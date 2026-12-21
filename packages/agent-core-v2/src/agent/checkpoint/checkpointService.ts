/* oxlint-disable typescript-eslint/no-unsafe-declaration-merging -- Event2 class+payload-interface declaration merging is the sanctioned event-declaration idiom. */
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import { join } from 'pathe';

import { createDecorator } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentConversationUndoParticipantRegistry } from '#/agent/contextMemory/conversationUndoParticipants';
import {
  IAgentFileCaptureService,
  readCapturedFile,
  sha256Hex,
  warnMissingFileCaptureOnce,
  type CapturedFileResult,
} from '#/agent/fileCapture/fileCapture';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { ToolDidExecuteContext } from '#/agent/toolExecutor/toolHooks';
import { Event2 } from '#/app/event/event2';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { IFileSystemStorageService } from '#/persistence/interface/storage';

export const CHECKPOINT_MAX_FILE_BYTES = 32 * 1024 * 1024;
export const CHECKPOINT_MAX_TURNS = 20;

export interface CheckpointRestoredPayload {
  readonly restored: readonly string[];
  readonly conflicts: readonly { readonly path: string; readonly reason: string }[];
}

export class CheckpointRestored extends Event2<CheckpointRestoredPayload> {
  static override readonly type = 'checkpoint.restored';
  static override readonly observable = true;
}
export interface CheckpointRestored extends CheckpointRestoredPayload {}

export const ITEM_ROLLBACK_MODES = {
  AUTO_LIGHT: 'auto_light',
  QUEUE_DRIVEN: 'queue_driven',
  WORKTREE: 'worktree',
} as const;

export type ItemRollbackMode = (typeof ITEM_ROLLBACK_MODES)[keyof typeof ITEM_ROLLBACK_MODES];

export const ITEM_ROLLBACK_STATUSES = {
  ROLLED_BACK: 'rolled_back',
  REFUSED_MODE: 'refused_mode',
  SNAPSHOT_NOT_FOUND: 'snapshot_not_found',
  GIT_UNAVAILABLE: 'git_unavailable',
} as const;

export type ItemRollbackStatus =
  (typeof ITEM_ROLLBACK_STATUSES)[keyof typeof ITEM_ROLLBACK_STATUSES];

export interface ItemSnapshot {
  readonly itemId: string;
  readonly cwd: string;
  readonly createdAt: string;
  readonly baseRef: string;
  readonly usedStashCreate: boolean;
  readonly initialUntracked: readonly string[];
  readonly initialTrackedDirty: readonly string[];
}

export interface ItemRollbackOptions {
  readonly mode: ItemRollbackMode;
  readonly patchLogDir?: string;
}

export interface ItemRollbackResult {
  readonly status: ItemRollbackStatus;
  readonly restoredTracked: readonly string[];
  readonly removedUntracked: readonly string[];
  readonly patchBackupPath?: string;
  readonly reason?: string;
}

export interface IAgentCheckpointService {
  readonly _serviceBrand: undefined;
  createItemSnapshot(itemId: string, cwd: string): Promise<ItemSnapshot | undefined>;
  rollbackItemSnapshot(itemId: string, options: ItemRollbackOptions): Promise<ItemRollbackResult>;
}

export const IAgentCheckpointService =
  createDecorator<IAgentCheckpointService>('agentCheckpointService');

interface FileSnapshot {
  readonly path: string;
  readonly existed: boolean | null;
  readonly preimageSha: string;
  readonly blobKey: string;
  afterSha: string | undefined;
}

interface CheckpointGroup {
  readonly turnId: number;
  contextLen: number;
  files: Map<string, FileSnapshot>;
  gaps: Set<string>;
}

export class AgentCheckpointService extends Disposable implements IAgentCheckpointService {
  declare readonly _serviceBrand: undefined;

  private readonly checkpoints = new Map<number, CheckpointGroup>();
  private readonly itemSnapshots = new Map<string, ItemSnapshot>();
  private readonly storageScope: string;

  constructor(
    @IAgentToolExecutorService toolExecutor: IAgentToolExecutorService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentConversationUndoParticipantRegistry
    undoRegistry: IAgentConversationUndoParticipantRegistry,
    @IAgentScopeContext agent: IAgentScopeContext,
    @IFileSystemStorageService private readonly storage: IFileSystemStorageService,
    @IHostFileSystem private readonly fs: IHostFileSystem,
    @IEventBus private readonly eventBus: IEventBus,
    @IFlagService private readonly flags: IFlagService,
    @IAgentFileCaptureService private readonly fileCapture?: IAgentFileCaptureService,
  ) {
    super();
    this.storageScope = agent.scope('checkpoints');
    if (this.flags.enabled(OPERATION_LOG_FLAG_ID)) return;
    this._register(
      toolExecutor.onWillExecuteTool((event) => {
        const writePaths = collectWritePaths(event.execution.accesses);
        if (writePaths.length === 0) return;
        event.waitUntil(this.capturePaths(event.turnId, event.toolCall?.id, writePaths));
      }),
    );
    this._register(
      toolExecutor.hooks.onDidExecuteTool.register('checkpoint-after', async (ctx, next) => {
        await this.recordAfterWrite(ctx);
        await next(ctx);
      }),
    );
    this._register(
      undoRegistry.register({
        id: 'checkpoint',
        reconcileAfterUndo: () => this.restoreAfterUndo(),
      }),
    );
  }

  private ensureGroup(turnId: number): CheckpointGroup {
    let group = this.checkpoints.get(turnId);
    if (group === undefined) {
      group = {
        turnId,
        contextLen: this.context.get().length,
        files: new Map(),
        gaps: new Set(),
      };
      this.checkpoints.set(turnId, group);
      if (this.checkpoints.size > CHECKPOINT_MAX_TURNS) {
        const oldest = [...this.checkpoints.keys()].toSorted((a, b) => a - b)[0];
        const evicted = oldest === undefined ? undefined : this.checkpoints.get(oldest);
        if (oldest !== undefined) this.checkpoints.delete(oldest);
        if (evicted !== undefined) void this.discardBlobs(evicted);
      }
    }
    return group;
  }

  private async capturePaths(
    turnId: number,
    callId: string | undefined,
    paths: readonly string[],
  ): Promise<void> {
    const group = this.ensureGroup(turnId);
    for (const path of paths) {
      if (group.files.has(path)) continue;
      const snapshot = await this.captureFile(path, callId);
      if (snapshot === null) {
        group.gaps.add('unreadable');
        continue;
      }
      group.files.set(path, snapshot);
    }
  }

  private async captureFile(
    path: string,
    callId: string | undefined,
  ): Promise<FileSnapshot | null> {
    const read = (): Promise<CapturedFileResult> =>
      readCapturedFile(this.fs, path, CHECKPOINT_MAX_FILE_BYTES);
    let result: CapturedFileResult;
    if (this.fileCapture !== undefined) {
      result = await this.fileCapture.capturePreImage(callId, path, CHECKPOINT_MAX_FILE_BYTES, read);
    } else {
      warnMissingFileCaptureOnce(this);
      result = await read();
    }
    if (result.kind === 'oversize') return null;

    const existed = result.kind === 'bytes' ? true : result.kind === 'missing' ? false : null;
    const key = `${sha256Hex(path).slice(0, 16)}-${randomUUID()}.bin`;
    if (result.kind === 'bytes' && result.bytes.length > 0) {
      await this.storage.write(this.storageScope, key, result.bytes, { atomic: true });
    }
    return {
      path,
      existed,
      preimageSha: result.kind === 'bytes' ? result.sha256 : '',
      blobKey: key,
      afterSha: undefined,
    };
  }

  private async recordAfterWrite(ctx: ToolDidExecuteContext): Promise<void> {
    if (ctx.outcome !== 'executed') return;
    const writePaths = collectWritePaths(ctx.accesses);
    if (writePaths.length === 0) return;
    const group = this.checkpoints.get(ctx.turnId);
    if (group === undefined) return;
    const callId = ctx.toolCall?.id;
    for (const path of writePaths) {
      const snapshot = group.files.get(path);
      if (snapshot === undefined) continue;
      const read = (): Promise<CapturedFileResult> =>
        readCapturedFile(this.fs, path, CHECKPOINT_MAX_FILE_BYTES);
      let after: CapturedFileResult;
      if (this.fileCapture !== undefined) {
        after = await this.fileCapture.capturePostImage(callId, path, CHECKPOINT_MAX_FILE_BYTES, read);
      } else {
        warnMissingFileCaptureOnce(this);
        after = await read();
      }
      snapshot.afterSha = after.kind === 'bytes' ? after.sha256 : undefined;
    }
  }

  private async restoreAfterUndo(): Promise<void> {
    const currentLen = this.context.get().length;
    const restored: string[] = [];
    const conflicts: Array<{ path: string; reason: string }> = [];
    const outcomes = new Map<string, string>();
    const undone = [...this.checkpoints.entries()]
      .filter(([, group]) => group.contextLen > currentLen)
      .toSorted((a, b) => b[0] - a[0]);
    for (const [turnId, group] of undone) {
      for (const [path, snapshot] of group.files) {
        const previous = outcomes.get(path);
        if (previous !== undefined && previous !== 'restored') continue;
        const outcome = await this.restoreFile(path, snapshot, previous === undefined);
        if (previous !== undefined) continue;
        outcomes.set(path, outcome);
        if (outcome === 'restored') restored.push(path);
        else if (outcome !== 'skipped') conflicts.push({ path, reason: outcome });
      }
      this.checkpoints.delete(turnId);
      await this.discardBlobs(group);
    }
    if (restored.length > 0 || conflicts.length > 0) {
      this.eventBus.publish(new CheckpointRestored({ restored, conflicts }));
    }
  }

  private async restoreFile(
    path: string,
    snapshot: FileSnapshot,
    guarded: boolean,
  ): Promise<string> {
    try {
      const current = await this.fs.readBytes(path, CHECKPOINT_MAX_FILE_BYTES + 1);
      if (guarded && snapshot.afterSha !== undefined && sha256Hex(current) !== snapshot.afterSha) {
        return 'manual_edit';
      }
    } catch {
      if (!snapshot.existed) return 'skipped';
      return 'deleted';
    }
    if (!snapshot.existed) {
      if (snapshot.existed === null || snapshot.afterSha === undefined) return 'unknown_preimage';
      await this.fs.remove(path).catch(() => {});
      return 'restored';
    }
    const bytes = await this.storage.read(this.storageScope, snapshot.blobKey).catch(() => {});
    if (bytes === undefined) return 'missing_payload';
    await this.fs.writeBytes(path, bytes);
    return 'restored';
  }

  private async discardBlobs(group: CheckpointGroup): Promise<void> {
    for (const snapshot of group.files.values()) {
      await this.storage.delete(this.storageScope, snapshot.blobKey).catch(() => {});
    }
  }

  async createItemSnapshot(itemId: string, cwd: string): Promise<ItemSnapshot | undefined> {
    const snapshot = await createItemSnapshot(itemId, cwd);
    if (snapshot !== undefined) {
      this.itemSnapshots.set(itemId, snapshot);
    }
    return snapshot;
  }

  async rollbackItemSnapshot(
    itemId: string,
    options: ItemRollbackOptions,
  ): Promise<ItemRollbackResult> {
    const snapshot = this.itemSnapshots.get(itemId);
    if (snapshot === undefined) {
      return {
        status: ITEM_ROLLBACK_STATUSES.SNAPSHOT_NOT_FOUND,
        restoredTracked: [],
        removedUntracked: [],
        reason: `No item snapshot recorded for ${itemId}`,
      };
    }
    const result = await rollbackItemSnapshot(snapshot, options);
    if (result.status === ITEM_ROLLBACK_STATUSES.ROLLED_BACK) {
      this.itemSnapshots.delete(itemId);
    }
    return result;
  }

  private async clearScope(): Promise<void> {
    this.checkpoints.clear();
    this.itemSnapshots.clear();
    const keys = await this.storage.list(this.storageScope).catch(() => [] as string[]);
    for (const key of keys) {
      await this.storage.delete(this.storageScope, key).catch(() => {});
    }
  }

  override dispose(): Promise<void> {
    super.dispose();
    return this.clearScope();
  }
}

interface GitExecResult {
  readonly exitCode: number | null;
  readonly stdout: string;
  readonly stderr: string;
}

function runGitCommand(cwd: string, args: readonly string[]): Promise<GitExecResult> {
  return new Promise<GitExecResult>((resolve) => {
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    const child = spawn('git', args, {
      cwd,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });
    child.stdout?.on('data', (chunk: Buffer) => out.push(chunk));
    child.stderr?.on('data', (chunk: Buffer) => err.push(chunk));
    child.on('error', (error) => {
      resolve({
        exitCode: null,
        stdout: Buffer.concat(out).toString('utf8'),
        stderr: error.message,
      });
    });
    child.on('close', (code) => {
      resolve({
        exitCode: code,
        stdout: Buffer.concat(out).toString('utf8'),
        stderr: Buffer.concat(err).toString('utf8'),
      });
    });
  });
}

function splitNonEmptyLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

export async function createItemSnapshot(
  itemId: string,
  cwd: string,
): Promise<ItemSnapshot | undefined> {
  if (cwd.trim().length === 0) return undefined;
  const headRes = await runGitCommand(cwd, ['rev-parse', '--verify', 'HEAD']);
  if (headRes.exitCode !== 0) return undefined;
  const headSha = headRes.stdout.trim();
  if (headSha.length === 0) return undefined;

  const stashRes = await runGitCommand(cwd, ['stash', 'create']);
  const stashSha = stashRes.exitCode === 0 ? stashRes.stdout.trim() : '';
  const usedStashCreate = stashSha.length > 0;
  const baseRef = usedStashCreate ? stashSha : headSha;

  const untrackedRes = await runGitCommand(cwd, ['ls-files', '--others', '--exclude-standard']);
  const initialUntracked =
    untrackedRes.exitCode === 0 ? splitNonEmptyLines(untrackedRes.stdout) : [];

  const dirtyRes = await runGitCommand(cwd, ['diff', '--name-only', 'HEAD']);
  const initialTrackedDirty = dirtyRes.exitCode === 0 ? splitNonEmptyLines(dirtyRes.stdout) : [];

  return {
    itemId,
    cwd,
    createdAt: new Date().toISOString(),
    baseRef,
    usedStashCreate,
    initialUntracked,
    initialTrackedDirty,
  };
}

export async function rollbackItemSnapshot(
  snapshot: ItemSnapshot,
  options: ItemRollbackOptions,
): Promise<ItemRollbackResult> {
  if (options.mode === ITEM_ROLLBACK_MODES.AUTO_LIGHT) {
    return {
      status: ITEM_ROLLBACK_STATUSES.REFUSED_MODE,
      restoredTracked: [],
      removedUntracked: [],
      reason: 'Auto-rollback is disabled in auto_light mode',
    };
  }

  const verifyRes = await runGitCommand(snapshot.cwd, ['rev-parse', '--verify', snapshot.baseRef]);
  if (verifyRes.exitCode !== 0) {
    return {
      status: ITEM_ROLLBACK_STATUSES.GIT_UNAVAILABLE,
      restoredTracked: [],
      removedUntracked: [],
      reason: `Snapshot ref ${snapshot.baseRef} is no longer valid`,
    };
  }

  const diffRes = await runGitCommand(snapshot.cwd, ['diff', '--no-color', snapshot.baseRef]);
  let patchBackupPath: string | undefined;
  if (
    options.patchLogDir !== undefined &&
    diffRes.exitCode === 0 &&
    diffRes.stdout.trim().length > 0
  ) {
    await mkdir(options.patchLogDir, { recursive: true });
    const safeId = snapshot.itemId.replaceAll(/[^a-zA-Z0-9._-]+/g, '_').slice(0, 64);
    const stamp = new Date().toISOString().replaceAll(/[:.]/g, '-');
    patchBackupPath = join(options.patchLogDir, `${safeId}-${stamp}.patch`);
    await writeFile(patchBackupPath, diffRes.stdout, 'utf8');
  }

  const changedTrackedRes = await runGitCommand(snapshot.cwd, [
    'diff',
    '--name-only',
    snapshot.baseRef,
  ]);
  const changedTracked =
    changedTrackedRes.exitCode === 0 ? splitNonEmptyLines(changedTrackedRes.stdout) : [];
  const restoredTracked: string[] = [];
  if (changedTracked.length > 0) {
    const restoreRes = await runGitCommand(snapshot.cwd, [
      'restore',
      '--worktree',
      `--source=${snapshot.baseRef}`,
      '--',
      ...changedTracked,
    ]);
    if (restoreRes.exitCode === 0) {
      restoredTracked.push(...changedTracked);
    } else {
      const checkoutRes = await runGitCommand(snapshot.cwd, [
        'checkout',
        snapshot.baseRef,
        '--',
        ...changedTracked,
      ]);
      if (checkoutRes.exitCode === 0) {
        restoredTracked.push(...changedTracked);
      }
    }
  }

  const currentUntrackedRes = await runGitCommand(snapshot.cwd, [
    'ls-files',
    '--others',
    '--exclude-standard',
  ]);
  const currentUntracked =
    currentUntrackedRes.exitCode === 0 ? splitNonEmptyLines(currentUntrackedRes.stdout) : [];
  const initialUntrackedSet = new Set(snapshot.initialUntracked);
  const patchDirPrefix =
    options.patchLogDir === undefined
      ? undefined
      : options.patchLogDir.replaceAll('\\', '/').replace(/\/+$/, '');
  const removedUntracked: string[] = [];
  for (const relPath of currentUntracked) {
    if (initialUntrackedSet.has(relPath)) continue;
    const absPath = join(snapshot.cwd, relPath);
    const normalizedAbs = absPath.replaceAll('\\', '/');
    if (
      patchDirPrefix !== undefined &&
      (normalizedAbs === patchDirPrefix || normalizedAbs.startsWith(`${patchDirPrefix}/`))
    ) {
      continue;
    }
    await rm(absPath, { force: true }).catch(() => {});
    removedUntracked.push(relPath);
  }

  return {
    status: ITEM_ROLLBACK_STATUSES.ROLLED_BACK,
    restoredTracked,
    removedUntracked,
    ...(patchBackupPath === undefined ? {} : { patchBackupPath }),
  };
}

function collectWritePaths(
  accesses: readonly { kind: string; operation?: string; path?: string }[] | undefined,
): string[] {
  const paths: string[] = [];
  for (const access of accesses ?? []) {
    if (access.kind !== 'file') continue;
    if (access.operation === 'write' || access.operation === 'readwrite') {
      if (access.path !== undefined) paths.push(access.path);
    }
  }
  return paths;
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentCheckpointService,
  AgentCheckpointService,
  ScopeActivation.OnScopeCreated,
  'checkpoint',
);
