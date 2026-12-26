import { join } from 'pathe';

import { Service } from '#/_base/di/service';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { IAgentEnvironmentService } from '#/agent/environmentBinding/agentEnvironment';
import {
  IAgentFileCaptureService,
  readCapturedFile,
  warnMissingFileCaptureOnce,
  type CapturedFileResult,
} from '#/agent/fileCapture/fileCapture';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolExecutorService, type AgentToolDecisionContext } from '#/agent/toolExecutor/toolExecutor';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import { didExecuteContextOf } from '#/agent/toolExecutor/toolResult';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import type { EnvironmentLease } from '#/environment/environment';
import { EnvironmentError } from '#/environment/environmentRegistry';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import { OperationSnapshotStore } from '#/features/operationLog/operationSnapshotStore';
import { IHostClock } from '#/os/interface/hostClock';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { SubagentSpawned } from '#/features/subagent/session/mirrorAgentRun';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { resolveWorkspacePath } from '#/session/workspaceContext/workspacePaths';

import { FileSnapshotStore, snapshotContentHash, snapshotPathKey } from './fileSnapshotStore';
import {
  SNAPSHOT_DIR_NAME,
  SNAPSHOT_MAX_BYTES,
  SNAPSHOT_PRUNE_INTERVAL_MS,
  SNAPSHOT_PRUNE_MAX_AGE_MS,
  SNAPSHOT_PRUNE_MAX_BYTES_PER_PATH,
  SNAPSHOT_PRUNE_MAX_PER_PATH,
  SNAPSHOT_PRUNE_MIN_OBJECT_AGE_MS,
  resolveSnapshotTarget,
  type ISnapshotService,
  type ISnapshotStore,
  type SnapshotTarget,
} from './snapshot';

let nextPruneAt = 0;

const snapshotWriteLocks = new Map<string, Promise<void>>();
const MAX_PENDING = 512;

function writtenContent(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null) return undefined;
  const content = (args as { content?: unknown }).content;
  return typeof content === 'string' ? content : undefined;
}

export class SnapshotService extends Service implements ISnapshotService {
  declare readonly _serviceBrand: undefined;

  readonly store: ISnapshotStore;

  private readonly pending = new Map<
    string,
    {
      readonly path: string;
      readonly id: string;
      readonly hash: string;
      readonly after?: { readonly hash: string; readonly size: number };
    }
  >();
  private readonly releases = new Map<string, () => void>();

  constructor(
    @IAgentScopeContext private readonly agentCtx: IAgentScopeContext,
    @ISessionContext private readonly sessionCtx: ISessionContext,
    @IBootstrapService bootstrap: IBootstrapService,
    @IAgentEnvironmentService private readonly environment: IAgentEnvironmentService,
    @ISessionWorkspaceContext private readonly workspaceCtx: ISessionWorkspaceContext,
    @IHostClock private readonly clock: IHostClock,
    @IAgentToolExecutorService private readonly toolExecutor: IAgentToolExecutorService,
    @IEventBus eventBus: IEventBus,
    @IFlagService private readonly flags?: IFlagService,
    @IAgentFileCaptureService private readonly fileCapture?: IAgentFileCaptureService,
  ) {
    super();
    if (this.flags?.enabled(OPERATION_LOG_FLAG_ID) === true) {
      this.store = new OperationSnapshotStore(workspaceCtx.workDir);
      return;
    }
    this.store = new FileSnapshotStore(join(bootstrap.storeDir, SNAPSHOT_DIR_NAME));
    this._register(
      toolExecutor.registerHook({
        beforeExecute: async (context) => {
          await this.captureBeforeExecution(context);
        },
      }),
    );
    this._register(
      toolExecutor.registerHook({
        afterExecute: async (context) => {
          const executed = didExecuteContextOf(context);
          await this.onDidExecuteTool(
            executed.toolCall.id,
            executed.outcome,
            executed.result.isError === true,
          );
        },
      }),
    );
    this._register(
      eventBus.subscribe(SubagentSpawned, (event) => {
        this.onSubagentSpawned(event);
      }),
    );
    void this.pruneIfDue().catch(onUnexpectedError);
  }

  async list(path: string) {
    const lease = await this.environment.acquireWhenReady(['fs']);
    try {
      const semantics = lease.environment.path;
      if (semantics === undefined) throw new Error('Snapshot path semantics are unavailable');
      return await this.store.list(
        resolveWorkspacePath(semantics, this.workspaceCtx.workDir, path),
      );
    } finally {
      lease.dispose();
    }
  }

  private async captureBeforeExecution(context: AgentToolDecisionContext): Promise<void> {
    const execution = toolExecutionMetadata(context.prepared, context.call.name);
    const target = resolveSnapshotTarget(execution?.display, context.args);
    if (target === undefined) return;
    const content = target.mode === 'overwrite' ? writtenContent(context.args) : undefined;
    await this.capture(context.call.id, target, content);
  }

  private async onDidExecuteTool(
    callId: string | undefined,
    outcome: string,
    failed: boolean,
  ): Promise<void> {
    if (callId === undefined) return;
    try {
      const entry = this.pending.get(callId);
      if (entry === undefined) return;
      this.pending.delete(callId);
      if (outcome !== 'executed') {
        await this.store.remove(entry.path, entry.id);
        return;
      }
      if (failed) {
        const after = await this.readImage('post', callId, entry.path);
        if (after.kind !== 'bytes') return;
        const hash = after.sha256;
        if (entry.hash !== '' && hash === entry.hash) {
          await this.store.remove(entry.path, entry.id);
        } else {
          await this.store.complete(entry.path, entry.id, {
            hash,
            size: after.bytes.byteLength,
          });
        }
        return;
      }
      if (entry.hash === '') return;
      if (entry.after !== undefined) {
        await this.store.complete(entry.path, entry.id, entry.after);
        return;
      }
      const after = await this.readImage('post', callId, entry.path);
      if (after.kind !== 'bytes') return;
      await this.store.complete(entry.path, entry.id, {
        hash: after.sha256,
        size: after.bytes.byteLength,
      });
    } finally {
      this.release(callId);
    }
  }

  private onSubagentSpawned(event: SubagentSpawned): void {
    if (event.callerAgentId !== this.agentCtx.agentId) return;
    void this.store
      .markAgent({
        agentId: event.subagentId,
        sessionId: this.sessionCtx.sessionId,
        at: this.clock.now(),
        cwd: this.sessionCtx.cwd,
        profileName: event.subagentName,
        ...(event.parentAgentId === undefined ? {} : { parentAgentId: event.parentAgentId }),
        ...(event.swarmIndex === undefined ? {} : { swarmIndex: event.swarmIndex }),
      })
      .catch(onUnexpectedError);
  }

  private async pruneIfDue(): Promise<void> {
    const now = this.clock.now();
    if (now.getTime() < nextPruneAt) return;
    nextPruneAt = now.getTime() + SNAPSHOT_PRUNE_INTERVAL_MS;
    await this.store.prune({
      now,
      maxPerPath: SNAPSHOT_PRUNE_MAX_PER_PATH,
      maxBytesPerPath: SNAPSHOT_PRUNE_MAX_BYTES_PER_PATH,
      maxAgeMs: SNAPSHOT_PRUNE_MAX_AGE_MS,
      minObjectAgeMs: SNAPSHOT_PRUNE_MIN_OBJECT_AGE_MS,
    });
  }

  private async capture(
    callId: string,
    target: SnapshotTarget,
    content: string | undefined,
  ): Promise<void> {
    this.releases.set(callId, await this.acquire(target.path));
    try {
      await this.captureInner(callId, target, content);
    } catch (error) {
      onUnexpectedError(error);
      this.release(callId);
    }
  }

  private async acquire(path: string): Promise<() => void> {
    const key = snapshotPathKey(path);
    const previous = snapshotWriteLocks.get(key) ?? Promise.resolve();
    let release!: () => void;
    const current = new Promise<void>((resolve) => {
      release = resolve;
    });
    const tail = previous.then(() => current);
    snapshotWriteLocks.set(key, tail);
    await previous;
    return () => {
      release();
      if (snapshotWriteLocks.get(key) === tail) snapshotWriteLocks.delete(key);
    };
  }

  private release(callId: string): void {
    const release = this.releases.get(callId);
    if (release === undefined) return;
    this.releases.delete(callId);
    release();
  }

  private async captureInner(
    callId: string,
    target: SnapshotTarget,
    content: string | undefined,
  ): Promise<void> {
    const pre = await this.readImage('pre', callId, target.path);
    if (pre.kind === 'missing') return;
    const at = this.clock.now();
    const record =
      pre.kind === 'bytes'
        ? await this.store.record({
            path: target.path,
            at,
            tool: target.tool,
            mode: target.mode,
            size: pre.bytes.byteLength,
            bytes: pre.bytes,
            sessionId: this.sessionCtx.sessionId,
            agentId: this.agentCtx.agentId,
          })
        : await this.store.record({
            path: target.path,
            at,
            tool: target.tool,
            mode: target.mode,
            size: pre.kind === 'oversize' ? pre.size : 0,
            skipped: pre.kind === 'oversize' ? 'max-size' : 'unreadable',
            sessionId: this.sessionCtx.sessionId,
            agentId: this.agentCtx.agentId,
          });
    this.pending.set(callId, {
      path: target.path,
      id: record.id,
      hash: record.hash,
      ...(content === undefined
        ? {}
        : {
            after: {
              hash: snapshotContentHash(new TextEncoder().encode(content)),
              size: Buffer.byteLength(content, 'utf8'),
            },
          }),
    });
    while (this.pending.size > MAX_PENDING) {
      const oldest = this.pending.keys().next().value;
      if (oldest === undefined) break;
      this.pending.delete(oldest);
    }
  }

  private async readImage(
    phase: 'pre' | 'post',
    callId: string,
    path: string,
  ): Promise<CapturedFileResult> {
    let lease: EnvironmentLease;
    try {
      lease = await this.environment.acquireWhenReady(['fs']);
    } catch (error) {
      if (error instanceof EnvironmentError) return { kind: 'unreadable' };
      throw error;
    }
    try {
      const fs = lease.environment.fs;
      const semantics = lease.environment.path;
      if (fs === undefined || semantics === undefined) return { kind: 'unreadable' };
      const absolute = resolveWorkspacePath(semantics, this.workspaceCtx.workDir, path);
      const read = (): Promise<CapturedFileResult> =>
        readCapturedFile(fs, absolute, SNAPSHOT_MAX_BYTES, { verifyExactSize: true });
      if (this.fileCapture === undefined) {
        warnMissingFileCaptureOnce(this);
        return await read();
      }
      return phase === 'pre'
        ? await this.fileCapture.capturePreImage(callId, absolute, SNAPSHOT_MAX_BYTES, read)
        : await this.fileCapture.capturePostImage(callId, absolute, SNAPSHOT_MAX_BYTES, read);
    } finally {
      lease.dispose();
    }
  }
}
