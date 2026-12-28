import { afterEach, describe, expect, it } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createControlledPromise } from '@antfu/utils';
import type { UserMessage } from '@moonshot-ai/core/llm/message';

import { SyncDescriptor } from '#/_base/di/descriptors';
import type { IDisposable } from '#/_base/di/lifecycle';
import type { IAgentScopeHandle } from '#/_base/di/scope';
import { Emitter, Event } from '#/_base/event';
import { userCancellationReason } from '#/_base/utils/abort';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import {
  createMaxStepsExceededError,
  IAgentLoopService,
  type LoopSnapshot,
  type Turn,
  type TurnResult,
} from '#/agent/loop/loop';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentTaskService, type AgentTaskInfo } from '#/features/task/agent/task';
import { TaskTerminatedNotice } from '#/features/task/agent/taskOps';
import { IEnvironmentService, type EnvironmentResolver } from '#/app/environment/environment';
import type { Event2 } from '#/app/event/event2';
import { IEventBus, ISessionEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import type {
  Environment,
  EnvironmentBinding,
  EnvironmentCapability,
  EnvironmentLease,
} from '#/environment/environment';
import { LocalEnvironment } from '#/environment/localEnvironment';
import { Error2, ErrorCodes, isError2 } from '#/errors';
import { AUTO_REVIEW_FLAG_ID } from '#/features/autoReview/flag';
import { GIT_MEMORY_FLAG_ID } from '#/features/gitMemory/flag';
import { ISessionNotify } from '#/features/notify/sessionNotify';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import { IWebSearchProviderService } from '#/features/web/app/webSearch/webSearch';
import { HostEnvironmentService } from '#/os/backends/node-local/hostEnvironmentService';
import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { IHostProcessService } from '#/os/interface/hostProcess';
import { IAppendLogStore } from '#/persistence/interface/appendLogStore';
import {
  IProjectInstanceManager,
  type WorkspaceInstanceChange,
} from '#/project/projectInstance/projectInstanceManager';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionInstructionsProvider } from '#/session/sessionInstructions/instructionsProvider';
import { mirrorAgentRun, SubagentCancelled } from '#/features/subagent/session/mirrorAgentRun';
import { runAgentTurn } from '#/features/subagent/session/runAgentTurn';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import type { WireRecord } from '#/wire/record';
import type { LlmRequester } from '#human/llm/requester/requester';
import { waitForAssertion } from '#test/helpers/waitFor';

import { stubFlag } from '../../../app/flag/stubs';
import {
  appService,
  createScriptedGenerate,
  llmGenerateServices,
  openTestAgent,
  sessionServices,
  type TestAgentContext,
} from '../../../harness';

function makeTurn(result: TurnResult): Turn {
  const controller = new AbortController();
  return {
    id: 1,
    signal: controller.signal,
    ready: Promise.resolve(),
    started: Promise.resolve(),
    result: Promise.resolve(result),
    cancel: () => {
      controller.abort();
      return true;
    },
  };
}

function pendingTurn(
  id: number,
  events?: EventBusStub,
): { readonly turn: Turn; finish(result: TurnResult): void } {
  const controller = new AbortController();
  const result = createControlledPromise<TurnResult>();
  return {
    turn: {
      id,
      signal: controller.signal,
      ready: Promise.resolve(),
      started: Promise.resolve(),
      result,
      cancel: () => {
        controller.abort();
        return true;
      },
    },
    finish: (value) => {
      if (events !== undefined) {
        const outcome =
          value.type === 'completed'
            ? { type: 'done' as const }
            : value.type === 'failed' || value.type === 'blocked'
              ? { type: 'failed' as const, error: value.error }
              : { type: 'aborted' as const, reason: value.reason };
        events.emit(turnEnded(id, 'none', outcome));
      }
      result.resolve(value);
    },
  };
}

function assistant(text: string): ContextMessage {
  return { role: 'assistant', content: [{ type: 'text', text }], toolCalls: [] };
}

class EventBusStub {
  private readonly handlers = new Map<string, Set<(event: Event2<any>) => void>>();
  activeTurnId: number | undefined;
  readonly queue: UserMessage[] = [];

  readonly bus = {
    subscribe: (cls: { readonly type: string }, handler: (event: Event2<any>) => void) => {
      const handlers = this.handlers.get(cls.type) ?? new Set();
      handlers.add(handler);
      this.handlers.set(cls.type, handlers);
      return {
        dispose: () => {
          handlers.delete(handler);
        },
      };
    },
  } as unknown as IEventBus;

  emit(event: Event2<any>): void {
    if (event instanceof CoreLoopEvent) this.trackLoopEvent(event.event);
    for (const handler of [...(this.handlers.get(event.type) ?? [])]) handler(event);
  }

  listenerCount(): number {
    let count = 0;
    for (const handlers of this.handlers.values()) count += handlers.size;
    return count;
  }

  snapshot(): LoopSnapshot {
    return {
      state: this.activeTurnId !== undefined ? 'running' : 'idle',
      activeTurnId: this.activeTurnId,
      activePromptId: undefined,
      queue: this.queue,
      notificationCount: 0,
      paused: false,
      hasPendingRequests: this.activeTurnId !== undefined || this.queue.length > 0,
      turn: undefined,
      activeRequestId: undefined,
    };
  }

  private trackLoopEvent(event: CoreLoopEvent['event']): void {
    if (event.type === 'turn.started') {
      this.activeTurnId = event.turnId;
      this.queue.shift();
      return;
    }
    if (event.type === 'step.started') {
      this.activeTurnId = event.turnId;
      return;
    }
    if (event.type === 'prompt.submitted' || event.type === 'prompt.notified') {
      this.queue.push(event.message);
      return;
    }
    if (event.type === 'prompt.canceled') {
      const index = this.queue.findIndex((entry) => entry.attributes?.promptId === event.promptId);
      if (index >= 0) this.queue.splice(index, 1);
      if (event.startingTurnId !== undefined && event.startingTurnId === this.activeTurnId) this.activeTurnId = undefined;
      return;
    }
    if (event.type !== 'turn.ended') return;
    if (event.continuation === 'turn') {
      this.activeTurnId = event.turnId + 1;
      return;
    }
    this.activeTurnId = undefined;
  }
}

function stepStarted(turnId: number, stepId: string, step = 1): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'step.started', turnId, step, stepId },
  });
}

function promptTurnStarted(turnId: number): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'turn.started', turnId, trigger: 'normal', promptId: 'p', promptIds: ['p'] },
  });
}

function turnStarted(turnId: number): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'turn.started', turnId, trigger: 'notify' , promptIds: []},
  });
}

function turnEnded(
  turnId: number,
  continuation: 'turn' | 'background' | 'none' = 'none',
  outcome: Extract<CoreLoopEvent['event'], { type: 'turn.ended' }>['outcome'] = { type: 'done' },
): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'turn.ended', turnId, outcome, continuation , promptIds: []},
  });
}

function promptNotified(promptId: string): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: {
      type: 'prompt.notified',
      message: {
        role: 'user',
        content: [{ type: 'text', text: 'background task completed' }],
        attributes: { promptId, origin: { kind: 'task' } },
      },
    },
  });
}

function delta(turnId: number, text: string): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'llm.delta.part', turnId, step: 1, block: 0, part: { type: 'text', text } },
  });
}

function thinking(turnId: number, think: string, hidden?: boolean): CoreLoopEvent {
  return new CoreLoopEvent({
    agentId: 'agent-child',
    event: { type: 'llm.delta.part', turnId, step: 1, block: 0, part: { type: 'think', think, hidden } },
  });
}

function retrying(
  turnId: number,
  reason: 'backoff' | 'invalid_tool_arguments' | 'recovery' = 'backoff',
): CoreLoopEvent {
  const error = { kind: 'connection', message: 'connection reset', retryable: true } as const;
  if (reason === 'recovery') {
    return new CoreLoopEvent({
      agentId: 'agent-child',
      event: { type: 'llm.retry', turnId, step: 1, reason, strategy: 'strict', action: 'retry', error },
    });
  }
  const event = {
    type: 'llm.retry',
    turnId,
    step: 1,
    reason,
    failedAttempt: 1,
    nextAttempt: 2,
    maxAttempts: 3,
    delayMs: 0,
    error,
  } as unknown as Extract<CoreLoopEvent['event'], { type: 'llm.retry' }>;
  return new CoreLoopEvent({ agentId: 'agent-child', event });
}

interface TaskFixture {
  readonly info: AgentTaskInfo;
  readonly wait?: Promise<AgentTaskInfo | undefined>;
  readonly stop?: Promise<AgentTaskInfo | undefined>;
}

class TaskServiceStub {
  private readonly fixtures = new Map<string, TaskFixture>();
  private readonly changeEmitter = new Emitter<AgentTaskInfo>();
  private events: EventBusStub | undefined;
  readonly waits: string[] = [];
  readonly stops: Array<{ readonly taskId: string; readonly reason: string | undefined }> = [];
  readonly service = {
    onDidChangeTask: this.changeEmitter.event,
    list: (activeOnly = false) =>
      activeOnly ? [...this.fixtures.values()].map((fixture) => fixture.info) : [],
    wait: (taskId: string) => {
      this.waits.push(taskId);
      const fixture = this.fixtures.get(taskId);
      return fixture?.wait ?? Promise.resolve(fixture?.info);
    },
    stop: async (taskId: string, reason?: string) => {
      this.stops.push({ taskId, reason });
      const fixture = this.fixtures.get(taskId);
      if (fixture?.stop !== undefined) await fixture.stop;
      this.finish(taskId);
      return fixture?.info;
    },
  } as unknown as IAgentTaskService;

  bind(events: EventBusStub): void {
    this.events = events;
  }

  add(taskId: string, fixture: Partial<Omit<TaskFixture, 'info'>> = {}): void {
    this.fixtures.set(taskId, {
      info: { taskId, status: 'running' } as AgentTaskInfo,
      ...fixture,
    });
  }

  finish(taskId: string): void {
    const fixture = this.fixtures.get(taskId);
    if (fixture === undefined) return;
    this.fixtures.delete(taskId);
    const info = { ...fixture.info, status: 'completed' } as AgentTaskInfo;
    this.changeEmitter.fire(info);
    this.events?.emit(new TaskTerminatedNotice({ agentId: 'agent-child', info }));
  }
}

function handleWith(
  turn: Turn | Promise<Turn>,
  messages: readonly ContextMessage[],
  events = new EventBusStub(),
  settled?: () => Promise<TurnResult | undefined>,
  tasks = new TaskServiceStub(),
): {
  readonly handle: IAgentScopeHandle;
  readonly prompts: unknown[];
  readonly cancellations: Array<{
    readonly target: unknown;
    readonly reason: unknown;
    readonly options: unknown;
  }>;
  readonly suppressions: readonly string[][];
} {
  tasks.bind(events);
  const prompts: unknown[] = [];
  const cancellations: Array<{
    readonly target: unknown;
    readonly reason: unknown;
    readonly options: unknown;
  }> = [];
  const suppressions: string[][] = [];
  const services = new Map<unknown, unknown>([
    [
      IAgentLoopService,
      {
        ready: async () => {},
        submit: (input: unknown) => {
          prompts.push(input);
          return { id: 'p' };
        },
        promptHandle: () => ({ launched: Promise.resolve(turn) }),
        promptSnapshot: () => undefined,
        settled: settled ?? (async () => (await turn).result),
        snapshot: () => events.snapshot(),
        cancel: (target?: unknown, reason?: unknown, options?: unknown) => {
          cancellations.push({ target, reason, options });
          return true;
        },
        suppressTaskNotifications: (taskIds: readonly string[]) => {
          suppressions.push([...taskIds]);
        },
      },
    ],
    [IAgentContextMemoryService, { get: () => messages }],
    [IEventBus, events.bus],
    [IAgentTaskService, tasks.service],
  ]);
  const handle: IAgentScopeHandle = {
    id: 'agent-child',
    kind: LifecycleScope.Agent,
    accessor: {
      get: ((id: unknown) => services.get(id)) as IAgentScopeHandle['accessor']['get'],
    },
    dispose: () => {},
  };
  return { handle, prompts, cancellations, suppressions };
}

async function rejection(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise;
  } catch (error) {
    return error;
  }
  throw new Error('expected rejection');
}

describe('runAgentTurn', () => {
  const signal = new AbortController().signal;

  it('returns a short final message as is without a continuation prompt', async () => {
    const { handle, prompts } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('src/a.ts:12')],
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    await expect(run.completion).resolves.toMatchObject({ summary: 'src/a.ts:12' });
    expect(prompts).toHaveLength(1);
  });

  it('carries the loop stop reason alongside the handoff text', async () => {
    const { handle } = handleWith(
      makeTurn({ type: 'completed', steps: 13, truncated: false, stopReason: 'repeat_breaker' }),
      [assistant('Stuck: the same grep keeps returning nothing.')],
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    await expect(run.completion).resolves.toMatchObject({
      summary: 'Stuck: the same grep keeps returning nothing.',
      stopReason: 'repeat_breaker',
    });
  });

  it('fails with agent.no_final_message when the turn ends without text', async () => {
    const { handle } = handleWith(
      makeTurn({ type: 'completed', steps: 13, truncated: false, stopReason: 'repeat_breaker' }),
      [assistant('')],
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    const error = await rejection(run.completion);
    expect(isError2(error) && error.code).toBe(ErrorCodes.AGENT_NO_FINAL_MESSAGE);
    expect((error as Error).message).toContain('stop reason: repeat_breaker');
  });

  it('rewrites the step-cap failure into a model-facing message', async () => {
    const { handle } = handleWith(
      makeTurn({ type: 'failed', steps: 5, error: createMaxStepsExceededError(5) }),
      [assistant('partial work')],
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    const error = await rejection(run.completion);
    expect(isError2(error) && error.code).toBe(ErrorCodes.LOOP_MAX_STEPS_EXCEEDED);
    expect((error as Error).message).toContain('maxSteps=5');
    expect((error as Error).message).not.toContain('config.toml');
  });

  it('still reports max tokens as a failure', async () => {
    const { handle } = handleWith(makeTurn({ type: 'completed', steps: 1, truncated: true }), [
      assistant('cut off'),
    ]);
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    const error = await rejection(run.completion);
    expect(isError2(error) && error.code).toBe(ErrorCodes.AGENT_MAX_TOKENS_EXCEEDED);
  });

  it('does not invent HTTP 429 when rebuilding a stream rate-limit failure', async () => {
    const failure = new Error2(ErrorCodes.PROVIDER_RATE_LIMIT, 'backend stream failure', {
      details: { requestId: 'req-stream' },
    });
    const { handle } = handleWith(makeTurn({ type: 'failed', steps: 1, error: failure }), [
      assistant('partial work'),
    ]);

    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    const error = await rejection(run.completion);

    expect(error).toMatchObject({
      name: 'APIProviderRateLimitError',
      message: 'backend stream failure',
      statusCode: undefined,
      requestId: 'req-stream',
    });
  });

  it('passes through a real HTTP 429 rate-limit error unchanged', async () => {
    const failure = Object.assign(
      new Error2(ErrorCodes.PROVIDER_RATE_LIMIT, 'backend HTTP failure', {
        details: { statusCode: 429, requestId: 'req-http' },
      }),
      { statusCode: 429 },
    );
    const { handle } = handleWith(makeTurn({ type: 'failed', steps: 1, error: failure }), [
      assistant('partial work'),
    ]);

    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    const error = await rejection(run.completion);

    expect(error).toBe(failure);
    expect(error).toMatchObject({ statusCode: 429 });
  });

  it('stamps a plain subagent origin when no helper is named', async () => {
    const { handle, prompts } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('ok')],
    );
    await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });

    const submitted = prompts[0] as {
      attributes: { origin: { kind: string; backgroundHelper?: string } };
    };
    expect(submitted.attributes.origin.kind).toBe('system_trigger');
    expect(submitted.attributes.origin.backgroundHelper).toBeUndefined();
  });

  it('carries the helper label on the turn origin when one is named', async () => {
    const { handle, prompts } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('ok')],
    );
    await runAgentTurn(
      handle,
      { kind: 'prompt', prompt: 'find it', helper: 'prompt_optimizer' },
      { signal },
    );

    const submitted = prompts[0] as {
      attributes: { origin: { kind: string; name: string; backgroundHelper?: string } };
    };
    expect(submitted.attributes.origin).toMatchObject({
      kind: 'system_trigger',
      name: 'subagent',
      backgroundHelper: 'prompt_optimizer',
    });
  });
});

describe('runAgentTurn partial output', () => {
  const signal = new AbortController().signal;
  const cancelled: TurnResult = { type: 'cancelled', steps: 1, reason: userCancellationReason() };

  it('collects only the public text its own turn streamed, without reading the compactable context', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(7, events);
    const launched = createControlledPromise<Turn>();
    const runPromise = runAgentTurn(
      handleWith(launched, [], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );
    events.emit(delta(6, 'text from another turn'));
    launched.resolve(turn);
    const run = await runPromise;

    events.emit(promptTurnStarted(7));
    events.emit(stepStarted(7, 'step-1'));
    events.emit(thinking(7, 'hidden reasoning'));
    events.emit(thinking(7, 'redacted reasoning', true));
    events.emit(delta(7, 'Found the loop '));
    events.emit(delta(7, 'at src/parser.ts:42.'));
    events.emit(stepStarted(7, 'step-2'));
    events.emit(delta(7, 'Drafting the report'));
    events.emit(delta(8, 'text from a later turn'));
    finish(cancelled);
    await rejection(run.completion);

    expect(run.partialOutput()).toBe('Found the loop at src/parser.ts:42.\n\nDrafting the report');
  });

  it('drops the text of a step attempt that is retried', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(1, events);
    const run = await runAgentTurn(
      handleWith(turn, [], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );

    events.emit(promptTurnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(delta(1, 'Checked the parser.'));
    events.emit(stepStarted(1, 'step-2', 2));
    events.emit(delta(1, 'The report starts'));
    events.emit(retrying(1));
    events.emit(stepStarted(1, 'step-3', 3));
    events.emit(delta(1, 'The report, retried'));
    finish({ type: 'failed', steps: 3, error: new Error('provider down') });
    await rejection(run.completion);

    expect(run.partialOutput()).toBe('Checked the parser.\n\nThe report, retried');
  });

  it('discards partial text on backoff and invalid-argument retries but keeps it on recovery retries', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(1, events);
    const run = await runAgentTurn(
      handleWith(turn, [], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );

    events.emit(promptTurnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(delta(1, 'Dropped on backoff.'));
    events.emit(retrying(1, 'backoff'));
    expect(run.partialOutput()).toBe('');

    events.emit(delta(1, 'Dropped on invalid arguments.'));
    events.emit(retrying(1, 'invalid_tool_arguments'));
    expect(run.partialOutput()).toBe('');

    events.emit(delta(1, 'Kept before recovery.'));
    events.emit(retrying(1, 'recovery'));
    expect(run.partialOutput()).toBe('Kept before recovery.');

    events.emit(delta(1, ' Final answer.'));
    finish(cancelled);
    await rejection(run.completion);

    expect(run.partialOutput()).toBe('Kept before recovery. Final answer.');
  });

  it('applies the same retry discard rules to retry-mode loop output', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(1, events);
    const run = await runAgentTurn(
      handleWith(turn, [assistant('done')], events).handle,
      { kind: 'retry' },
      { signal },
    );

    events.emit(promptTurnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(delta(1, 'Dropped.'));
    events.emit(retrying(1, 'backoff'));
    expect(run.partialOutput()).toBe('');

    events.emit(delta(1, 'Kept on recovery.'));
    events.emit(retrying(1, 'recovery'));
    finish({ type: 'failed', steps: 1, error: new Error('retry exhausted') });
    await rejection(run.completion);

    expect(run.partialOutput()).toBe('Kept on recovery.');
  });

  it('does not hand back text from an earlier run of the same agent', async () => {
    const events = new EventBusStub();
    const first = pendingTurn(1, events);
    const firstRun = await runAgentTurn(
      handleWith(first.turn, [assistant('Earlier answer.')], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );
    events.emit(promptTurnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(delta(1, 'Earlier answer.'));
    first.finish({ type: 'completed', steps: 1, truncated: false });
    await expect(firstRun.completion).resolves.toMatchObject({ summary: 'Earlier answer.' });

    const second = pendingTurn(2, events);
    const secondRun = await runAgentTurn(
      handleWith(second.turn, [assistant('Earlier answer.')], events).handle,
      { kind: 'prompt', prompt: 'continue' },
      { signal },
    );
    events.emit(promptTurnStarted(2));
    events.emit(delta(1, 'late text from the earlier turn'));
    second.finish(cancelled);
    await rejection(secondRun.completion);

    expect(firstRun.partialOutput()).toBe('Earlier answer.');
    expect(secondRun.partialOutput()).toBe('');
  });

  it('keeps only the most recent text and never splits a code point', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(1, events);
    const run = await runAgentTurn(
      handleWith(turn, [], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );

    events.emit(promptTurnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(delta(1, 'oldest finding '));
    for (let index = 0; index < 50; index += 1) {
      events.emit(delta(1, '中文🔁'.repeat(500)));
    }
    events.emit(delta(1, ' newest finding'));
    finish(cancelled);
    await rejection(run.completion);

    const [marker, ...rest] = run.partialOutput().split('\n');
    const kept = rest.join('\n');
    expect(marker).toBe('[earlier text truncated]');
    expect(kept.length).toBeLessThanOrEqual(32 * 1024);
    expect(kept.endsWith(' newest finding')).toBe(true);
    expect(kept).not.toContain('oldest finding');
    expect(kept).not.toMatch(/[\uD800-\uDFFF]/u);
  });

  it('returns the final message only after the loop and background tasks are quiescent', async () => {
    const events = new EventBusStub();
    const messages = [assistant('')];
    const continuation = createControlledPromise<TurnResult | undefined>();
    const taskWait = createControlledPromise<AgentTaskInfo | undefined>();
    const tasks = new TaskServiceStub();
    tasks.add('bash-background', { wait: taskWait });
    const { handle, prompts } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      messages,
      events,
      () => continuation,
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    let didSettle = false;
    void run.completion.then(
      () => {
        didSettle = true;
      },
      () => {
        didSettle = true;
      },
    );
    await new Promise<void>((resolve) => setImmediate(resolve));
    expect(didSettle).toBe(false);

    messages.push(assistant('src/a.ts:12'));
    continuation.resolve({ type: 'completed', steps: 1, truncated: false });
    await new Promise<void>((resolve) => setImmediate(resolve));
    expect(didSettle).toBe(false);
    expect(tasks.waits).toEqual([]);

    tasks.finish('bash-background');
    taskWait.resolve(undefined);
    await expect(run.completion).resolves.toMatchObject({ summary: 'src/a.ts:12' });
    expect(prompts).toHaveLength(1);

    events.emit(delta(1, ' late text'));
    expect(events.listenerCount()).toBe(0);
  });

  it('waits for task cleanup and loop unwinding before completing a cancellation', async () => {
    const continuation = createControlledPromise<TurnResult | undefined>();
    const taskStop = createControlledPromise<AgentTaskInfo | undefined>();
    const controller = new AbortController();
    const reason = userCancellationReason();
    const tasks = new TaskServiceStub();
    tasks.add('bash-background', { stop: taskStop });
    const { handle, cancellations, suppressions } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('')],
      new EventBusStub(),
      () => continuation,
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, {
      signal: controller.signal,
    });
    let didSettle = false;
    void run.completion.then(
      () => {
        didSettle = true;
      },
      () => {
        didSettle = true;
      },
    );

    controller.abort(reason);
    await new Promise<void>((resolve) => setImmediate(resolve));
    expect(didSettle).toBe(false);
    expect(cancellations).toContainEqual({ target: undefined, reason, options: { continue: false } });
    expect(suppressions).toContainEqual(['bash-background']);
    expect(tasks.stops).toEqual([{ taskId: 'bash-background', reason: reason.message }]);

    tasks.finish('bash-background');
    taskStop.resolve(undefined);
    continuation.resolve({ type: 'cancelled', steps: 1, reason });
    const error = await rejection(run.completion);
    expect(error).toBe(reason);
  });

  it('stops listening once the run settles', async () => {
    const events = new EventBusStub();
    const { turn, finish } = pendingTurn(1, events);
    const run = await runAgentTurn(
      handleWith(turn, [assistant('Done.')], events).handle,
      { kind: 'prompt', prompt: 'find it' },
      { signal },
    );
    expect(events.listenerCount()).toBe(6);

    events.emit(promptTurnStarted(1));
    events.emit(delta(1, 'Done.'));
    finish({ type: 'completed', steps: 1, truncated: false });
    await run.completion;
    events.emit(delta(1, ' late text'));

    expect(events.listenerCount()).toBe(0);
    expect(run.partialOutput()).toBe('Done.');
  });

  it('follows a continuation turn boundary into the follow-up turn before resolving', async () => {
    const events = new EventBusStub();
    const messages = [assistant('prompt-only ack')];
    const first = pendingTurn(1);
    const followUpSettled = createControlledPromise<TurnResult | undefined>();
    const { handle } = handleWith(first.turn, messages, events, () => followUpSettled);
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    let didSettle = false;
    void run.completion.then(
      () => {
        didSettle = true;
      },
      () => {
        didSettle = true;
      },
    );

    events.emit(stepStarted(1, 'step-1'));
    events.emit(turnEnded(1, 'turn'));
    events.emit(promptNotified('p-follow-up'));
    first.finish({ type: 'completed', steps: 1, truncated: false, stopReason: 'prompt_only' });
    await Promise.resolve();
    await Promise.resolve();
    expect(didSettle).toBe(false);

    events.emit(turnStarted(2));
    events.emit(stepStarted(2, 'step-2-1'));
    await Promise.resolve();
    expect(didSettle).toBe(false);

    messages.push(assistant('follow-up summary'));
    events.emit(turnEnded(2, 'none'));
    followUpSettled.resolve({ type: 'completed', steps: 1, truncated: false });
    await expect(run.completion).resolves.toMatchObject({ summary: 'follow-up summary' });
    expect(didSettle).toBe(true);
    expect(events.listenerCount()).toBe(0);
  });

  it('waits for a background task outliving the final turn and resolves with the task-notification turn summary', async () => {
    const events = new EventBusStub();
    const messages = [assistant('started background work')];
    const first = pendingTurn(1);
    const tasks = new TaskServiceStub();
    tasks.add('bg-task');
    const followUpSettled = createControlledPromise<TurnResult | undefined>();
    const { handle, prompts } = handleWith(first.turn, messages, events, () => followUpSettled, tasks);
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    let didSettle = false;
    void run.completion.then(
      () => {
        didSettle = true;
      },
      () => {
        didSettle = true;
      },
    );

    events.emit(stepStarted(1, 'step-1'));
    events.emit(turnEnded(1, 'background'));
    first.finish({ type: 'completed', steps: 1, truncated: false });
    await Promise.resolve();
    await Promise.resolve();
    expect(didSettle).toBe(false);

    tasks.finish('bg-task');
    events.emit(promptNotified('task-bg-task'));
    events.emit(turnStarted(2));
    events.emit(stepStarted(2, 'step-2-1'));
    await Promise.resolve();
    expect(didSettle).toBe(false);

    messages.push(assistant('background result incorporated'));
    events.emit(turnEnded(2, 'none'));
    followUpSettled.resolve({ type: 'completed', steps: 1, truncated: false });
    await expect(run.completion).resolves.toMatchObject({ summary: 'background result incorporated' });
    expect(prompts).toHaveLength(1);
    expect(tasks.waits).toEqual([]);
  });

  it('aborts an active model turn and waits for child task termination before rejecting', async () => {
    const events = new EventBusStub();
    const controller = new AbortController();
    const reason = userCancellationReason();
    const first = pendingTurn(1);
    const taskStop = createControlledPromise<AgentTaskInfo | undefined>();
    const tasks = new TaskServiceStub();
    tasks.add('bg-task', { stop: taskStop });
    const { handle, cancellations, suppressions, prompts } = handleWith(
      first.turn,
      [assistant('partial')],
      events,
      undefined,
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal: controller.signal });
    events.emit(stepStarted(1, 'step-1'));
    let didSettle = false;
    void run.completion.then(
      () => {
        didSettle = true;
      },
      () => {
        didSettle = true;
      },
    );

    controller.abort(reason);
    events.emit(turnEnded(1, 'background', { type: 'aborted', reason }));
    first.finish({ type: 'cancelled', steps: 1, reason });
    await waitForAssertion(() => {
      expect(tasks.stops).toEqual([{ taskId: 'bg-task', reason: reason.message }]);
    });
    expect(cancellations).toEqual([{ target: undefined, reason, options: { continue: false } }]);
    expect(suppressions).toEqual([['bg-task']]);
    expect(didSettle).toBe(false);

    taskStop.resolve(undefined);
    expect(await rejection(run.completion)).toBe(reason);
    expect(didSettle).toBe(true);
    expect(prompts).toHaveLength(1);
    expect(events.listenerCount()).toBe(0);
  });

  it('aborts while waiting for background child tasks without starting a stray notification turn', async () => {
    const events = new EventBusStub();
    const controller = new AbortController();
    const reason = userCancellationReason();
    const first = pendingTurn(1);
    const taskStop = createControlledPromise<AgentTaskInfo | undefined>();
    const tasks = new TaskServiceStub();
    tasks.add('bg-task', { stop: taskStop });
    const { handle, suppressions, prompts } = handleWith(
      first.turn,
      [assistant('waiting on background work')],
      events,
      undefined,
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal: controller.signal });
    events.emit(stepStarted(1, 'step-1'));
    events.emit(turnEnded(1, 'background'));
    first.finish({ type: 'completed', steps: 1, truncated: false });
    await Promise.resolve();
    await Promise.resolve();

    controller.abort(reason);
    await waitForAssertion(() => {
      expect(suppressions).toEqual([['bg-task']]);
    });
    expect(tasks.stops).toEqual([{ taskId: 'bg-task', reason: reason.message }]);

    taskStop.resolve(undefined);
    expect(await rejection(run.completion)).toBe(reason);
    expect(prompts).toHaveLength(1);
    expect(events.activeTurnId).toBeUndefined();
  });

  it('does not miss turn or task terminal events that occurred before subscription', async () => {
    const events = new EventBusStub();
    const tasks = new TaskServiceStub();
    tasks.bind(events);
    tasks.add('bg-task');
    events.emit(turnStarted(1));
    events.emit(stepStarted(1, 'step-1'));
    events.emit(turnEnded(1, 'background'));
    tasks.finish('bg-task');
    const { handle } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('already finished')],
      events,
      undefined,
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    await expect(run.completion).resolves.toMatchObject({ summary: 'already finished' });
    expect(events.listenerCount()).toBe(0);
  });

  it('disposes output listeners when prompt submission throws synchronously', async () => {
    const events = new EventBusStub();
    const { handle } = handleWith(
      makeTurn({ type: 'completed', steps: 1, truncated: false }),
      [assistant('done')],
      events,
    );
    handle.accessor.get(IAgentLoopService).submit = (() => {
      throw new Error('Agent loop disposed');
    }) as IAgentLoopService['submit'];

    expect(await rejection(runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal }))).toMatchObject({
      message: 'Agent loop disposed',
    });
    expect(events.listenerCount()).toBe(0);
  });

  it('stops child tasks that appear while the aborted loop is settling', async () => {
    const events = new EventBusStub();
    const controller = new AbortController();
    const reason = 'Timed out';
    const first = pendingTurn(1);
    const tasks = new TaskServiceStub();
    tasks.add('initial-task');
    let spawnOnSettle = false;
    const { handle } = handleWith(
      first.turn,
      [assistant('partial')],
      events,
      async () => {
        if (spawnOnSettle) {
          spawnOnSettle = false;
          tasks.add('late-detached-task');
        }
        return { type: 'cancelled', steps: 1, reason };
      },
      tasks,
    );
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal: controller.signal });
    events.emit(stepStarted(1, 'step-1'));

    spawnOnSettle = true;
    controller.abort(reason);

    expect(await rejection(run.completion)).toBe('Timed out');
    expect(tasks.stops).toEqual([
      { taskId: 'initial-task', reason },
      { taskId: 'late-detached-task', reason },
    ]);
  });

  it('settles when a starting continuation turn is retracted without turn.ended', async () => {
    const events = new EventBusStub();
    const first = pendingTurn(1);
    const { handle } = handleWith(first.turn, [assistant('done')], events);
    const run = await runAgentTurn(handle, { kind: 'prompt', prompt: 'find it' }, { signal });
    events.emit(stepStarted(1, 'step-1'));
    events.emit(promptNotified('p-retracted'));
    events.emit(turnEnded(1, 'turn'));
    first.finish({ type: 'completed', steps: 1, truncated: false });
    await Promise.resolve();
    events.emit(
      new CoreLoopEvent({
        agentId: 'agent-child',
        event: { type: 'prompt.canceled', promptId: 'p-retracted', canceled: true, startingTurnId: 2 },
      }),
    );
    await expect(run.completion).resolves.toMatchObject({ summary: 'done' });
  });
});

class EngineTestAppendLogStore implements IAppendLogStore {
  declare readonly _serviceBrand: undefined;
  private readonly logs = new Map<string, WireRecord[]>();
  readonly onDidWrite: IAppendLogStore['onDidWrite'] = Event.None as IAppendLogStore['onDidWrite'];

  append<R>(scope: string, key: string, record: R): void {
    const id = `${scope}/${key}`;
    const records = this.logs.get(id) ?? [];
    records.push(structuredClone(record) as WireRecord);
    this.logs.set(id, records);
  }

  async *read<R>(scope: string, key: string): AsyncIterable<R> {
    for (const record of this.logs.get(`${scope}/${key}`) ?? []) {
      yield structuredClone(record) as R;
    }
  }

  rewrite<R>(scope: string, key: string, records: readonly R[]): Promise<void> {
    this.logs.set(
      `${scope}/${key}`,
      records.map((record) => structuredClone(record) as WireRecord),
    );
    return Promise.resolve();
  }

  flush(): Promise<void> {
    return Promise.resolve();
  }

  flushLog(): Promise<void> {
    return Promise.resolve();
  }

  close(): Promise<void> {
    return Promise.resolve();
  }

  acquire(): IDisposable {
    return { dispose: () => {} };
  }

  drainRetirements(): Promise<void> {
    return Promise.resolve();
  }

  externallyModified(): boolean {
    return false;
  }

  bindWriteGuard(): IDisposable {
    return { dispose: () => {} };
  }
}

class EngineTestEnvironmentResolver implements EnvironmentResolver {
  readonly onDidChange = () => ({ dispose: () => {} });
  declare readonly _serviceBrand: undefined;
  private readonly environment: LocalEnvironment;

  constructor(
    @IHostEnvironment environment: IHostEnvironment,
    @IHostFileSystem fs: IHostFileSystem,
    @IHostProcessService processes: IHostProcessService,
  ) {
    this.environment = new LocalEnvironment(environment, fs, processes);
  }

  inspect(_binding: EnvironmentBinding): Environment {
    return this.environment;
  }

  acquire(_binding: EnvironmentBinding, _required?: readonly EnvironmentCapability[]): EnvironmentLease {
    return { environment: this.environment, track: (resource) => resource, dispose: () => {} };
  }

  acquireWhenReady(_binding: EnvironmentBinding, _required?: readonly EnvironmentCapability[]): Promise<EnvironmentLease> {
    return Promise.resolve({
      environment: this.environment,
      track: (resource) => resource,
      dispose: () => {},
    });
  }
}

describe('runAgentTurn engine lifecycle', () => {
  let ctx: TestAgentContext | undefined;

  afterEach(async () => {
    await ctx?.dispose();
    ctx = undefined;
  });

  async function createEngine(
    requester?: LlmRequester,
  ): Promise<{
    readonly agent: TestAgentContext;
    readonly scripted: ReturnType<typeof createScriptedGenerate>;
    readonly main: IAgentScopeHandle;
  }> {
    const hostEnv = new HostEnvironmentService();
    await hostEnv.ready;
    const scripted = createScriptedGenerate();
    const effectiveRequester: LlmRequester = requester ?? scripted.requester;
    ctx = await openTestAgent(
      llmGenerateServices(effectiveRequester),
      appService(IHostEnvironment, hostEnv),
      appService(IAppendLogStore, new EngineTestAppendLogStore()),
      appService(
        IFlagService,
        stubFlag((id) => id !== AUTO_REVIEW_FLAG_ID && id !== GIT_MEMORY_FLAG_ID && id !== OPERATION_LOG_FLAG_ID),
      ),
      appService(IWebSearchProviderService, {
        _serviceBrand: undefined,
        hasWebSearchProvider: () => true,
        getWebSearchProvider: () => ({ search: () => Promise.resolve([]) }),
      }),
      sessionServices((reg) => {
        reg.defineDescriptor(IEnvironmentService, new SyncDescriptor(EngineTestEnvironmentResolver));
        reg.definePartialInstance(IProjectInstanceManager, {
          onDidChange: Event.None as Event<WorkspaceInstanceChange>,
          get: () => {},
        });
        reg.defineInstance(ISessionNotify, {
          _serviceBrand: undefined,
          ready: Promise.resolve(),
          enabled: true,
        });
        reg.defineInstance(ISessionInstructionsProvider, {
          _serviceBrand: undefined,
          ready: Promise.resolve(),
          agentsMd: '',
          agentsMdWarning: undefined,
          agentsMdPaths: [],
          onDidChange: Event.None as ISessionInstructionsProvider['onDidChange'],
        });
      }),
    );
    const main = ctx.get(IAgentLifecycleService).handleOf('main')!;
    const mainProfile = main.accessor.get(IAgentProfileService);
    await mainProfile.bind({ profile: 'coder', model: 'mock-model' });
    mainProfile.update({ activeToolNames: ['Bash', 'TaskList', 'TaskOutput', 'TaskStop'] });
    main.accessor.get(IAgentPermissionModeService).setMode('yolo');
    return { agent: ctx, scripted, main };
  }

  async function createChild(main: IAgentScopeHandle): Promise<IAgentScopeHandle> {
    const lifecycle = main.accessor.get(IAgentLifecycleService);
    const model = main.accessor.get(IAgentLoopService).getModel();
    const created = await lifecycle.create({ binding: { profile: 'coder', model } });
    const child = lifecycle.handleOf(created.agentId)!;
    child.accessor.get(IAgentPermissionModeService).setMode('yolo');
    child.accessor.get(IAgentProfileService).update({
      activeToolNames: ['Bash', 'TaskList', 'TaskOutput', 'TaskStop'],
    });
    await child.accessor.get(IAgentLoopService).ready();
    return child;
  }

  const runtimeExecPath = process.execPath.replaceAll('\\', '/');

  it('waits for a child background task to notify and resolves with the follow-up turn summary', async () => {
    const { scripted, main } = await createEngine();
    const child = await createChild(main);
    const turnOrigins: string[] = [];
    const subscription = child.accessor.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.event.type !== 'turn.started') return;
      const origin = envelope.event.message?.attributes?.origin;
      turnOrigins.push(origin?.kind ?? 'unknown');
    });
    try {
      scripted.mockNextResponse({
        type: 'function',
        id: 'call_bash_bg',
        name: 'Bash',
        arguments: JSON.stringify({
          command: `${JSON.stringify(runtimeExecPath)} -e ${JSON.stringify('setTimeout(() => console.log("bg-done"), 30)')}`,
          run_in_background: true,
          description: 'short background probe',
        }),
      });
      scripted.mockNextResponse({ type: 'text', text: 'Background probe launched.' });
      scripted.mockNextResponse({
        type: 'text',
        text: 'Background probe finished and folded into summary.',
      });
      const run = await runAgentTurn(child, { kind: 'prompt', prompt: 'run the background probe' }, {
        signal: new AbortController().signal,
      });
      await expect(run.completion).resolves.toMatchObject({
        summary: 'Background probe finished and folded into summary.',
      });
      expect(turnOrigins).toEqual(['system_trigger', 'task']);
      expect(scripted.calls).toHaveLength(3);
    } finally {
      subscription.dispose();
    }
  }, 20_000);

  it('follows a same-turn background completion handoff into the task-notification turn', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'subagent-handoff-'));
    const releasePath = join(dir, 'release').replaceAll('\\', '/');
    try {
      const scripted = createScriptedGenerate();
      const step2Reached = createControlledPromise<void>();
      const step2Release = createControlledPromise<void>();
      let requestIndex = 0;
      const { main } = await createEngine({
        async generate(config, content, control) {
          const current = requestIndex;
          requestIndex += 1;
          if (current === 1) {
            step2Reached.resolve();
            await step2Release;
          }
          await scripted.requester.generate(config, content, control);
        },
      });
      const child = await createChild(main);
      const taskFinished = createControlledPromise<void>();
      const sub = child.accessor.get(IEventBus).subscribe(TaskTerminatedNotice, () => {
        sub.dispose();
        taskFinished.resolve();
      });
      const gateScript = [
        `const fs = require('node:fs');`,
        `const timer = setInterval(() => {`,
        `  if (!fs.existsSync(${JSON.stringify(releasePath)})) return;`,
        `  clearInterval(timer);`,
        `  console.log('gated-done');`,
        `}, 10);`,
      ].join('\n');
      scripted.mockNextResponse({
        type: 'function',
        id: 'call_bash_gated',
        name: 'Bash',
        arguments: JSON.stringify({
          command: `${JSON.stringify(runtimeExecPath)} -e ${JSON.stringify(gateScript)}`,
          run_in_background: true,
          description: 'gated background probe',
        }),
      });
      scripted.mockNextResponse({ type: 'text', text: 'Initial reply before handoff.' });
      scripted.mockNextResponse({
        type: 'text',
        text: 'Reply after same-turn background handoff.',
      });
      const run = await runAgentTurn(
        child,
        { kind: 'prompt', prompt: 'run a gated background probe' },
        {
          signal: new AbortController().signal,
        },
      );
      await step2Reached;
      await writeFile(releasePath, '1', 'utf8');
      await taskFinished;
      step2Release.resolve();
      await expect(run.completion).resolves.toMatchObject({
        summary: 'Reply after same-turn background handoff.',
      });
      expect(scripted.calls).toHaveLength(3);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  }, 20_000);

  it('does not start a continuation turn when aborted with a string reason and a pending notification', async () => {
    const scripted = createScriptedGenerate();
    const turnReached = createControlledPromise<void>();
    const turnRelease = createControlledPromise<void>();
    let requestCount = 0;
    const { main } = await createEngine({
      async generate(config, content, control) {
        requestCount += 1;
        turnReached.resolve();
        await turnRelease;
        await scripted.requester.generate(config, content, control);
      },
    });
    const child = await createChild(main);
    const childLoop = child.accessor.get(IAgentLoopService);
    const controller = new AbortController();
    const startedTurnIds: number[] = [];
    const subscription = child.accessor.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.event.type === 'turn.started') startedTurnIds.push(envelope.event.turnId);
    });
    try {
      scripted.mockNextResponse({ type: 'text', text: 'working' });
      const run = await runAgentTurn(child, { kind: 'prompt', prompt: 'do work' }, {
        signal: controller.signal,
      });
      await turnReached;
      childLoop.notify({
        message: {
          role: 'user',
          content: [{ type: 'text', text: 'late task note' }],
          toolCalls: [],
          origin: { kind: 'system_trigger', name: 'stop_hook' },
        },
      });

      controller.abort('Timed out');
      turnRelease.resolve();
      await expect(run.completion).rejects.toThrow('Timed out');

      expect(startedTurnIds).toEqual([0]);
      expect(requestCount).toBe(1);
      expect(childLoop.snapshot().state).toBe('idle');
    } finally {
      subscription.dispose();
    }
  }, 20_000);

  it('cancels a child waiting on background tasks through mirrorAgentRun with a single SubagentCancelled', async () => {
    const { scripted, main } = await createEngine();
    const child = await createChild(main);
    const controller = new AbortController();
    const terminalTypes: string[] = [];
    const subscription = main.accessor.get(ISessionEventBus).subscribe(SubagentCancelled, (event) => {
      terminalTypes.push(event.type);
    });
    const waitingBackground = createControlledPromise<void>();
    const loopSub = child.accessor.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.event.type !== 'turn.ended' || envelope.event.continuation === 'turn') return;
      if (child.accessor.get(IAgentTaskService).list(true).length === 0) return;
      loopSub.dispose();
      waitingBackground.resolve();
    });
    try {
      scripted.mockNextResponse({
        type: 'function',
        id: 'call_bash_long',
        name: 'Bash',
        arguments: JSON.stringify({
          command: `${JSON.stringify(runtimeExecPath)} -e ${JSON.stringify('setInterval(() => {}, 1000)')}`,
          run_in_background: true,
          description: 'long background probe',
        }),
      });
      scripted.mockNextResponse({ type: 'text', text: 'Waiting on the background probe.' });
      const run = await main.accessor.get(ISessionSubagentService).run(
        child.accessor.get(IAgentScopeContext).agentContext,
        { kind: 'prompt', prompt: 'start a long background probe' },
        { signal: controller.signal },
      );
      const mirrored = mirrorAgentRun(main, run, {
        profileName: 'coder',
        prompt: 'start a long background probe',
        signal: controller.signal,
        cancel: (reason) =>{  controller.abort(reason); },
      });
      void mirrored.catch(() => {});
      await waitingBackground;
      await waitForAssertion(() => {
        expect(child.accessor.get(IAgentTaskService).list(true)).toHaveLength(1);
      });

      controller.abort(userCancellationReason());
      await expect(mirrored).rejects.toThrow('Aborted by the user');
      expect(terminalTypes).toEqual(['subagent.cancelled']);
      expect(child.accessor.get(IAgentTaskService).list(true)).toHaveLength(0);
      expect(scripted.calls).toHaveLength(2);
    } finally {
      loopSub.dispose();
      subscription.dispose();
    }
  }, 20_000);
});
