import { loopUserEntry } from '#/agent/loop/userEntry';
import { createControlledPromise } from '@antfu/utils';
import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';

import { createUserMessage, type Message, type ToolCall } from '@moonshot-ai/core/llm/message';
import { createUserMessage as createPromptMessage } from '#human/llm/message';
import type { LoopEmitted } from '@moonshot-ai/core/loop/index';
import type { LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import { IAgentLoopService, isMaxStepsExceededError } from '#/agent/loop/loop';
import { ErrorCodes, isError2 } from '#/errors';
import { abortError } from '#/_base/utils/abort';
import { LOOP_CONTROL_SECTION } from '#/agent/loop/configSection';
import { CoreLoopEvent, lastUserMessage, onCoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { LoopJournal, restoreLoopJournal } from '#/agent/loop/journal';
import { IConfigService } from '#/app/config/config';
import { IAgentFullCompactionService } from '#/agent/fullCompaction/fullCompaction';
import { IAgentConversationUndoService } from '#/agent/undo/undo';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionRunGate } from '#/session/sessionActivity/sessionRunGate';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentToolActivationService } from '#/agent/toolActivation/toolActivation';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolResultTruncationService } from '#/agent/toolResultTruncation/toolResultTruncation';
import { IAgentTaskOutputService } from '#/agent/task/taskOutput';
import { IAgentTaskService } from '#/agent/task/task';
import { IEventBus, ISessionEventBus } from '#/app/event/eventBus';
import { IWireService } from '#/wire/wire';
import { TOOLS_SECTION } from '#/agent/toolPolicy/configSection';
import { subscribeLegacyTurnEvents } from '#/agent/loop/legacyTurnEventProjector';
import type {
  TurnStepCompletedPayload,
  TurnStepRetryingPayload,
  TurnStepStartedPayload,
  TurnStepStreamResetPayload,
} from '#/agent/loop/turnEvents';
import type { TurnEndedPayload } from '#/agent/loop/turnOps';
import { TurnCancel } from '#/agent/loop/turnOps';
import { PromptAborted, PromptCompleted, PromptStarted, PromptSubmitted } from '#/agent/prompt/promptEvents';
import type { PromptOrigin } from '#/agent/contextMemory/types';
import { InterruptionCancellationRequested } from '#/features/interruptionReminder/interruptionReminderOps';
import { IEventDispatcher } from '#/state/eventDispatcher';
import type { ExecutableTool } from '#/tool/toolContract';
import type { ProcessTaskInfo } from '#/agent/task/types';

import {
  configServices,
  createTestAgent,
  InMemoryWireRecordPersistence,
  wireRecordPersistenceServices,
  type TestAgentContext,
} from '../../harness';
import { submitPromptTurn } from './stubs';
import { waitForAssertion } from '#test/helpers/waitFor';


function expectPromptNotFound(fn: () => unknown): void {
  let error: unknown;
  try {
    fn();
  } catch (caught) {
    error = caught;
  }
  expect(isError2(error) && error.code === ErrorCodes.PROMPT_NOT_FOUND).toBe(true);
}

function lastUserText(call: { readonly history: readonly unknown[] }): string | undefined {
  for (let index = call.history.length - 1; index >= 0; index -= 1) {
    const message = call.history[index] as {
      readonly role?: string;
      readonly content?: readonly { readonly type?: string; readonly text?: string }[];
    } | undefined;
    if (message?.role !== 'user') continue;
    return (message.content ?? [])
      .filter((part) => part.type === 'text')
      .map((part) => part.text ?? '')
      .join('');
  }
  return undefined;
}

function makeStaticPairTool(name: string): ExecutableTool<{ value: string }> {
  return {
    name,
    description: `${name} test tool`,
    parameters: {
      type: 'object',
      properties: { value: { type: 'string' } },
      required: ['value'],
      additionalProperties: false,
    },
    resolveExecution: ({ value }) => ({
      approvalRule: name,
      execute: () => Promise.resolve({ output: `${name}:${value}`, note: `${name} note` }),
    }),
  };
}

function rejectBeforeExecuteHook(rejectedName: string) {
  return {
    beforeExecute: (hookCtx: { call: { name: string } }) => {
      if (hookCtx.call.name === rejectedName) {
        throw new Error(`${rejectedName} rejected before execute`);
      }
    },
  };
}

const CORE_BACKBONE_EVENT_TYPES = new Set<string>([
  'turn.started',
  'step.started',
  'llm.started',
  'llm.requested',
  'llm.ended',
  'step.ended',
  'turn.ended',
]);

function subscribeCoreLoopObservations(
  bus: { readonly subscribe: (token: typeof CoreLoopEvent, fn: (envelope: CoreLoopEvent) => void) => unknown },
  agentId: string,
  journalSpy: { mock: { calls: Array<[LoopEmitted, ...unknown[]]> } },
  wireAppendSpy: { mock: { calls: Array<[unknown, ...unknown[]]> } },
  wireAppendRecordSpy: { mock: { calls: Array<[unknown, ...unknown[]]> } },
) {
  const observed: Array<{
    readonly type: LoopEmitted['type'];
    readonly journalCalls: number;
    readonly wireCalls: number;
    readonly journaledTypes: readonly LoopEmitted['type'][];
    readonly wireJson: string;
  }> = [];
  const turnStarted: Array<Extract<LoopEmitted, { type: 'turn.started' }>> = [];
  const stepStarted: Array<Extract<LoopEmitted, { type: 'step.started' }>> = [];
  bus.subscribe(CoreLoopEvent, (envelope) => {
    expect(envelope.agentId).toBe(agentId);
    observed.push({
      type: envelope.event.type,
      journalCalls: journalSpy.mock.calls.length,
      wireCalls: wireAppendSpy.mock.calls.length + wireAppendRecordSpy.mock.calls.length,
      journaledTypes: journalSpy.mock.calls.map(([event]) => event.type),
      wireJson: JSON.stringify([
        ...wireAppendSpy.mock.calls.map(([record]) => record),
        ...wireAppendRecordSpy.mock.calls.map(([record]) => record),
      ]),
    });
    if (envelope.event.type === 'turn.started') turnStarted.push(envelope.event);
    if (envelope.event.type === 'step.started') stepStarted.push(envelope.event);
  });
  return { observed, turnStarted, stepStarted };
}

function messageToolCallIds(message: Message | { toolCalls?: readonly ToolCall[] } | undefined): string[] {
  if (message === undefined) return [];
  if ('role' in message && message.role !== 'assistant') return [];
  return 'toolCalls' in message && Array.isArray(message.toolCalls)
    ? message.toolCalls.map((entry) => entry.id)
    : [];
}

describe('core LoopService integration', () => {
  let ctx: TestAgentContext;

  beforeEach(async () => {
    ctx = createTestAgent();
    await ctx.open();
    await ctx.restorePersisted();
  });

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  it('runs text-only turns without rebinding initialized tools through the real RPC path', async () => {
    const loop = ctx.get(IAgentLoopService);
    const baseline = ctx.get(IAgentToolActivationService).activeToolDescriptions();
    loop.update({ activeToolNames: [] });
    loop.update({ activeToolNames: ['Read'] });
    ctx.mockNextResponse({ type: 'think', think: 'reasoning' }, { type: 'text', text: 'answer' });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    const firstTools = ctx.llmCalls[0]!.tools;
    expect(firstTools.map((tool) => tool.name)).toEqual(baseline.flatMap((tool) =>
      tool.deferred === true || tool.name === 'select_tools' || tool.name === 'ReadMediaFile' ? [] : [tool.name]));
    expect(JSON.stringify(ctx.llmCalls[0])).toContain('"Hello"');
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({
        type: '[wire]',
        event: 'context.append_loop_event',
        args: expect.objectContaining({
          event: expect.objectContaining({ type: 'step.end', llmFirstTokenLatencyMs: expect.any(Number) }),
        }),
      }),
    );
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({ type: '[wire]', event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );

    loop.update({ activeToolNames: [] });
    ctx.mockNextResponse({ type: 'text', text: 'after updates' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello again' }] });
    await ctx.untilTurnEnd();
    expect(ctx.llmCalls[1]!.tools).toEqual(firstTools);
  });

  it('executes a tool batch and continues with a second core step', async () => {
    const now = spyOn(Date, 'now').mockReturnValue(0);
    const subscription = ctx.get(IAgentToolExecutorService).registerHook({
      beforeExecute: () => {
        now.mockReturnValue(100);
      },
    });
    const truncation = ctx.get(IAgentToolResultTruncationService);
    const truncate = truncation.truncateForModel.bind(truncation);
    const finalizer = spyOn(truncation, 'truncateForModel').mockImplementation(async (input) => {
      now.mockReturnValue(250);
      return truncate(input);
    });
    try {
      const lookupCall: ToolCall = {
        type: 'function',
        id: 'call_lookup',
        name: 'Lookup',
        arguments: '{"query":"moon"}',
      };
      const lookupTool: ExecutableTool<{ query: string }> = {
        name: 'Lookup',
        description: 'Look up a short test value.',
        parameters: {
          type: 'object',
          properties: { query: { type: 'string' } },
          required: ['query'],
          additionalProperties: false,
        },
        resolveExecution: ({ query }) => query === 'sun'
          ? { output: 'synthetic-result', isError: true }
          : {
              approvalRule: 'Lookup',
              execute: async (toolCtx) => {
                toolCtx.onUpdate?.({ kind: 'stdout', text: 'live-output\n' });
                now.mockReturnValue(150);
                return { output: 'lookup-result' };
              },
            },
      };
      await ctx.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxStepsPerTurn: 0 });
      ctx.get(IAgentLoopService).update({ activeToolNames: ['Lookup'] });
      ctx.get(IAgentToolRegistryService).register(lookupTool);
      ctx.mockNextResponse({ type: 'text', text: 'I will look it up.' }, lookupCall);
      ctx.mockNextResponse({ type: 'text', text: 'The lookup result is lookup-result.' });

      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Look up moon' }] });
      await ctx.untilApproval(true);
      await ctx.untilTurnEnd();

      expect(ctx.llmCalls).toHaveLength(2);
      expect(JSON.stringify(ctx.llmInputs())).toContain('lookup-result');
      expect(ctx.allEvents).toContainEqual(
        expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
      );
      const progressEvent = ctx.allEvents.find((entry) =>
        entry.event === 'tool.progress' &&
        (entry.args as { toolCallId?: string; update?: { text?: string } }).toolCallId === 'call_lookup' &&
        (entry.args as { update?: { text?: string } }).update?.text === 'live-output\n',
      );
      expect(progressEvent).toBeDefined();
      const outputEvent = ctx.allEvents.find(
        (entry) =>
          entry.event === 'tool.updated' &&
          (entry.args as { toolCallId?: string; output?: unknown }).toolCallId === 'call_lookup' &&
          (entry.args as { output?: unknown }).output !== undefined,
      );
      const taskId = (outputEvent?.args as { taskId: string }).taskId;
      const output = await ctx.get(IAgentTaskOutputService).readTaskOutputSnapshot(taskId, 100);
      expect(output).toMatchObject({ outputSizeBytes: 12, preview: 'live-output\n' });
      expect(output?.outputPath).toContain(`/agents/main/tasks/${taskId}/output.log`);

      const syntheticCall: ToolCall = {
        type: 'function',
        id: 'call_synthetic',
        name: 'Lookup',
        arguments: '{"query":"sun"}',
      };
      ctx.mockNextResponse({ type: 'text', text: 'I will use a synthetic result.' }, syntheticCall);
      ctx.mockNextResponse({ type: 'text', text: 'The synthetic result is synthetic-result.' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Look up sun' }] });
      await ctx.untilTurnEnd();
      const records = await ctx.persistedWireRecords();
      const resultFor = (toolCallId: string) => records.find((record) => {
        if (record.type !== 'context.append_loop_event') return false;
        const event = record['event'] as LoopRecordedEvent;
        return event.type === 'tool.result' && event.toolCallId === toolCallId;
      });
      expect(resultFor('call_lookup')).toMatchObject({
        event: {
          type: 'tool.result',
          result: { output: 'lookup-result', durationMs: expect.any(Number) },
        },
      });
      expect(resultFor('call_synthetic')).toMatchObject({
        event: {
          type: 'tool.result',
          result: { output: 'synthetic-result', durationMs: expect.any(Number) },
        },
      });
      expect(ctx.get(IAgentToolExecutorService).handlers()).toEqual([]);
    } finally {
      subscription.dispose();
      finalizer.mockRestore();
      now.mockRestore();
    }
  });

  it('serializes queued prompts in FIFO order with one active turn', async () => {
    const loop = ctx.get(IAgentLoopService);
    const events: string[] = [];
    const subscription = subscribeLegacyTurnEvents(ctx.get(IEventBus), {
      agentId: 'main',
      fallbackMessage: () => lastUserMessage(loop.rawHistory()),
      onEvent: (event) => {
        if (event.type === 'turn.started' || event.type === 'turn.ended') {
          events.push(`${event.type}:${event.turnId}`);
        }
      },
    });
    ctx.mockNextResponse({ type: 'text', text: 'one' });
    ctx.mockNextResponse({ type: 'text', text: 'two' });
    ctx.mockNextResponse({ type: 'text', text: 'three' });

    const first = submitPromptTurn(loop, { role: 'user', content: [{ type: 'text', text: 'first' }] }).turn;
    const second = submitPromptTurn(loop, { role: 'user', content: [{ type: 'text', text: 'second' }] }).turn;
    const third = submitPromptTurn(loop, { role: 'user', content: [{ type: 'text', text: 'third' }] }).turn;
    await Promise.all([first.result, second.result, third.result]);
    subscription.dispose();

    expect(events).toEqual([
      'turn.started:0',
      'turn.ended:0',
      'turn.started:1',
      'turn.ended:1',
      'turn.started:2',
      'turn.ended:2',
    ]);
    expect(ctx.llmCalls).toHaveLength(3);
  });

  it('retries a failed step through the registered loop error handler', async () => {
    const loop = ctx.get(IAgentLoopService);
    const seen: unknown[] = [];
    loop.registerLoopErrorHandler({
      id: 'test-recovery',
      match: () => true,
      handle: async (hookCtx) => {
        seen.push(hookCtx.error);
        ctx.mockNextResponse({ type: 'text', text: 'Recovered.' });
        hookCtx.retry();
        return true;
      },
    });

    await ctx.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxAttemptsPerStep: 1 });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    expect(seen).toHaveLength(1);
    expect(ctx.llmCalls).toHaveLength(1);
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );
  });

  it('maps the max-steps failure and bypasses the notified turn’s first step', async () => {
    const loop = ctx.get(IAgentLoopService);
    await ctx.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxStepsPerTurn: 1 });
    const lookupCall = (id: string): ToolCall => ({
      type: 'function',
      id,
      name: 'Lookup',
      arguments: '{"query":"moon"}',
    });
    const lookupTool: ExecutableTool<{ query: string }> = {
      name: 'Lookup',
      description: 'Look up a short test value.',
      parameters: {
        type: 'object',
        properties: { query: { type: 'string' } },
        required: ['query'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'Lookup',
        execute: async () => ({ output: 'lookup-result' }),
      }),
    };
    ctx.get(IAgentLoopService).update({ activeToolNames: ['Lookup'] });
    ctx.get(IAgentToolRegistryService).register(lookupTool);
    loop.hooks.onDidFinishStep.register('ordinary-notify', async (hookCtx, next) => {
      if (hookCtx.turnId === 0 && hookCtx.step === 1) {
        loop.notify({
          message: { role: 'user', content: [{ type: 'text', text: 'ordinary continuation' }], toolCalls: [] } as never,
          turnScoped: false,
        });
      }
      await next();
    });
    loop.hooks.onDidFinishStep.register('bypass-notify', async (hookCtx, next) => {
      if (hookCtx.turnId === 1 && hookCtx.step === 1) {
        loop.notify({
          message: { role: 'user', content: [{ type: 'text', text: 'bypass continuation' }], toolCalls: [] } as never,
          turnScoped: false,
          bypassMaxSteps: true,
        });
      }
      await next();
    });
    ctx.mockNextResponse({ type: 'text', text: 'first answer' }, lookupCall('call_first'));
    ctx.mockNextResponse({ type: 'text', text: 'ordinary answer' });
    ctx.mockNextResponse({ type: 'text', text: 'bypass tool' }, lookupCall('call_bypass'));
    ctx.mockNextResponse({ type: 'text', text: 'bypass answer' });

    const firstTurnCoreEnds: LoopEmitted[] = [];
    const coreSubscription = ctx.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.event.type !== 'step.ended' && envelope.event.type !== 'turn.ended') return;
      if (envelope.event.turnId === 0) firstTurnCoreEnds.push(envelope.event);
    });
    const { turn } = submitPromptTurn(loop, {
      role: 'user',
      content: [{ type: 'text', text: 'hello' }],
    });
    await ctx.untilApproval(true);
    const firstResult = await turn.result;
    expect(firstResult).toMatchObject({
      type: 'failed',
      steps: 1,
      error: {
        code: 'loop.max_steps_exceeded',
        name: 'LoopError',
        message: 'Turn exceeded maxSteps=1. If max_steps_per_turn is too small, raise it in config.toml (loop_control.max_steps_per_turn), or run "/update-config" to update it, then "/reload".',
        details: { maxSteps: 1 },
      },
    });
    expect(firstResult.type === 'failed' && isError2(firstResult.error)).toBe(true);
    expect(firstResult.type === 'failed' && isMaxStepsExceededError(firstResult.error)).toBe(true);
    expect(firstTurnCoreEnds).toMatchObject([
      {
        type: 'step.ended',
        turnId: 0,
        step: 1,
        outcome: {
          type: 'blocked',
          at: 'step.continuing',
          cause: { by: 'max-steps', reason: 'max_steps', details: { maxSteps: 1 } },
        },
      },
      {
        type: 'turn.ended',
        turnId: 0,
        outcome: {
          type: 'failed',
          error: {
            code: 'loop.max_steps_exceeded',
            name: 'LoopError',
            message: 'Turn exceeded maxSteps=1. If max_steps_per_turn is too small, raise it in config.toml (loop_control.max_steps_per_turn), or run "/update-config" to update it, then "/reload".',
            details: { maxSteps: 1 },
            retryable: false,
          },
        },
      },
    ]);
    coreSubscription.dispose();
    await ctx.untilApproval(true);
    await loop.settled();

    expect(ctx.llmCalls).toHaveLength(4);
    const bypassSteps = ctx.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'core.loop.event')
      .map((event) => (event.args as unknown as CoreLoopEvent).event)
      .filter((event): event is Extract<LoopEmitted, { type: 'step.started' }> =>
        event.type === 'step.started' && event.turnId === 2,
      )
      .map((event) => event.step);
    expect(bypassSteps).toEqual([1, 2]);
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({ type: '[wire]', event: 'turn.ended', args: expect.objectContaining({ turnId: 2, reason: 'completed' }) }),
    );
  });

  it('derives waitPrompt modes and re-entrant waits from prompt events', async () => {
    const loop = ctx.get(IAgentLoopService);
    const bus = ctx.get(IEventBus);
    ctx.mockNextResponse({ type: 'text', text: 'mode answer' });
    const reentrantLaunched: Array<Promise<unknown>> = [];
    const reentrantCompleted: Array<Promise<unknown>> = [];
    const startedSubscription = bus.subscribe(PromptStarted, (event) => {
      if (event.promptId !== 'p_modes') return;
      reentrantLaunched.push(loop.waitPrompt('p_modes', 'launched'));
      reentrantLaunched.push(loop.waitPrompt('p_modes', 'launched-or-completed'));
    });
    const completedSubscription = bus.subscribe(PromptCompleted, (event) => {
      if (event.promptId !== 'p_modes') return;
      reentrantCompleted.push(loop.waitPrompt('p_modes', 'completed'));
      reentrantCompleted.push(loop.waitPrompt('p_modes', 'settled'));
    });
    try {
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'modes' }] },
        meta: { promptId: 'p_modes', origin: { kind: 'user' } },
      }));
      const launched = await loop.waitPrompt('p_modes', 'launched');
      expect(launched?.id).toBe(0);
      await expect(reentrantLaunched[0]).resolves.toMatchObject({ id: 0 });
      await expect(reentrantLaunched[1]).resolves.toMatchObject({
        turn: { id: 0 },
        snapshot: { id: 'p_modes', turnId: 0 },
      });
      await expect(loop.waitPrompt('p_modes', 'completed')).resolves.toMatchObject({
        promptId: 'p_modes',
        state: 'completed',
        result: { type: 'completed' },
      });
      await expect(loop.waitPrompt('p_modes', 'settled')).resolves.toMatchObject({ state: 'completed' });
      expect(reentrantCompleted).toHaveLength(2);
      await expect(reentrantCompleted[0]).resolves.toMatchObject({ state: 'completed' });
      await expect(reentrantCompleted[1]).resolves.toMatchObject({ state: 'completed' });
      expect(loop.promptSnapshot('p_modes')).toMatchObject({
        id: 'p_modes',
        state: 'completed',
        turnId: 0,
        result: { type: 'completed' },
      });
    } finally {
      startedSubscription.dispose();
      completedSubscription.dispose();
    }
  });

  it('holds waitPrompt(settled) until durable records flush while waitPrompt(completed) observes settlement', async () => {
    const loop = ctx.get(IAgentLoopService);
    const wire = ctx.get(IWireService);
    ctx.mockNextResponse({ type: 'text', text: 'flushed answer' });
    const flushGate = createControlledPromise<void>();
    const originalFlush = wire.flush.bind(wire);
    let holdFlush = false;
    const flushSpy = spyOn(wire, 'flush').mockImplementation(async () => {
      if (holdFlush) await flushGate;
      await originalFlush();
    });
    try {
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'flush me' }] },
        meta: { promptId: 'p_flush', origin: { kind: 'user' } },
      }));
      await loop.waitPrompt('p_flush', 'launched');
      holdFlush = true;
      await expect(loop.waitPrompt('p_flush', 'completed')).resolves.toMatchObject({ state: 'completed' });
      let settledResolved = false;
      const settledWait = loop.waitPrompt('p_flush', 'settled').then((outcome) => {
        settledResolved = true;
        return outcome;
      });
      for (let index = 0; index < 5; index += 1) await Promise.resolve();
      expect(settledResolved).toBe(false);
      expect(flushSpy).toHaveBeenCalled();
      flushGate.resolve();
      await expect(settledWait).resolves.toMatchObject({ promptId: 'p_flush', state: 'completed' });
      const records = await ctx.persistedWireRecords();
      expect(records.some((record) => record.type === 'turn.ended' && record['turnId'] === 0)).toBe(true);
      expect(records.some((record) => record.type === 'prompt.completed' && record['promptId'] === 'p_flush')).toBe(true);
    } finally {
      flushGate.resolve();
      flushSpy.mockRestore();
    }
  });

  it('aborts only the waitPrompt waiter on signal abort without disturbing the loop', async () => {
    const loop = ctx.get(IAgentLoopService);
    ctx.mockNextResponse({ type: 'text', text: 'kept running' });
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const hook = loop.hooks.onWillBeginStep.register('hold-wait-abort', async (_hookCtx, next) => {
      entered.resolve();
      await release;
      await next();
    });
    try {
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'keep running' }] },
        meta: { promptId: 'p_wait', origin: { kind: 'user' } },
      }));
      await entered;
      const controller = new AbortController();
      const abortedWait = loop.waitPrompt('p_wait', 'settled', { signal: controller.signal });
      controller.abort();
      await expect(abortedWait).rejects.toMatchObject({ name: 'AbortError' });
      expect(loop.promptSnapshot('p_wait')?.state).toBe('running');
      expect(loop.snapshot().turn?.ending).toBe(false);
      const remaining = loop.waitPrompt('p_wait', 'settled');
      release.resolve();
      await expect(remaining).resolves.toMatchObject({ state: 'completed' });
      await expect(loop.waitPrompt('p_wait', 'settled')).resolves.toMatchObject({ state: 'completed' });
    } finally {
      release.resolve();
      hook.dispose();
    }
  });

  it('settles a notification-seeded turn and its prompt waiter', async () => {
    const loop = ctx.get(IAgentLoopService);
    ctx.mockNextResponse({ type: 'text', text: 'seeded answer' });
    loop.notify({
      message: {
        role: 'user',
        id: 'seed-1',
        content: [{ type: 'text', text: 'wake up' }],
        toolCalls: [],
      } as never,
    });

    const lifecycle: string[] = [];
    const subscriptions = [
      ctx.get(IEventBus).subscribe(PromptCompleted, (event) => lifecycle.push(event.type)),
      onCoreLoopEvent(ctx.get(IEventBus), 'turn.ended', (event) => lifecycle.push(event.type)),
    ];
    let handle: ReturnType<IAgentLoopService['promptHandle']>;
    await waitForAssertion(() => {
      handle = loop.promptHandle('seed-1');
      expect(handle).toBeDefined();
    });
    await expect(handle!.completion).resolves.toMatchObject({ state: 'completed' });
    await loop.settled();
    expect(lifecycle).toEqual(['turn.ended', 'prompt.completed']);
    for (const subscription of subscriptions) subscription.dispose();
  });

  it('honors afterStep stopTurn without starting another LLM step', async () => {
    const loop = ctx.get(IAgentLoopService);
    loop.hooks.onDidFinishStep.register('test-stop', async (hookCtx, next) => {
      hookCtx.stopTurn = true;
      await next();
    });
    ctx.mockNextResponse({ type: 'text', text: 'First answer.' });
    ctx.mockNextResponse({ type: 'text', text: 'This should not run.' });

    const { turn } = submitPromptTurn(loop, {
      role: 'user',
      content: [{ type: 'text', text: 'hello' }],
    });
    await expect(turn.result).resolves.toEqual({ type: 'completed', steps: 1, truncated: false });
    expect(ctx.llmCalls).toHaveLength(1);
  });

  it('distinguishes prompt blocked and gate failure while applying hookParts on success', async () => {
    const loop = ctx.get(IAgentLoopService);
    loop.hooks.onBeforeSubmitPrompt.register('test-gate', async (hookCtx, next) => {
      const text = hookCtx.promptMessage.content[0];
      const value = text?.type === 'text' ? text.text : '';
      if (value === 'block') hookCtx.block = true;
      if (value === 'fail') throw new Error('gate exploded');
      hookCtx.hookParts.push({ type: 'text', text: 'hook-prefix' });
      await next();
    });

    const blocked = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'block' }] },
      meta: { tracked: true, promptId: 'blocked' },
    }));
    await expect(loop.promptHandle(blocked.id)!.completion).resolves.toMatchObject({ state: 'blocked' });
    const failed = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'fail' }] },
      meta: { tracked: true, promptId: 'failed' },
    }));
    await expect(loop.promptHandle(failed.id)!.completion).resolves.toMatchObject({ state: 'failed' });

    ctx.mockNextResponse({ type: 'text', text: 'allowed' });
    const allowed = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'allowed' }] },
      meta: { tracked: true, promptId: 'allowed' },
    }));
    const allowedCompletion = await loop.promptHandle(allowed.id)!.completion;
    expect(allowedCompletion).toMatchObject({ state: 'completed' });
    expect(ctx.llmCalls).toHaveLength(1);
    expect(JSON.stringify(ctx.lastLlmInput())).toContain('hook-prefix');
  });

  it('cancels a prompt while its turn is starting and runs the next queued prompt', async () => {
    const loop = ctx.get(IAgentLoopService);
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const firstPrompt = 'Cancel this prompt.';
    const nextPrompt = 'Keep this prompt.';
    const hook = loop.hooks.onBeforeSubmitPrompt.register('hold-starting-prompt', async (hookCtx, next) => {
      const text = hookCtx.promptMessage.content[0];
      if (text?.type === 'text' && text.text === firstPrompt) {
        entered.resolve();
        await release;
      }
      await next();
    });
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    try {
      const starting = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: firstPrompt }] },
        meta: { tracked: true, promptId: 'starting' },
      }));
      await entered;
      const queued = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: nextPrompt }] },
        meta: { tracked: true, promptId: 'queued' },
      }));

      expect(loop.cancel({ promptId: starting.id })).toBe(true);
      release.resolve();
      await expect(loop.promptHandle(starting.id)!.completion).resolves.toMatchObject({ state: 'cancelled' });
      await expect(loop.promptHandle(queued.id)!.completion).resolves.toMatchObject({ state: 'completed' });

      expect(ctx.llmCalls).toHaveLength(1);
    } finally {
      release.resolve();
      hook.dispose();
    }
  });

  it('resets the same core loop after undo with continuous turn ids and history revision', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'first' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await ctx.untilTurnEnd();
    ctx.mockNextResponse({ type: 'text', text: 'second' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'second' }] });
    await ctx.untilTurnEnd();

    const loop = ctx.get(IAgentLoopService);
    const previousRevision = loop.historyRevision();
    const begin = spyOn(ctx.get(ISessionRunGate), 'begin');
    const acquire = spyOn(ctx.get(ISessionRunGate), 'acquire');
    await ctx.get(IAgentConversationUndoService).undo(1);
    expect(begin).toHaveBeenCalledTimes(2);
    expect(acquire).toHaveBeenCalledTimes(1);
    expect(loop.historyRevision()).toBeGreaterThan(previousRevision);
    ctx.mockNextResponse({ type: 'text', text: 'third' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'third' }] });
    await ctx.untilTurnEnd();

    const started = ctx.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'core.loop.event')
      .map((event) => (event.args as unknown as CoreLoopEvent).event)
      .filter((event) => event.type === 'turn.started');
    expect(started.map((event) => event.turnId)).toEqual([0, 1, 2]);
    expect(ctx.context.history().some((message) => message.content.some((part) => part.type === 'text' && part.text === 'second'))).toBe(false);
  });

  it('keeps full compaction on the independent side-request path and uses the new history next step', async () => {
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'old user two', 'old assistant two', 40);
    ctx.appendExchange(3, 'recent user three', 'recent assistant three', 120);
    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => resolve());
    });
    const completed = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({ instruction: 'Keep the important test facts.' });
    await compacted;
    await completed;

    ctx.mockNextResponse({ type: 'text', text: 'after compaction' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
    await ctx.untilTurnEnd();

    expect(JSON.stringify(ctx.llmInputs())).toContain('Compacted summary.');
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );
  });

  it('steers a queued prompt into the next turn and settles both waiters', async () => {
    const loop = ctx.get(IAgentLoopService);
    let release!: () => void;
    const started = new Promise<void>((resolve) => {
      loop.hooks.onWillBeginStep.register('hold-first-step', async (hookCtx, next) => {
        if (hookCtx.turnId === 0 && hookCtx.step === 1) {
          resolve();
          await new Promise<void>((done) => {
            release = done;
          });
        }
        await next();
      });
    });
    const first = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'first' }] },
      meta: { tracked: true, promptId: 'first' },
    }));
    await started;
    const second = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'second' }] },
      meta: { tracked: true, promptId: 'second' },
    }));
    const firstCompletion = loop.promptHandle(first.id)!.completion;
    const secondCompletion = loop.promptHandle(second.id)!.completion;
    await loop.steer([second.id]);
    ctx.mockNextResponse({ type: 'text', text: 'first answer' });
    ctx.mockNextResponse({ type: 'text', text: 'steered answer' });
    release();

    await expect(firstCompletion).resolves.toMatchObject({ state: 'completed' });
    await expect(secondCompletion).resolves.toMatchObject({ state: 'completed' });
    expect(ctx.llmCalls.length).toBeGreaterThanOrEqual(1);
    expect(ctx.allEvents).toContainEqual(
      expect.objectContaining({ event: 'prompt.steered', args: expect.objectContaining({ promptIds: ['second'] }) }),
    );
  });

  it('cancels the active turn and explicitly continues queued work', async () => {
    const loop = ctx.get(IAgentLoopService);
    const started = new Promise<void>((resolve) => {
      loop.hooks.onWillBeginStep.register('hold-active', async (hookCtx, next) => {
        if (hookCtx.turnId === 0) {
          resolve();
          await new Promise<void>((done) => {
            hookCtx.signal.addEventListener('abort', () => done(), { once: true });
          });
        }
        await next();
      });
    });
    const first = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'first' }] },
      meta: { tracked: true, promptId: 'first' },
    }).turn;
    const second = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'second' }] },
      meta: { tracked: true, promptId: 'second' },
    }).turn;
    await started;

    expect(loop.cancel({ turnId: 0 }, 'stop')).toBe(true);
    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await expect(first.result).resolves.toMatchObject({ type: 'cancelled' });
    await expect(second.result).resolves.toMatchObject({ type: 'completed' });
    expect(ctx.llmCalls).toHaveLength(1);
  });

  it('holds admissions during quiescence and drains them on release', async () => {
    const loop = ctx.get(IAgentLoopService);
    const lease = loop.loop.tryAcquireHold('quiescence');
    expect(lease).toBeDefined();
    const held = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'held' }] },
      meta: { tracked: true, promptId: 'held' },
    }).turn;

    expect(loop.snapshot().paused).toBe(true);
    expect(ctx.llmCalls).toHaveLength(0);
    ctx.mockNextResponse({ type: 'text', text: 'released' });
    lease?.dispose();
    await expect(held.result).resolves.toMatchObject({ type: 'completed' });
    expect(loop.snapshot().paused).toBe(false);
  });

  it('restores an interrupted public Wire turn without resuming Core-only unfinished state', async () => {
    const original = createTestAgent();
    await original.restorePersisted();
    const workTool: ExecutableTool = {
      name: 'Work',
      description: 'Pretend to work.',
      parameters: { type: 'object', properties: {}, additionalProperties: false },
      resolveExecution: () => ({
        approvalRule: 'Work',
        execute: () => new Promise(() => {}),
      }),
    };
    original.get(IAgentLoopService).update({ activeToolNames: ['Work'] });
    original.get(IAgentToolRegistryService).register(workTool);
    original.mockNextResponse(
      { type: 'text', text: 'working' },
      { type: 'function', id: 'call-work', name: 'Work', arguments: '{}' },
    );
    await original.rpc.prompt({ input: [{ type: 'text', text: 'interrupted' }] });
    await original.untilApproval(true);
    await waitForAssertion(() => {
      expect(original.llmCalls.length).toBeGreaterThan(0);
    });
    const records = await original.persistedWireRecords();

    const resumed = createTestAgent(wireRecordPersistenceServices(new InMemoryWireRecordPersistence(records)));
    ctx = resumed;
    await resumed.restorePersisted();

    expect(resumed.llmCalls).toHaveLength(0);
    resumed.mockNextResponse({ type: 'text', text: 'fresh answer' });
    await resumed.rpc.prompt({ input: [{ type: 'text', text: 'fresh prompt' }] });
    await resumed.untilTurnEnd();

    const started = resumed.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'core.loop.event')
      .map((event) => (event.args as unknown as CoreLoopEvent).event)
      .filter((event) => event.type === 'turn.started');
    expect(started.map((event) => event.turnId)).toEqual([1]);
    expect(resumed.allEvents).toContainEqual(
      expect.objectContaining({
        type: '[rpc]',
        event: 'core.loop.event',
        args: expect.objectContaining({
          committed: expect.objectContaining({ turnId: 1, reason: 'completed' }),
        }),
      }),
    );
    await original.dispose();
  });

  it('closes after the final LLM outcome and persists the FIFO tail', async () => {
    const subject = createTestAgent();
    await subject.restorePersisted();
    try {
      const loop = subject.get(IAgentLoopService);
      const started = createControlledPromise<void>();
      const release = createControlledPromise<void>();
      loop.hooks.onWillBeginStep.register('hold-close', async (hookCtx, next) => {
        if (hookCtx.turnId === 0) {
          started.resolve();
          await release;
        }
        await next();
      });
      const first = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'first' }] },
        meta: { tracked: true, promptId: 'first' },
      }));
      const second = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'second' }] },
        meta: { tracked: true, promptId: 'second' },
      }));
      const firstCompletion = loop.promptHandle(first.id)!.completion;
      const secondCompletion = loop.promptHandle(second.id)!.completion;
      await started;

      let closed = false;
      const closing = loop.close().then(() => {
        closed = true;
      });
      await Promise.resolve();
      expect(closed).toBe(false);
      release.resolve();
      await closing;

      await expect(firstCompletion).resolves.toMatchObject({ state: 'cancelled' });
      await expect(secondCompletion).resolves.toMatchObject({ state: 'cancelled' });
      expect(subject.llmCalls).toHaveLength(0);
      const records = await subject.persistedWireRecords();
      expect(records.some((record) =>
        record.type === 'context.append_loop_event' &&
        (record['event'] as { type?: unknown } | undefined)?.type === 'step.end'
      )).toBe(true);
      expect(records.some((record) => record.type === 'turn.ended')).toBe(true);
    } finally {
      await subject.dispose();
    }
  });

  it('reuses the same close promise and rejects new work', async () => {
    const subject = createTestAgent();
    await subject.restorePersisted();
    try {
      const loop = subject.get(IAgentLoopService);
      const first = loop.close();
      const second = loop.close();

      expect(second).toBe(first);
      await Promise.all([first, second]);
      expect(() => loop.submit(loopUserEntry({ message: { role: 'user', content: [] }, meta: { tracked: true } }))).toThrow();
    } finally {
      await subject.dispose();
    }
  });

  it('cancels parked work without starting it when quiescence is released after close', async () => {
    const subject = createTestAgent();
    await subject.restorePersisted();
    try {
      const loop = subject.get(IAgentLoopService);
      const lease = loop.loop.tryAcquireHold('quiescence');
      const parked = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'parked' }] },
        meta: { tracked: true, promptId: 'parked' },
      }));
      const completion = loop.promptHandle(parked.id)!.completion;

      await loop.close();
      lease?.dispose();

      await expect(completion).resolves.toMatchObject({ state: 'cancelled' });
      expect(subject.llmCalls).toHaveLength(0);
      expect(loop.snapshot().queue).toHaveLength(0);
    } finally {
      await subject.dispose();
    }
  });

  const runDetachedLifecycle = async (
    closeWhileRunning: boolean,
    completionError?: Error,
  ): Promise<void> => {
    const subject = createTestAgent();
    await subject.restorePersisted();
    const gate = createControlledPromise<void>();
    try {
        const loop = subject.get(IAgentLoopService);
        const promptLifecycle: string[] = [];
        const eventBus = subject.get(IEventBus);
        eventBus.subscribe(PromptSubmitted, (event) => promptLifecycle.push(`submitted:${event.promptId}`));
        eventBus.subscribe(PromptStarted, (event) => promptLifecycle.push(`started:${event.promptId}`));
        eventBus.subscribe(PromptCompleted, (event) => promptLifecycle.push(`completed:${event.promptId}`));
        const detached = createControlledPromise<void>();
        let processInfo: ProcessTaskInfo & { stopCode?: string } = {
          taskId: 'task-process',
          description: 'process work',
          status: 'running',
          detached: false,
          startedAt: 100,
          endedAt: null,
          kind: 'process',
          command: 'sleep 1',
          pid: 123,
          exitCode: null,
        };
        const workTool: ExecutableTool = {
          name: 'Work',
          description: 'Complete background work.',
          parameters: { type: 'object', properties: {}, additionalProperties: false },
          resolveExecution: () => ({
            approvalRule: 'Work',
            stopping: ({ abandon }) => {
              abandon();
            },
            execute: async (toolCtx) => {
              const taskId = toolCtx.taskId ?? toolCtx.toolCallId;
              processInfo = { ...processInfo, taskId, detached: true };
              const fields = (): void => {
                toolCtx.set?.({
                  task: {
                    kind: 'process',
                    description: processInfo.description,
                    command: processInfo.command,
                    pid: processInfo.pid,
                    exitCode: processInfo.exitCode,
                    parentToolCallId: toolCtx.toolCallId,
                    stopReason: processInfo.stopReason,
                    stopCode: processInfo.stopCode,
                    timedOut: processInfo.status === 'timed_out' || undefined,
                  },
                });
              };
              fields();
              toolCtx.onDetach?.(() => ({
                content: [{ type: 'text', text: `background task_id=${taskId}` }],
              }));
              toolCtx.detach?.(`background task_id=${taskId}`);
              detached.resolve();
              await gate;
              fields();
              toolCtx.write?.(completionError?.message ?? 'background-result');
              return {
                output: completionError?.message ?? 'background-result',
                isError: completionError !== undefined || processInfo.status === 'timed_out' || undefined,
              };
            },
          }),
        };
        subject.get(IAgentLoopService).update({ activeToolNames: ['Work'] });
        subject.get(IAgentToolRegistryService).register(workTool);
        subject.mockNextResponse(
          { type: 'text', text: 'working' },
          { type: 'function', id: 'process-call', name: 'Work', arguments: '{}' },
        );
        subject.mockNextResponse({ type: 'text', text: 'detached' });
        subject.mockNextResponse({ type: 'text', text: 'async finished' });
        const submitted = loop.submit(loopUserEntry({
          message: { role: 'user', content: [{ type: 'text', text: 'start work' }] },
          meta: { tracked: true, promptId: 'work' },
        }));
        await subject.untilApproval(true);
        await detached;
        const toolExecutor = subject.get(IAgentToolExecutorService);
        const handler = toolExecutor.handlerForCall('process-call')!;
        const taskId = handler.taskId;
        expect(taskId).toBeDefined();
        const stop = spyOn(handler, 'stop');
        if (closeWhileRunning) {
          await loop.close();
          expect(stop).toHaveBeenCalled();
        } else {
          if (completionError === undefined) {
            processInfo = {
              ...processInfo,
              status: 'timed_out',
              endedAt: 500,
              exitCode: 124,
              stopReason: 'deadline',
              stopCode: 'TASK_TIMEOUT',
            };
          }
          await expect(loop.promptHandle(submitted.id)!.completion).resolves.toMatchObject({ state: 'completed' });
          await subject.get(IAgentConversationUndoService).undo(1);
          expect(stop).not.toHaveBeenCalled();
          gate.resolve();
          await waitForAssertion(() => expect(subject.llmCalls).toHaveLength(3));
          expect(stop).not.toHaveBeenCalled();
          await loop.settled();
          await loop.close();
        }
        await waitForAssertion(() => {
          expect(subject.allEvents.filter((event) => event.type === '[rpc]' && event.event === 'task.terminated')).toHaveLength(1);
        });

        const records = await subject.persistedWireRecords();
        const toolResults = records
          .filter((record) => record.type === 'context.append_loop_event')
          .map((record) => record['event'] as LoopRecordedEvent)
          .filter((event): event is Extract<LoopRecordedEvent, { type: 'tool.result' }> => event.type === 'tool.result');
        expect(toolResults).toHaveLength(1);
        expect(toolResults[0]?.result).not.toHaveProperty('durationMs');
        const started = records.filter((record) => record.type === 'task.started').map((record) => record['info']);
        const terminated = records.filter((record) => record.type === 'task.terminated').map((record) => record['info']);
        expect(started).toEqual([
          expect.objectContaining({ taskId, status: 'running', detached: true, startedAt: expect.any(Number), endedAt: null, exitCode: null }),
        ]);
        if (closeWhileRunning) {
          expect(terminated).toEqual([
            expect.objectContaining({ taskId, status: 'killed', startedAt: expect.any(Number), endedAt: expect.any(Number) }),
          ]);
        } else if (completionError !== undefined) {
          expect(terminated).toEqual([
            expect.objectContaining({ taskId, status: 'failed', startedAt: expect.any(Number), endedAt: expect.any(Number) }),
          ]);
        } else {
          expect(terminated).toEqual([
            expect.objectContaining({ taskId, status: 'timed_out', startedAt: expect.any(Number), endedAt: expect.any(Number), exitCode: 124, stopReason: 'deadline', stopCode: 'TASK_TIMEOUT' }),
          ]);
        }
        expect(toolExecutor.handlerForCall('process-call')).toBeUndefined();
        expect(toolExecutor.handler(taskId!)).toBeUndefined();
        expect(toolExecutor.handlers()).toEqual([]);
        const bookkeeping = toolExecutor as unknown as {
          readonly taskIdsByCall: Map<string, string[]>;
          readonly batches: Map<string, { handlers: number }>;
        };
        expect(bookkeeping.taskIdsByCall.has('process-call')).toBe(false);
        expect(bookkeeping.batches.size).toBe(0);
        expect(subject.allEvents.filter((event) => event.type === '[rpc]' && event.event === 'task.started')).toHaveLength(1);
        expect(records.every((record) =>
          !record.type.startsWith('agent.') ||
          (!closeWhileRunning && record.type === 'agent.switched' && record['reason'] === 'undo')
        )).toBe(true);
        if (!closeWhileRunning) {
          const taskPrompt = records.find((record) =>
            record.type === 'turn.prompt' && (record['origin'] as { kind?: string }).kind === 'task'
          );
          const taskPromptId = (taskPrompt?.['origin'] as { readonly notificationId?: string } | undefined)?.notificationId;
          expect(taskPromptId).toEqual(expect.any(String));
          expect(promptLifecycle.filter((entry) => entry.endsWith(`:${taskPromptId}`))).toEqual([
            `submitted:${taskPromptId}`,
            `started:${taskPromptId}`,
            `completed:${taskPromptId}`,
          ]);
          const recordsText = JSON.stringify(records);
          const status = completionError === undefined ? processInfo.status : 'failed';
          expect(recordsText).toContain(`type=\\"task.${status}\\"`);
          expect(recordsText).toContain('source_kind=\\"background_task\\"');
          expect(recordsText).toContain('Wall time:');
          expect(recordsText).toContain('<output-file');
          expect(recordsText).not.toContain('[async tool');
          expect(records.some((record) =>
            record.type === 'turn.prompt' &&
            (record['origin'] as { kind?: string; taskId?: string }).kind === 'task' &&
            (record['origin'] as { taskId?: string }).taskId === taskId
          )).toBe(true);
          expect(JSON.stringify(subject.llmInputs())).toContain('<output-file');
          expect(JSON.stringify(records)).toContain('async finished');
          if (completionError !== undefined) {
            expect(JSON.stringify(records)).toContain(`task:${taskId}:failed`);
            expect(records.some((record) => record.type === 'turn.prompt' && (record['origin'] as { status?: string }).status === 'failed')).toBe(true);
          } else {
            expect(JSON.stringify(records)).toContain('deadline');
          }
        } else {
          expect(records.some((record) => record.type === 'turn.prompt' && (record['origin'] as { kind?: string } | undefined)?.kind === 'task')).toBe(false);
        }
      } finally {
        gate.resolve();
        (subject as unknown as { root: { dispose(): void } }).root.dispose();
      }
  };

  it.each([
    ['completes while the loop stays open', false, undefined],
    ['closes while the detached task runs', true, undefined],
    ['reports a completion factory failure', false, new Error('completion factory blew up')],
    ['closes while a failing detached task runs', true, new Error('completion factory blew up')],
  ])(
    'publishes detached task lifecycle once with model acknowledgements and final metadata (%s)',
    async (_label, closeWhileRunning, completionError) => {
      await runDetachedLifecycle(closeWhileRunning, completionError);
    },
  );

  it('waits for loop close before disposing an adopted agent scope', async () => {
    const subject = createTestAgent();
    await subject.restorePersisted();
    const loop = subject.get(IAgentLoopService);
    const handle = subject.get(IAgentLifecycleService).handleOf('main');
    if (handle === undefined) throw new Error('missing adopted agent handle');
    const closeStarted = createControlledPromise<void>();
    const releaseClose = createControlledPromise<void>();
    const close = loop.close.bind(loop);
    loop.close = () => {
      closeStarted.resolve();
      return close().then(() => releaseClose);
    };

    const disposing = Promise.resolve(handle.dispose());
    await closeStarted;
    expect(handle.accessor.get(IAgentScopeContext).agentId).toBe('main');
    releaseClose.resolve();
    await disposing;

    expect(() => handle.accessor.get(IAgentScopeContext)).toThrow();
    (subject as unknown as { root: { dispose(): void } }).root.dispose();
  });
  it('settles queued prompt cancellation from core prompt.canceled and enforces PROMPT_NOT_FOUND', async () => {
    const loop = ctx.get(IAgentLoopService);
    const aborted: string[] = [];
    const subscription = ctx.get(IEventBus).subscribe(PromptAborted, (event) => aborted.push(event.promptId));
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const gate = loop.hooks.onWillBeginStep.register('hold-active-turn', async (hookCtx, next) => {
      if (hookCtx.turnId === 0) {
        entered.resolve();
        await release;
      }
      await next();
    });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'first answer' });
      ctx.mockNextResponse({ type: 'text', text: 'tail answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'first' }] },
        meta: { promptId: 'p_first', origin: { kind: 'user' } },
      }));
      await entered;
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'queued' }] },
        meta: { promptId: 'p_queued', origin: { kind: 'user' } },
      }));
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'tail' }] },
        meta: { promptId: 'p_tail', origin: { kind: 'user' } },
      }));
      const queuedHandle = loop.promptHandle('p_queued')!;

      expect(loop.cancel({ promptId: 'p_queued' })).toBe(true);
      await expect(queuedHandle.launched).resolves.toBeUndefined();
      await expect(queuedHandle.completion).resolves.toEqual({
        promptId: 'p_queued',
        result: undefined,
        state: 'cancelled',
      });
      expect(queuedHandle.state).toBe('cancelled');
      expect(aborted).toEqual(['p_queued']);
      expectPromptNotFound(() => loop.cancel({ promptId: 'p_queued' }));
      expectPromptNotFound(() => loop.cancel({ promptId: 'p_unknown' }));

      release.resolve();
      await expect(loop.promptHandle('p_first')!.completion).resolves.toMatchObject({ state: 'completed' });
      await expect(loop.promptHandle('p_tail')!.completion).resolves.toMatchObject({ state: 'completed' });
      expectPromptNotFound(() => loop.cancel({ promptId: 'p_first' }));
      expect(ctx.llmCalls.map(lastUserText)).toEqual(['first', 'tail']);
      expect(aborted).toEqual(['p_queued']);
    } finally {
      release.resolve();
      gate.dispose();
      subscription.dispose();
    }
  });

  it('commits TurnCancel before PromptAborted and clears per-turn bookkeeping on starting-window cancel', async () => {
    const loop = ctx.get(IAgentLoopService);
    const internals = loop as unknown as {
      prompts: {
        hasPendingTurns(): boolean;
        pending(turnId: number): unknown;
        entryForTurn(turnId: number): unknown;
        materializedTurnIds: Map<string, number>;
      };
    };
    const entered = createControlledPromise<void>();
    const gate = loop.hooks.onBeforeSubmitPrompt.register('hold-starting-prompt', async (hookCtx, next) => {
      if (hookCtx.promptMessage.id !== 'p_starting') {
        await next();
        return;
      }
      entered.resolve();
      await new Promise<void>((resolve) => {
        if (hookCtx.signal.aborted) resolve();
        else hookCtx.signal.addEventListener('abort', () => resolve(), { once: true });
      });
      await next();
    });
    try {
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'starting prompt' }] },
        meta: { promptId: 'p_starting', origin: { kind: 'user' } },
      }));
      await entered;
      expect(internals.prompts.hasPendingTurns()).toBe(true);
      expect(internals.prompts.pending(0)).toBeDefined();

      const wireTypes: string[] = [];
      const wire = ctx.get(IWireService);
      const appendRecord = wire.appendRecord.bind(wire);
      const wireSpy = spyOn(wire, 'appendRecord').mockImplementation((record, dehydrate) => {
        wireTypes.push(record.type);
        return appendRecord(record, dehydrate);
      });
      const handle = loop.promptHandle('p_starting')!;
      expect(loop.cancel({ promptId: 'p_starting' })).toBe(true);
      await expect(handle.launched).resolves.toBeUndefined();
      wireSpy.mockRestore();

      expect(wireTypes).toEqual(['turn.cancel', 'prompt.aborted']);
      await expect(handle.completion).resolves.toEqual({
        promptId: 'p_starting',
        result: undefined,
        state: 'cancelled',
      });
      expect(internals.prompts.hasPendingTurns()).toBe(false);
      expect(internals.prompts.pending(0)).toBeUndefined();
      expect(internals.prompts.entryForTurn(0)).toBeUndefined();
      expect(internals.prompts.materializedTurnIds.size).toBe(0);

      ctx.mockNextResponse({ type: 'text', text: 'survivor answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'survivor prompt' }] },
        meta: { promptId: 'p_survivor', origin: { kind: 'user' } },
      }));
      await expect(loop.promptHandle('p_survivor')!.completion).resolves.toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls.map(lastUserText)).toEqual(['survivor prompt']);
    } finally {
      gate.dispose();
    }
  });

  it('settles prompts and notifications cancelled or dropped before the loop starts', async () => {
    const aborted: string[] = [];
    const subscription = ctx.get(IEventBus).subscribe(PromptAborted, (event) => aborted.push(event.promptId));
    const loop = ctx.get(IAgentLoopService);
    const lease = loop.loop.tryAcquireHold('quiescence');
    expect(lease).toBeDefined();
    try {
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'parked before start' }] },
        meta: { promptId: 'p_parked', origin: { kind: 'user' } },
      }));
      const parkedHandle = loop.promptHandle('p_parked')!;
      expect(loop.cancel({ promptId: 'p_parked' })).toBe(true);
      await expect(parkedHandle.launched).resolves.toBeUndefined();
      await expect(parkedHandle.completion).resolves.toEqual({
        promptId: 'p_parked',
        result: undefined,
        state: 'cancelled',
      });
      expectPromptNotFound(() => loop.cancel({ promptId: 'p_parked' }));

      const onDrop = mock(() => {});
      const note = loop.notify({
        message: { role: 'user', id: 'n_parked', content: [{ type: 'text', text: 'parked notification' }], toolCalls: [] },
        onDrop,
      });
      const noteHandle = loop.promptHandle('n_parked')!;
      note.drop();
      expect(note.dropped).toBe(true);
      expect(onDrop).toHaveBeenCalledTimes(1);
      await expect(noteHandle.launched).resolves.toBeUndefined();
      await expect(noteHandle.completion).resolves.toEqual({
        promptId: 'n_parked',
        result: undefined,
        state: 'cancelled',
      });
      expect(aborted).toEqual(['p_parked', 'n_parked']);
    } finally {
      lease?.dispose();
    }

    ctx.mockNextResponse({ type: 'text', text: 'live answer' });
    loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'live prompt' }] },
      meta: { promptId: 'p_live', origin: { kind: 'user' } },
    }));
    await expect(loop.promptHandle('p_live')!.completion).resolves.toMatchObject({ state: 'completed' });
    expect(ctx.llmCalls.map(lastUserText)).toEqual(['live prompt']);
    const records = await ctx.persistedWireRecords();
    const prompts = records.filter((record) => record.type === 'turn.prompt');
    expect(prompts).toHaveLength(1);
    expect(prompts[0]).toMatchObject({ promptId: 'p_live', turnId: 0 });
    subscription.dispose();
  });

  it('settles a queued notification waiter and emits PromptAborted when dropped before materialization', async () => {
    const loop = ctx.get(IAgentLoopService);
    const aborted: string[] = [];
    const subscription = ctx.get(IEventBus).subscribe(PromptAborted, (event) => aborted.push(event.promptId));
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const gate = loop.hooks.onBeforeSubmitPrompt.register('hold-blocker-step', async (hookCtx, next) => {
      if (hookCtx.promptMessage.id === 'p_blocker') {
        entered.resolve();
        await release;
      }
      await next();
    });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'blocker answer' });
      ctx.mockNextResponse({ type: 'text', text: 'tail answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'blocker' }] },
        meta: { promptId: 'p_blocker', origin: { kind: 'user' } },
      }));
      await entered;
      const onDrop = mock(() => {});
      const note = loop.notify({
        message: { role: 'user', id: 'n_drop', content: [{ type: 'text', text: 'drop before consume' }], toolCalls: [] },
        onDrop,
      });
      const noteHandle = loop.promptHandle('n_drop')!;
      note.drop();

      expect(note.dropped).toBe(true);
      expect(onDrop).toHaveBeenCalledTimes(1);
      await expect(noteHandle.launched).resolves.toBeUndefined();
      await expect(noteHandle.completion).resolves.toEqual({
        promptId: 'n_drop',
        result: undefined,
        state: 'cancelled',
      });
      expect(aborted).toEqual(['n_drop']);

      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'tail' }] },
        meta: { promptId: 'p_tail', origin: { kind: 'user' } },
      }));
      release.resolve();
      await expect(loop.promptHandle('p_blocker')!.completion).resolves.toMatchObject({ state: 'completed' });
      await expect(loop.promptHandle('p_tail')!.completion).resolves.toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls.map(lastUserText)).toEqual(['blocker', 'tail']);
      expect(aborted).toEqual(['n_drop']);
    } finally {
      release.resolve();
      gate.dispose();
      subscription.dispose();
    }
  });

  it('returns false when cancelling a stale Turn handle or non-active turnId', async () => {
    const loop = ctx.get(IAgentLoopService);
    ctx.mockNextResponse({ type: 'text', text: 'first answer' });
    loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'first' }] },
      meta: { promptId: 'p_first', origin: { kind: 'user' } },
    }));
    const firstTurn = await loop.promptHandle('p_first')!.launched;
    await loop.promptHandle('p_first')!.completion;
    expect(firstTurn?.id).toBe(0);

    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const gate = loop.hooks.onWillBeginStep.register('hold-stale-second', async (hookCtx, next) => {
      if (hookCtx.turnId === 1) {
        entered.resolve();
        await release;
      }
      await next();
    });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'second answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'second' }] },
        meta: { promptId: 'p_second', origin: { kind: 'user' } },
      }));
      await entered;
      const secondTurn = await loop.promptHandle('p_second')!.launched;
      expect(secondTurn?.id).toBe(1);

      expect(firstTurn!.cancel()).toBe(false);
      expect(loop.cancel({ turnId: 0 })).toBe(false);
      expect(secondTurn!.signal.aborted).toBe(false);
      expect(loop.snapshot()).toMatchObject({ state: 'running', activeTurnId: 1 });

      release.resolve();
      await expect(secondTurn!.result).resolves.toMatchObject({ type: 'completed' });
      expect(secondTurn!.cancel()).toBe(false);
    } finally {
      release.resolve();
      gate.dispose();
    }
  });

  it('delegates skill queue cancellation and interruption reminders to TurnCancel exactly once', async () => {
    const loop = ctx.get(IAgentLoopService);
    const dispatcher = ctx.get(IEventDispatcher);
    const bus = ctx.get(IEventBus);
    const turnCancels: TurnCancel[] = [];
    const reminders: number[] = [];
    const aborted: string[] = [];
    const turnCancelSub = dispatcher.onDidCommit(TurnCancel, (event) => turnCancels.push(event));
    const reminderSub = dispatcher.onDidCommit(InterruptionCancellationRequested, (event) => reminders.push(event.turnId));
    const abortedSub = bus.subscribe(PromptAborted, (event) => aborted.push(event.promptId));
    const skillOrigin: PromptOrigin = {
      kind: 'skill_activation',
      activationId: 'act_cancel',
      skillName: 'queued-skill',
      trigger: 'model-tool',
    };
    const results: boolean[] = [];
    let endingAfterFirst: boolean | undefined;
    let cancelled = false;
    const deltaSub = subscribeLegacyTurnEvents(bus, {
      agentId: 'main',
      onEvent: (event) => {
        if (event.type !== 'assistant.delta') return;
        if (cancelled) return;
        cancelled = true;
        results.push(loop.cancel());
        endingAfterFirst = loop.snapshot().turn?.ending;
        results.push(loop.cancel());
      },
    });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'partial' }, { type: 'text', text: ' more' });
      ctx.mockNextResponse({ type: 'text', text: 'explicit answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'active user prompt' }] },
        meta: { promptId: 'p_active', origin: { kind: 'user' } },
      }));
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'queued skill' }] },
        meta: { promptId: 'p_skill', origin: skillOrigin, tracked: true },
      }));
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'explicit follow up' }] },
        meta: { promptId: 'p_explicit', origin: { kind: 'user' } },
      }));
      const activeHandle = loop.promptHandle('p_active')!;
      const activeTurn = await activeHandle.launched;
      await expect(activeHandle.completion).resolves.toMatchObject({ state: 'cancelled' });
      await expect(loop.promptHandle('p_skill')!.completion).resolves.toEqual({
        promptId: 'p_skill',
        result: undefined,
        state: 'cancelled',
      });
      await expect(loop.promptHandle('p_explicit')!.completion).resolves.toMatchObject({ state: 'completed' });
      expect(activeTurn).toBeDefined();

      expect(results).toEqual([true, true]);
      expect(endingAfterFirst).toBe(true);
      expect(turnCancels).toHaveLength(1);
      expect(turnCancels[0]).toMatchObject({ turnId: 0, target: 'active', reason: 'user_cancelled' });
      expect(reminders).toEqual([0]);
      expect(aborted).toEqual(['p_skill', 'p_active']);
    } finally {
      deltaSub.dispose();
    }

    let stopped = false;
    const secondDeltaSub = subscribeLegacyTurnEvents(bus, {
      agentId: 'main',
      onEvent: (event) => {
        if (event.type !== 'assistant.delta') return;
        if (stopped) return;
        stopped = true;
        expect(loop.cancel(undefined, new Error('programmatic stop'))).toBe(true);
      },
    });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'partial programmatic' }, { type: 'text', text: ' more' });
      ctx.mockNextResponse({ type: 'text', text: 'skill answer' });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'programmatic active' }] },
        meta: { promptId: 'p_prog', origin: { kind: 'user' } },
      }));
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'kept skill' }] },
        meta: { promptId: 'p_skill_kept', origin: { ...skillOrigin, activationId: 'act_kept' }, tracked: true },
      }));
      await expect(loop.promptHandle('p_prog')!.completion).resolves.toMatchObject({ state: 'cancelled' });
      await expect(loop.promptHandle('p_skill_kept')!.completion).resolves.toMatchObject({ state: 'completed' });

      expect(reminders).toEqual([0]);
      expect(turnCancels).toHaveLength(2);
      expect(turnCancels[1]).toMatchObject({ turnId: 2, target: 'active', reason: 'aborted' });
      expect(aborted).toEqual(['p_skill', 'p_active', 'p_prog']);
      expect(ctx.llmCalls).toHaveLength(4);
    } finally {
      secondDeltaSub.dispose();
      turnCancelSub.dispose();
      reminderSub.dispose();
      abortedSub.dispose();
    }
  });
});

describe('loop lifecycle failure paths', () => {
  let ctx: TestAgentContext;

  afterEach(async () => {
    await ctx.dispose();
  });

  it('settles a prompt as failed when the loop fails to start', async () => {
    ctx = createTestAgent();
    await ctx.restorePersisted(false);
    const loop = ctx.get(IAgentLoopService);
    const reconcile = spyOn(ctx.get(IAgentTaskService), 'reconcile').mockImplementation(async () => {
      throw new Error('task history unavailable');
    });

    const { id } = loop.submit({ role: 'user', content: [{ type: 'text', text: 'hello' }] });
    const handle = loop.promptHandle(id);
    expect(handle).toBeDefined();
    const completion = await handle!.completion;

    expect(completion.state).toBe('failed');
    reconcile.mockRestore();
  });

  it('keeps settled() usable after a background task reconciliation failure', async () => {
    ctx = createTestAgent();
    await ctx.restorePersisted();
    const loop = ctx.get(IAgentLoopService);
    const reconcile = spyOn(ctx.get(IAgentTaskService), 'reconcile').mockImplementation(async () => {
      throw new Error('task history unavailable');
    });

    await loop.resetLoop();
    await expect(loop.settled()).resolves.toBeUndefined();
    reconcile.mockRestore();
  });
});

describe('loop settled baseline tools', () => {
  it('restores persisted baseline tools verbatim across policy changes and persists forked subagent baselines', async () => {
    const agent = createTestAgent();
    let resumed: TestAgentContext | undefined;
    let legacy: TestAgentContext | undefined;
    try {
      const alpha: ExecutableTool = {
        name: 'Alpha',
        description: 'Alpha persisted schema.',
        parameters: { type: 'object', properties: { a: { type: 'string' } } },
        resolveExecution: () => ({ approvalRule: 'Alpha', execute: () => Promise.resolve({ output: 'a' }) }),
      };
      const beta: ExecutableTool = {
        name: 'Beta',
        description: 'Beta persisted schema.',
        parameters: { type: 'object', properties: { b: { type: 'string' } } },
        resolveExecution: () => ({ approvalRule: 'Beta', execute: () => Promise.resolve({ output: 'b' }) }),
      };
      agent.get(IAgentToolRegistryService).register(alpha);
      agent.get(IAgentToolRegistryService).register(beta);
      await agent.restorePersisted();
      const loop = agent.get(IAgentLoopService);
      await loop.ready();
      const parentBaseline = structuredClone(loop.baselineTools());

      const childContext = await agent.get(IAgentLifecycleService).create({
        agentId: 'child-baseline',
        initialTools: parentBaseline,
      });
      const childHandle = agent.get(IAgentLifecycleService).handleOf(childContext.agentId)!;
      const childLoop = childHandle.accessor.get(IAgentLoopService);
      expect(childLoop.baselineTools()).toEqual(parentBaseline);
      const childWire = childHandle.accessor.get(IWireService);
      await childWire.flush();
      const childRecords = (await childWire.readRestoreChains()).journal;
      expect(childRecords.filter((record) => record.type === 'tools.settled')).toHaveLength(1);
      const childLoopRecords = childWire.readLoopChain().map(({ record }) => record);
      expect(restoreLoopJournal(childLoopRecords).input.profile?.tools).toEqual(parentBaseline);

      agent.mockNextResponse({ type: 'text', text: 'seed' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'seed' }] });
      await agent.untilTurnEnd();
      const mainRecords = await agent.persistedWireRecords();
      expect(mainRecords.some((record) => record.type === 'tools.settled')).toBe(true);
      expect(mainRecords.some((record) => record.type === 'tool_select.initialized')).toBe(true);
      const baseConfig = structuredClone(agent.get(IConfigService).getAll());
      const disabledConfig = configServices(() => ({ ...baseConfig, tools: { disabled: ['Beta'] } }) as never);

      resumed = createTestAgent(
        wireRecordPersistenceServices(new InMemoryWireRecordPersistence(mainRecords)),
        disabledConfig,
      );
      legacy = createTestAgent(
        wireRecordPersistenceServices(new InMemoryWireRecordPersistence(
          mainRecords.filter((record) => record.type !== 'tools.settled'),
        )),
        disabledConfig,
      );

      await resumed.restorePersisted();
      expect(resumed.get(IAgentLoopService).baselineTools()).toEqual(parentBaseline);

      await legacy.restorePersisted();
      expect(legacy.get(IAgentLoopService).baselineTools()).toEqual(
        parentBaseline.filter((tool) => tool.name !== 'Beta'),
      );
    } finally {
      await resumed?.dispose();
      await legacy?.dispose();
      await agent.dispose();
    }
  });

  it('persists the pre-resolver baseline once on the first turn and restores it over registry changes', async () => {
    const agent = createTestAgent();
    let resumed: TestAgentContext | undefined;
    try {
      const lookupV1: ExecutableTool<{ query: string }> = {
        name: 'Lookup',
        description: 'Original lookup schema.',
        parameters: { type: 'object', properties: { query: { type: 'string' } }, required: ['query'] },
        resolveExecution: () => ({
          approvalRule: 'Lookup',
          execute: () => Promise.resolve({ output: 'v1' }),
        }),
      };
      agent.get(IAgentToolRegistryService).register(lookupV1);
      await agent.restorePersisted();
      const loop = agent.get(IAgentLoopService);
      await loop.ready();
      const baseline = structuredClone(loop.baselineTools());

      const beforeAnyTurn = await agent.persistedWireRecords();
      expect(beforeAnyTurn.filter((record) => record.type === 'tools.settled')).toHaveLength(0);

      agent.mockNextResponse({ type: 'text', text: 'first' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
      await agent.untilTurnEnd();
      expect((await agent.persistedWireRecords()).filter((record) => record.type === 'tools.settled')).toHaveLength(1);

      agent.mockNextResponse({ type: 'text', text: 'second' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'second' }] });
      await agent.untilTurnEnd();

      const records = await agent.persistedWireRecords();
      expect(records.filter((record) => record.type === 'tools.settled')).toHaveLength(1);

      const persistence = new InMemoryWireRecordPersistence(records);
      resumed = createTestAgent(wireRecordPersistenceServices(persistence));
      const lookupV2: ExecutableTool = {
        name: 'Lookup',
        description: 'Rewritten lookup schema from current registry.',
        parameters: { type: 'object', properties: { renamed: { type: 'number' } } },
        resolveExecution: () => ({
          approvalRule: 'Lookup',
          execute: () => Promise.resolve({ output: 'v2' }),
        }),
      };
      const lateTool: ExecutableTool = {
        name: 'LateTool',
        description: 'Registered only in the new process.',
        parameters: { type: 'object', properties: {} },
        resolveExecution: () => ({
          approvalRule: 'LateTool',
          execute: () => Promise.resolve({ output: 'late' }),
        }),
      };
      resumed.get(IAgentToolRegistryService).register(lookupV2);
      resumed.get(IAgentToolRegistryService).register(lateTool);
      await resumed.get(IConfigService).set(TOOLS_SECTION, { disabled: ['LateTool'] });
      await resumed.restorePersisted();

      const resumedLoop = resumed.get(IAgentLoopService);
      expect(resumedLoop.baselineTools()).toEqual(baseline);
      expect(resumedLoop.previewRequestContent().tools).toEqual(baseline);

      resumed.mockNextResponse({ type: 'text', text: 'resumed answer' });
      await resumed.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
      await resumed.untilTurnEnd();

      const outbound = resumed.llmCalls.at(-1)!.tools;
      expect(outbound.find((tool) => tool.name === 'Lookup')).toMatchObject({
        description: 'Original lookup schema.',
        parameters: { type: 'object', properties: { query: { type: 'string' } }, required: ['query'] },
      });
      expect(outbound.some((tool) => tool.name === 'LateTool')).toBe(false);
      await resumed.get(IWireService).flush();
      expect(persistence.records.filter((record) => record.type === 'tools.settled')).toHaveLength(1);
    } finally {
      await resumed?.dispose();
      await agent.dispose();
    }
  });

  it('keeps settled baselines intact across restarts under new disables while execution policy still vetoes calls', async () => {
    const agent = createTestAgent();
    let resumed: TestAgentContext | undefined;
    try {
      const alpha: ExecutableTool = {
        name: 'Alpha',
        description: 'Alpha schema.',
        parameters: { type: 'object', properties: {} },
        resolveExecution: () => ({ approvalRule: 'Alpha', execute: () => Promise.resolve({ output: 'a' }) }),
      };
      const echo: ExecutableTool = {
        name: 'mcp__srv__echo',
        description: 'Echo schema.',
        parameters: { type: 'object', properties: {} },
        resolveExecution: () => ({ approvalRule: 'mcp__srv__echo', execute: () => Promise.resolve({ output: 'echo' }) }),
      };
      agent.get(IAgentToolRegistryService).register(alpha);
      agent.get(IAgentToolRegistryService).register(echo, { source: 'mcp' });
      await agent.restorePersisted();
      const loop = agent.get(IAgentLoopService);
      await loop.ready();
      const baseline = structuredClone(loop.baselineTools());

      agent.mockNextResponse({ type: 'text', text: 'seed' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'seed' }] });
      await agent.untilTurnEnd();

      loop.update({ disallowedTools: ['Alpha', 'mcp__srv__*'] });
      expect(loop.baselineTools()).toEqual(baseline);
      await agent.dispatcher.flush();

      const records = await agent.persistedWireRecords();
      expect(records.filter((record) => record.type === 'tools.settled')).toHaveLength(1);
      const persistence = new InMemoryWireRecordPersistence(records);
      resumed = createTestAgent(wireRecordPersistenceServices(persistence));
      resumed.get(IAgentToolRegistryService).register(alpha);
      resumed.get(IAgentToolRegistryService).register(echo, { source: 'mcp' });
      await resumed.get(IConfigService).set(TOOLS_SECTION, { disabled: ['Alpha', 'mcp__srv__*'] });
      await resumed.restorePersisted();
      await resumed.rpc.setPermission({ mode: 'yolo' });

      const resumedLoop = resumed.get(IAgentLoopService);
      expect(resumedLoop.baselineTools()).toEqual(baseline);
      expect(resumedLoop.previewRequestContent().tools).toEqual(baseline);

      resumed.mockNextResponse(
        { type: 'function', id: 'call-alpha', name: 'Alpha', arguments: '{}' },
        { type: 'function', id: 'call-echo', name: 'mcp__srv__echo', arguments: '{}' },
      );
      resumed.mockNextResponse({ type: 'text', text: 'after calls' });
      await resumed.rpc.prompt({ input: [{ type: 'text', text: 'call both tools' }] });
      await resumed.untilTurnEnd();

      const outboundNames = resumed.llmCalls[0]!.tools.map((tool) => tool.name);
      expect(outboundNames).toContain('Alpha');
      expect(outboundNames).toContain('mcp__srv__echo');

      const toolResults = resumedLoop.history().filter((message) => message.role === 'tool');
      expect(toolResults).toHaveLength(2);
      for (const result of toolResults) {
        expect(result.isError).toBe(true);
        expect(JSON.stringify(result.content)).toContain('is disabled by the active tool policy');
      }

      await resumed.get(IWireService).flush();
      expect(persistence.records.filter((record) => record.type === 'tools.settled')).toHaveLength(1);
    } finally {
      await resumed?.dispose();
      await agent.dispose();
    }
  });

  it('aligns history, request preview, and the next turn request after a partially answered tool batch fails', async () => {
    const agent = createTestAgent();
    await agent.restorePersisted();
    await agent.rpc.setPermission({ mode: 'yolo' });
    const loop = agent.get(IAgentLoopService);
    agent.get(IAgentToolRegistryService).register(makeStaticPairTool('PairOk'));
    agent.get(IAgentToolRegistryService).register(makeStaticPairTool('PairFail'));
    loop.addActiveTool('PairOk');
    loop.addActiveTool('PairFail');
    const hook = agent.get(IAgentToolExecutorService).registerHook(rejectBeforeExecuteHook('PairFail'));
    try {
      agent.mockNextResponse(
        { type: 'text', text: 'Running both.' },
        { type: 'function', id: 'call_pair_ok', name: 'PairOk', arguments: '{"value":"kept"}' },
        { type: 'function', id: 'call_pair_dangling', name: 'PairFail', arguments: '{"value":"dangling"}' },
      );
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'run pair' }] });
      expect(await agent.untilTurnEnd()).toContainEqual(
        expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'failed' }) }),
      );

      const raw = loop.rawHistory();
      const assistantIndex = raw.findIndex((message) => message.role === 'assistant');
      expect(assistantIndex).toBeGreaterThanOrEqual(1);
      expect(raw.slice(assistantIndex).map((message) => message.role)).toEqual(['assistant', 'tool']);
      expect(messageToolCallIds(raw[assistantIndex])).toEqual(['call_pair_ok', 'call_pair_dangling']);

      const history = loop.history();
      expect(loop.history()).toBe(history);
      expect(history[assistantIndex]?.toolCalls?.map((entry) => entry.id)).toEqual(['call_pair_ok']);
      expect(history[assistantIndex + 1]).toMatchObject({
        role: 'tool',
        toolCallId: 'call_pair_ok',
        note: 'PairOk note',
        durationMs: expect.any(Number),
      });

      const preview = loop.previewRequestContent().messages;
      expect(preview).toHaveLength(raw.length);
      expect(preview[assistantIndex]).not.toBe(raw[assistantIndex]);
      expect(messageToolCallIds(preview[assistantIndex])).toEqual(['call_pair_ok']);
      expect(preview[assistantIndex + 1]).toBe(raw[assistantIndex + 1]);

      agent.mockNextResponse({ type: 'text', text: 'continued after failed batch' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
      await agent.untilTurnEnd();

      const nextMessages = agent.llmCalls[1]!.history;
      const nextAssistantIndex = nextMessages.findIndex((message) => message.role === 'assistant');
      expect(nextAssistantIndex).toBeGreaterThanOrEqual(1);
      expect(nextMessages.slice(nextAssistantIndex).map((message) => message.role)).toEqual([
        'assistant',
        'tool',
        'user',
      ]);
      expect(nextMessages[nextAssistantIndex]?.toolCalls?.map((entry) => entry.id)).toEqual(['call_pair_ok']);
      expect(nextMessages[nextAssistantIndex + 1]).toMatchObject({ role: 'tool', toolCallId: 'call_pair_ok' });
      expect(nextMessages.some((message) => message.toolCallId === 'call_pair_dangling')).toBe(false);
      expect(loop.rawHistory()[assistantIndex]).toBe(raw[assistantIndex]);
      expect(loop.history()[assistantIndex]?.toolCalls?.map((entry) => entry.id)).toEqual(['call_pair_ok']);
    } finally {
      hook.dispose();
      await agent.dispose();
    }
  });

  it('publishes enriched core loop events synchronously on the agent bus before journal append and wire writes', async () => {
    const agent = createTestAgent();
    await agent.restorePersisted();
    const bus = agent.get(IEventBus);
    const sessionBus = agent.get(ISessionEventBus);
    const wire = agent.get(IWireService);
    const agentId = agent.get(IAgentScopeContext).agentId;
    const originalAppend = LoopJournal.prototype.append;
    const journalSpy = spyOn(LoopJournal.prototype, 'append').mockImplementation(function (
      this: LoopJournal,
      event: LoopEmitted,
    ) {
      originalAppend.call(this, event);
    });
    const wireAppendSpy = spyOn(wire, 'append');
    const wireAppendRecordSpy = spyOn(wire, 'appendRecord');
    const sessionObserved: CoreLoopEvent[] = [];
    const ended: Array<Extract<LoopEmitted, { type: 'turn.ended' }>> = [];
    try {
      const { observed, turnStarted, stepStarted } = subscribeCoreLoopObservations(
        bus,
        agentId,
        journalSpy,
        wireAppendSpy,
        wireAppendRecordSpy,
      );
      sessionBus.onAgent(agent.agentContext, CoreLoopEvent, (envelope) => {
        sessionObserved.push(envelope);
      });
      onCoreLoopEvent(bus, 'turn.ended', (event, envelope) => {
        expect(envelope.agentId).toBe(agentId);
        ended.push(event);
      });

      agent.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'hello' }, { type: 'text', text: ' world' }],
        usage: { inputOther: 12, output: 4 },
      });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi core bus' }] });
      await agent.untilTurnEnd();

      const types = observed.map((entry) => entry.type);
      expect(types).toEqual(sessionObserved.map((envelope) => envelope.event.type));
      const backbone = types.filter((type) => CORE_BACKBONE_EVENT_TYPES.has(type));
      expect(backbone).toEqual([
        'turn.started',
        'step.started',
        'llm.started',
        'llm.requested',
        'llm.ended',
        'step.ended',
        'turn.ended',
      ]);

      for (const [index, entry] of observed.entries()) {
        if (entry.type === 'turn.ended') continue;
        expect(entry.journaledTypes).toEqual(types.slice(0, index));
      }
      expect(observed[0]).toMatchObject({ type: 'prompt.submitted', journalCalls: 0, wireCalls: 0 });
      const stepObservation = observed.find((entry) => entry.type === 'step.started')!;
      expect(stepObservation.wireJson).not.toContain('"step.begin"');
      const endedObservation = observed.find((entry) => entry.type === 'turn.ended')!;
      expect(endedObservation.journaledTypes).not.toContain('turn.ended');
      expect(endedObservation.wireJson).toContain('"turn.ended"');
      expect(endedObservation.wireJson).not.toContain('"prompt.completed"');

      expect(turnStarted).toHaveLength(1);
      expect(turnStarted[0]!.message?.content).toEqual([{ type: 'text', text: 'hi core bus' }]);
      expect(stepStarted).toHaveLength(1);
      expect(ended).toHaveLength(1);
      expect(ended[0]).toMatchObject({
        turnId: 0,
        outcome: { type: 'done' },
        durationMs: expect.any(Number),
      });
      expect(Object.hasOwn(ended[0]!, 'requestId')).toBe(true);
      expect(Object.hasOwn(ended[0]!, 'stopReason')).toBe(true);
    } finally {
      journalSpy.mockRestore();
      wireAppendSpy.mockRestore();
      wireAppendRecordSpy.mockRestore();
      await agent.dispose();
    }
  });

  it('unifies step.started stepId across projection and a single durable step pair across retries', async () => {
    const agent = createTestAgent();
    await agent.restorePersisted();
    const bus = agent.get(IEventBus);
    const coreSteps: Array<Extract<LoopEmitted, { type: 'step.started' }>> = [];
    const projectionSteps: TurnStepStartedPayload[] = [];
    const resets: TurnStepStreamResetPayload[] = [];
    const retries: TurnStepRetryingPayload[] = [];
    const completed: TurnStepCompletedPayload[] = [];
    onCoreLoopEvent(bus, 'step.started', (event) => coreSteps.push(event));
    subscribeLegacyTurnEvents(bus, {
      agentId: 'main',
      onEvent: (event) => {
        if (event.type === 'turn.step.started') projectionSteps.push(event);
        if (event.type === 'turn.step.stream_reset') resets.push(event);
        if (event.type === 'turn.step.retrying') retries.push(event);
        if (event.type === 'turn.step.completed') completed.push(event);
      },
    });
    try {
      agent.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'partial-429' }],
        httpError: { statusCode: 429, message: 'rate limited', retryAfterMs: 1 },
      });
      agent.mockNextProviderResponse({
        httpError: { statusCode: 503, message: 'unavailable', retryAfterMs: 1 },
      });
      agent.mockNextResponse({ type: 'text', text: 'recovered after retries' });
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'retry please' }] });
      await agent.untilTurnEnd();
      await agent.get(IWireService).flush();

      expect(coreSteps).toHaveLength(1);
      const stepId = coreSteps[0]!.stepId;
      expect(stepId).toEqual(expect.any(String));
      expect(projectionSteps.map((event) => event.stepId)).toEqual([stepId, stepId, stepId]);
      expect(resets.map((event) => event.stepId)).toEqual([stepId, stepId]);
      expect(retries.map((event) => event.stepId)).toEqual([stepId, stepId]);
      expect(completed.map((event) => event.stepId)).toEqual([stepId]);

      const records = await agent.persistedWireRecords();
      const loopEvents = records
        .filter((record) => record.type === 'context.append_loop_event')
        .map((record) => record['event'] as LoopRecordedEvent);
      const begins = loopEvents.filter((event) => event.type === 'step.begin');
      const ends = loopEvents.filter((event) => event.type === 'step.end');
      const parts = loopEvents.filter((event) => event.type === 'content.part');

      expect(begins).toMatchObject([{ uuid: stepId, turnId: '0', step: 1 }]);
      expect(ends).toMatchObject([{ uuid: stepId, finishReason: 'end_turn' }]);
      expect(parts).toMatchObject([
        { stepUuid: stepId, part: { text: 'partial-429' } },
        { stepUuid: stepId, part: { text: 'recovered after retries' } },
      ]);
    } finally {
      await agent.dispose();
    }
  });

  it('persists setup reminders before step.begin so a wire 1.5 rollback keeps request history order', async () => {
    const agent = createTestAgent();
    await agent.restorePersisted();
    const loop = agent.get(IAgentLoopService);
    let injected = false;
    loop.hooks.onWillBeginStep.register('inject-setup-reminder', async (_hookCtx, next) => {
      if (!injected) {
        injected = true;
        loop.remind({ role: 'user', content: [{ type: 'text', text: '<setup-reminder>' }] });
      }
      await next();
    });

    agent.mockNextResponse({ type: 'text', text: 'answer after reminder' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
    await agent.untilTurnEnd();
    await agent.get(IWireService).flush();

    const records = await agent.persistedWireRecords();
    const reminderIndex = records.findIndex(
      (record) =>
        record.type === 'context.append_message' &&
        JSON.stringify(record['message']).includes('<setup-reminder>'),
    );
    const stepBeginIndex = records.findIndex(
      (record) =>
        record.type === 'context.append_loop_event' &&
        (record['event'] as LoopRecordedEvent).type === 'step.begin',
    );
    expect(reminderIndex).toBeGreaterThan(-1);
    expect(stepBeginIndex).toBeGreaterThan(-1);
    expect(reminderIndex).toBeLessThan(stepBeginIndex);

    const legacyHistory: Array<{ role: string; text: string }> = [];
    let openAssistant: { role: string; text: string } | undefined;
    for (const record of records) {
      if (record.type === 'context.append_message') {
        const message = record['message'] as {
          role: string;
          content: Array<{ type: string; text?: string }>;
        };
        legacyHistory.push({
          role: message.role,
          text: message.content
            .filter((part) => part.type === 'text')
            .map((part) => part.text ?? '')
            .join(''),
        });
      } else if (record.type === 'context.append_loop_event') {
        const event = record['event'] as LoopRecordedEvent;
        if (event.type === 'step.begin') {
          openAssistant = { role: 'assistant', text: '' };
          legacyHistory.push(openAssistant);
        } else if (event.type === 'content.part' && event.part.type === 'text' && openAssistant !== undefined) {
          openAssistant.text += event.part.text;
        } else if (event.type === 'step.end') {
          openAssistant = undefined;
        }
      }
    }
    expect(legacyHistory[0]).toEqual({ role: 'user', text: 'hello' });
    const setupIndex = legacyHistory.findIndex((entry) => entry.text === '<setup-reminder>');
    expect(setupIndex).toBeGreaterThan(0);
    expect(legacyHistory.slice(setupIndex)).toEqual([
      { role: 'user', text: '<setup-reminder>' },
      { role: 'assistant', text: 'answer after reminder' },
    ]);
    await agent.dispose();
  });

  it('does not publish CoreLoopEvent after the agent context is deactivated while still journaling', async () => {
    const agent = createTestAgent();
    await agent.restorePersisted();
    const loop = agent.get(IAgentLoopService);
    const sessionBus = agent.get(ISessionEventBus);
    const published: string[] = [];
    sessionBus.subscribe(CoreLoopEvent, (event) => { published.push(event.event.type); });
    const inactive = spyOn(sessionBus, 'isAgentActive').mockReturnValue(false);
    try {
      loop.remind({ role: 'user', content: [{ type: 'text', text: 'late reminder' }] });
      loop.flushReminders();

      expect(published).toEqual([]);
      expect(JSON.stringify(loop.history())).toContain('late reminder');
      await agent.get(IWireService).flush();
      const records = await agent.persistedWireRecords();
      expect(records.some((record) => record.type === 'context.append_message')).toBe(true);
    } finally {
      inactive.mockRestore();
      await agent.dispose();
    }
  });
});

interface CoreLoopProbe {
  readonly state: {
    readonly held: boolean;
    readonly status: 'idle' | 'running' | 'interrupted';
    readonly inbox: {
      readonly normal: readonly unknown[];
      readonly notify: readonly unknown[];
      readonly remind: readonly unknown[];
    };
  };
  recordNotification(message: ReturnType<typeof createUserMessage>): unknown;
}

function coreLoopOf(loop: IAgentLoopService): CoreLoopProbe {
  return (loop as unknown as { loop: CoreLoopProbe }).loop;
}

function holdFirstStepUntilAbort(
  loop: IAgentLoopService,
  entered: { resolve(): void },
): { dispose(): void } {
  return loop.hooks.onWillBeginStep.register('hold-active', async (hookCtx, next) => {
    if (hookCtx.turnId === 0) {
      entered.resolve();
      await new Promise<void>((done) => {
        hookCtx.signal.addEventListener('abort', () => { done(); }, { once: true });
      });
    }
    await next();
  });
}

function holdFirstStepUntilRelease(
  loop: IAgentLoopService,
  entered: { resolve(): void },
  release: Promise<void>,
): { dispose(): void } {
  return loop.hooks.onWillBeginStep.register('hold-active', async (hookCtx, next) => {
    if (hookCtx.turnId === 0) {
      entered.resolve();
      await release;
    }
    await next();
  });
}

function holdPromptSubmission(
  loop: IAgentLoopService,
  promptText: string,
  entered: { resolve(): void },
  release: Promise<void>,
  captureSignal: (signal: AbortSignal) => void,
): { dispose(): void } {
  return loop.hooks.onBeforeSubmitPrompt.register('hold-starting-prompt', async (hookCtx, next) => {
    const text = hookCtx.promptMessage.content[0];
    if (text?.type === 'text' && text.text === promptText) {
      captureSignal(hookCtx.signal);
      entered.resolve();
      await release;
    }
    await next();
  });
}

describe('stop and quiescence semantics', () => {
  let ctx: TestAgentContext;

  beforeEach(async () => {
    ctx = createTestAgent();
    await ctx.open();
    await ctx.restorePersisted();
  });

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  it('grants quiescence, undo and manual compaction for a parked prompt-only notification on a held loop', async () => {
    const loop = ctx.get(IAgentLoopService);
    const core = coreLoopOf(loop);
    const undo = ctx.get(IAgentConversationUndoService);
    const compaction = ctx.get(IAgentFullCompactionService);
    ctx.mockNextResponse({ type: 'text', text: 'answer one' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'question one' }] });
    await ctx.untilTurnEnd();
    ctx.mockNextResponse({ type: 'text', text: 'answer two' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'question two' }] });
    await ctx.untilTurnEnd();

    core.recordNotification(createUserMessage('task completed notice', { promptId: 'n_parked' }));
    expect(core.state.held).toBe(true);
    expect(core.state.inbox.notify).toHaveLength(1);
    expect(loop.snapshot().hasPendingRequests).toBe(true);

    const hold = loop.loop.tryAcquireHold('quiescence');
    expect(hold).toBeDefined();
    hold!.dispose();

    expect(await undo.undo(1)).toBe(1);
    await loop.settled();
    expect(core.state.inbox.notify).toHaveLength(0);
    expect(JSON.stringify(loop.history())).toContain('task completed notice');

    ctx.mockNextResponse({ type: 'text', text: 'compaction summary' });
    const completed = ctx.once('compaction.completed');
    expect(compaction.begin({ source: 'manual' })).toBe(true);
    await compaction.compacting?.promise;
    await completed;
  });

  it('allows a second undo and manual compaction with only a parked reminder and flushes it into history', async () => {
    const loop = ctx.get(IAgentLoopService);
    const core = coreLoopOf(loop);
    const undo = ctx.get(IAgentConversationUndoService);
    const compaction = ctx.get(IAgentFullCompactionService);
    const ask = async (promptId: string, text: string) => {
      ctx.mockNextResponse({ type: 'text', text: `answer ${promptId}` });
      const { id } = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text }] },
        meta: { tracked: true, promptId, origin: { kind: 'user' } },
      }));
      expect(await loop.promptHandle(id)!.completion).toMatchObject({ state: 'completed' });
    };
    await ask('p_u1', 'question one');
    await ask('p_u2', 'question two');
    await undo.undo(1);
    expect(core.state.held).toBe(true);

    loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>after-first-undo</system-reminder>' }] });
    expect(core.state.inbox.remind).toHaveLength(1);
    expect(loop.snapshot().hasPendingRequests).toBe(false);
    const hold = loop.loop.tryAcquireHold('quiescence');
    expect(hold).toBeDefined();
    hold!.dispose();

    expect(await undo.undo(1)).toBe(1);
    expect(JSON.stringify(loop.history())).toContain('after-first-undo');

    await ask('p_u3', 'question three');
    expect(JSON.stringify(ctx.llmCalls.at(-1))).toContain('after-first-undo');

    loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>before-compact</system-reminder>' }] });
    expect(loop.snapshot().hasPendingRequests).toBe(false);
    ctx.mockNextResponse({ type: 'text', text: 'compaction summary' });
    const completed = ctx.once('compaction.completed');
    expect(compaction.begin({ source: 'manual' })).toBe(true);
    await compaction.compacting?.promise;
    await completed;
    expect(JSON.stringify(ctx.llmCalls.at(-1))).toContain('before-compact');
  });

  it('keeps a parked reminder passive on an unstarted loop and delivers it with the first prompt', async () => {
    const fresh = createTestAgent();
    await fresh.open();
    try {
      const loop = fresh.get(IAgentLoopService);
      loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>unstarted-note</system-reminder>' }] });
      expect(loop.snapshot().state).toBe('idle');
      expect(loop.snapshot().hasPendingRequests).toBe(false);
      const hold = loop.loop.tryAcquireHold('quiescence');
      expect(hold).toBeDefined();
      hold!.dispose();

      await fresh.restorePersisted();
      fresh.mockNextResponse({ type: 'text', text: 'first answer' });
      await fresh.rpc.prompt({ input: [{ type: 'text', text: 'first question' }] });
      await fresh.untilTurnEnd();
      expect(fresh.llmCalls).toHaveLength(1);
      expect(JSON.stringify(fresh.llmCalls[0])).toContain('unstarted-note');
      expect(JSON.stringify(fresh.llmCalls[0])).toContain('first question');
    } finally {
      await fresh.dispose();
    }
  });

  it('allows continueTurn after cancellation with a parked reminder and delivers it on the continued turn', async () => {
    const loop = ctx.get(IAgentLoopService);
    const core = coreLoopOf(loop);
    const entered = createControlledPromise<void>();
    const subscription = holdFirstStepUntilAbort(loop, entered);
    try {
      const first = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'stream until cancelled' }] },
        meta: { tracked: true, promptId: 'p_cancel', origin: { kind: 'user' } },
      }));
      await entered;
      expect(loop.cancel({ turnId: 0 })).toBe(true);
      expect(await loop.promptHandle(first.id)!.completion).toMatchObject({ state: 'cancelled' });
      expect(core.state.held).toBe(true);

      loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>after-cancel-note</system-reminder>' }] });
      expect(core.state.inbox.remind).toHaveLength(1);
      expect(loop.snapshot().hasPendingRequests).toBe(false);
      const hold = loop.loop.tryAcquireHold('quiescence');
      expect(hold).toBeDefined();
      hold!.dispose();

      ctx.mockNextResponse({ type: 'text', text: 'resumed after cancel' });
      expect(() => { loop.continueTurn(); }).not.toThrow();
      await loop.settled();
      expect(ctx.llmCalls).toHaveLength(1);
      expect(JSON.stringify(ctx.llmCalls[0])).toContain('after-cancel-note');
    } finally {
      subscription.dispose();
    }
  });

  it('cancels a starting prompt when cancelled without a target', async () => {
    const loop = ctx.get(IAgentLoopService);
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const firstPrompt = 'Cancel this prompt.';
    const nextPrompt = 'Keep this prompt.';
    let hookSignal: AbortSignal | undefined;
    const hook = holdPromptSubmission(loop, firstPrompt, entered, release, (signal) => {
      hookSignal = signal;
    });
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    try {
      const starting = submitPromptTurn(loop, {
        role: 'user',
        content: [{ type: 'text', text: firstPrompt }],
        attributes: { promptId: 'starting-prompt', origin: { kind: 'user' } },
      }).turn;
      await entered;
      expect(loop.cancel()).toBe(true);
      expect(hookSignal?.aborted).toBe(true);
      release.resolve();
      expect(await starting.result).toMatchObject({ type: 'cancelled' });
      expect(await loop.promptHandle('starting-prompt')!.completion).toMatchObject({ state: 'cancelled' });

      const next = submitPromptTurn(loop, createPromptMessage(nextPrompt)).turn;
      expect(await next.result).toMatchObject({ type: 'completed' });
      expect(ctx.llmCalls.map(lastUserText)).toEqual([nextPrompt]);
    } finally {
      release.resolve();
      hook.dispose();
    }
  });

  it('cancels the first queued prompt when cancelled without a target', async () => {
    const loop = ctx.get(IAgentLoopService);
    const hold = loop.loop.tryAcquireHold('quiescence');
    expect(hold).toBeDefined();
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    try {
      const queued = submitPromptTurn(loop, {
        role: 'user',
        content: [{ type: 'text', text: 'Cancel this prompt.' }],
        attributes: { promptId: 'queued-first', origin: { kind: 'user' } },
      }).turn;
      expect(loop.snapshot().queue).toHaveLength(1);

      expect(loop.cancel()).toBe(true);
      expect(await queued.result).toMatchObject({ type: 'cancelled' });
      expect(await loop.promptHandle('queued-first')!.completion).toMatchObject({ state: 'cancelled' });

      const next = submitPromptTurn(loop, createPromptMessage('Keep this prompt.')).turn;
      hold?.dispose();
      expect(await next.result).toMatchObject({ type: 'completed' });
      expect(ctx.llmCalls.map(lastUserText)).toEqual(['Keep this prompt.']);
    } finally {
      hold?.dispose();
    }
  });

  it('cancels a client prompt admitted after a targetless cancel during metadata update', async () => {
    const loop = ctx.get(IAgentLoopService);
    const metadata = ctx.get(ISessionMetadata);
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const gates: Array<Promise<void> | undefined> = [release];
    const update = spyOn(metadata, 'applyPromptMetadata').mockImplementation(async () => {
      entered.resolve();
      await gates.shift();
      return false;
    });
    try {
      const launching = loop.submit({
        input: [{ type: 'text', text: 'Cancel this prompt.' }],
        promptId: 'admitting-prompt',
      });
      await entered;

      expect(loop.cancel()).toBe(true);
      release.resolve();
      expect(await launching).toBeUndefined();
      expect(await loop.promptHandle('admitting-prompt')!.completion).toMatchObject({ state: 'cancelled' });

      ctx.mockNextResponse({ type: 'text', text: 'kept' });
      const next = loop.submit({
        input: [{ type: 'text', text: 'Keep this prompt.' }],
        promptId: 'next-prompt',
      });
      expect(await next).toMatchObject({ turn_id: expect.any(Number) });
      expect(await loop.promptHandle('next-prompt')!.completion).toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls.map(lastUserText)).toEqual(['Keep this prompt.']);
    } finally {
      release.resolve();
      update.mockRestore();
    }
  });

  it('stops only the active turn when cancelled without a target and keeps queued prompts', async () => {
    const loop = ctx.get(IAgentLoopService);
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const hook = holdFirstStepUntilRelease(loop, entered, release);
    ctx.mockNextResponse({ type: 'text', text: 'Active reply.' });
    ctx.mockNextResponse({ type: 'text', text: 'Queued reply.' });
    try {
      const active = submitPromptTurn(loop, createPromptMessage('Start the active turn.')).turn;
      await entered;
      const queuedHandle = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'Run the queued turn.' }] },
        meta: { promptId: 'queued-prompt', origin: { kind: 'user' } },
      }));

      expect(loop.cancel()).toBe(true);
      release.resolve();
      expect(await active.result).toMatchObject({ type: 'cancelled' });
      expect(await loop.promptHandle(queuedHandle.id)!.completion).toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls).toHaveLength(1);
      expect(lastUserText(ctx.llmCalls[0]!)).toContain('Run the queued turn.');
    } finally {
      release.resolve();
      hook.dispose();
    }
  });

  it('returns false for a targetless cancel while idle', async () => {
    const loop = ctx.get(IAgentLoopService);
    expect(loop.cancel()).toBe(false);
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    const turn = submitPromptTurn(loop, createPromptMessage('Keep this prompt.')).turn;
    expect(await turn.result).toMatchObject({ type: 'completed' });
    expect(ctx.llmCalls.map(lastUserText)).toEqual(['Keep this prompt.']);
  });

  it('grants quiescence after a gate-blocked prompt with a parked reminder and delivers it on the next prompt', async () => {
    const loop = ctx.get(IAgentLoopService);
    const gate = blockPromptGate(loop, 'BLOCK_ME');
    try {
      const blocked = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'BLOCK_ME' }] },
        meta: { promptId: 'p_blocked', origin: { kind: 'user' } },
      }));
      expect(await loop.promptHandle(blocked.id)!.completion).toMatchObject({ state: 'blocked' });
      await loop.settled();
      expect(ctx.llmCalls).toHaveLength(0);

      loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>after-block-note</system-reminder>' }] });
      expect(loop.snapshot().hasPendingRequests).toBe(false);
      const hold = loop.loop.tryAcquireHold('quiescence');
      expect(hold).toBeDefined();
      hold!.dispose();

      ctx.mockNextResponse({ type: 'text', text: 'after gate' });
      const after = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'normal question' }] },
        meta: { promptId: 'p_after', origin: { kind: 'user' } },
      }));
      expect(await loop.promptHandle(after.id)!.completion).toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls).toHaveLength(1);
      expect(JSON.stringify(ctx.llmCalls[0])).toContain('after-block-note');
    } finally {
      gate.dispose();
    }
  });

  it('rejects quiescence for queued normal and unheld notify triggers while granting it for parked prompt-only notifications', async () => {
    const loop = ctx.get(IAgentLoopService);
    loop.loop.start();
    ctx.mockNextResponse({ type: 'text', text: 'queued reply' });
    ctx.mockNextResponse({ type: 'text', text: 'after gated notify' });
    ctx.mockNextResponse({ type: 'text', text: 'after parked notify' });

    const hold = loop.loop.tryAcquireHold('quiescence');
    expect(hold).toBeDefined();
    const submitted = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'queued while held' }] },
      meta: { promptId: 'p_held', origin: { kind: 'user' } },
    }));
    expect(loop.snapshot().state).toBe('idle');
    expect(loop.snapshot().hasPendingRequests).toBe(true);
    expect(loop.loop.tryAcquireHold('quiescence')).toBeUndefined();
    hold!.dispose();
    expect(await loop.promptHandle(submitted.id)!.completion).toMatchObject({ state: 'completed' });
    expect(ctx.llmCalls).toHaveLength(1);

    const gate = loop.loop.acquireGate()!;
    loop.notify({
      role: 'user',
      content: [{ type: 'text', text: 'gated active notify' }],
      attributes: { promptId: 'n_gated' },
    });
    await loop.loop.waitForIdle();
    expect(loop.loop.state.held).toBe(false);
    expect(loop.loop.tryAcquireHold('quiescence')).toBeUndefined();
    gate.dispose();
    expect(await loop.promptHandle('n_gated')!.completion).toMatchObject({ state: 'completed' });
    expect(ctx.llmCalls).toHaveLength(2);

    loop.loop.recordNotification({
      role: 'user',
      content: [{ type: 'text', text: 'parked notify trigger' }],
      attributes: { promptId: 'n_parked' },
    });
    await loop.loop.waitForIdle();
    expect(loop.loop.state.held).toBe(true);
    expect(loop.snapshot().hasPendingRequests).toBe(true);
    const parkedHold = loop.loop.tryAcquireHold('quiescence');
    expect(parkedHold).toBeDefined();
    parkedHold!.dispose();
    expect(loop.loop.state.held).toBe(true);
    expect(loop.loop.state.inbox.notify).toHaveLength(1);

    loop.notify({
      role: 'user',
      content: [{ type: 'text', text: 'wake after parked notify' }],
      attributes: { promptId: 'n_wake' },
    });
    expect(await loop.promptHandle('n_wake')!.completion).toMatchObject({ state: 'completed' });
    await loop.settled();
    expect(ctx.llmCalls).toHaveLength(3);
  });

  it('persists non-held reminders to wire before settled resolves', async () => {
    const loop = ctx.get(IAgentLoopService);
    ctx.mockNextResponse({ type: 'text', text: 'turn one' });
    ctx.mockNextResponse({ type: 'text', text: 'turn two' });
    const first = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'first turn' }] },
      meta: { promptId: 'p_one', origin: { kind: 'user' } },
    }));
    expect(await loop.promptHandle(first.id)!.completion).toMatchObject({ state: 'completed' });

    loop.remind({ role: 'user', content: [{ type: 'text', text: '<system-reminder>unheld-flush-note</system-reminder>' }] });
    await loop.settled();
    expect(JSON.stringify(loop.rawHistory())).toContain('unheld-flush-note');
    const wireBeforeNext = await ctx.persistedWireRecords();
    expect(hasUnheldFlushRecord(wireBeforeNext, 'unheld-flush-note')).toBe(true);

    const second = loop.submit(loopUserEntry({
      message: { role: 'user', content: [{ type: 'text', text: 'second turn' }] },
      meta: { promptId: 'p_two', origin: { kind: 'user' } },
    }));
    expect(await loop.promptHandle(second.id)!.completion).toMatchObject({ state: 'completed' });
    expect(JSON.stringify(ctx.llmCalls[1])).toContain('unheld-flush-note');
  });

  it('publishes streaming and committed turn.ended events while wire appends are held, then persists in order on release', async () => {
    const loop = ctx.get(IAgentLoopService);
    const wire = ctx.get(IWireService);
    const bus = ctx.get(IEventBus);

    const published: string[] = [];
    let notifyTurnEnded: () => void = () => {};
    const committedTurnEnded = new Promise<void>((resolve) => {
      notifyTurnEnded = resolve;
    });
    trackTurnEvents(bus, published, notifyTurnEnded);

    const heldWrites: Array<() => void> = [];
    const gate = { gating: true };
    const originalAppendRecord = gateWireAppends(wire, heldWrites, gate);

    try {
      ctx.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'immediate passthrough reply' }],
        usage: { inputOther: 48, output: 10 },
      });
      loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'check passthrough under held wire' }] },
        meta: { promptId: 'p_delay', origin: { kind: 'user' } },
      }));
      await committedTurnEnded;

      expect(published).toContain('llm.delta.part');
      expect(published.filter((type) => type === 'turn.ended')).toHaveLength(1);
      expect(published.indexOf('llm.delta.part')).toBeLessThan(published.indexOf('turn.ended'));
      expect(heldWrites.length).toBeGreaterThan(0);
      const persistedDuringHold = await ctx.persistedWireRecords();
      expect(persistedDuringHold.some((record) => record.type === 'turn.ended')).toBe(false);
    } finally {
      gate.gating = false;
      wire.appendRecord = originalAppendRecord;
      for (const write of heldWrites.splice(0)) write();
    }

    expect(await loop.promptHandle('p_delay')!.completion).toMatchObject({ state: 'completed' });
    await loop.settled();
    await ctx.wire.flush();
    const persisted = await ctx.persistedWireRecords();
    const types = persisted.map((record) => record.type);
    expect(types).toContain('turn.ended');
    expect(types.indexOf('turn.ended')).toBeLessThan(types.indexOf('prompt.completed'));
    expect(published.filter((type) => type === 'turn.ended')).toHaveLength(1);
  });

  it('quiesceAndClose cancels queued and active turns and converges hung turns without negative timeouts', async () => {
    const loop = ctx.get(IAgentLoopService);
    const bus = ctx.get(IEventBus);
    const aborted: string[] = [];
    bus.subscribe(PromptAborted, (event) => aborted.push(event.promptId));
    const delays: number[] = [];
    const timerSpy = recordTimeoutDelays(delays);
    const entered = createControlledPromise<void>();
    const release = createControlledPromise<void>();
    const hook = loop.hooks.onWillBeginStep.register('hold-close-active', async (_hookCtx, next) => {
      entered.resolve();
      await release;
      await next();
    });
    try {
      const active = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'active' }] },
        meta: { promptId: 'p_active', origin: { kind: 'user' } },
      }));
      await entered;
      const queued = loop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'queued' }] },
        meta: { promptId: 'p_queued', origin: { kind: 'user' } },
      }));
      await loop.quiesceAndClose({ reason: abortError('Agent removed'), timeoutMs: 1_000 });
      expect(await loop.promptHandle(active.id)!.completion).toMatchObject({ state: 'cancelled' });
      expect(await loop.promptHandle(queued.id)!.completion).toMatchObject({ state: 'cancelled' });
      expect(aborted).toEqual(['p_queued', 'p_active']);
      expect(await ctx.persistedWireRecords()).toContainEqual(
        expect.objectContaining({ type: 'turn.cancel', target: 'active', turnId: 0 }),
      );
      expect(() => loop.submit({ role: 'user', content: [{ type: 'text', text: 'late' }] })).toThrow();
      expect(delays.every((delay) => delay >= 0)).toBe(true);

      const hung = createTestAgent();
      try {
        await hung.open();
        await hung.restorePersisted();
        const hungLoop = hung.get(IAgentLoopService);
        hungLoop.hooks.onWillBeginStep.register('hang-forever', () => new Promise(() => {}));
        hungLoop.submit(loopUserEntry({
          message: { role: 'user', content: [{ type: 'text', text: 'hung' }] },
          meta: { promptId: 'p_hung', origin: { kind: 'user' } },
        }));
        await waitForAssertion(() => {
          expect(hungLoop.snapshot().state).toBe('running');
        });
        const started = Date.now();
        await hungLoop.quiesceAndClose({ reason: abortError('Agent removed'), timeoutMs: 20 });
        expect(Date.now() - started).toBeLessThan(1_500);
        expect(delays.every((delay) => delay >= 0)).toBe(true);
      } finally {
        await hung.dispose();
      }
    } finally {
      release.resolve();
      hook.dispose();
      timerSpy.mockRestore();
    }
  });
});


function blockPromptGate(loop: IAgentLoopService, text: string) {
  return loop.hooks.onBeforeSubmitPrompt.register('block-gate', async (hookCtx, next) => {
    if (hookCtx.promptMessage.content.some((part) => part.type === 'text' && part.text.includes(text))) {
      hookCtx.block = true;
      return;
    }
    await next();
  });
}

function hasUnheldFlushRecord(records: readonly Record<string, unknown>[], needle: string): boolean {
  return records.some((record) =>
    record['type'] === 'context.append_message' && JSON.stringify(record).includes(needle)
  );
}

function trackTurnEvents(
  bus: { subscribe(token: typeof CoreLoopEvent, handler: (envelope: CoreLoopEvent) => void): unknown },
  published: string[],
  onTurnEnded: () => void,
): void {
  bus.subscribe(CoreLoopEvent, (envelope) => {
    published.push(envelope.event.type);
    if (envelope.event.type === 'turn.ended') onTurnEnded();
  });
}

function gateWireAppends(
  wire: IWireService,
  heldWrites: Array<() => void>,
  gate: { gating: boolean },
): IWireService['appendRecord'] {
  const original = wire.appendRecord.bind(wire);
  wire.appendRecord = (record, dehydrate) => {
    if (!gate.gating) {
      original(record, dehydrate);
      return;
    }
    heldWrites.push(() => {
      original(record, dehydrate);
    });
  };
  return original;
}

function recordTimeoutDelays(delays: number[]) {
  const originalSetTimeout = globalThis.setTimeout;
  return spyOn(globalThis, 'setTimeout').mockImplementation(((handler: (...args: never[]) => void, timeout?: number, ...args: never[]) => {
    if (typeof timeout === 'number') delays.push(timeout);
    return originalSetTimeout(handler, timeout, ...args);
  }) as unknown as typeof setTimeout);
}
