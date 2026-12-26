import { registerLegacyWillExecute } from '#test/harness/legacyHookCompat';
import { describe, expect, it, mock, spyOn } from 'bun:test';
import { PassThrough, Readable, type Writable } from 'node:stream';

import { createControlledPromise } from '@antfu/utils';

import { abortError } from '#/_base/utils/abort';
import { onCoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { makeAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import {
  IAgentTaskService,
  type AgentTask,
  type AgentTaskIncrementalOutput,
  type AgentTaskInfo,
  type AgentTaskOutputSnapshot,
  type AgentTaskTrackOptions,
  type AgentTaskWaitDelivery,
  type ForegroundTaskReleaseReason,
  type IAgentTaskEntry,
  type RegisterAgentTaskOptions,
} from '#/features/task/agent/task';
import { type AgentTaskStatus, TERMINAL_STATUSES } from '#/features/task/agent/types';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolActivationService } from '#/agent/toolActivation/toolActivation';
import { ToolProgress } from '#/agent/toolExecutor/toolExecutorEvents';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { DEFAULT_AGENT_PROFILE_NAME } from '#/app/agentProfileCatalog/agentProfileCatalog';
import { SubagentTask } from '#/features/subagent/tools/agent/subagent-task';
import type { SubagentTaskInfo } from '#/features/subagent/tools/agent/subagent-task';
import { ProcessTask, type ProcessTaskInfo } from '#/agent/tools/os/bash/process-task';
import { TaskListInputSchema } from '#/features/task/tools/task-list/task-list';
import { TaskListTool } from '#/features/task/tools/task-list/taskListTool';
import { ITaskOutputTool, TaskOutputInputSchema } from '#/features/task/tools/task-output/task-output';
import {
  TaskOutputTool,
  startTaskOutputProgress,
  taskOutputProgressUpdate,
} from '#/features/task/tools/task-output/taskOutputTool';
import { TaskStopInputSchema } from '#/features/task/tools/task-stop/task-stop';
import { TaskStopTool } from '#/features/task/tools/task-stop/taskStopTool';
import { IWaitForTool, WaitForInputSchema } from '#/features/task/tools/task-wait/task-wait';
import { startWaitProgress, waitProgressUpdate } from '#/features/task/tools/taskWaitSupport';
import { WaitForTool } from '#/features/task/tools/task-wait/taskWaitTool';
import { IEventBus } from '#/app/event/eventBus';
import type { ITaskHandle } from '#/app/task/task';
import type { IHostProcess } from '#/os/interface/hostProcess';
import { IHostTimers } from '#/os/interface/hostTimers';
import { compileToolArgsValidator, validateToolArgs } from '#/tool/args-validator';
import { waitForAssertion } from '#test/helpers/waitFor';

import { recordingTelemetry, type TelemetryRecord } from '../../../app/telemetry/stubs';
import { stubGoal } from '../../../features/goal/stubs';
import { appService, createTestAgent, InMemoryWireRecordPersistence, openTestAgent, telemetryServices } from '../../../harness';
import { executeTool } from '../../../tools/fixtures/execute-tool';
import { shortTimeoutHostTimers } from '../../../helpers/hostTimers';

const signal = new AbortController().signal;

const fastTimers = shortTimeoutHostTimers();

{
  const warmup = createTestAgent();
  await warmup.dispose();
}

function context<Input>(toolCallId: string, args: Input, executionSignal: AbortSignal = signal) {
  return { turnId: 0, toolCallId, args, signal: executionSignal };
}

function agentScope(agentId = 'main') {
  return makeAgentScopeContext({ agentId, agentScope: agentId });
}

function taskOutputTool(
  tasks: IAgentTaskService,
  telemetry = recordingTelemetry([]),
  goals = stubGoal(),
  scope = agentScope(),
): TaskOutputTool {
  return new TaskOutputTool(tasks, telemetry, goals, scope);
}

function waitForTool(
  tasks: IAgentTaskService,
  telemetry = recordingTelemetry([]),
  goals = stubGoal(),
  scope = agentScope(),
): WaitForTool {
  return new WaitForTool(tasks, telemetry, goals, scope);
}

function outputString(result: { readonly output: string | readonly unknown[] }): string {
  expect(typeof result.output).toBe('string');
  return result.output as string;
}

function processTask(overrides: Partial<ProcessTaskInfo> = {}): ProcessTaskInfo {
  return {
    taskId: 'bash-abc12345',
    kind: 'process',
    command: 'sleep 60',
    description: 'test task',
    pid: 12345,
    exitCode: null,
    status: 'running',
    detached: true,
    startedAt: 1_700_000_000_000,
    endedAt: null,
    ...overrides,
  };
}

function agentTaskInfo(overrides: Partial<SubagentTaskInfo> = {}): SubagentTaskInfo {
  return {
    taskId: 'agent-abc12345',
    kind: 'agent',
    description: 'agent task',
    agentId: 'agent-child',
    subagentType: 'coder',
    status: 'completed',
    detached: true,
    startedAt: 1_700_000_000_000,
    endedAt: 1_700_000_001_000,
    ...overrides,
  };
}

function outputSnapshot(
  preview = '',
  overrides: Partial<AgentTaskOutputSnapshot> = {},
): AgentTaskOutputSnapshot {
  const size = Buffer.byteLength(preview);
  return {
    outputSizeBytes: size,
    previewBytes: size,
    truncated: false,
    fullOutputAvailable: false,
    preview,
    ...overrides,
  };
}

interface FakeTaskEntry {
  info: AgentTaskInfo;
  output: AgentTaskOutputSnapshot;
}

const neverFires = () => ({ dispose: () => {} });

class FakeTaskService implements IAgentTaskService {
  declare readonly _serviceBrand: undefined;

  readonly onDidAppendOutput = neverFires;
  readonly onDidChangeTask = neverFires;

  refresh(): void {}

  reconcile(): Promise<readonly AgentTaskInfo[]> {
    return Promise.resolve([]);
  }

  private readonly cursors = new Map<string, number>();

  setOutput(taskId: string, text: string, overrides: Partial<AgentTaskOutputSnapshot> = {}): void {
    const entry = this.entries.get(taskId);
    if (entry === undefined) return;
    entry.output = {
      ...entry.output,
      ...outputSnapshot(text),
      ...overrides,
    };
  }

  readOutputTail(
    taskId: string,
    maxBytes: number,
  ): Promise<{ readonly offset: number; readonly data: Uint8Array }> {
    const preview = Buffer.from(this.entries.get(taskId)?.output.preview ?? '', 'utf8');
    const size = this.entries.get(taskId)?.output.outputSizeBytes ?? preview.byteLength;
    const start = Math.max(0, size - Math.max(0, Math.trunc(maxBytes)));
    return Promise.resolve({ offset: start, data: preview.subarray(start) });
  }

  async readIncrementalOutput(
    taskId: string,
    maxNewBytes = 32 * 1024,
    oldLines = 20,
  ): Promise<AgentTaskIncrementalOutput | undefined> {
    const entry = this.entries.get(taskId);
    if (entry === undefined) return undefined;
    if (this.failSnapshotTaskIds.has(taskId)) return undefined;
    const data = Buffer.from(entry.output.preview, 'utf8');
    const safeTotal = entry.output.outputSizeBytes;
    const baseOffset = Math.max(0, safeTotal - data.byteLength);
    const previous = this.cursors.get(taskId);
    const hasCursor = previous !== undefined && previous >= baseOffset && previous <= safeTotal;
    const anchor = hasCursor ? previous : safeTotal;
    const newStart = hasCursor
      ? Math.max(baseOffset, anchor, safeTotal - maxNewBytes)
      : Math.max(baseOffset, safeTotal - maxNewBytes);
    const omittedBytes = hasCursor
      ? newStart - anchor
      : entry.output.truncated
        ? newStart
        : Math.max(0, safeTotal - baseOffset - maxNewBytes);
    const oldStart = Math.max(baseOffset, anchor - 4096);
    const oldText = hasCursor
      ? data
          .subarray(oldStart - baseOffset, anchor - baseOffset)
          .toString('utf8')
          .split('\n')
          .filter(Boolean)
          .slice(-oldLines)
          .join('\n')
      : '';
    const newText = data.subarray(newStart - baseOffset, safeTotal - baseOffset).toString('utf8');
    this.cursors.set(taskId, safeTotal);
    return {
      outputPath: entry.output.outputPath,
      outputSizeBytes: safeTotal,
      previousCursorBytes: hasCursor ? previous : undefined,
      oldEndBytes: anchor,
      newStartBytes: newStart,
      cursorBytes: safeTotal,
      oldOutput: oldText,
      newOutput: newText,
      newOutputBytes: Buffer.byteLength(newText),
      omittedBytes,
      truncated: omittedBytes > 0 || entry.output.truncated,
      fullOutputAvailable: entry.output.fullOutputAvailable,
    };
  }

  readonly stopCalls: Array<{ taskId: string; reason: string | undefined }> = [];
  readonly suppressCalls: string[] = [];
  readonly waitCalls: Array<{ taskId: string; timeoutMs: number | undefined }> = [];
  readonly waitDeliveries: Array<readonly AgentTaskWaitDelivery[]> = [];
  waitDelegate:
    | ((
        taskId: string,
        timeoutMs: number | undefined,
        signal: AbortSignal | undefined,
      ) => Promise<AgentTaskInfo | undefined>)
    | undefined;

  private readonly entries = new Map<string, FakeTaskEntry>();

  add(info: AgentTaskInfo, output: AgentTaskOutputSnapshot = outputSnapshot()): string {
    this.entries.set(info.taskId, { info, output });
    return info.taskId;
  }

  settle(taskId: string, status: AgentTaskStatus = 'completed'): void {
    const entry = this.entries.get(taskId);
    if (entry === undefined) return;
    entry.info = {
      ...entry.info,
      status,
      endedAt: entry.info.endedAt ?? 1_700_000_002_000,
    } as AgentTaskInfo;
  }

  track(_handle: ITaskHandle, _options: AgentTaskTrackOptions): IAgentTaskEntry {
    throw new Error('track is not implemented in FakeTaskService.');
  }

  registerTask(_task: AgentTask, _options?: RegisterAgentTaskOptions): string {
    throw new Error('registerTask is not implemented in FakeTaskService.');
  }

  getTask(taskId: string): AgentTaskInfo | undefined {
    return this.entries.get(taskId)?.info;
  }

  outputSizeBytes(taskId: string): number | undefined {
    return this.entries.get(taskId)?.output.outputSizeBytes;
  }

  list(activeOnly = true, limit?: number): readonly AgentTaskInfo[] {
    const result: AgentTaskInfo[] = [];
    for (const entry of this.entries.values()) {
      const info = entry.info;
      if (activeOnly && TERMINAL_STATUSES.has(info.status)) continue;
      if (!activeOnly && TERMINAL_STATUSES.has(info.status) && info.detached === false) continue;
      result.push(info);
      if (limit !== undefined && result.length >= limit) break;
    }
    return result;
  }

  persistOutput(_taskId: string): void {}

  readonly failSnapshotTaskIds = new Set<string>();

  async getOutputSnapshot(
    taskId: string,
    _maxPreviewBytes: number,
  ): Promise<AgentTaskOutputSnapshot> {
    if (this.failSnapshotTaskIds.has(taskId)) throw new Error('snapshot read failed');
    return this.entries.get(taskId)?.output ?? outputSnapshot();
  }

  readOutput(taskId: string, tail?: number): Promise<string> {
    const preview = this.entries.get(taskId)?.output.preview ?? '';
    if (tail === undefined) return Promise.resolve(preview);
    return Promise.resolve(preview.slice(-Math.max(0, Math.trunc(tail))));
  }

  async suppressTerminalNotification(taskId: string): Promise<void> {
    this.suppressCalls.push(taskId);
    const entry = this.entries.get(taskId);
    if (entry === undefined) return;
    entry.info = {
      ...entry.info,
      terminalNotificationSuppressed: true,
    } as AgentTaskInfo;
  }

  async suppressAllTerminalNotifications(): Promise<void> {
    const active = this.list(true).filter((info) => info.detached === true);
    await Promise.all(active.map((info) => this.suppressTerminalNotification(info.taskId)));
  }

  markTasksDeliveredViaWait(tasks: readonly AgentTaskWaitDelivery[]): void {
    this.waitDeliveries.push(tasks);
  }

  detach(taskId: string): AgentTaskInfo | undefined {
    const entry = this.entries.get(taskId);
    if (entry === undefined) return undefined;
    entry.info = {
      ...entry.info,
      detached: true,
    } as AgentTaskInfo;
    return entry.info;
  }

  async stop(taskId: string, reason?: string): Promise<AgentTaskInfo | undefined> {
    this.stopCalls.push({ taskId, reason });
    const entry = this.entries.get(taskId);
    if (entry === undefined) return undefined;
    if (TERMINAL_STATUSES.has(entry.info.status)) return entry.info;
    entry.info = {
      ...entry.info,
      status: 'killed',
      endedAt: 1_700_000_002_000,
      stopReason: reason,
      ...(entry.info.kind === 'process' ? { exitCode: 143 } : undefined),
    } as AgentTaskInfo;
    return entry.info;
  }

  async stopByUser(taskId: string): Promise<AgentTaskInfo | undefined> {
    return this.stop(taskId, 'Aborted by the user');
  }

  async stopAll(reason?: string): Promise<readonly AgentTaskInfo[]> {
    const stopped = await Promise.all(
      Array.from(this.entries.keys()).map((taskId) => this.stop(taskId, reason)),
    );
    return stopped.filter((info): info is AgentTaskInfo => info !== undefined);
  }

  async stopAllOnExit(reason: string): Promise<readonly AgentTaskInfo[]> {
    return this.stopAll(reason);
  }

  async drainWrites(): Promise<void> {
    return;
  }

  async wait(
    taskId: string,
    timeoutMs?: number,
    signal?: AbortSignal,
  ): Promise<AgentTaskInfo | undefined> {
    this.waitCalls.push({ taskId, timeoutMs });
    if (this.waitDelegate !== undefined) {
      return this.waitDelegate(taskId, timeoutMs, signal);
    }
    return this.entries.get(taskId)?.info;
  }

  async waitForForegroundRelease(taskId: string): Promise<ForegroundTaskReleaseReason | undefined> {
    return this.entries.has(taskId) ? 'detached' : undefined;
  }
}

function isErrorResult(result: { readonly isError?: boolean }): boolean {
  return result.isError === true;
}

function patchWaitForToolRecords<T extends { type: string }>(
  records: readonly T[],
  descriptor: { readonly name: string; readonly description: string; readonly parameters: Record<string, unknown> },
): T[] {
  const result: T[] = [];
  for (const record of records) {
    const raw = record as Record<string, unknown>;
    if (raw['agentId'] !== 'main') {
      result.push(record);
      continue;
    }
    if (record.type === 'tool_select.initialized') {
      const tools = [
        ...((raw['tools'] as readonly unknown[] | undefined) ?? []),
        { ...descriptor, source: 'builtin', disclosure: 'inline', origin: 'initial' },
      ];
      result.push({ ...record, tools } as T);
      continue;
    }
    if (record.type === 'tools.settled') {
      const tools = [...((raw['tools'] as readonly unknown[] | undefined) ?? []), { ...descriptor }];
      result.push({ ...record, tools } as T);
      continue;
    }
    result.push(record);
  }
  return result;
}

describe('TaskListTool', () => {
  it('has name and accepts the current schema', () => {
    const tool = new TaskListTool(new FakeTaskService());

    expect(tool.name).toBe('TaskList');
    expect(TaskListInputSchema.safeParse({}).success).toBe(true);
    expect(TaskListInputSchema.safeParse({ active_only: true, limit: 1 }).success).toBe(true);
    expect(TaskListInputSchema.safeParse({ active_only: true, limit: 0 }).success).toBe(false);
    expect(tool.parameters).toMatchObject({
      type: 'object',
      additionalProperties: false,
      properties: {
        active_only: { type: 'boolean' },
        limit: { type: 'integer' },
      },
    });
  });

  it('returns the empty active-task message', async () => {
    const result = await executeTool(
      new TaskListTool(new FakeTaskService()),
      context('task_list_empty', { active_only: true }),
    );

    expect(isErrorResult(result)).toBe(false);
    expect(outputString(result)).toContain(
      'active_background_tasks: 0\nNo background tasks found.',
    );
  });

  it('lists active process tasks', async () => {
    const tasks = new FakeTaskService();
    tasks.add(
      processTask({
        taskId: 'bash-running1',
        command: 'sleep 60',
        description: 'running list',
      }),
    );

    const result = await executeTool(
      new TaskListTool(tasks),
      context('task_list_active', { active_only: true }),
    );
    const output = outputString(result);

    expect(output).toMatch(/^active_background_tasks:\s*1/);
    expect(output).toContain('kind: process');
    expect(output).toContain('task_id: bash-running1');
    expect(output).toContain('command: sleep 60');
    expect(output).toContain('description: running list');
    expect(output).toMatch(/Wall time: .+/);
    expect(output).toMatch(/^started_at: \d{4}-\d{2}-\d{2}T/m);
    expect(output).toContain('output_size_bytes: 0');
    expect(output).not.toMatch(/^detached:/m);
    expect(output).not.toMatch(/^parent_tool_call_id:/m);
  });

  it('excludes terminal tasks from active_only=true and includes them when all tasks are listed', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-failed01',
        command: 'exit 7',
        description: 'exit code test',
        status: 'failed',
        endedAt: 1_700_000_001_000,
        exitCode: 7,
      }),
    );

    const active = await executeTool(
      new TaskListTool(tasks),
      context('task_list_active_terminal', { active_only: true }),
    );
    expect(outputString(active)).toContain(
      'active_background_tasks: 0\nNo background tasks found.',
    );

    const all = await executeTool(
      new TaskListTool(tasks),
      context('task_list_all_terminal', { active_only: false }),
    );
    const output = outputString(all);

    expect(output).toMatch(/^background_tasks:\s*1/);
    expect(output).toContain(taskId);
    expect(output).toContain('status: failed');
    expect(output).toContain('exit_code: 7');
  });

  it('honours the limit parameter', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-first001', description: 'one' }));
    tasks.add(processTask({ taskId: 'bash-second01', description: 'two' }));

    const result = await executeTool(
      new TaskListTool(tasks),
      context('task_list_limit', { active_only: true, limit: 1 }),
    );
    const output = outputString(result);

    expect(output).toContain('active_background_tasks: 1');
    expect(output).toContain('bash-first001');
    expect(output).not.toContain('bash-second01');
  });

  it('includes stop_reason for stopped tasks in all-tasks view', async () => {
    const tasks = new FakeTaskService();
    tasks.add(
      processTask({
        taskId: 'bash-stopped1',
        status: 'killed',
        endedAt: 1_700_000_001_000,
        stopReason: 'superseded by newer task',
      }),
    );

    const result = await executeTool(
      new TaskListTool(tasks),
      context('task_list_stop_reason', { active_only: false }),
    );

    expect(outputString(result)).toContain('stop_reason: superseded by newer task');
  });

  it('does not wait when listing a running task', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-running2', description: 'running task' }));
    const wait = spyOn(tasks, 'wait');

    const result = await executeTool(
      new TaskListTool(tasks),
      context('task_list_no_wait', { active_only: true }),
    );

    expect(outputString(result)).toContain('running task');
    expect(wait).not.toHaveBeenCalled();
  });
});

describe('TaskOutputTool', () => {
  function waitTelemetry(): {
    records: TelemetryRecord[];
    telemetry: ReturnType<typeof recordingTelemetry>;
  } {
    const records: TelemetryRecord[] = [];
    return { records, telemetry: recordingTelemetry(records) };
  }

  function lastEvent(records: TelemetryRecord[]): TelemetryRecord | undefined {
    return records.findLast((record) => record.event === 'task_output_completed');
  }

  it('exposes an optional 0..1500s timeout schema without block or required fields', () => {
    const tool = taskOutputTool(new FakeTaskService());

    expect(tool.name).toBe('TaskOutput');
    expect(TaskOutputInputSchema.safeParse({}).success).toBe(true);
    expect(TaskOutputInputSchema.safeParse({ task_id: 'bash-1' }).success).toBe(true);
    expect(TaskOutputInputSchema.safeParse({ timeout: 0, task_id: 'bash-1' }).success).toBe(true);
    expect(TaskOutputInputSchema.safeParse({ timeout: 1500 }).success).toBe(true);
    expect(TaskOutputInputSchema.safeParse({ timeout: -1 }).success).toBe(false);
    expect(TaskOutputInputSchema.safeParse({ timeout: 1501 }).success).toBe(false);
    expect(TaskOutputInputSchema.safeParse({ timeout: 1.5 }).success).toBe(false);
    expect(tool.parameters).toMatchObject({
      type: 'object',
      additionalProperties: false,
      properties: {
        task_id: { type: 'string' },
        timeout: { type: 'integer', minimum: 0, maximum: 1500, default: 0 },
      },
    });
    expect(tool.parameters).not.toHaveProperty('required');
    expect(JSON.stringify(tool.parameters)).not.toContain('"block"');
  });

  it('rejects block, timeout=1501, and negative timeout at the args validator', () => {
    const validator = compileToolArgsValidator(
      taskOutputTool(new FakeTaskService()).parameters,
    );

    expect(validateToolArgs(validator, { task_id: 'bash-1' })).toBeNull();
    expect(validateToolArgs(validator, { task_id: 'bash-1', timeout: 1500 })).toBeNull();
    expect(validateToolArgs(validator, { task_id: 'bash-1', block: true })).toContain(
      "must NOT have additional property 'block'",
    );
    expect(validateToolArgs(validator, { task_id: 'bash-1', timeout: 1501 })).toContain(
      'must be <= 1500',
    );
    expect(validateToolArgs(validator, { task_id: 'bash-1', timeout: -1 })).toContain(
      'must be >= 0',
    );
  });

  it('requires task_id when timeout is 0 or omitted', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-running0' }));

    for (const args of [{}, { timeout: 0 }]) {
      const result = await executeTool(
        taskOutputTool(tasks),
        context('task_output_no_id', args),
      );
      expect(result.isError).toBe(true);
      expect(outputString(result)).toContain('task_id is required when timeout is 0');
    }
    expect(tasks.waitCalls).toEqual([]);
  });

  it('returns error and tracks task_not_found for an unknown task_id in snapshot and blocking modes', async () => {
    const { records, telemetry } = waitTelemetry();
    for (const args of [
      { task_id: 'bash-unknown0' },
      { task_id: 'bash-unknown0', timeout: 10 },
    ]) {
      const result = await executeTool(
        taskOutputTool(new FakeTaskService(), telemetry),
        context('task_output_unknown', args),
      );
      expect(result.isError).toBe(true);
      expect(outputString(result)).toContain('Task not found: bash-unknown0');
    }
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'task_not_found',
      timeout_ms: 10_000,
      has_task_id: true,
      extra_completed_count: 0,
    });
  });

  it('returns a non-blocking snapshot with not_ready retrieval status for a running task', async () => {
    const { records, telemetry } = waitTelemetry();
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({ taskId: 'bash-running3', description: 'running task' }),
      outputSnapshot('PARTIAL\n'),
    );

    const result = await executeTool(
      taskOutputTool(tasks, telemetry),
      context('task_output_not_ready', { task_id: taskId }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: snapshot');
    expect(output).toContain('retrieval_status: not_ready');
    expect(output).toContain('[task]');
    expect(output).toContain('status: running');
    expect(output).toContain('[new_output]');
    expect(output).toContain('PARTIAL');
    expect(output).not.toContain('next_step');
    expect(tasks.waitCalls).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'snapshot',
      timeout_ms: 0,
      has_task_id: true,
    });
  });

  it('returns live output and human-readable metadata for a completed agent task without leaking internal fields', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(agentTaskInfo(), outputSnapshot('SUBAGENT-FINAL-SUMMARY\n'));

    const result = await executeTool(
      taskOutputTool(tasks),
      context('task_output_agent', { task_id: taskId }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: completed');
    expect(output).toContain('retrieval_status: success');
    expect(output).toContain('kind: agent');
    expect(output).toContain('agent_id: agent-child');
    expect(output).toContain('subagent_type: coder');
    expect(output).toContain('Wall time: 1.0s');
    expect(output.indexOf('Wall time:')).toBeLessThan(output.indexOf('\nstatus: completed'));
    expect(output).toMatch(/^started_at: \d{4}-\d{2}-\d{2}T/m);
    expect(output).toMatch(/^ended_at: \d{4}-\d{2}-\d{2}T/m);
    expect(output).not.toMatch(/^detached:/m);
    expect(output).not.toMatch(/^parent_tool_call_id:/m);
    expect(output).not.toMatch(/^tool_call_id:/m);
    expect(output).not.toMatch(/^duration_ms:/m);
    expect(output).toContain('[finished]');
    expect(output).toContain('[new_output]');
    expect(output).toContain('SUBAGENT-FINAL-SUMMARY');
    expect(output).not.toMatch(/^pid:/m);
    expect(output).not.toMatch(/^command:/m);
    expect(output).not.toMatch(/^exit_code:/m);
  });

  it('returns persisted output path and paging guidance when a log is available', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-persist1',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
      outputSnapshot('STDOUT-PAYLOAD-LINE\n', {
        outputPath: '/tmp/session/tasks/bash-persist1/output.log',
        fullOutputAvailable: true,
      }),
    );

    const result = await executeTool(
      taskOutputTool(tasks),
      context('task_output_persisted', { task_id: taskId }),
    );
    const output = outputString(result);

    expect(output).toContain('status: completed');
    expect(output).toContain('output_path: /tmp/session/tasks/bash-persist1/output.log');
    expect(output).toContain('full_output_hint:');
    expect(output).toContain(
      'The next TaskOutput call on this task returns only output after byte 20.',
    );
    expect(output).toContain('[new_output]');
    expect(output).toContain('STDOUT-PAYLOAD-LINE');
  });

  it('returns old_output context and only new bytes on subsequent reads without repeating history', async () => {
    const tasks = new FakeTaskService();
    const lines = ['first-line', ...Array.from({ length: 25 }, (_, i) => `old-${String(i)}`)].join('\n');
    const taskId = tasks.add(
      processTask({ taskId: 'bash-incr001', description: 'incremental' }),
      outputSnapshot(`${lines}\n`, { outputPath: '/tmp/incr.log', fullOutputAvailable: true }),
    );
    const tool = taskOutputTool(tasks);

    const first = outputString(await executeTool(tool, context('incr-1', { task_id: taskId })));
    expect(first).toContain('[new_output]');
    expect(first).toContain('first-line');
    expect(first).not.toContain('[old_output]');

    tasks.setOutput(taskId, `${lines}\nsecond-line\n`);
    const second = outputString(await executeTool(tool, context('incr-2', { task_id: taskId })));
    expect(second).toContain('[old_output]');
    expect(second).toContain('[new_output]');
    const newSection = second.split('[new_output]')[1]!;
    expect(newSection).toContain('second-line');
    expect(newSection).not.toContain('first-line');
    expect(newSection).not.toContain('old-0');
    const oldSection = second.split('[old_output]')[1]!.split('[new_output]')[0]!;
    expect(oldSection).toContain('old-24');
    expect(oldSection.split('\n').filter((line) => line.startsWith('old-')).length).toBeLessThanOrEqual(20);

    const third = outputString(await executeTool(tool, context('incr-3', { task_id: taskId })));
    expect(third).toContain('[new_output] (no new output since last check)');
  });

  it('reports omitted bytes when a task produced more than the preview window', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-trunc001',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
      outputSnapshot('TAIL-MARKER\n', {
        outputPath: '/tmp/session/tasks/bash-trunc001/output.log',
        outputSizeBytes: 200 * 1024,
        previewBytes: 32 * 1024,
        truncated: true,
        fullOutputAvailable: true,
      }),
    );

    const output = outputString(
      await executeTool(
        taskOutputTool(tasks),
        context('task_output_truncated', { task_id: taskId }),
      ),
    );

    expect(output).toContain('output_size_bytes: 204800');
    expect(output).toContain('bytes omitted before new_output');
    expect(output).toContain('full log: /tmp/session/tasks/bash-trunc001/output.log');
    expect(output).toContain('TAIL-MARKER');
  });

  it('reports empty incremental output without output_path for a silent task and falls back cleanly on read failure', async () => {
    const tasks = new FakeTaskService();
    const silent = tasks.add(
      processTask({
        taskId: 'bash-silent01',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
    );
    const output = outputString(
      await executeTool(taskOutputTool(tasks), context('task_output_silent', { task_id: silent })),
    );
    expect(output).not.toContain('output_path:');
    expect(output).toContain('output_size_bytes: 0');
    expect(output).toContain('[new_output] (no new output since last check)');

    const failing = tasks.add(
      processTask({
        taskId: 'bash-fmtfail1',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
    );
    tasks.failSnapshotTaskIds.add(failing);
    const failedRead = outputString(
      await executeTool(
        taskOutputTool(tasks),
        context('wait_fmt_fail', { task_id: failing, timeout: 10 }),
      ),
    );
    expect(failedRead).toContain('output_status: completed');
    expect(failedRead).toContain('[no output available]');
  });

  it('surfaces timeout and stopped terminal reasons', async () => {
    const tasks = new FakeTaskService();
    const timedOut = tasks.add(
      processTask({
        taskId: 'bash-timeout1',
        status: 'timed_out',
        endedAt: 1_700_000_001_000,
      }),
    );
    const stopped = tasks.add(
      processTask({
        taskId: 'bash-stopped2',
        status: 'killed',
        endedAt: 1_700_000_001_000,
        stopReason: 'operator cancelled',
      }),
    );
    const tool = taskOutputTool(tasks);

    const timedOutput = outputString(
      await executeTool(tool, context('task_output_timed_out', { task_id: timedOut })),
    );
    expect(timedOutput).toContain('status: timed_out');
    expect(timedOutput).not.toContain('stop_reason:');
    expect(timedOutput).toContain('terminal_reason: timed_out');

    const stoppedOutput = outputString(
      await executeTool(tool, context('task_output_stopped', { task_id: stopped })),
    );
    expect(stoppedOutput).toContain('status: killed');
    expect(stoppedOutput).toContain('stop_reason: operator cancelled');
    expect(stoppedOutput).toContain('terminal_reason: stopped');
  });

  it('returns immediately without waiting when no background tasks are running', async () => {
    const tasks = new FakeTaskService();
    const result = await executeTool(taskOutputTool(tasks), context('wait_none', { timeout: 10 }));

    expect(isErrorResult(result)).toBe(false);
    expect(outputString(result)).toContain('output_status: no_tasks');
    expect(tasks.waitCalls).toEqual([]);
  });

  it('returns completed output for an already terminal task in blocking mode without marking it delivered', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-done0003',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
      outputSnapshot('DONE\n'),
    );
    const { records, telemetry } = waitTelemetry();

    const result = await executeTool(
      taskOutputTool(tasks, telemetry),
      context('wait_done_at_once', { timeout: 10, task_id: taskId }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: completed');
    expect(output).toContain('DONE');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      timeout_ms: 10_000,
    });
  });

  it('reports tasks that finished during a blocking wait without marking them delivered', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-wait001', description: 'main wait' }), outputSnapshot('WAITED-OUT\n'));
    tasks.add(processTask({ taskId: 'bash-extra001', description: 'side task' }));
    tasks.waitDelegate = async (taskId) => {
      tasks.settle('bash-wait001');
      tasks.settle('bash-extra001', 'failed');
      return tasks.getTask(taskId);
    };

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      taskOutputTool(tasks, telemetry),
      context('wait_extras', { timeout: 10, task_id: 'bash-wait001' }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: completed');
    expect(output).toContain('WAITED-OUT');
    expect(output).toContain('[completed_during_wait]');
    expect(output).toContain('task_id: bash-extra001');
    expect(output).toContain('status: failed');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      extra_completed_count: 1,
    });
  });

  it('waits for any running task when task_id is omitted and aborts losing waits once the race resolves', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-win0001' }), outputSnapshot('WIN-OUT\n'));
    tasks.add(processTask({ taskId: 'bash-lose001' }));
    const signals = new Map<string, AbortSignal>();
    tasks.waitDelegate = (taskId, _timeoutMs, waitSignal) => {
      signals.set(taskId, waitSignal!);
      if (taskId === 'bash-win0001') {
        tasks.settle('bash-win0001');
        return Promise.resolve(tasks.getTask(taskId));
      }
      return new Promise<AgentTaskInfo | undefined>(() => {});
    };

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      taskOutputTool(tasks, telemetry),
      context('wait_any', { timeout: 10 }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: completed');
    expect(output).toContain('task_id: bash-win0001');
    expect(output).toContain('WIN-OUT');
    expect(output).toContain('[still_running]');
    expect(output).toContain('task_id: bash-lose001');
    expect(signals.get('bash-lose001')?.aborted).toBe(true);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      has_task_id: false,
    });
  });

  it('returns incremental output and the still-running list on blocking timeout', async () => {
    const tasks = new FakeTaskService();
    tasks.add(
      processTask({ taskId: 'bash-running9', description: 'slow task' }),
      outputSnapshot('SLOW-TICK\n'),
    );

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      taskOutputTool(tasks, telemetry),
      context('wait_timeout', { timeout: 10, task_id: 'bash-running9' }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('output_status: timed_out');
    expect(output).toContain('[task]');
    expect(output).toContain('SLOW-TICK');
    expect(output).toContain('[still_running]');
    expect(output).toContain('bash-running9');
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'timed_out',
      timeout_ms: 10_000,
      has_task_id: true,
    });
  });

  it('propagates an abort of the execution signal and leaves tasks running', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-abort01' }));
    tasks.add(processTask({ taskId: 'bash-abort02' }));
    tasks.waitDelegate = (_taskId, _timeoutMs, waitSignal) =>
      new Promise<never>((_resolve, reject) => {
        waitSignal?.addEventListener('abort', () =>{  reject(abortError()); }, { once: true });
      });

    const { records, telemetry } = waitTelemetry();
    const controller = new AbortController();
    const pending = executeTool(
      taskOutputTool(tasks, telemetry),
      context('wait_abort_any', { timeout: 90 }, controller.signal),
    );
    controller.abort();

    await expect(pending).rejects.toThrow('Aborted');
    expect(tasks.getTask('bash-abort01')?.status).toBe('running');
    expect(tasks.getTask('bash-abort02')?.status).toBe('running');
    expect(lastEvent(records)?.properties).toMatchObject({ outcome: 'aborted' });
  });

  it('warns on repeated blocking TaskOutput calls in the same turn', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({ taskId: 'bash-repeat01' }),
      outputSnapshot('TICK\n'),
    );
    const tool = taskOutputTool(tasks);

    const first = outputString(
      await executeTool(tool, context('task_output_repeat1', { timeout: 10, task_id: taskId })),
    );
    expect(first).not.toContain('[wait_warning]');

    const second = outputString(
      await executeTool(tool, context('task_output_repeat2', { timeout: 10, task_id: taskId })),
    );
    expect(second).toContain('[wait_warning]');
    expect(second).toContain('This is blocking TaskOutput call 2 in this turn');
    expect(second).toContain('Stop blocking on TaskOutput.');
  });

  it('emits status progress updates while a blocking call is pending', () => {
    const update = taskOutputProgressUpdate({ timeout: 600 }, 2, 1_000, 31_000);
    expect(update).toMatchObject({
      kind: 'status',
      replace: true,
      text: 'Waiting 30s / 10m · 2 background tasks still running',
      fields: { wait: { elapsedS: 30, timeoutS: 600, runningCount: 2 } },
    });
    expect(taskOutputProgressUpdate({ timeout: 600 }, 1, 1_000, 31_000).text).toContain(
      '1 background task still running',
    );
    expect(taskOutputProgressUpdate({ timeout: 600 }, 0, 1_000, 31_000).text).toContain(
      '0 background tasks still running',
    );
    expect(taskOutputProgressUpdate({ timeout: 600 }, 1, 1_000, 76_000).text).toContain(
      'Waiting 1m 15s / 10m',
    );
    expect(taskOutputProgressUpdate({ timeout: 180 }, 1, 1_000, 61_000).text).toContain(
      'Waiting 1m / 3m',
    );
  });

  it('routes the composed progress update through onUpdate on a manual tick', () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-prog002' }));
    const onUpdate = mock();

    const progress = startTaskOutputProgress(
      { timeout: 600 },
      tasks,
      onUpdate,
      Date.now() - 30_000,
    );
    progress.tick();
    progress.stop();

    expect(onUpdate).toHaveBeenCalledWith(
      expect.objectContaining({
        kind: 'status',
        replace: true,
        text: expect.stringMatching(/^Waiting 3\ds \/ 10m · 1 background task still running$/),
        fields: { wait: expect.objectContaining({ timeoutS: 600, runningCount: 1 }) },
      }),
    );
  });

  it('stays silent for snapshot mode progress handles', () => {
    const tasks = new FakeTaskService();
    const onUpdate = mock();
    const progress = startTaskOutputProgress(
      { timeout: 0, task_id: 'bash-1' },
      tasks,
      onUpdate,
      Date.now(),
    );
    progress.tick();
    progress.stop();
    expect(onUpdate).not.toHaveBeenCalled();
  });
});

describe('TaskStopTool', () => {
  it('has name and accepts the current schema', () => {
    const tool = new TaskStopTool(new FakeTaskService());

    expect(tool.name).toBe('TaskStop');
    expect(TaskStopInputSchema.safeParse({ task_id: 'bash-1' }).success).toBe(true);
    expect(TaskStopInputSchema.safeParse({ task_id: 'bash-1', reason: '' }).success).toBe(true);
    expect(TaskStopInputSchema.safeParse({}).success).toBe(false);
    expect(tool.parameters).toMatchObject({
      type: 'object',
      additionalProperties: false,
      required: ['task_id'],
      properties: {
        task_id: { type: 'string' },
        reason: { type: 'string' },
      },
    });
  });

  it('returns error for unknown task', async () => {
    const result = await executeTool(
      new TaskStopTool(new FakeTaskService()),
      context('task_stop_unknown', { task_id: 'bash-unknown0' }),
    );

    expect(result.isError).toBe(true);
    expect(outputString(result)).toContain('Task not found: bash-unknown0');
  });

  it('stops a running task, records the reason, and suppresses terminal notification', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(processTask({ taskId: 'bash-stop0001' }));

    const result = await executeTool(
      new TaskStopTool(tasks),
      context('task_stop_running', { task_id: taskId, reason: 'custom stop reason' }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output.split('\n')[0]).toBe('Wall time: 2.0s');
    expect(output).toContain('task_id: bash-stop0001');
    expect(output).toContain('status: killed');
    expect(output).toContain('reason: custom stop reason');
    expect(tasks.stopCalls).toEqual([{ taskId, reason: 'custom stop reason' }]);
    expect(tasks.suppressCalls).toEqual([taskId]);
    expect(tasks.getTask(taskId)).toMatchObject({
      status: 'killed',
      stopReason: 'custom stop reason',
      terminalNotificationSuppressed: true,
    });
  });

  it.each([
    { label: 'an empty-string reason', reason: '' },
    { label: 'a whitespace-only reason', reason: '   ' },
    { label: 'an omitted reason', reason: undefined as string | undefined },
  ])('falls back to default reason given $label', async ({ reason }) => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(processTask({ taskId: 'bash-default1' }));

    const result = await executeTool(
      new TaskStopTool(tasks),
      context('task_stop_default_reason', { task_id: taskId, reason }),
    );

    expect(isErrorResult(result)).toBe(false);
    expect(outputString(result)).toContain('reason: Stopped by TaskStop');
    expect(tasks.stopCalls).toEqual([{ taskId, reason: 'Stopped by TaskStop' }]);
    expect(tasks.getTask(taskId)?.stopReason).toBe('Stopped by TaskStop');
  });

  it('returns info when task is already terminal without suppressing notification', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-done0001',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
    );

    const result = await executeTool(
      new TaskStopTool(tasks),
      context('task_stop_terminal', { task_id: taskId }),
    );

    expect(isErrorResult(result)).toBe(false);
    expect(outputString(result).trim().split('\n')).toEqual([
      'Wall time: 1.0s',
      `task_id: ${taskId}`,
      'status: completed',
      'reason: Task already in terminal state',
    ]);
    expect(tasks.suppressCalls).toEqual([]);
    expect(tasks.getTask(taskId)?.terminalNotificationSuppressed).not.toBe(true);
  });

  it('falls back to the placeholder when a terminal task has a blank stored reason', async () => {
    const tasks = new FakeTaskService();
    tasks.add(
      processTask({
        taskId: 'bash-blank001',
        status: 'killed',
        endedAt: 1_700_000_001_000,
        stopReason: '',
      }),
    );

    const result = await executeTool(
      new TaskStopTool(tasks),
      context('task_stop_blank_stored_reason', { task_id: 'bash-blank001' }),
    );

    expect(isErrorResult(result)).toBe(false);
    expect(outputString(result).trim().split('\n')[3]).toBe(
      'reason: Task already in terminal state',
    );
  });
});

describe('WaitForTool', () => {
  function waitTelemetry(): {
    records: TelemetryRecord[];
    telemetry: ReturnType<typeof recordingTelemetry>;
  } {
    const records: TelemetryRecord[] = [];
    return { records, telemetry: recordingTelemetry(records) };
  }

  function lastEvent(records: TelemetryRecord[]): TelemetryRecord | undefined {
    return records.findLast((record) => record.event === 'wait_for_completed');
  }

  it('has name and accepts the current schema', () => {
    const tool = waitForTool(new FakeTaskService());

    expect(tool.name).toBe('WaitFor');
    expect(WaitForInputSchema.safeParse({ timeout: 60 }).success).toBe(true);
    expect(WaitForInputSchema.safeParse({ timeout: 60, task_id: 'bash-1' }).success).toBe(true);
    expect(WaitForInputSchema.safeParse({ timeout: 90 }).success).toBe(true);
    expect(WaitForInputSchema.safeParse({}).success).toBe(false);
    expect(WaitForInputSchema.safeParse({ timeout: 0 }).success).toBe(false);
    expect(WaitForInputSchema.safeParse({ timeout: -5 }).success).toBe(false);
    expect(WaitForInputSchema.safeParse({ timeout: 91 }).success).toBe(false);
    expect(WaitForInputSchema.safeParse({ timeout: 1.5 }).success).toBe(false);
    expect(tool.parameters).toMatchObject({
      type: 'object',
      additionalProperties: false,
      required: ['timeout'],
      properties: {
        timeout: { type: 'integer' },
        task_id: { type: 'string' },
      },
    });
  });

  it('returns error and tracks task_not_found for an unknown task_id', async () => {
    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      waitForTool(new FakeTaskService(), telemetry),
      context('wait_unknown', { timeout: 10, task_id: 'bash-unknown0' }),
    );

    expect(result.isError).toBe(true);
    expect(outputString(result)).toContain('Task not found: bash-unknown0');
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'task_not_found',
      timeout_ms: 10_000,
      has_task_id: true,
      extra_completed_count: 0,
    });
  });

  it('returns immediately without waiting when no background tasks are running', async () => {
    const tasks = new FakeTaskService();
    const result = await executeTool(
      waitForTool(tasks),
      context('wait_none', { timeout: 10 }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('wait_status: no_tasks');
    expect(tasks.waitCalls).toEqual([]);
    expect(tasks.waitDeliveries).toEqual([]);
  });

  it('returns a finished task immediately without marking it delivered', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-done0002',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
      outputSnapshot('DONE-OUTPUT\n'),
    );

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      waitForTool(tasks, telemetry),
      context('wait_done', { timeout: 10, task_id: taskId }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('wait_status: completed');
    expect(output).toContain('status: completed');
    expect(output).toContain('[finished]');
    expect(output).not.toContain('[output]');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      has_task_id: true,
      extra_completed_count: 0,
    });
  });

  it('reports no progress for a wait that returns at once', async () => {
    const tasks = new FakeTaskService();
    const taskId = tasks.add(
      processTask({
        taskId: 'bash-done0003',
        status: 'completed',
        endedAt: 1_700_000_001_000,
        exitCode: 0,
      }),
      outputSnapshot('DONE\n'),
    );
    const onUpdate = mock();

    await executeTool(
      waitForTool(tasks),
      {
        ...context('wait_done_at_once', { timeout: 10, task_id: taskId }),
        onUpdate,
      },
    );

    expect(onUpdate).not.toHaveBeenCalled();
  });

  it('reports tasks that finished during the wait without marking them delivered', async () => {
    const tasks = new FakeTaskService();
    tasks.add(
      processTask({ taskId: 'bash-wait001', description: 'main wait' }),
      outputSnapshot('WAITED-OUT\n'),
    );
    tasks.add(processTask({ taskId: 'bash-extra001', description: 'side task' }));
    tasks.waitDelegate = async (taskId) => {
      tasks.settle('bash-wait001');
      tasks.settle('bash-extra001', 'failed');
      return tasks.getTask(taskId);
    };

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      waitForTool(tasks, telemetry),
      context('wait_extras', { timeout: 10, task_id: 'bash-wait001' }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('wait_status: completed');
    expect(output).toContain('[completed_during_wait]');
    expect(output).toContain('task_id: bash-extra001');
    expect(output).toContain('status: failed');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      extra_completed_count: 1,
    });
  });

  it('waits for any running task when task_id is omitted', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-a1', description: 'task A' }), outputSnapshot('A-OUT\n'));
    tasks.add(processTask({ taskId: 'bash-b1', description: 'task B' }));
    tasks.waitDelegate = async (taskId) => {
      if (taskId === 'bash-a1') tasks.settle('bash-a1');
      return tasks.getTask(taskId);
    };

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      waitForTool(tasks, telemetry),
      context('wait_any', { timeout: 10 }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('wait_status: completed');
    expect(output).toContain('task_id: bash-a1');
    expect(output).not.toContain('[output]');
    expect(output).toContain('[still_running]');
    expect(output).toContain('task_id: bash-b1');
    expect(tasks.waitCalls).toHaveLength(2);
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'completed',
      has_task_id: false,
      extra_completed_count: 0,
    });
  });

  it('returns the still-running list on timeout without marking anything delivered', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-running9', description: 'slow task' }));

    const { records, telemetry } = waitTelemetry();
    const result = await executeTool(
      waitForTool(tasks, telemetry),
      context('wait_timeout', { timeout: 10, task_id: 'bash-running9' }),
    );
    const output = outputString(result);

    expect(isErrorResult(result)).toBe(false);
    expect(output).toContain('wait_status: timed_out');
    expect(output).toContain('[still_running]');
    expect(output).toContain('bash-running9');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({
      outcome: 'timed_out',
      timeout_ms: 10_000,
      has_task_id: true,
    });
  });

  it('advises active goal runs against repeatedly waiting', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-goal9', description: 'long build' }));
    const tool = waitForTool(tasks, recordingTelemetry([]), stubGoal('active'));

    await executeTool(
      tool,
      context('wait_goal_timeout1', { timeout: 10, task_id: 'bash-goal9' }),
    );
    const result = await executeTool(
      tool,
      context('wait_goal_timeout2', { timeout: 10, task_id: 'bash-goal9' }),
    );
    const output = outputString(result);

    expect(output).toContain('wait_status: timed_out');
    expect(output).toContain('[wait_warning]');
    expect(output).toContain('This is WaitFor call 2 in this turn');
    expect(output).toContain('Stop waiting by reflex: repeated waits stall the goal.');
    expect(output).toContain(
      'WaitFor beats polling with Bash sleep or ending the turn only to be continued again.',
    );
  });

  it('propagates an abort of the execution signal and tracks the aborted outcome', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-abort01' }));
    tasks.waitDelegate = (_taskId, _timeoutMs, waitSignal) =>
      new Promise<never>((_resolve, reject) => {
        waitSignal?.addEventListener('abort', () =>{  reject(abortError()); }, { once: true });
      });

    const { records, telemetry } = waitTelemetry();
    const controller = new AbortController();
    const pending = executeTool(
      waitForTool(tasks, telemetry),
      context('wait_abort', { timeout: 90, task_id: 'bash-abort01' }, controller.signal),
    );
    controller.abort();

    await expect(pending).rejects.toThrow('Aborted');
    expect(tasks.waitDeliveries).toEqual([]);
    expect(lastEvent(records)?.properties).toMatchObject({ outcome: 'aborted' });
  });

  it('propagates an abort from a general wait and leaves tasks running', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-abort02' }));
    tasks.add(processTask({ taskId: 'bash-abort03' }));
    tasks.waitDelegate = (_taskId, _timeoutMs, waitSignal) =>
      new Promise<never>((_resolve, reject) => {
        waitSignal?.addEventListener('abort', () =>{  reject(abortError()); }, { once: true });
      });

    const controller = new AbortController();
    const pending = executeTool(
      waitForTool(tasks),
      context('wait_abort_any', { timeout: 90 }, controller.signal),
    );
    controller.abort();

    await expect(pending).rejects.toThrow('Aborted');
    expect(tasks.getTask('bash-abort02')?.status).toBe('running');
    expect(tasks.getTask('bash-abort03')?.status).toBe('running');
    expect(tasks.waitDeliveries).toEqual([]);
  });

  it('aborts the losing waits once the race resolves', async () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-win0001' }));
    tasks.add(processTask({ taskId: 'bash-lose001' }));
    const signals = new Map<string, AbortSignal>();
    tasks.waitDelegate = (taskId, _timeoutMs, waitSignal) => {
      signals.set(taskId, waitSignal!);
      if (taskId === 'bash-win0001') {
        tasks.settle('bash-win0001');
        return Promise.resolve(tasks.getTask(taskId));
      }
      return new Promise<AgentTaskInfo | undefined>(() => {});
    };

    const result = await executeTool(
      waitForTool(tasks),
      context('wait_losers', { timeout: 90 }),
    );

    expect(outputString(result)).toContain('wait_status: completed');
    expect(signals.get('bash-lose001')?.aborted).toBe(true);
  });

  it('emits status progress updates while the wait is pending', async () => {
    const update = waitProgressUpdate(600, 2, 1_000, 31_000);
    expect(update).toMatchObject({
      kind: 'status',
      replace: true,
      text: 'Waiting 30s / 10m · 2 background tasks still running',
      fields: { wait: { elapsedS: 30, timeoutS: 600, runningCount: 2 } },
    });
    expect(waitProgressUpdate(600, 1, 1_000, 31_000).text).toContain(
      '1 background task still running',
    );
    expect(waitProgressUpdate(600, 0, 1_000, 31_000).text).toContain(
      '0 background tasks still running',
    );
    expect(waitProgressUpdate(600, 1, 1_000, 76_000).text).toContain(
      'Waiting 1m 15s / 10m',
    );
    expect(waitProgressUpdate(180, 1, 1_000, 61_000).text).toContain(
      'Waiting 1m / 3m',
    );
  });

  it('routes the composed progress update through onUpdate on a manual tick', () => {
    const tasks = new FakeTaskService();
    tasks.add(processTask({ taskId: 'bash-prog002' }));
    const onUpdate = mock();

    const progress = startWaitProgress(600, tasks, onUpdate, Date.now() - 30_000);
    progress.tick();
    progress.stop();

    expect(onUpdate).toHaveBeenCalledWith(
      expect.objectContaining({
        kind: 'status',
        replace: true,
        text: expect.stringMatching(/^Waiting 3\ds \/ 10m · 1 background task still running$/),
      }),
    );
  });
});

describe('TaskOutputTool (harness)', () => {
  function controllableProcess(): {
    proc: IHostProcess;
    pushOutput: (text: string) => void;
    resolveWait: (code: number) => void;
  } {
    const stdout = new PassThrough();
    let resolveWait!: (code: number) => void;
    const waitPromise = new Promise<number>((resolve) => {
      resolveWait = resolve;
    });
    const proc = {
      _serviceBrand: undefined,
      stdin: { write: mock(), end: mock() } as unknown as Writable,
      stdout,
      stderr: Readable.from([]),
      pid: 10099,
      exitCode: null,
      wait: mock(() => waitPromise) as IHostProcess['wait'],
      kill: mock(async () => {
        stdout.destroy();
        resolveWait(143);
      }) as IHostProcess['kill'],
      dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
    } as IHostProcess;
    return {
      proc,
      pushOutput: (text) => {
        stdout.write(text);
      },
      resolveWait: (code) => {
        stdout.end();
        resolveWait(code);
      },
    };
  }

  async function waitForTerminal(tasks: IAgentTaskService, taskId: string): Promise<void> {
    const deadline = Date.now() + 30_000;
    while (Date.now() <= deadline) {
      const info = await tasks.wait(taskId, 5);
      if (info !== undefined && TERMINAL_STATUSES.has(info.status)) return;
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    throw new Error(`Timed out waiting for task to terminate: ${taskId}`);
  }

  async function legacyWaitForPersistence(): Promise<InMemoryWireRecordPersistence> {
    const seed = await openTestAgent();
    try {
      await seed.restorePersisted();
      await seed.get(IAgentProfileService).bind({
        profile: DEFAULT_AGENT_PROFILE_NAME,
        model: 'mock-model',
      });
      const waitFor = seed.get(IWaitForTool);
      const descriptor = {
        name: waitFor.name,
        description: waitFor.description,
        parameters: waitFor.parameters,
      };
      seed.mockNextResponse({ type: 'text', text: 'ready' });
      await seed.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
      await seed.untilTurnEnd();
      const records = patchWaitForToolRecords(await seed.persistedWireRecords(), descriptor);
      return new InMemoryWireRecordPersistence(records);
    } finally {
      await seed.dispose();
    }
  }

  it.each(['specific', 'any'] as const)(
    'steers out of a running %s wait without losing tool history or stopping the background task',
    async (target) => {
      const ctx = createTestAgent(appService(IHostTimers, fastTimers));
      const slow = controllableProcess();
      try {
        await ctx.restorePersisted();
        ctx.get(IAgentProfileService).update({ activeToolNames: ['TaskList', 'TaskOutput'] });
        const tasks = ctx.get(IAgentTaskService);
        const taskId = tasks.registerTask(
          new ProcessTask(slow.proc, 'sleep 60', 'background work'),
        );
        ctx.mockNextResponse(
          { type: 'function', id: 'list-before-wait', name: 'TaskList', arguments: '{}' },
          {
            type: 'function',
            id: 'wait-for-task',
            name: 'TaskOutput',
            arguments: JSON.stringify({
              timeout: 90,
              task_id: target === 'specific' ? taskId : undefined,
            }),
          },
        );
        ctx.mockNextResponse({ type: 'text', text: 'Handling the new request.' });

        const waiting = ctx.once('tool.progress');
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Wait for the background work.' }] });
        await waiting;
        await ctx.rpc.steer({ input: [{ type: 'text', text: 'Handle this new request first.' }] });

        await waitForAssertion(
          () => {
            expect(ctx.llmCalls).toHaveLength(2);
          },
          { timeout: 1_000 },
        );
        const history = ctx.llmCalls[1]!.history;
        expect(history.filter((message) => message.role === 'tool')).toMatchObject([
          {
            toolCallId: 'list-before-wait',
            content: [{ type: 'text', text: expect.stringContaining(taskId) }],
          },
          {
            toolCallId: 'wait-for-task',
            content: [{ type: 'text', text: expect.stringContaining('output_status: interrupted') }],
          },
        ]);
        expect(history.at(-1)).toMatchObject({
          role: 'user',
          content: [{ type: 'text', text: 'Handle this new request first.' }],
        });
        expect(ctx.allEvents).not.toContainEqual(
          expect.objectContaining({
            event: 'tool.result',
            args: expect.objectContaining({ toolCallId: 'wait-for-task', isError: true }),
          }),
        );
        expect(tasks.getTask(taskId)?.status).toBe('running');
        expect(slow.proc.kill).not.toHaveBeenCalled();
        await ctx.get(IAgentLoopService).settled();
        ctx.mockNextResponse({ type: 'text', text: 'The background work has finished.' });
        const notified = ctx.once('task.notified');
        slow.resolveWait(0);
        await notified;
        await ctx.get(IAgentLoopService).settled();
        expect(tasks.getTask(taskId)?.status).toBe('completed');
        expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
        await ctx.expectResumeMatches();
      } finally {
        slow.resolveWait(0);
        await ctx.dispose();
      }
    },
  );

  it.each(['before-request', 'before-tool'] as const)(
    'settles every wait after %s steering and can wait again after consuming the new input',
    async (timing) => {
      const ctx = createTestAgent(appService(IHostTimers, fastTimers));
      const slow = controllableProcess();
      try {
        await ctx.restorePersisted();
        ctx.get(IAgentProfileService).update({ activeToolNames: ['TaskOutput'] });
        const tasks = ctx.get(IAgentTaskService);
        const taskId = tasks.registerTask(
          new ProcessTask(slow.proc, 'sleep 60', 'background work'),
        );
        ctx.mockNextResponse(
          {
            type: 'function',
            id: 'wait-specific',
            name: 'TaskOutput',
            arguments: JSON.stringify({ timeout: 90, task_id: taskId }),
          },
          { type: 'function', id: 'wait-any', name: 'TaskOutput', arguments: '{"timeout":90}' },
        );
        ctx.mockNextResponse({
          type: 'function',
          id: 'wait-again',
          name: 'TaskOutput',
          arguments: JSON.stringify({ timeout: 90, task_id: taskId }),
        });
        ctx.mockNextResponse({ type: 'text', text: 'The background work has finished.' });
        const steerMessages = [
          'Check this message before waiting again.',
          'Keep the background task running.',
        ] as const;
        const steerPromises: Promise<unknown>[] = [];
        const steer = async () => {
          for (const text of steerMessages) {
            await ctx.rpc.steer({ input: [{ type: 'text', text }] });
          }
        };
        if (timing === 'before-request') {
          let steerIndex = 0;
          ctx
            .get(IAgentLoopService)
            .hooks.onWillBeginStep.register('steer-before-request', async (event, next) => {
              while (event.step === 1 && steerIndex < steerMessages.length) {
                const text = steerMessages[steerIndex]!;
                steerIndex += 1;
                const notified = createControlledPromise<void>();
                const subscription = onCoreLoopEvent(ctx.get(IEventBus), 'prompt.steered', () => {
                  notified.resolve();
                });
                const steering = ctx.rpc.steer({ input: [{ type: 'text', text }] });
                void steering.catch(() => undefined);
                steerPromises.push(steering);
                try {
                  await Promise.race([notified, steering]);
                } finally {
                  subscription.dispose();
                }
              }
              await next();
            });
        } else {
          registerLegacyWillExecute(ctx.get(IAgentToolExecutorService), (event) => {
            if (event.toolCall.id === 'wait-specific') {
              const steering = steer();
              steerPromises.push(steering);
              event.waitUntil(steering);
            }
          });
        }
        const waitingSpecific = createControlledPromise<void>();
        const waitingAgain = createControlledPromise<void>();
        ctx.get(IEventBus).subscribe(ToolProgress, (event) => {
          const toolCallId = (event as unknown as { toolCallId: string }).toolCallId;
          if (toolCallId === 'wait-specific') waitingSpecific.resolve();
          if (toolCallId === 'wait-again') waitingAgain.resolve();
        });

        const baselineRequests = ctx.llmCalls.length;
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Wait for the background work.' }] });
        let statusWhileWaiting: string | undefined;
        if (timing === 'before-request') {
          await waitingSpecific;
          await Promise.all(steerPromises);
          statusWhileWaiting = tasks.getTask(taskId)?.status;
          slow.resolveWait(0);
          await ctx.get(IAgentLoopService).settled();
        } else {
          await waitingAgain;
          await Promise.all(steerPromises);
          statusWhileWaiting = tasks.getTask(taskId)?.status;
        }
        expect(steerPromises).toHaveLength(timing === 'before-request' ? steerMessages.length : 1);
        expect(statusWhileWaiting).toBe('running');
        await waitForAssertion(
          () => {
            expect(ctx.llmCalls.length).toBeGreaterThanOrEqual(2);
          },
          { timeout: 5_000 },
        );

        const firstWaitStatus = timing === 'before-request' ? 'completed' : 'interrupted';
        const anyWaitStatus = timing === 'before-request' ? 'no_tasks' : firstWaitStatus;
        expect(ctx.llmCalls[1]?.history.filter((message) => message.role === 'tool')).toMatchObject(
          [
            {
              toolCallId: 'wait-specific',
              content: [{ text: expect.stringContaining(`output_status: ${firstWaitStatus}`) }],
            },
            {
              toolCallId: 'wait-any',
              content: [{ text: expect.stringContaining(`output_status: ${anyWaitStatus}`) }],
            },
          ],
        );
        const inputCall = timing === 'before-request' ? ctx.llmCalls[baselineRequests] : ctx.llmCalls[1];
        expect(inputCall?.history.filter((message) => message.role === 'user').slice(-2)).toMatchObject([
          { content: [{ text: 'Check this message before waiting again.' }] },
          { content: [{ text: 'Keep the background task running.' }] },
        ]);
        expect(tasks.getTask(taskId)?.status).toBe(
          timing === 'before-request' ? 'completed' : 'running',
        );
        slow.resolveWait(0);
        await ctx.get(IAgentLoopService).settled();
        expect(ctx.llmCalls).toHaveLength(3);
        expect(
          ctx.llmCalls[2]?.history.find(
            (message) => message.role === 'tool' && message.toolCallId === 'wait-again',
          ),
        ).toMatchObject({
          content: [{ text: expect.stringContaining('output_status: completed') }],
        });
        expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
        await ctx.expectResumeMatches();
      } finally {
        slow.resolveWait(0);
        await ctx.dispose();
      }
    },
  );

  it.each(['steer-first', 'completion-first'] as const)(
    'reports task completion once when it races with steering (%s)',
    async (order) => {
      const ctx = createTestAgent(appService(IHostTimers, fastTimers));
      const slow = controllableProcess();
      try {
        await ctx.restorePersisted();
        ctx.get(IAgentProfileService).update({ activeToolNames: ['TaskOutput'] });
        const tasks = ctx.get(IAgentTaskService);
        const taskId = tasks.registerTask(
          new ProcessTask(slow.proc, 'sleep 60', 'background work'),
        );
        ctx.mockNextResponse({
          type: 'function',
          id: 'racing-wait',
          name: 'TaskOutput',
          arguments: JSON.stringify({ timeout: 90, task_id: taskId }),
        });
        ctx.mockNextResponse({ type: 'text', text: 'Handling the new request.' });
        ctx.mockNextResponse({ type: 'text', text: 'The background work has finished.' });
        const waiting = ctx.once('tool.progress');
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Wait for the background work.' }] });
        await waiting;

        slow.pushOutput('BACKGROUND-RESULT');
        if (order === 'completion-first') slow.resolveWait(0);
        const steered = ctx.rpc.steer({
          input: [{ type: 'text', text: 'Handle the new request too.' }],
        });
        if (order === 'steer-first') slow.resolveWait(0);
        await steered;
        await waitForTerminal(tasks, taskId);
        await waitForAssertion(() => {
          const notifications = ctx.context
            .get()
            .filter(
              (message) => message.origin?.kind === 'task' && message.origin.taskId === taskId,
            );
          expect(notifications).toHaveLength(1);
        });
        await ctx.get(IAgentLoopService).settled();

        const history = ctx.context.get();
        expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
        expect(await tasks.readOutput(taskId)).toBe('BACKGROUND-RESULT');
        expect(
          history.filter((message) =>
            message.content.some(
              (part) => part.type === 'text' && part.text === 'Handle the new request too.',
            ),
          ),
        ).toHaveLength(1);
        expect(tasks.getTask(taskId)?.status).toBe('completed');
        expect(slow.proc.kill).not.toHaveBeenCalled();
        await ctx.expectResumeMatches();
      } finally {
        slow.resolveWait(0);
        await ctx.dispose();
      }
    },
  );

  it('still cancels a wait when execution is aborted together with steering', async () => {
    const ctx = await openTestAgent();
    const slow = controllableProcess();
    try {
      const tasks = ctx.get(IAgentTaskService);
      const taskId = tasks.registerTask(new ProcessTask(slow.proc, 'sleep 60', 'background work'));
      const cancelled = new AbortController();
      const steered = new AbortController();
      const pending = executeTool(ctx.get(ITaskOutputTool), {
        ...context('cancelled-wait', { timeout: 90, task_id: taskId }, cancelled.signal),
        steerSignal: steered.signal,
      });
      steered.abort();
      cancelled.abort();

      await expect(pending).rejects.toThrow('Aborted');
      expect(tasks.getTask(taskId)?.status).toBe('running');
    } finally {
      slow.resolveWait(0);
      await ctx.dispose();
    }
  });

  it('waits for a real registered task end-to-end without suppressing its notification', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent(telemetryServices(recordingTelemetry(records)));
    const slow = controllableProcess();
    try {
      const tasks = ctx.get(IAgentTaskService);
      const tool = ctx.get(IAgentToolRegistryService).resolve('TaskOutput');
      expect(tool).toBeDefined();

      const taskId = tasks.registerTask(new ProcessTask(slow.proc, 'echo done', 'wait target'));
      const pending = executeTool(tool!, context('wait_e2e', { timeout: 30, task_id: taskId }));
      await new Promise((resolve) => setTimeout(resolve, 10));

      ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
      slow.pushOutput('DONE-OUTPUT\n');
      slow.resolveWait(0);
      const result = await pending;
      const output = outputString(result);

      expect(isErrorResult(result)).toBe(false);
      expect(output).toContain('output_status: completed');
      expect(output).toContain(`task_id: ${taskId}`);
      expect(output).toContain('[finished]');
      expect(output).toContain('[new_output]');
      expect(output).toContain('DONE-OUTPUT');
      expect(ctx.allEvents.some((event) => event.event === 'task.waitDelivered')).toBe(false);

      await waitForAssertion(() => {
        expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
      });
      await ctx.get(IAgentLoopService).settled();
      expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
      expect(await tasks.readOutput(taskId)).toBe('DONE-OUTPUT\n');
      expect(
        records.findLast((record) => record.event === 'task_output_completed')?.properties,
      ).toMatchObject({ outcome: 'completed', has_task_id: true, extra_completed_count: 0 });
    } finally {
      slow.resolveWait(0);
      await ctx.dispose();
    }
  });

  it('does not include tasks registered after the wait started', async () => {
    const ctx = await openTestAgent();
    try {
      const tasks = ctx.get(IAgentTaskService);
      const tool = ctx.get(IAgentToolRegistryService).resolve('TaskOutput');
      expect(tool).toBeDefined();

      const slow = controllableProcess();
      const taskA = tasks.registerTask(new ProcessTask(slow.proc, 'sleep 30', 'slow'));
      const pending = executeTool(tool!, context('wait_race', { timeout: 30 }));

      const late = controllableProcess();
      const taskB = tasks.registerTask(new ProcessTask(late.proc, 'echo b', 'late comer'));
      await tasks.suppressTerminalNotification(taskB);
      late.pushOutput('B-OUT\n');
      late.resolveWait(0);
      await waitForTerminal(tasks, taskB);

      const race = await Promise.race([
        pending.then(() => 'resolved' as const),
        new Promise<'pending'>((resolve) => {
          setTimeout(() =>{  resolve('pending'); }, 50);
        }),
      ]);
      expect(race).toBe('pending');

      ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
      slow.pushOutput('A-OUT\n');
      slow.resolveWait(0);
      const result = await pending;
      const output = outputString(result);

      expect(isErrorResult(result)).toBe(false);
      expect(output).toContain('output_status: completed');
      expect(output).toContain(`task_id: ${taskA}`);
      expect(output).not.toContain(taskB);
      expect(output).not.toContain('[completed_during_wait]');
      await waitForAssertion(() => {
        expect(ctx.allEvents.filter((event) => event.event === 'task.notified')).toHaveLength(1);
      });
      await ctx.get(IAgentLoopService).settled();
      await ctx.persistedWireRecords();
      expect(ctx.allEvents.some((event) => event.event === 'task.waitDelivered')).toBe(false);
    } finally {
      await ctx.dispose();
    }
  });

  it('keeps TaskOutput registered and active by default while removing WaitFor and honoring session-disabled tools', async () => {
    const ctx = await openTestAgent();
    try {
      await ctx.restorePersisted();
      await ctx.get(IAgentProfileService).bind({
        profile: DEFAULT_AGENT_PROFILE_NAME,
        model: 'mock-model',
      });
      const registry = ctx.get(IAgentToolRegistryService);
      const policy = ctx.get(IAgentToolPolicyService);
      const taskOutput = registry.resolve('TaskOutput');
      expect(taskOutput).toBeDefined();
      expect(registry.resolve('WaitFor')).toBeUndefined();
      expect(policy.isToolSupported('TaskOutput')).toBe(true);
      expect(policy.isToolActive('TaskOutput')).toBe(true);

      await policy.setSessionDisabledTools(['TaskOutput']);
      expect(registry.resolve('TaskOutput')).toBe(taskOutput);
      expect(policy.isToolSupported('TaskOutput')).toBe(true);
      expect(policy.isToolActive('TaskOutput')).toBe(false);

      await policy.setSessionDisabledTools([]);
      expect(registry.resolve('TaskOutput')).toBe(taskOutput);
      expect(policy.isToolActive('TaskOutput')).toBe(true);
    } finally {
      await ctx.dispose();
    }
  });

  it('keeps WaitFor executable in a resumed legacy session without registering it in the tool registry', async () => {
    const persistence = await legacyWaitForPersistence();
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ persistence }, telemetryServices(recordingTelemetry(records)));
    const slow = controllableProcess();
    try {
      await ctx.restorePersisted();
      const tasks = ctx.get(IAgentTaskService);
      const taskId = tasks.registerTask(
        new ProcessTask(slow.proc, 'echo LEGACY_DONE', 'legacy wait target'),
      );
      await tasks.suppressTerminalNotification(taskId);
      slow.pushOutput('LEGACY_DONE\n');
      slow.resolveWait(0);
      await waitForTerminal(tasks, taskId);

      const registry = ctx.get(IAgentToolRegistryService);
      const policy = ctx.get(IAgentToolPolicyService);
      expect(registry.resolve('WaitFor')).toBeUndefined();
      expect(policy.isToolRetired('WaitFor')).toBe(true);
      expect(policy.isToolActive('WaitFor')).toBe(true);
      expect(
        ctx.get(IAgentToolActivationService).activeToolDescriptions().map((tool) => tool.name),
      ).toContain('WaitFor');

      ctx.mockNextResponse({
        type: 'function',
        id: 'legacy-wait-call',
        name: 'WaitFor',
        arguments: JSON.stringify({ timeout: 5, task_id: taskId }),
      });
      ctx.mockNextResponse({ type: 'text', text: 'legacy wait finished' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'wait for the background task' }] });
      await ctx.untilTurnEnd();

      const waitMessage = ctx.llmCalls
        .at(-1)
        ?.history.find(
          (message) => message.role === 'tool' && message.toolCallId === 'legacy-wait-call',
        );
      const waitText =
        waitMessage?.content
          .map((part) => (part.type === 'text' ? part.text : ''))
          .join('') ?? '';
      expect(waitText).toContain('wait_status: completed');
      expect(waitText).toContain('[finished]');
      expect(
        records
          .filter((record) => record.event === 'deprecated_tool_called')
          .map((record) => record.properties),
      ).toEqual([
        expect.objectContaining({ tool_name: 'WaitFor', tool_call_id: 'legacy-wait-call' }),
      ]);
      expect(
        records.findLast((record) => record.event === 'wait_for_completed')?.properties,
      ).toMatchObject({ outcome: 'completed', has_task_id: true });
    } finally {
      slow.resolveWait(0);
      await ctx.dispose();
    }
  });

  it('hides and rejects WaitFor in a new session without recording deprecated_tool_called', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent(telemetryServices(recordingTelemetry(records)));
    try {
      await ctx.restorePersisted();
      const policy = ctx.get(IAgentToolPolicyService);
      expect(policy.isToolRetired('WaitFor')).toBe(true);
      expect(policy.isToolActive('WaitFor')).toBe(false);
      expect(
        ctx.get(IAgentToolActivationService).activeToolDescriptions().map((tool) => tool.name),
      ).not.toContain('WaitFor');

      ctx.mockNextResponse({
        type: 'function',
        id: 'new-session-wait',
        name: 'WaitFor',
        arguments: '{"timeout":5}',
      });
      ctx.mockNextResponse({ type: 'text', text: 'done' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'wait' }] });
      await ctx.untilTurnEnd();

      const waitMessage = ctx.llmCalls
        .at(-1)
        ?.history.find(
          (message) => message.role === 'tool' && message.toolCallId === 'new-session-wait',
        );
      const waitText =
        waitMessage?.content
          .map((part) => (part.type === 'text' ? part.text : ''))
          .join('') ?? '';
      expect(waitText).toContain('Tool "WaitFor" is disabled by the active tool policy');
      expect(records.filter((record) => record.event === 'deprecated_tool_called')).toHaveLength(0);
    } finally {
      await ctx.dispose();
    }
  });

  it('still honors an explicit user disable of WaitFor in a resumed legacy session', async () => {
    const persistence = await legacyWaitForPersistence();
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ persistence }, telemetryServices(recordingTelemetry(records)));
    try {
      await ctx.restorePersisted();
      const policy = ctx.get(IAgentToolPolicyService);
      await policy.setSessionDisabledTools(['WaitFor']);
      expect(policy.isToolActive('WaitFor')).toBe(false);
      expect(
        ctx.get(IAgentToolActivationService).activeToolDescriptions().map((tool) => tool.name),
      ).not.toContain('WaitFor');

      ctx.mockNextResponse({
        type: 'function',
        id: 'disabled-legacy-wait',
        name: 'WaitFor',
        arguments: '{"timeout":5}',
      });
      ctx.mockNextResponse({ type: 'text', text: 'done' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'wait' }] });
      await ctx.untilTurnEnd();

      const waitMessage = ctx.llmCalls
        .at(-1)
        ?.history.find(
          (message) => message.role === 'tool' && message.toolCallId === 'disabled-legacy-wait',
        );
      const waitText =
        waitMessage?.content
          .map((part) => (part.type === 'text' ? part.text : ''))
          .join('') ?? '';
      expect(waitText).toContain('Tool "WaitFor" is disabled by the active tool policy');
      expect(records.filter((record) => record.event === 'deprecated_tool_called')).toHaveLength(0);
    } finally {
      await ctx.dispose();
    }
  });

  it('returns from a wait on a task that never settles once the timeout elapses', async () => {
    const ctx = await openTestAgent(appService(IHostTimers, fastTimers));
    try {
      const tasks = ctx.get(IAgentTaskService);
      const tool = ctx.get(ITaskOutputTool);
      const taskId = tasks.registerTask(
        new SubagentTask(
          {
            agentId: 'agent-hang',
            profileName: 'coder',
            completion: new Promise<{ result: string }>(() => {}),
          },
          'hung work',
          new AbortController(),
        ),
      );

      const result = await executeTool(tool, context('wait_hang', { timeout: 1, task_id: taskId }));
      const output = outputString(result);

      expect(isErrorResult(result)).toBe(false);
      expect(output).toContain('output_status: timed_out');
      expect(output).toContain('[still_running]');
      expect(output).toContain(taskId);
    } finally {
      await ctx.dispose();
    }
  });
});
