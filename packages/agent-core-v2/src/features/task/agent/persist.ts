import { existsSync } from 'node:fs';
import { open, stat } from 'node:fs/promises';

import { join } from 'pathe';

import type { EnvironmentPath } from '#/environment/environment';
import { BugIndicatingError } from '#/errors';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import type { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import type { IFileSystemStorageService } from '#/persistence/interface/storage';
import { ExternalFileBody, OutputBody, TOOL_OUTPUT_CLOSED_ERROR } from '@moonshot-ai/core/tool/output-store';
import type { ToolOutput } from '@moonshot-ai/core/tool/types';

import { alignToCharacterStart } from './textAlign';
import type { AgentTaskInfo, AgentTaskStatus } from './types';

const VALID_TASK_ID: RegExp = /^[a-z0-9]+(?:-[a-z0-9]+)*-[0-9a-z]{8}$/;

const TASK_READ_CONCURRENCY = 16;

const TASKS_SCOPE = 'tasks';
const OUTPUT_LOG_KEY = 'output.log';
const JSON_SUFFIX = '.json';

const OUTPUT_TAIL_ALIGN_BYTES = 4;

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

type PersistedTask = AgentTaskInfo;

type DiskPersistedTask = PersistedTask | LegacyPersistedTask;

export interface AgentTaskPersistenceRoot {
  readonly dir: string;
  readonly scope: string;
}

export interface AgentTaskSpillTarget {
  readonly fs: IHostFileSystem;
  readonly dir: string;
  readonly path?: Pick<EnvironmentPath, 'join'>;
}

export interface AgentTaskStoredOutputSnapshot {
  readonly outputPath: string;
  readonly outputSizeBytes: number;
  readonly previewBytes: number;
  readonly truncated: boolean;
  readonly preview: string;
}

interface ListedTask {
  readonly keyId: string;
  readonly task: PersistedTask;
}

interface TaskOutputData {
  readonly root: AgentTaskPersistenceRoot;
  readonly data: Uint8Array;
}

interface TaskOutputLocation {
  readonly root: AgentTaskPersistenceRoot;
  readonly totalBytes: number;
}

function validateTaskId(taskId: string): void {
  if (!VALID_TASK_ID.test(taskId)) {
    throw new BugIndicatingError(`Invalid task id: "${taskId}"`);
  }
}

export function isTaskOutputFilePath(
  path: string,
  agentDir: string,
  pathApi: Pick<EnvironmentPath, 'isAbsolute' | 'relative'>,
): boolean {
  if (!pathApi.isAbsolute(path) || path.includes('\0')) return false;
  const parts = pathApi.relative(agentDir, path).replaceAll('\\', '/').split('/');
  return (
    parts.length === 3 &&
    parts[0] === TASKS_SCOPE &&
    VALID_TASK_ID.test(parts[1]!) &&
    parts[2] === OUTPUT_LOG_KEY
  );
}

export class AgentTaskPersistence {
  private readonly mirrors = new WeakMap<
    IHostFileSystem,
    Map<string, { readonly scope: string; readonly size: number }>
  >();
  private readonly bodies = new Map<string, OutputBody>();
  private readonly outputs = new Map<string, ToolOutput>();
  private readonly outputTails = new Map<string, Promise<unknown>>();

  constructor(
    private readonly agentDir: string,
    private readonly agentScope: string,
    private readonly docs: IAtomicDocumentStore,
    private readonly bytes: IFileSystemStorageService,
    private readonly fallbackRoot?: AgentTaskPersistenceRoot,
    private readonly spillTarget?: () => AgentTaskSpillTarget | undefined,
  ) {}

  private primaryRoot(): AgentTaskPersistenceRoot {
    return { dir: this.agentDir, scope: this.agentScope };
  }

  private tasksScope(root: AgentTaskPersistenceRoot = this.primaryRoot()): string {
    return `${root.scope}/${TASKS_SCOPE}`;
  }

  private taskOutputScope(
    taskId: string,
    root: AgentTaskPersistenceRoot = this.primaryRoot(),
  ): string {
    validateTaskId(taskId);
    return `${root.scope}/${TASKS_SCOPE}/${taskId}`;
  }

  private taskOutputFileAt(taskId: string, root: AgentTaskPersistenceRoot): string {
    validateTaskId(taskId);
    return join(root.dir, TASKS_SCOPE, taskId, OUTPUT_LOG_KEY);
  }

  private async outputPathFor(taskId: string, output: TaskOutputData): Promise<string> {
    const target = this.spillTarget?.();
    if (target !== undefined && (await this.mirrorOutput(taskId, output, target))) {
      return (target.path?.join ?? join)(target.dir, `${taskId}.log`);
    }
    return this.taskOutputFileAt(taskId, output.root);
  }

  private async mirrorOutput(
    taskId: string,
    output: TaskOutputData,
    target: AgentTaskSpillTarget,
  ): Promise<boolean> {
    const mirrors =
      this.mirrors.get(target.fs) ??
      new Map<string, { readonly scope: string; readonly size: number }>();
    this.mirrors.set(target.fs, mirrors);
    const path = (target.path?.join ?? join)(target.dir, `${taskId}.log`);
    const mirrored = mirrors.get(path);
    if (mirrored?.scope === output.root.scope && mirrored.size === output.data.byteLength)
      return true;
    try {
      await target.fs.mkdir(target.dir, { recursive: true });
      await target.fs.writeText(path, textDecoder.decode(output.data));
      mirrors.set(path, { scope: output.root.scope, size: output.data.byteLength });
      return true;
    } catch {
      mirrors.delete(path);
      return false;
    }
  }

  private serializeOutput<T>(taskId: string, operation: () => Promise<T>): Promise<T> {
    validateTaskId(taskId);
    const run = (this.outputTails.get(taskId) ?? Promise.resolve())
      .catch((error) => {
        void error;
      })
      .then(operation);
    this.outputTails.set(taskId, run);
    return run.finally(() => {
      if (this.outputTails.get(taskId) === run) this.outputTails.delete(taskId);
    });
  }

  taskOutputFile(taskId: string): string {
    return this.taskOutputFileAt(taskId, this.primaryRoot());
  }

  taskOutputPhysicalPath(taskId: string): string {
    return this.taskOutputPhysicalFile(taskId);
  }

  private taskOutputPhysicalFile(taskId: string): string {
    return (
      this.bytes.pathFor?.(this.taskOutputScope(taskId), OUTPUT_LOG_KEY) ??
      this.taskOutputFileAt(taskId, this.primaryRoot())
    );
  }

  open(taskId: string): ToolOutput {
    const current = this.outputs.get(taskId);
    if (current !== undefined && current.closed !== true) return current;
    const body: OutputBody = this.bodies.get(taskId) ?? this.createOutputBody(taskId);
    this.bodies.set(taskId, body);
    const output = body.open();
    this.outputs.set(taskId, output);
    return output;
  }

  openExternalFile(taskId: string): ToolOutput {
    validateTaskId(taskId);
    if (!(this.bodies.get(taskId) instanceof ExternalFileBody)) {
      this.bodies.set(taskId, new ExternalFileBody(this.taskOutputPhysicalFile(taskId), 0o700));
      this.outputs.delete(taskId);
    }
    return this.open(taskId);
  }

  private createOutputBody(taskId: string): StorageOutputBody {
    const scope = this.taskOutputScope(taskId);
    const size = this.bytes.sizeSync(scope, OUTPUT_LOG_KEY) ?? 0;
    return new StorageOutputBody(this.bytes, scope, OUTPUT_LOG_KEY, size);
  }

  async writeTask(task: PersistedTask): Promise<void> {
    validateTaskId(task.taskId);
    await this.docs.set(this.tasksScope(), `${task.taskId}${JSON_SUFFIX}`, task);
  }

  async readTask(taskId: string): Promise<PersistedTask | undefined> {
    validateTaskId(taskId);
    const key = `${taskId}${JSON_SUFFIX}`;
    const task = await this.docs.get<DiskPersistedTask>(this.tasksScope(), key);
    if (task !== undefined) {
      return isReadablePersistedTask(task) ? normalizePersistedTask(task) : undefined;
    }
    const fallbackRoot = this.fallbackRoot;
    if (fallbackRoot === undefined) return undefined;
    const fallback = await this.docs.get<DiskPersistedTask>(this.tasksScope(fallbackRoot), key);
    if (fallback === undefined || !isReadablePersistedTask(fallback)) return undefined;
    return normalizePersistedTask(fallback);
  }

  async appendTaskOutput(taskId: string, chunk: string): Promise<void> {
    if (chunk.length === 0) return;
    await this.serializeOutput(taskId, async () => {
      const output = this.open(taskId);
      const previousSize = output.preview(0).totalBytes;
      if (output.append(chunk) === undefined) {
        throw new Error(output.error() ?? `Unable to append task output: ${taskId}`);
      }
      await output.flush();
      const size = previousSize + textEncoder.encode(chunk).byteLength;
      const target = this.spillTarget?.();
      if (target === undefined) return;
      const path = (target.path?.join ?? join)(target.dir, `${taskId}.log`);
      const mirrors = this.mirrors.get(target.fs);
      const mirrored = mirrors?.get(path);
      if (mirrored?.scope === this.agentScope && mirrored.size === previousSize) {
        try {
          await target.fs.appendText(path, chunk);
          mirrors!.set(path, { scope: this.agentScope, size });
        } catch {
          mirrors!.delete(path);
        }
        return;
      }
      const persisted = await this.readTaskOutputData(taskId);
      if (persisted !== undefined) await this.mirrorOutput(taskId, persisted, target);
    });
  }

  writeTaskOutput(taskId: string, text: string): Promise<string> {
    return this.serializeOutput(taskId, async () => {
      await this.bytes.write(this.taskOutputScope(taskId), OUTPUT_LOG_KEY, textEncoder.encode(text), { atomic: true });
      return this.taskOutputFileAt(taskId, this.primaryRoot());
    });
  }

  async taskOutputSizeBytes(taskId: string): Promise<number> {
    await this.flushTaskOutput(taskId);
    if (existsSync(this.taskOutputPhysicalFile(taskId))) {
      const size = await this.physicalFileSize(taskId);
      if (size !== undefined) return size;
    }
    const location = await this.locateTaskOutput(taskId);
    return location?.totalBytes ?? 0;
  }

  async taskOutputExists(taskId: string): Promise<boolean> {
    if (existsSync(this.taskOutputPhysicalFile(taskId))) return true;
    return (await this.locateTaskOutput(taskId)) !== undefined;
  }

  async readTaskOutputBytes(taskId: string, offset: number, maxBytes: number): Promise<string> {
    const start = Math.max(0, Math.trunc(offset));
    const limit = Math.max(0, Math.trunc(maxBytes));
    validateTaskId(taskId);
    if (limit === 0) return '';
    await this.flushTaskOutput(taskId);
    const slice = await this.readPhysicalSlice(taskId, start, limit);
    if (slice !== undefined) return textDecoder.decode(slice.data);
    const output = await this.readTaskOutputData(taskId);
    if (output === undefined || start >= output.data.byteLength) return '';
    const end = Math.min(output.data.byteLength, start + limit);
    return textDecoder.decode(output.data.subarray(start, end));
  }

  async readExternalOutputSlice(
    taskId: string,
    offset: number,
    maxBytes: number,
  ): Promise<
    { readonly offset: number; readonly totalBytes: number; readonly data: Uint8Array } | undefined
  > {
    validateTaskId(taskId);
    const start = Math.max(0, Math.trunc(offset));
    const limit = Math.max(0, Math.trunc(maxBytes));
    const size = await this.physicalFileSize(taskId);
    if (size === undefined) return undefined;
    if (limit === 0 || start >= size) {
      return { totalBytes: size, offset: Math.min(start, size), data: new Uint8Array() };
    }
    const file = await open(this.taskOutputPhysicalFile(taskId), 'r').catch(
      (error: unknown) => {
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') return;
        throw error;
      },
    );
    if (file === undefined) return undefined;
    try {
      const end = Math.min(size, start + limit);
      const data = Buffer.alloc(end - start);
      const { bytesRead } = await file.read(data, 0, data.byteLength, start);
      return { totalBytes: size, offset: start, data: data.subarray(0, bytesRead) };
    } finally {
      await file.close();
    }
  }

  async readTaskOutputTailBytes(
    taskId: string,
    maxBytes: number,
  ): Promise<{ readonly offset: number; readonly data: Uint8Array } | undefined> {
    validateTaskId(taskId);
    await this.flushTaskOutput(taskId);
    if (existsSync(this.taskOutputPhysicalFile(taskId))) {
      const limit = Math.max(0, Math.trunc(maxBytes));
      const size = await this.physicalFileSize(taskId);
      if (size !== undefined) {
        const offset = Math.max(0, size - limit);
        if (offset === size || limit === 0) return { offset: size, data: new Uint8Array() };
        const slice = await this.readPhysicalSlice(taskId, offset, limit);
        if (slice !== undefined) return { offset: slice.offset, data: slice.data };
      }
    }
    const roots =
      this.fallbackRoot === undefined
        ? [this.primaryRoot()]
        : [this.primaryRoot(), this.fallbackRoot];
    for (const root of roots) {
      const scope = this.taskOutputScope(taskId, root);
      const size = await this.bytes.size(scope, OUTPUT_LOG_KEY);
      if (size === undefined) continue;
      const offset = Math.max(0, size - Math.max(0, Math.trunc(maxBytes)));
      if (offset === size) return { offset, data: new Uint8Array() };
      const parts: Uint8Array[] = [];
      for await (const part of this.bytes.readStream(scope, OUTPUT_LOG_KEY, {
        start: offset,
        end: size - 1,
      })) {
        parts.push(part);
      }
      return { offset, data: Buffer.concat(parts) };
    }
    return undefined;
  }

  async readTaskOutputSnapshot(
    taskId: string,
    maxPreviewBytes: number,
  ): Promise<AgentTaskStoredOutputSnapshot | undefined> {
    const previewLimit = Math.max(0, Math.trunc(maxPreviewBytes));
    const location = await this.locateTaskOutput(taskId);
    if (location === undefined) return this.readPhysicalSnapshot(taskId, previewLimit);
    const previewBytes = Math.min(previewLimit, location.totalBytes);
    if (previewBytes === 0 || location.totalBytes === 0) {
      return {
        outputPath: this.taskOutputFileAt(taskId, location.root),
        outputSizeBytes: location.totalBytes,
        previewBytes,
        truncated: previewBytes < location.totalBytes,
        preview: '',
      };
    }
    const from = location.totalBytes - previewBytes;
    const start = Math.max(0, from - OUTPUT_TAIL_ALIGN_BYTES);
    const window = await this.readOutputRange(
      taskId,
      location.root,
      start,
      location.totalBytes - 1,
    );
    const offset = alignToCharacterStart(window, from - start);
    return {
      outputPath: this.taskOutputFileAt(taskId, location.root),
      outputSizeBytes: location.totalBytes,
      previewBytes,
      truncated: previewBytes < location.totalBytes,
      preview: textDecoder.decode(window.subarray(offset)),
    };
  }

  private async readPhysicalSnapshot(
    taskId: string,
    previewLimit: number,
  ): Promise<AgentTaskStoredOutputSnapshot | undefined> {
    const physicalSize = await this.physicalFileSize(taskId);
    if (physicalSize === undefined) return undefined;
    const previewBytes = Math.min(previewLimit, physicalSize);
    const outputPath = this.taskOutputFileAt(taskId, this.primaryRoot());
    if (previewBytes === 0 || physicalSize === 0) {
      return {
        outputPath,
        outputSizeBytes: physicalSize,
        previewBytes,
        truncated: previewBytes < physicalSize,
        preview: '',
      };
    }
    const from = physicalSize - previewBytes;
    const start = Math.max(0, from - OUTPUT_TAIL_ALIGN_BYTES);
    const slice = await this.readPhysicalSlice(taskId, start, physicalSize - start);
    const window = slice?.data ?? new Uint8Array();
    const offset = alignToCharacterStart(window, from - start);
    return {
      outputPath,
      outputSizeBytes: physicalSize,
      previewBytes,
      truncated: previewBytes < physicalSize,
      preview: textDecoder.decode(window.subarray(offset)),
    };
  }

  private async flushTaskOutput(taskId: string): Promise<void> {
    const output = this.outputs.get(taskId);
    if (output !== undefined && output.error() !== TOOL_OUTPUT_CLOSED_ERROR) await output.flush();
  }

  private async physicalFileSize(taskId: string): Promise<number | undefined> {
    try {
      return (await stat(this.taskOutputPhysicalFile(taskId))).size;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined;
      throw error;
    }
  }

  private async readPhysicalSlice(
    taskId: string,
    offset: number,
    maxBytes: number,
  ): Promise<
    { readonly totalBytes: number; readonly offset: number; readonly data: Uint8Array } | undefined
  > {
    const file = await open(this.taskOutputPhysicalFile(taskId), 'r').catch((error: unknown) => {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return;
      throw error;
    });
    if (file === undefined) return undefined;
    try {
      const { size } = await file.stat();
      const start = Math.min(size, Math.max(0, Math.trunc(offset)));
      const end = Math.min(size, start + Math.max(0, Math.trunc(maxBytes)));
      if (end <= start) return { totalBytes: size, offset: start, data: new Uint8Array() };
      const data = Buffer.alloc(end - start);
      const { bytesRead } = await file.read(data, 0, data.byteLength, start);
      return { totalBytes: size, offset: start, data: data.subarray(0, bytesRead) };
    } finally {
      await file.close();
    }
  }

  private async locateTaskOutput(taskId: string): Promise<TaskOutputLocation | undefined> {
    const primaryRoot = this.primaryRoot();
    const primarySize = await this.bytes.size(
      this.taskOutputScope(taskId, primaryRoot),
      OUTPUT_LOG_KEY,
    );
    if (primarySize !== undefined) return { root: primaryRoot, totalBytes: primarySize };
    const fallbackRoot = this.fallbackRoot;
    if (fallbackRoot === undefined) return undefined;
    const fallbackSize = await this.bytes.size(
      this.taskOutputScope(taskId, fallbackRoot),
      OUTPUT_LOG_KEY,
    );
    return fallbackSize === undefined
      ? undefined
      : { root: fallbackRoot, totalBytes: fallbackSize };
  }

  private async readTaskOutputTail(
    location: TaskOutputLocation,
    taskId: string,
    previewBytes: number,
  ): Promise<string> {
    if (previewBytes <= 0 || location.totalBytes <= 0) return '';
    const from = location.totalBytes - previewBytes;
    const start = Math.max(0, from - OUTPUT_TAIL_ALIGN_BYTES);
    const window = await this.readOutputRange(
      taskId,
      location.root,
      start,
      location.totalBytes - 1,
    );
    if (window.byteLength === 0) return '';
    const offset = alignToCharacterStart(window, from - start);
    return textDecoder.decode(window.subarray(offset));
  }

  private async readOutputRange(
    taskId: string,
    root: AgentTaskPersistenceRoot,
    start: number,
    end: number,
  ): Promise<Uint8Array> {
    const scope = this.taskOutputScope(taskId, root);
    const chunks: Uint8Array[] = [];
    let total = 0;
    for await (const chunk of this.bytes.readStream(scope, OUTPUT_LOG_KEY, { start, end })) {
      chunks.push(chunk);
      total += chunk.byteLength;
    }
    if (chunks.length === 1) return chunks[0]!;
    const merged = new Uint8Array(total);
    let offset = 0;
    for (const chunk of chunks) {
      merged.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return merged;
  }

  async listTasks(): Promise<readonly PersistedTask[]> {
    const primary = await this.listTasksAt(this.primaryRoot());
    const tasks = [...primary.tasks];
    const fallbackRoot = this.fallbackRoot;
    if (fallbackRoot !== undefined) {
      const fallback = await this.listTasksAt(fallbackRoot);
      for (const entry of fallback.tasks) {
        if (!primary.reservedIds.has(entry.keyId)) tasks.push(entry);
      }
    }
    return tasks.map((entry) => entry.task).toSorted((a, b) => a.taskId.localeCompare(b.taskId));
  }

  private async listTasksAt(root: AgentTaskPersistenceRoot): Promise<{
    readonly reservedIds: ReadonlySet<string>;
    readonly tasks: readonly ListedTask[];
  }> {
    const keys = (await this.docs.list(this.tasksScope(root))).toSorted();
    const reservedIds = new Set<string>();
    const candidates: { readonly keyId: string; readonly key: string }[] = [];
    for (const key of keys) {
      if (!key.endsWith(JSON_SUFFIX)) continue;
      const id = key.slice(0, -JSON_SUFFIX.length);
      if (!VALID_TASK_ID.test(id)) continue;
      reservedIds.add(id);
      candidates.push({ keyId: id, key });
    }
    const fetched = Array.from<DiskPersistedTask | undefined>({ length: candidates.length });
    let next = 0;
    const workers = Array.from(
      { length: Math.min(TASK_READ_CONCURRENCY, candidates.length) },
      async () => {
        while (next < candidates.length) {
          const index = next++;
          const candidate = candidates[index]!;
          try {
            fetched[index] = await this.docs.get<DiskPersistedTask>(
              this.tasksScope(root),
              candidate.key,
            );
          } catch {
            fetched[index] = undefined;
          }
        }
      },
    );
    await Promise.all(workers);
    const tasks: ListedTask[] = [];
    for (let index = 0; index < candidates.length; index++) {
      const task = fetched[index];
      if (task === undefined || !isReadablePersistedTask(task)) continue;
      tasks.push({ keyId: candidates[index]!.keyId, task: normalizePersistedTask(task) });
    }
    return { reservedIds, tasks };
  }

  private async readTaskOutputData(taskId: string): Promise<TaskOutputData | undefined> {
    const primaryRoot = this.primaryRoot();
    const primary = await this.bytes.read(
      this.taskOutputScope(taskId, primaryRoot),
      OUTPUT_LOG_KEY,
    );
    if (primary !== undefined) return { root: primaryRoot, data: primary };
    const fallbackRoot = this.fallbackRoot;
    if (fallbackRoot === undefined) return undefined;
    const fallback = await this.bytes.read(
      this.taskOutputScope(taskId, fallbackRoot),
      OUTPUT_LOG_KEY,
    );
    return fallback === undefined ? undefined : { root: fallbackRoot, data: fallback };
  }
}

function normalizePersistedTask(task: DiskPersistedTask): PersistedTask {
  if (isLegacyPersistedTask(task)) return legacyPersistedTaskToInfo(task);
  return {
    ...task,
    detached: task.detached ?? true,
  };
}

type LegacyAgentTaskStatus =
  | 'running'
  | 'awaiting_approval'
  | 'completed'
  | 'failed'
  | 'killed'
  | 'lost';

interface LegacyPersistedTask {
  readonly task_id: string;
  readonly command: string;
  readonly description: string;
  readonly pid: number;
  readonly started_at: number;
  readonly ended_at: number | null;
  readonly exit_code: number | null;
  readonly status: LegacyAgentTaskStatus;
  readonly timed_out?: boolean;
  readonly stop_reason?: string;
  readonly timeout_ms?: number;
  readonly agent_id?: string;
  readonly subagent_type?: string;
}

function legacyPersistedTaskToInfo(task: LegacyPersistedTask): PersistedTask {
  const status = legacyStatusToCurrent(task);
  const stopReason = optionalNonEmptyString(task.stop_reason);
  const timeoutMs = typeof task.timeout_ms === 'number' ? task.timeout_ms : undefined;
  const base = {
    taskId: task.task_id,
    description: task.description,
    status,
    detached: true,
    startedAt: task.started_at,
    endedAt: task.ended_at,
    stopReason,
    timeoutMs,
  };

  if (task.task_id.startsWith('agent-')) {
    return {
      ...base,
      kind: 'agent',
      agentId: optionalNonEmptyString(task.agent_id),
      subagentType: optionalNonEmptyString(task.subagent_type),
    };
  }

  return {
    ...base,
    kind: 'process',
    command: task.command,
    pid: task.pid,
    exitCode: task.exit_code,
  };
}

function legacyStatusToCurrent(task: LegacyPersistedTask): AgentTaskStatus {
  if (task.status === 'awaiting_approval') return 'running';
  if (task.status === 'failed' && task.timed_out === true) return 'timed_out';
  return task.status;
}

function isReadablePersistedTask(obj: unknown): obj is DiskPersistedTask {
  return isRecord(obj) && (typeof obj['taskId'] === 'string' || typeof obj['task_id'] === 'string');
}

function isLegacyPersistedTask(task: DiskPersistedTask): task is LegacyPersistedTask {
  return 'task_id' in task;
}

class StorageOutputBody extends OutputBody {
  constructor(
    private readonly bytes: IFileSystemStorageService,
    private readonly scope: string,
    private readonly key: string,
    size: number,
  ) {
    super({ totalBytes: size, chunks: [] });
  }

  protected override async persist(text: string): Promise<void> {
    await this.bytes.append(this.scope, this.key, textEncoder.encode(text));
  }

  protected override async readPersisted(
    offset: number,
    maxBytes: number,
  ): Promise<string | undefined> {
    const size = await this.bytes.size(this.scope, this.key);
    if (size === undefined) return '';
    const end = Math.min(size - 1, offset + maxBytes - 1);
    if (offset > end) return '';
    const parts: Uint8Array[] = [];
    for await (const part of this.bytes.readStream(this.scope, this.key, { start: offset, end })) {
      parts.push(part);
    }
    return textDecoder.decode(Buffer.concat(parts));
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function optionalNonEmptyString(value: string | undefined): string | undefined {
  if (value === undefined) return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}
