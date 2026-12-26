import { describe, expect, it, mock, spyOn } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { Readable } from 'node:stream';
import type { Writable } from 'node:stream';

import { join } from 'pathe';

import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentLoopService } from '#/agent/loop/loop';
import { makeAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { noopTelemetryService } from '#/app/telemetry/telemetry';
import {
  type AgentTaskInfo,
  IAgentTaskService,
  type RegisterAgentTaskOptions,
} from '#/features/task/agent/task';
import {
  NO_PARTIAL_OUTPUT,
  PARTIAL_OUTPUT_NOTICE,
  SubagentTask,
  type SubagentHandle,
} from '#/features/subagent/tools/agent/subagent-task';
import { QuestionBackgroundTask } from '#/features/interaction/tools/ask-user-question/question-background-task';
import { ProcessTask } from '#/agent/tools/os/bash/process-task';
import { TaskOutputTool } from '#/features/task/tools/task-output/taskOutputTool';
import { TaskStopTool } from '#/features/task/tools/task-stop/taskStopTool';
import { IAgentConversationUndoService } from '#/agent/undo/undo';
import { IEventBus } from '#/app/event/eventBus';
import { ErrorCodes } from '#/errors';
import type { IExternalHooksRunnerService } from '#/features/externalHooks/app/externalHooksRunner';
import type { IHostProcess } from '#/os/interface/hostProcess';
import { IHostTimers, type IHostTimerHandle } from '#/os/interface/hostTimers';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import type { WireRecord } from '#/wire/record';
import { waitForAssertion } from '#test/helpers/waitFor';

import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import {
  appService,
  configServices,
  openTestAgent,
  externalHookServices,
  homeDirServices,
  telemetryServices,
  type TestAgentContext,
  type TestAgentServiceOverride,
} from '../../harness';
import { executeTool, type TestExecutableToolContext } from '../../tools/fixtures/execute-tool';
import { submitPromptTurn } from '../../agent/loop/stubs';
import { stubGoal } from '../../features/goal/stubs';
import { createAgentTaskPersistence, type TaskServiceTestManager } from './stubs';

type FireAndForgetTrigger = IExternalHooksRunnerService['fireAndForgetTrigger'];

function immediateProcess(exitCode: number, stdoutText = ''): IHostProcess {
  return {
    _serviceBrand: undefined,
    stdin: { write: mock(), end: mock() } as unknown as Writable,
    stdout: Readable.from(stdoutText ? [stdoutText] : []),
    stderr: Readable.from([]),
    pid: 30000 + exitCode,
    exitCode,
    wait: mock().mockResolvedValue(exitCode) as IHostProcess['wait'],
    kill: mock().mockResolvedValue(undefined) as IHostProcess['kill'],
    dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
  };
}

function controllableProcess(): {
  proc: IHostProcess;
  write: (text: string) => void;
  finish: (exitCode: number) => void;
} {
  const stdout = new Readable({ read() {} });
  let resolveWait!: (code: number) => void;
  const waitPromise = new Promise<number>((resolve) => {
    resolveWait = resolve;
  });
  let currentExitCode: number | null = null;
  const proc: IHostProcess = {
    _serviceBrand: undefined,
    stdin: { write: mock(), end: mock() } as unknown as Writable,
    stdout,
    stderr: Readable.from([]),
    pid: 62000,
    get exitCode(): number | null {
      return currentExitCode;
    },
    wait: () => waitPromise,
    kill: mock(async () => {
      if (currentExitCode !== null) return;
      currentExitCode = 143;
      stdout.push(null);
      resolveWait(143);
    }) as unknown as IHostProcess['kill'],
    dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
  };
  return {
    proc,
    write: (text) => {
      stdout.push(text);
    },
    finish: (exitCode) => {
      if (currentExitCode !== null) return;
      currentExitCode = exitCode;
      stdout.push(null);
      resolveWait(exitCode);
    },
  };
}

function pendingProcess(): IHostProcess {
  let resolveWait: (code: number) => void = () => {};
  const waitPromise = new Promise<number>((resolve) => {
    resolveWait = resolve;
  });
  let currentExitCode: number | null = null;
  return {
    _serviceBrand: undefined,
    stdin: { write: mock(), end: mock() } as unknown as Writable,
    stdout: Readable.from([]),
    stderr: Readable.from([]),
    pid: 99999,
    get exitCode(): number | null {
      return currentExitCode;
    },
    wait: () => waitPromise,
    kill: mock(async () => {
      if (currentExitCode !== null) return;
      currentExitCode = 143;
      resolveWait(143);
    }) as unknown as IHostProcess['kill'],
    dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
  };
}

function agentTask(
  completion: Promise<{ result: string }>,
  description: string,
  options: {
    readonly agentId?: string;
    readonly subagentType?: string;
    readonly abortController?: AbortController;
    readonly timeoutMs?: number;
    readonly partialOutput?: () => string;
  } = {},
): SubagentTask {
  const handle: SubagentHandle = {
    agentId: options.agentId ?? 'agent-child',
    profileName: options.subagentType ?? 'coder',
    completion,
    partialOutput: options.partialOutput,
  };
  const task = new SubagentTask(
    handle,
    description,
    options.abortController ?? new AbortController(),
  );
  if (options.timeoutMs !== undefined) {
    Object.defineProperty(task, 'timeoutMs', {
      value: options.timeoutMs,
      enumerable: true,
    });
  }
  return task;
}

function persistedProcess(
  overrides: Partial<Extract<AgentTaskInfo, { kind: 'process' }>> = {},
): Extract<AgentTaskInfo, { kind: 'process' }> {
  return {
    taskId: 'bash-done0000',
    kind: 'process',
    command: 'echo done',
    description: 'restored shell task',
    pid: 12345,
    startedAt: 1_700_000_000,
    endedAt: 1_700_000_010,
    exitCode: 0,
    status: 'completed',
    ...overrides,
  };
}

function persistedAgent(
  overrides: Partial<Extract<AgentTaskInfo, { kind: 'agent' }>> = {},
): Extract<AgentTaskInfo, { kind: 'agent' }> {
  return {
    taskId: 'agent-done0000',
    kind: 'agent',
    description: 'restored task',
    startedAt: 1_700_000_000,
    endedAt: 1_700_000_010,
    status: 'completed',
    agentId: 'agent-session-id',
    subagentType: 'coder',
    ...overrides,
  };
}

interface FakeTaskAgent {
  emitEvent: ReturnType<typeof mock>;
  emittedEvents: Array<{ type: string; info?: unknown }>;
  kimiConfig?: { task?: { maxRunningTasks?: number } };
  context: { appendUserMessage: ReturnType<typeof mock> };
  hooks?: { fireAndForgetTrigger: FireAndForgetTrigger };
}

interface TaskServiceFixture {
  ctx: TestAgentContext;
  agent: FakeTaskAgent;
  manager: TaskServiceTestManager;
  records: TelemetryRecord[];
  persistence?: ReturnType<typeof createAgentTaskPersistence>;
}

type TestContextMessage = {
  readonly origin?: {
    readonly kind: string;
    readonly taskId: string;
    readonly status: string;
    readonly notificationId: string;
  };
  readonly content: readonly { readonly text: string }[];
};

interface FakeHostTimerHandle extends IHostTimerHandle {
  readonly id: number;
}

interface FakeHostTimers extends IHostTimers {
  advance(byMs: number): void;
  readonly pending: number;
}

function createFakeHostTimers(): FakeHostTimers {
  let nowMs = 0;
  let nextId = 1;
  const scheduled: Array<{
    readonly id: number;
    due: number;
    readonly callback: () => void;
    cancelled: boolean;
  }> = [];

  const schedule = (callback: () => void, delayMs: number): FakeHostTimerHandle => {
    const id = nextId;
    nextId += 1;
    scheduled.push({ id, due: nowMs + delayMs, callback, cancelled: false });
    return { id, unref: () => {} };
  };

  return {
    _serviceBrand: undefined,
    setClampedTimeout: (callback, timeoutMs) => schedule(callback, timeoutMs),
    setTimeout: (callback, timeoutMs) => schedule(callback, timeoutMs),
    clearTimeout: (handle) => {
      const id = (handle as FakeHostTimerHandle).id;
      const timer = scheduled.find((candidate) => candidate.id === id);
      if (timer !== undefined) timer.cancelled = true;
    },
    advance: (byMs) => {
      const limit = nowMs + byMs;
      let guard = 0;
      for (;;) {
        const next = scheduled
          .filter((timer) => !timer.cancelled && timer.due <= limit)
          .sort((left, right) => left.due - right.due || left.id - right.id)[0];
        if (next === undefined) break;
        guard += 1;
        if (guard > 1_000) throw new Error('fake host timers advanced more than 1000 timers');
        nowMs = next.due;
        next.cancelled = true;
        next.callback();
      }
      nowMs = limit;
    },
    get pending() {
      return scheduled.filter((timer) => !timer.cancelled).length;
    },
  };
}

async function flushHostWork(): Promise<void> {
  for (let index = 0; index < 4; index += 1) {
    await Promise.resolve();
    await new Promise<void>((resolve) => {
      setImmediate(resolve);
    });
  }
}

async function advanceHostTime(timers: FakeHostTimers, byMs: number): Promise<void> {
  await flushHostWork();
  timers.advance(byMs);
  await flushHostWork();
}

async function createAgentTaskService(
  options: {
    sessionDir?: string;
    maxRunningTasks?: number;
    hooks?: FakeTaskAgent['hooks'];
    timers?: FakeHostTimers;
  } = {},
): Promise<TaskServiceFixture> {
  const records: TelemetryRecord[] = [];
  const telemetry = recordingTelemetry(records);
  const hookEngine:
    | Pick<IExternalHooksRunnerService, 'trigger' | 'triggerBlock' | 'fireAndForgetTrigger'>
    | undefined =
    options.hooks === undefined
      ? undefined
      : {
          trigger: mock().mockResolvedValue([]),
          triggerBlock: mock().mockResolvedValue(undefined),
          fireAndForgetTrigger: options.hooks.fireAndForgetTrigger,
        };
  const overrides: TestAgentServiceOverride[] = [telemetryServices(telemetry)];
  if (options.timers !== undefined) {
    overrides.push(appService(IHostTimers, options.timers));
  }
  if (options.sessionDir !== undefined) {
    overrides.push(homeDirServices(options.sessionDir));
  }
  const maxRunningTasks = options.maxRunningTasks;
  if (maxRunningTasks !== undefined) {
    overrides.push(
      configServices(() => ({
        providers: {},
        task: { maxRunningTasks },
      })),
    );
  }
  if (hookEngine !== undefined) {
    overrides.push(externalHookServices(hookEngine));
  }
  const ctx = await openTestAgent(...overrides);

  const emittedEvents: Array<{ type: string; info?: unknown }> = [];
  const events = ctx.get(IEventBus);
  const disposable = events.subscribe((event) => {
    emittedEvents.push(event as { type: string; info?: unknown });
  });

  const context = ctx.get(IAgentContextMemoryService);
  const appendHistorySpy = spyOn(context, 'append');

  const agent: FakeTaskAgent = {
    emittedEvents,
    emitEvent: mock((event: { type: string; info?: unknown }) => {
      emittedEvents.push(event);
    }),
    kimiConfig:
      options.maxRunningTasks === undefined
        ? undefined
        : { task: { maxRunningTasks: options.maxRunningTasks } },
    context: { appendUserMessage: appendHistorySpy },
    hooks: options.hooks,
  };

  const persistence =
    options.sessionDir === undefined ? undefined : createAgentTaskPersistence(options.sessionDir);

  return {
    ctx,
    agent,
    manager: ctx.get(IAgentTaskService) as TaskServiceTestManager,
    records,
    persistence,
  };
}

async function cleanupSessionDir(sessionDir: string, fixture?: TaskServiceFixture): Promise<void> {
  if (fixture !== undefined) {
    await fixture.ctx.get(ISessionMetadata).ready;
    await fixture.ctx.dispose();
  }
  await rm(sessionDir, { recursive: true, force: true });
}

function firstAppendedContextMessage(agent: FakeTaskAgent): TestContextMessage {
  const call = agent.context.appendUserMessage.mock.calls[0] as unknown as TestContextMessage[];
  const message = call.at(-1);
  if (message === undefined) throw new Error('Expected an appended context message');
  return message;
}

function notifiedCount(ctx: TestAgentContext): number {
  return ctx.allEvents.filter((e) => e.event === 'task.notified').length;
}

async function drainNotifications(ctx: TestAgentContext): Promise<void> {
  ctx.mockNextResponse({ type: 'text', text: 'notification drain ack' });
  await waitForAssertion(() => {
    const loop = ctx.get(IAgentLoopService);
    expect(loop.snapshot().state).toBe('idle');
    expect(loop.snapshot().hasPendingRequests).toBe(false);
  });
}

function notificationMessageFor(ctx: TestAgentContext, taskId: string): TestContextMessage {
  for (const message of ctx.context.get()) {
    if (message.origin?.kind === 'task' && message.origin.taskId === taskId) {
      return message as TestContextMessage;
    }
  }
  throw new Error(`Expected an appended notification message for ${taskId}`);
}

function toolContext<Input>(toolCallId: string, args: Input): TestExecutableToolContext<Input> {
  return {
    turnId: 0,
    toolCallId,
    args,
    signal: new AbortController().signal,
  };
}

function outputString(result: { readonly output: string | readonly unknown[] }): string {
  return typeof result.output === 'string' ? result.output : JSON.stringify(result.output);
}

function registerProcess(
  manager: IAgentTaskService,
  proc: IHostProcess,
  command: string,
  description: string,
  options: RegisterAgentTaskOptions = {},
  parentToolCallId?: string,
): string {
  return manager.registerTask(
    new ProcessTask(proc, command, description, undefined, undefined, parentToolCallId),
    options,
  );
}

async function taskRecordsOf(
  ctx: TestAgentContext,
  taskId: string,
  type: 'task.started' | 'task.terminated',
): Promise<WireRecord[]> {
  return (await ctx.persistedWireRecords()).filter(
    (record) =>
      record.type === type &&
      (record['info'] as AgentTaskInfo | undefined)?.taskId === taskId,
  );
}

const STOPPED_AGENT_FINDING = '已定位 src/parser.ts:42 的循环条件，尚未执行验证。';

function registerStoppableAgent(
  manager: IAgentTaskService,
  partialOutput: () => string,
  onAbort: (signal: AbortSignal) => Promise<{ result: string }> = (signal) =>
    Promise.reject(signal.reason),
): string {
  const abortController = new AbortController();
  const completion = new Promise<{ result: string }>((resolve, reject) => {
    abortController.signal.addEventListener(
      'abort',
      () => {
        onAbort(abortController.signal).then(resolve, reject);
      },
      { once: true },
    );
  });
  return manager.registerTask(
    agentTask(completion, 'trace parser loop', { abortController, partialOutput }),
  );
}

describe('AgentTaskService — event emission', () => {
  it('emits task.started for process tasks', async () => {
    const { agent, manager, records } = await createAgentTaskService();
    const taskId = registerProcess(manager, pendingProcess(), 'sleep 60', 'demo');

    expect(agent.emittedEvents).toContainEqual(
      expect.objectContaining({
        type: 'task.started',
        info: expect.objectContaining({
          taskId,
          kind: 'process',
          status: 'running',
        }),
      }),
    );
    expect(records).toContainEqual({
      event: 'background_task_created',
      properties: {
        agent_id: 'main',
        task_id: taskId,
        kind: 'bash',
        mode: 'agent',
        model: 'mock-model',
        protocol: 'openai',
        provider_type: 'kimi',
      },
    });
  });

  it('emits task.started for agent tasks', async () => {
    const { agent, manager, records } = await createAgentTaskService();
    const taskId = manager.registerTask(agentTask(new Promise(() => {}), 'agent task'));

    expect(agent.emittedEvents).toContainEqual(
      expect.objectContaining({
        type: 'task.started',
        info: expect.objectContaining({
          taskId,
          kind: 'agent',
          status: 'running',
        }),
      }),
    );
    expect(records).toContainEqual({
      event: 'background_task_created',
      properties: {
        agent_id: 'main',
        task_id: taskId,
        kind: 'agent',
        mode: 'agent',
        model: 'mock-model',
        protocol: 'openai',
        provider_type: 'kimi',
      },
    });
  });

  it('emits process task changes and persists only detached tasks', async () => {
    const { ctx, manager } = await createAgentTaskService();
    const changes: AgentTaskInfo[] = [];
    manager.onDidChangeTask((info) => changes.push(info));
    const sh = controllableProcess();
    const taskId = registerProcess(
      manager,
      sh.proc,
      'echo',
      'process',
      { detached: false },
      'call_bash',
    );
    const recordsOf = (type: 'task.started' | 'task.terminated'): Promise<WireRecord[]> =>
      taskRecordsOf(ctx, taskId, type);

    await waitForAssertion(() => {
      expect(changes).toHaveLength(1);
    });
    expect(changes[0]).toMatchObject({
      taskId,
      status: 'running',
      detached: false,
      parentToolCallId: 'call_bash',
    });
    expect(await recordsOf('task.started')).toEqual([]);
    expect(await recordsOf('task.terminated')).toEqual([]);

    sh.write('output only\n');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(changes).toHaveLength(1);

    expect(manager.detach(taskId)?.detached).toBe(true);
    await waitForAssertion(() => {
      expect(changes).toHaveLength(2);
    });
    expect(changes[1]).toMatchObject({ status: 'running', detached: true });
    expect(await recordsOf('task.started')).toHaveLength(1);

    sh.finish(0);
    await manager.wait(taskId);
    await waitForAssertion(() => {
      expect(changes.at(-1)).toMatchObject({ status: 'completed', detached: true });
    });
    const delivered = changes.length;
    await drainNotifications(ctx);
    expect(changes).toHaveLength(delivered);
    expect(await recordsOf('task.terminated')).toHaveLength(1);

    const background = await createAgentTaskService();
    const backgroundChanges: AgentTaskInfo[] = [];
    background.manager.onDidChangeTask((info) => backgroundChanges.push(info));
    const backgroundSh = controllableProcess();
    const backgroundId = registerProcess(
      background.manager,
      backgroundSh.proc,
      'echo',
      'background',
    );
    await waitForAssertion(() => {
      expect(backgroundChanges).toHaveLength(1);
    });
    expect(backgroundChanges[0]).toMatchObject({ status: 'running', detached: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(backgroundChanges).toHaveLength(1);
    expect(await taskRecordsOf(background.ctx, backgroundId, 'task.started')).toHaveLength(1);
    backgroundSh.finish(0);
    await background.manager.wait(backgroundId);
    await drainNotifications(background.ctx);
  });

  it('emits agent task changes and persists only detached tasks', async () => {
    const { ctx, manager } = await createAgentTaskService();
    const changes: AgentTaskInfo[] = [];
    manager.onDidChangeTask((info) => changes.push(info));
    let resolveCompletion!: (value: { result: string }) => void;
    const completion = new Promise<{ result: string }>((resolve) => {
      resolveCompletion = resolve;
    });
    const taskId = manager.registerTask(agentTask(completion, 'agent work'), { detached: false });
    const recordsOf = (type: 'task.started' | 'task.terminated'): Promise<WireRecord[]> =>
      taskRecordsOf(ctx, taskId, type);

    await waitForAssertion(() => {
      expect(changes).toHaveLength(1);
    });
    expect(changes[0]).toMatchObject({ taskId, status: 'running', detached: false });
    expect(await recordsOf('task.started')).toEqual([]);
    expect(await recordsOf('task.terminated')).toEqual([]);

    expect(manager.detach(taskId)?.detached).toBe(true);
    await waitForAssertion(() => {
      expect(changes).toHaveLength(2);
    });
    expect(changes[1]).toMatchObject({ status: 'running', detached: true });
    expect(await recordsOf('task.started')).toHaveLength(1);

    resolveCompletion({ result: 'done' });
    await manager.wait(taskId);
    await waitForAssertion(() => {
      expect(changes.at(-1)).toMatchObject({ status: 'completed', detached: true });
    });
    const delivered = changes.length;
    await drainNotifications(ctx);
    expect(changes).toHaveLength(delivered);
    expect(await recordsOf('task.terminated')).toHaveLength(1);

    const background = await createAgentTaskService();
    const backgroundChanges: AgentTaskInfo[] = [];
    background.manager.onDidChangeTask((info) => backgroundChanges.push(info));
    let resolveBackground!: (value: { result: string }) => void;
    const backgroundCompletion = new Promise<{ result: string }>((resolve) => {
      resolveBackground = resolve;
    });
    const backgroundTaskId = background.manager.registerTask(
      agentTask(backgroundCompletion, 'background agent'),
    );
    await waitForAssertion(() => {
      expect(backgroundChanges).toHaveLength(1);
    });
    expect(backgroundChanges[0]).toMatchObject({ status: 'running', detached: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(backgroundChanges).toHaveLength(1);
    resolveBackground({ result: 'background done' });
    await background.manager.wait(backgroundTaskId);
    await drainNotifications(background.ctx);
  });

  it('emits task.terminated and telemetry on natural exit', async () => {
    const { agent, manager, records } = await createAgentTaskService();
    const taskId = registerProcess(manager, immediateProcess(0), 'echo', 'done');
    records.length = 0;

    await manager.wait(taskId);

    expect(agent.emittedEvents).toContainEqual(
      expect.objectContaining({
        type: 'task.terminated',
        info: expect.objectContaining({
          taskId,
          status: 'completed',
        }),
      }),
    );
    expect(records).toContainEqual({
      event: 'background_task_completed',
      properties: expect.objectContaining({
        agent_id: 'main',
        task_id: taskId,
        kind: 'process',
        duration_ms: expect.any(Number),
        status: 'completed',
      }),
    });
  });

  it('tracks failed and timed-out terminal statuses', async () => {
    const timers = createFakeHostTimers();
    const { manager, records } = await createAgentTaskService({ timers });
    const failedId = registerProcess(manager, immediateProcess(1), 'false', 'failed');
    const timedOutId = manager.registerTask(
      agentTask(new Promise(() => {}), 'slow agent', { timeoutMs: 1 }),
    );
    records.length = 0;

    await manager.wait(failedId);
    const timedOut = manager.wait(timedOutId);
    await advanceHostTime(timers, 5_010);
    await timedOut;

    expect(records).toContainEqual({
      event: 'background_task_completed',
      properties: expect.objectContaining({ agent_id: 'main', kind: 'process', status: 'failed' }),
    });
    expect(records).toContainEqual({
      event: 'background_task_completed',
      properties: expect.objectContaining({ agent_id: 'main', kind: 'agent', status: 'timed_out' }),
    });
  });

  it('emits task.terminated on stop', async () => {
    const { agent, manager } = await createAgentTaskService();
    const taskId = registerProcess(manager, pendingProcess(), 'sleep 60', 'long');
    agent.emittedEvents.length = 0;

    await manager.stop(taskId, 'user');

    expect(agent.emittedEvents.filter((e) => e.type === 'task.terminated')).toEqual([
      expect.objectContaining({
        type: 'task.terminated',
        info: expect.objectContaining({
          taskId,
          status: 'killed',
        }),
      }),
    ]);
  });

  it('emits task.terminated when a restored task is marked lost', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-reconcile-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(
        persistedProcess({
          taskId: 'bash-orphan00',
          command: 'sleep 60',
          description: 'orphan task',
          endedAt: null,
          exitCode: null,
          status: 'running',
        }),
      );
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, manager } = fixture;

      await manager.loadFromDisk();
      await manager.reconcile();

      expect(agent.emittedEvents).toContainEqual(
        expect.objectContaining({
          type: 'task.terminated',
          info: expect.objectContaining({
            taskId: 'bash-orphan00',
            status: 'lost',
          }),
        }),
      );
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });
});

describe('AgentTaskService — notification delivery', () => {
  it('delivers completed agent task notifications through an auto-launched turn', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
    const turnEnd = ctx.untilTurnEnd();
    const taskId = manager.registerTask(
      agentTask(Promise.resolve({ result: 'final subagent summary' }), 'agent task'),
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await turnEnd;

    const message = notificationMessageFor(ctx, taskId);
    expect(message.origin).toEqual({
      kind: 'task',
      taskId,
      status: 'completed',
      notificationId: `task:${taskId}:completed`,
    });
    const text = message.content[0]!.text;
    expect(text).toContain('Background agent completed');
    expect(text).toContain('agent task completed.');
    expect(text).toContain('<output-preview');
    expect(text).not.toContain('<output-file');
    expect(text).toContain('final subagent summary');
  });

  it('inlines the answer in completed question task notifications', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
    const turnEnd = ctx.untilTurnEnd();
    const answer = JSON.stringify({ answers: { 'Which database?': 'Postgres' } });
    const taskId = manager.registerTask(
      new QuestionBackgroundTask(
        async () => ({ isError: false, output: answer }),
        'Which database?',
        { questionCount: 1, toolCallId: 'call_q' },
      ),
      { detached: true },
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await turnEnd;

    const message = notificationMessageFor(ctx, taskId);
    expect(message.origin).toEqual({
      kind: 'task',
      taskId,
      status: 'completed',
      notificationId: `task:${taskId}:completed`,
    });
    const text = message.content[0]!.text;
    expect(text).toContain('Title: Background question answered');
    expect(text).toContain('The user answered "Which database?".');
    expect(text).toContain(`<answer>\n${answer}\n</answer>`);
    expect(text).not.toContain('<output-file');
    expect(text).not.toContain('<output-preview');
  });

  it('reports a dismissed question task without an output file', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
    const turnEnd = ctx.untilTurnEnd();
    const dismissed = JSON.stringify({
      answers: {},
      note: 'User dismissed the question without answering.',
    });
    const taskId = manager.registerTask(
      new QuestionBackgroundTask(
        async () => ({ isError: false, output: dismissed }),
        'Which database?',
        { questionCount: 1, toolCallId: 'call_q' },
      ),
      { detached: true },
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await turnEnd;

    const text = notificationMessageFor(ctx, taskId).content[0]!.text;
    expect(text).toContain('Title: Background question dismissed');
    expect(text).toContain('The user dismissed "Which database?" without answering.');
    expect(text).toContain(`<answer>\n${dismissed}\n</answer>`);
    expect(text).not.toContain('<output-file');
  });

  it('keeps the generic wording for question output that is not an answer payload', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
    const turnEnd = ctx.untilTurnEnd();
    const taskId = manager.registerTask(
      new QuestionBackgroundTask(
        async () => ({ isError: false, output: 'not an answer payload' }),
        'Which database?',
        { questionCount: 1, toolCallId: 'call_q' },
      ),
      { detached: true },
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await turnEnd;

    const text = notificationMessageFor(ctx, taskId).content[0]!.text;
    expect(text).toContain('Title: Background question completed');
    expect(text).toContain('Which database? completed.');
    expect(text).not.toContain('dismissed');
    expect(text).toContain('<answer>\nnot an answer payload\n</answer>');
    expect(text).not.toContain('<output-file');
  });

  it('reports a failed question task with its reason and no answer block', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
    const turnEnd = ctx.untilTurnEnd();
    const taskId = manager.registerTask(
      new QuestionBackgroundTask(
        async () => ({
          isError: true,
          output: 'The connected client does not support interactive questions.',
        }),
        'Which database?',
        { questionCount: 1, toolCallId: 'call_q' },
      ),
      { detached: true },
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await turnEnd;

    const message = notificationMessageFor(ctx, taskId);
    expect(message.origin).toMatchObject({ kind: 'task', taskId, status: 'failed' });
    const text = message.content[0]!.text;
    expect(text).toContain('Title: Background question failed');
    expect(text).toContain(
      'Which database? failed. Reason: The connected client does not support interactive questions.',
    );
    expect(text).not.toContain('<answer>');
    expect(text).not.toContain('dismissed');
  });

  it('enqueues completed process task notifications into the turn flow', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = registerProcess(manager, immediateProcess(0), 'echo ok', 'shell task');

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await drainNotifications(ctx);

    const message = notificationMessageFor(ctx, taskId);
    expect(message.origin).toEqual({
      kind: 'task',
      taskId,
      status: 'completed',
      notificationId: `task:${taskId}:completed`,
    });
    const text = message.content[0]!.text;
    expect(text).toContain('Background process completed');
    expect(text).toContain('shell task completed.');
    expect(text).toMatch(/Wall time: [^\n]+/);
  });

  it('enqueues stopped process task notifications into the turn flow', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = registerProcess(manager, pendingProcess(), 'sleep 60', 'long shell task');

    await manager.stopByUser(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await drainNotifications(ctx);

    const message = notificationMessageFor(ctx, taskId);
    expect(message.origin).toEqual({
      kind: 'task',
      taskId,
      status: 'killed',
      notificationId: `task:${taskId}:killed`,
    });
    expect(message.content[0]!.text).toContain('long shell task was stopped by user.');
  });

  it('TaskStopTool suppresses the real terminal notification for model-requested stops', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = registerProcess(manager, pendingProcess(), 'sleep 60', 'stop test');

    const result = await executeTool(
      new TaskStopTool(manager),
      toolContext('task_stop_silent', { task_id: taskId }),
    );
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(result.isError ?? false).toBe(false);
    expect(outputString(result)).toContain('status: killed');
    expect(notifiedCount(ctx)).toBe(0);
    expect(agent.context.appendUserMessage).not.toHaveBeenCalled();
    expect(ctx.get(IAgentLoopService).snapshot().hasPendingRequests).toBe(false);
    expect(manager.getTask(taskId)).toMatchObject({
      status: 'killed',
      terminalNotificationSuppressed: true,
    });
  });

  it('TaskStopTool persists stop reason and suppression across reload', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-tool-stop-'));
    let writerFixture: TaskServiceFixture | undefined;
    let readerFixture: TaskServiceFixture | undefined;
    try {
      writerFixture = await createAgentTaskService({ sessionDir });
      const taskId = registerProcess(
        writerFixture.manager,
        pendingProcess(),
        'sleep 60',
        'persist stop',
      );

      const result = await executeTool(
        new TaskStopTool(writerFixture.manager),
        toolContext('task_stop_persisted', { task_id: taskId, reason: 'operator cancelled' }),
      );
      expect(result.isError ?? false).toBe(false);

      readerFixture = await createAgentTaskService({ sessionDir });
      const { agent, manager: reader } = readerFixture;
      await reader.loadFromDisk();
      expect(reader.getTask(taskId)).toMatchObject({
        stopReason: 'operator cancelled',
        terminalNotificationSuppressed: true,
      });

      await reader.reconcile();
      await new Promise((resolve) => setTimeout(resolve, 20));

      expect(agent.context.appendUserMessage).not.toHaveBeenCalled();
      expect(readerFixture.ctx.get(IAgentLoopService).snapshot().hasPendingRequests).toBe(false);
    } finally {
      if (readerFixture !== undefined) {
        await readerFixture.ctx.dispose();
      }
      await cleanupSessionDir(sessionDir, writerFixture);
    }
  });

  it('TaskStopTool hands back a stopped agent task partial output once without notifying', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = registerStoppableAgent(manager, () => STOPPED_AGENT_FINDING);
    const tool = new TaskStopTool(manager);

    const output = outputString(
      await executeTool(tool, toolContext('task_stop_agent', { task_id: taskId })),
    );
    const again = outputString(
      await executeTool(tool, toolContext('task_stop_agent_again', { task_id: taskId })),
    );
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(output).toContain('status: killed');
    expect(output).toContain('reason: Stopped by TaskStop');
    expect(output).toContain('agent_id: agent-child');
    expect(output).toMatch(/^output_path: \S+$/m);
    expect(output).toContain(`${PARTIAL_OUTPUT_NOTICE}\n\n${STOPPED_AGENT_FINDING}`);
    expect(output).toContain('resume_hint: To continue this subagent from where it stopped, call Agent(resume="agent-child"');
    expect(again).toContain('status: killed');
    expect(again).not.toContain(STOPPED_AGENT_FINDING);
    const snapshot = await manager.getOutputSnapshot(taskId, 64 * 1024);
    expect(snapshot.preview).toBe(`${PARTIAL_OUTPUT_NOTICE}\n\n${STOPPED_AGENT_FINDING}`);
    expect(notifiedCount(ctx)).toBe(0);
    expect(agent.context.appendUserMessage).not.toHaveBeenCalled();
    expect(ctx.get(IAgentLoopService).snapshot().hasPendingRequests).toBe(false);
  });

  it('TaskStopTool says when a stopped agent task wrote no text', async () => {
    const { manager } = await createAgentTaskService();
    const taskId = registerStoppableAgent(manager, () => '   ');

    const output = outputString(
      await executeTool(new TaskStopTool(manager), toolContext('task_stop_empty', { task_id: taskId })),
    );

    expect(output).toContain('status: killed');
    expect(output).toContain(NO_PARTIAL_OUTPUT);
    expect(output).not.toContain(PARTIAL_OUTPUT_NOTICE);
    expect((await manager.getOutputSnapshot(taskId, 1024)).outputSizeBytes).toBe(0);
  });

  it('TaskStopTool keeps the full result when the agent completes before the stop lands', async () => {
    const { manager } = await createAgentTaskService();
    const taskId = registerStoppableAgent(
      manager,
      () => STOPPED_AGENT_FINDING,
      () => Promise.resolve({ result: 'Final report: the loop never advances.' }),
    );

    const output = outputString(
      await executeTool(new TaskStopTool(manager), toolContext('task_stop_race', { task_id: taskId })),
    );

    expect(output).toContain('status: completed');
    expect(output).toContain('Final report: the loop never advances.');
    expect(output).not.toContain(PARTIAL_OUTPUT_NOTICE);
    expect(output).not.toContain(STOPPED_AGENT_FINDING);
  });

  it('keeps a stopped agent task partial output readable after reload', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-partial-'));
    let writerFixture: TaskServiceFixture | undefined;
    let readerFixture: TaskServiceFixture | undefined;
    try {
      writerFixture = await createAgentTaskService({ sessionDir });
      const taskId = registerStoppableAgent(writerFixture.manager, () => STOPPED_AGENT_FINDING);
      await executeTool(
        new TaskStopTool(writerFixture.manager),
        toolContext('task_stop_reload', { task_id: taskId }),
      );

      readerFixture = await createAgentTaskService({ sessionDir });
      await readerFixture.manager.loadFromDisk();
      const output = outputString(
        await executeTool(
          new TaskOutputTool(
            readerFixture.manager,
            noopTelemetryService,
            stubGoal(),
            makeAgentScopeContext({ agentId: 'main', agentScope: 'main' }),
          ),
          toolContext('task_output_reload', { task_id: taskId }),
        ),
      );

      expect(output).toContain('output_status: completed');
      expect(output).toContain('status: killed');
      expect(output).toContain('terminal_reason: stopped');
      expect(output).toContain('full_output_hint:');
      expect(output).toContain('[new_output]');
      expect(output).toContain(`${PARTIAL_OUTPUT_NOTICE}\n\n${STOPPED_AGENT_FINDING}`);
    } finally {
      if (readerFixture !== undefined) {
        await readerFixture.ctx.dispose();
      }
      await cleanupSessionDir(sessionDir, writerFixture);
    }
  });

  it('replays restored terminal agent task notifications when undelivered', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-replay-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(persistedAgent());
      await persistence.appendTaskOutput('agent-done0000', 'restored subagent summary');
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, manager } = fixture;

      await manager.loadFromDisk();
      await manager.reconcile();

      await waitForAssertion(() => {
        expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      });
      const message = firstAppendedContextMessage(agent);
      expect(message.origin).toEqual({
        kind: 'task',
        taskId: 'agent-done0000',
        status: 'completed',
        notificationId: 'task:agent-done0000:completed',
      });
      const text = message.content[0]!.text;
      expect(text).toContain('Background agent completed');
      expect(text).toContain('<output-preview');
      expect(text).not.toContain('<output-file');
      expect(text).toContain('restored subagent summary');
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('replays restored terminal process task notifications when undelivered', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-bash-replay-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(persistedProcess());
      await persistence.appendTaskOutput('bash-done0000', 'restored shell output');
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, manager } = fixture;

      await manager.loadFromDisk();
      await manager.reconcile();

      await waitForAssertion(() => {
        expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      });
      const message = firstAppendedContextMessage(agent);
      expect(message.origin).toEqual({
        kind: 'task',
        taskId: 'bash-done0000',
        status: 'completed',
        notificationId: 'task:bash-done0000:completed',
      });
      const text = message.content[0]!.text;
      expect(text).toContain('Background process completed');
      expect(text).toContain('<output-preview');
      expect(text).not.toContain('<output-file');
      expect(text).toContain('restored shell output');
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('references persisted output without reading a tail for restored process notifications', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-bash-tail-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const taskId = 'bash-large000';
      const largeOutput = `early-output-marker\n${'x'.repeat(8_000)}\nfinal output line`;
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(persistedProcess({ taskId }));
      await persistence.appendTaskOutput(taskId, largeOutput);
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, manager } = fixture;

      await manager.loadFromDisk();
      await manager.reconcile();

      await waitForAssertion(() => {
        expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      });
      const message = firstAppendedContextMessage(agent);
      const text = message.content[0]!.text;
      expect(text).toContain('<output-file');
      expect(text).toContain(persistence.taskOutputFile(taskId));
      expect(text).not.toContain('final output line');
      expect(text).not.toContain('early-output-marker');
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('does not replay restored notifications already marked delivered', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-replay-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const origin = {
        kind: 'task',
        taskId: 'agent-seen0000',
        status: 'completed',
        notificationId: 'task:agent-seen0000:completed',
      } as const;
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(persistedAgent({ taskId: 'agent-seen0000' }));
      await persistence.appendTaskOutput('agent-seen0000', 'already delivered summary');
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, ctx, manager } = fixture;
      const context = ctx.get(IAgentContextMemoryService);
      context.append({
        role: 'user',
        content: [{ type: 'text', text: 'already delivered' }],
        toolCalls: [],
        origin,
      });
      await new Promise((resolve) => setTimeout(resolve, 0));
      agent.context.appendUserMessage.mockClear();

      await manager.loadFromDisk();
      await manager.reconcile();

      expect(agent.context.appendUserMessage).not.toHaveBeenCalled();
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('does not re-deliver a terminal task notification removed by undo when output is unavailable', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-undo-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(persistedAgent());
      await persistence.appendTaskOutput('agent-done0000', 'restored subagent summary');
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, ctx, manager } = fixture;
      ctx.appendUserTurn('start the background task');
      agent.context.appendUserMessage.mockClear();

      await manager.loadFromDisk();
      await manager.reconcile();
      await waitForAssertion(() => {
        expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      });
      spyOn(manager, 'getOutputSnapshot').mockRejectedValueOnce(new Error('output unavailable'));

      await ctx.restorePersisted();
      await ctx.get(IAgentConversationUndoService).undo(1);
      await ctx.get(IAgentLoopService).settled();

      expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      expect(ctx.context.get().some((message) => message.origin?.kind === 'user')).toBe(false);
      expect(ctx.context.get().filter((message) => message.origin?.kind === 'task')).toHaveLength(
        0,
      );
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('preserves a queued notification when undo rejects an active turn', async () => {
    const fixture = await createAgentTaskService();
    const { ctx, manager } = fixture;
    const loop = ctx.get(IAgentLoopService);
    let markStarted!: () => void;
    const started = new Promise<void>((resolve) => {
      markStarted = resolve;
    });
    let release!: () => void;
    const canFinish = new Promise<void>((resolve) => {
      release = resolve;
    });
    const hook = loop.hooks.onWillBeginStep.register(
      'test-notification-undo',
      async (_hookCtx, next) => {
        markStarted();
        await canFinish;
        await next();
      },
    );

    try {
      ctx.appendTurnExchange('kept prompt', 'kept answer');
      const active = submitPromptTurn(loop, {
        message: { role: 'user', content: [{ type: 'text', text: 'remove me' }] },
        meta: { origin: { kind: 'user' } },
      }).turn;
      await started;
      const taskId = registerProcess(manager, immediateProcess(0, 'done'), 'echo done', 'done');
      await waitForAssertion(() => {
        expect(manager.getTask(taskId)?.status).toBe('completed');
        expect(loop.snapshot().hasPendingRequests).toBe(true);
      });
      expect(notifiedCount(ctx)).toBe(0);

      await expect(ctx.get(IAgentConversationUndoService).undo(1)).rejects.toMatchObject({
        code: ErrorCodes.SESSION_BUSY,
        details: { reason: 'loop' },
      });
      expect(active.signal.aborted).toBe(false);
      expect(ctx.context.get().filter((message) => message.origin?.kind === 'task')).toEqual([]);

      ctx.mockNextResponse({ type: 'text', text: 'notification acknowledged' });
      ctx.mockNextResponse({ type: 'text', text: 'turn completed' });
      release();
      await expect(active.result).resolves.toMatchObject({ type: 'completed' });
      console.error('[ctx origins]', JSON.stringify(ctx.context.get().map((m) => ({ role: m.role, origin: m.origin, text: m.content.find((c) => c.type === 'text')?.text?.slice(0, 60) }))));
      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(ctx.context.get().filter((message) => message.origin?.kind === 'task')).toEqual([
        expect.objectContaining({
          origin: expect.objectContaining({ taskId, status: 'completed' }),
        }),
      ]);
      expect(notifiedCount(ctx)).toBe(1);
    } finally {
      release();
      hook.dispose();
      await ctx.get(ISessionMetadata).ready;
      await ctx.dispose();
    }
  });

  it('does not double-notify newly lost restored agent tasks', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-lost-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const fireAndForgetTrigger = mock<FireAndForgetTrigger>(async () => []);
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(
        persistedAgent({
          taskId: 'agent-run00000',
          description: 'interrupted task',
          endedAt: null,
          status: 'running',
        }),
      );
      fixture = await createAgentTaskService({
        sessionDir,
        hooks: { fireAndForgetTrigger },
      });
      const { agent, manager } = fixture;

      await manager.loadFromDisk();
      await manager.reconcile();
      await manager.reconcile();

      await waitForAssertion(() => {
        expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      });
      const message = firstAppendedContextMessage(agent);
      expect(message.origin).toMatchObject({
        kind: 'injection',
        variant: 'task_resume_termination',
      });
      expect(message.content[0]!.text).toContain('<system-reminder>');
      expect(message.content[0]!.text).toContain('agent-run00000');
      await waitForAssertion(() => {
        expect(fireAndForgetTrigger).toHaveBeenCalledTimes(1);
      });
      expect(fireAndForgetTrigger).toHaveBeenCalledWith(
        'Notification',
        expect.objectContaining({
          matcherValue: 'task.lost',
          inputData: expect.objectContaining({
            sink: 'context',
            notificationType: 'task.lost',
            title: 'Background agent lost',
            body: expect.stringContaining('interrupted task lost.'),
            severity: 'warning',
            sourceKind: 'background_task',
            sourceId: 'agent-run00000',
          }),
        }),
      );
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('does not repeat a restored lost-task reminder when its marker is missing', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-reminded-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(
        persistedAgent({
          taskId: 'agent-hist0000',
          description: 'interrupted task',
          status: 'lost',
        }),
      );
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, ctx, manager } = fixture;
      ctx.appendSystemReminder('- agent-hist0000 "interrupted task" (subagent)', {
        kind: 'injection',
        variant: 'task_resume_termination',
      });

      await manager.loadFromDisk();
      await manager.reconcile();

      expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      await waitForAssertion(async () => {
        await expect(persistence.readTask('agent-hist0000')).resolves.toMatchObject({
          resumeReminded: true,
        });
      });
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('does not replace a delivered legacy lost-task notification with a reminder', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-delivered-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(
        persistedAgent({
          taskId: 'agent-old00000',
          description: 'interrupted task',
          status: 'lost',
        }),
      );
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, ctx, manager } = fixture;
      ctx.get(IAgentContextMemoryService).append({
        role: 'user',
        content: [{ type: 'text', text: '<notification>interrupted task lost.</notification>' }],
        toolCalls: [],
        origin: {
          kind: 'task',
          taskId: 'agent-old00000',
          status: 'lost',
          notificationId: 'task:agent-old00000:lost',
        },
      });

      await manager.loadFromDisk();
      await manager.reconcile();

      expect(agent.context.appendUserMessage).toHaveBeenCalledTimes(1);
      expect(
        ctx
          .contextData()
          .history.filter(
            (message) =>
              message.origin?.kind === 'injection' &&
              message.origin.variant === 'task_resume_termination',
          ),
      ).toEqual([]);
      await waitForAssertion(async () => {
        await expect(persistence.readTask('agent-old00000')).resolves.toMatchObject({
          resumeReminded: true,
        });
      });
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('does not block restore when persisting a reminder marker fails', async () => {
    const sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-agent-marker-'));
    let fixture: TaskServiceFixture | undefined;
    try {
      const persistence = createAgentTaskPersistence(sessionDir);
      await persistence.writeTask(
        persistedAgent({
          taskId: 'agent-mark0000',
          description: 'interrupted task',
          status: 'lost',
        }),
      );
      fixture = await createAgentTaskService({ sessionDir });
      const { agent, manager } = fixture;
      await manager.loadFromDisk();
      const internalPersistence = (
        manager as unknown as {
          readonly persistence: Pick<ReturnType<typeof createAgentTaskPersistence>, 'writeTask'>;
        }
      ).persistence;
      spyOn(internalPersistence, 'writeTask').mockRejectedValueOnce(
        new Error('marker write failed'),
      );

      await expect(manager.reconcile()).resolves.toEqual([]);

      expect(manager.getTask('agent-mark0000')).toMatchObject({
        status: 'lost',
        resumeReminded: true,
      });
      expect(firstAppendedContextMessage(agent).origin).toMatchObject({
        kind: 'injection',
        variant: 'task_resume_termination',
      });
    } finally {
      await cleanupSessionDir(sessionDir, fixture);
    }
  });

  it('fires a Notification hook when a task agent notification is delivered', async () => {
    const fireAndForgetTrigger = mock<FireAndForgetTrigger>(async () => []);
    const { ctx, manager } = await createAgentTaskService({
      hooks: { fireAndForgetTrigger },
    });
    const taskId = manager.registerTask(
      agentTask(Promise.resolve({ result: 'final agent output' }), 'inspect repository'),
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
      expect(fireAndForgetTrigger).toHaveBeenCalled();
    });
    expect(fireAndForgetTrigger).toHaveBeenCalledWith(
      'Notification',
      expect.objectContaining({
        matcherValue: 'task.completed',
        inputData: expect.objectContaining({
          sink: 'context',
          notificationType: 'task.completed',
          title: 'Background agent completed',
          body: expect.stringMatching(
            /^Wall time: [^\n]+\ninspect repository completed\.$/,
          ),
          severity: 'info',
          sourceKind: 'background_task',
          sourceId: taskId,
        }),
      }),
    );
  });

  it('does not let Notification hook failures interrupt notification delivery', async () => {
    const fireAndForgetTrigger = mock<FireAndForgetTrigger>(() => {
      throw new Error('notification hook failed');
    });
    const { agent, ctx, manager } = await createAgentTaskService({
      hooks: { fireAndForgetTrigger },
    });
    const taskId = manager.registerTask(
      agentTask(Promise.resolve({ result: 'final agent output' }), 'inspect repository'),
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
      expect(fireAndForgetTrigger).toHaveBeenCalled();
    });

    await drainNotifications(ctx);
    expect(notificationMessageFor(ctx, taskId).content[0]!.text).toContain(
      'inspect repository completed.',
    );
  });

  it('fires Notification hooks for process task notifications', async () => {
    const fireAndForgetTrigger = mock<FireAndForgetTrigger>(async () => []);
    const { ctx, manager } = await createAgentTaskService({
      hooks: { fireAndForgetTrigger },
    });
    const taskId = registerProcess(manager, immediateProcess(0), 'echo', 'done');

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
      expect(fireAndForgetTrigger).toHaveBeenCalled();
    });
    expect(fireAndForgetTrigger).toHaveBeenCalledWith(
      'Notification',
      expect.objectContaining({
        matcherValue: 'task.completed',
        inputData: expect.objectContaining({
          sink: 'context',
          notificationType: 'task.completed',
          title: 'Background process completed',
          body: expect.stringMatching(/^Wall time: [^\n]+\ndone completed\.$/),
          severity: 'info',
          sourceKind: 'background_task',
          sourceId: taskId,
        }),
      }),
    );
  });
});

describe('AgentTaskService — agent recovery notification bodies', () => {
  it('failed agent task body includes resume instructions with the correct agent_id', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = manager.registerTask(
      agentTask(Promise.reject(new Error('subagent crashed')), 'inspect repository', {
        agentId: 'agent-7',
      }),
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await drainNotifications(ctx);
    const text = notificationMessageFor(ctx, taskId).content[0]!.text;
    expect(text).toContain('agent_id="agent-7"');
    expect(text).toMatch(/Agent\(resume="agent-7"/);
    expect(text).toMatch(/agent_id.*NOT source_id|source_id.*NOT agent_id/);
  });

  it('completed agent task body does not add resume instructions', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = manager.registerTask(
      agentTask(Promise.resolve({ result: 'all good' }), 'inspect repository', {
        agentId: 'agent-8',
      }),
    );

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await drainNotifications(ctx);
    const text = notificationMessageFor(ctx, taskId).content[0]!.text;
    expect(text).toContain('agent_id="agent-8"');
    expect(text).not.toMatch(/Agent\(resume="agent-8"/);
  });

  it('process task body never mentions resume', async () => {
    const { agent, ctx, manager } = await createAgentTaskService();
    const taskId = registerProcess(manager, immediateProcess(1), 'false', 'shell');

    await manager.wait(taskId);

    await waitForAssertion(() => {
      expect(notifiedCount(ctx)).toBe(1);
    });
    await drainNotifications(ctx);
    const text = notificationMessageFor(ctx, taskId).content[0]!.text;
    expect(text).not.toContain('agent_id=');
    expect(text).not.toMatch(/Agent\(resume=/);
    expect(text).toContain(`source_id="${taskId}"`);
  });
});
