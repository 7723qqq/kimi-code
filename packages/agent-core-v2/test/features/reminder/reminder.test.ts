import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { contextMemoryKey } from '#/agent/contextMemory/contextOps';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentToolSelectAnnouncementsService } from '#/features/toolSelect/toolSelectAnnouncements';
import { IEventBus } from '#/app/event/eventBus';
import { IFeatureManager } from '#/app/feature/featureManager';
import { resolveReminderCadence } from '#/features/reminder/reminderCadence';
import { IAgentReminderService } from '#/features/reminder/reminderService';

import { runWillBeginStepHooks, type StubLoop } from '../../agent/loop/stubs';
import { createTestAgent, openTestAgent, type TestAgentContext } from '../../harness';

function userMessage(text: string): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text }],
    toolCalls: [],
    origin: { kind: 'user' },
  };
}

function compactionSummary(text: string): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text }],
    toolCalls: [],
    origin: { kind: 'compaction_summary' },
  };
}

function assistantMessage(text: string): ContextMessage {
  return { role: 'assistant', content: [{ type: 'text', text }], toolCalls: [] };
}

function injectionMessage(turnsSinceFull: number): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text: 'mode reminder' }],
    toolCalls: [],
    origin: { kind: 'injection', variant: 'mode', disclosure: { turnsSinceFull } },
  };
}

function cadenceInput(
  history: readonly ContextMessage[],
  lastInjectedAt: number | null,
  turnsSinceFull: number,
  refreshOnUserMessage: 'any' | 'after_assistant' = 'any',
) {
  return {
    history,
    lastInjectedAt,
    turnsSinceFull,
    sparseAfterTurns: 2,
    fullAfterTurns: 5,
    refreshOnUserMessage,
  } as const;
}

describe('resolveReminderCadence', () => {
  it('accumulates full-refresh turns across sparse reminders', () => {
    const history = [
      injectionMessage(0),
      assistantMessage('assistant one'),
      assistantMessage('assistant two'),
    ];
    const sparseAtTwo = resolveReminderCadence(cadenceInput(history, 0, 0));
    expect(sparseAtTwo).toEqual({ variant: 'sparse', turnsSinceFull: 2 });

    history.push(
      injectionMessage(sparseAtTwo.turnsSinceFull),
      assistantMessage('assistant three'),
      assistantMessage('assistant four'),
    );
    const sparseAtFour = resolveReminderCadence(
      cadenceInput(history, 3, sparseAtTwo.turnsSinceFull),
    );
    expect(sparseAtFour).toEqual({ variant: 'sparse', turnsSinceFull: 4 });

    history.push(injectionMessage(sparseAtFour.turnsSinceFull), assistantMessage('assistant five'));
    expect(resolveReminderCadence(cadenceInput(history, 6, sparseAtFour.turnsSinceFull))).toEqual({
      variant: 'full',
      turnsSinceFull: 0,
    });
  });

  it('starts a full cycle when no previous injection survives compaction', () => {
    expect(resolveReminderCadence(cadenceInput([compactionSummary('summary')], null, 4))).toEqual({
      variant: 'full',
      turnsSinceFull: 0,
    });
  });

  it('applies the configured user-message refresh policy and ignores injected user messages', () => {
    const history = [injectionMessage(0), userMessage('next task')];
    expect(resolveReminderCadence(cadenceInput(history, 0, 0, 'any')).variant).toBe('full');
    expect(
      resolveReminderCadence(cadenceInput(history, 0, 0, 'after_assistant')).variant,
    ).toBeNull();

    history.splice(1, 0, assistantMessage('assistant one'));
    expect(resolveReminderCadence(cadenceInput(history, 0, 0, 'after_assistant')).variant).toBe(
      'full',
    );
    const injectedOnly = [
      injectionMessage(0),
      assistantMessage('assistant one'),
      injectionMessage(0),
    ];
    expect(resolveReminderCadence(cadenceInput(injectedOnly, 0, 0, 'any')).variant).toBeNull();
  });
});

function lastText(context: IAgentContextMemoryService): string | undefined {
  const message = context.get().at(-1);
  const part = message?.content[0];
  return part?.type === 'text' ? part.text : undefined;
}

describe('AgentReminderService', () => {
  let ctx: TestAgentContext;
  let reminder: IAgentReminderService;
  let context: IAgentContextMemoryService;
  let loop: StubLoop;

  beforeEach(async () => {
    ctx = createTestAgent({ initialConfig: { experimental: { tool_select: false } } });
    await ctx.open();
    context = ctx.get(IAgentContextMemoryService);
    loop = ctx.get(IAgentLoopService) as StubLoop;
    await ctx.restorePersisted();
    ctx.get(IAgentToolSelectAnnouncementsService).dispose();
    reminder = ctx.get(IAgentReminderService);
  });

  afterEach(async () => {
    await ctx.dispose();
  });

  async function runInjectionStep(firstStepOfTurn = false): Promise<void> {
    await runWillBeginStepHooks(loop, firstStepOfTurn);
  }

  function spliceContext(
    start: number,
    deleteCount: number,
    inserted: readonly ContextMessage[],
  ): void {
    const backing = [...ctx.agentState.get(contextMemoryKey)];
    backing.splice(start, deleteCount, ...inserted);
    ctx.agentState.set(contextMemoryKey, backing);
    ctx.get(IEventBus).publish(
      new ContextSpliced({
        agentId: 'main',
        start,
        deleteCount,
        messages: [...inserted],
      }),
      ctx.agentContext,
    );
  }

  it('registers providers and appends injection messages with the provider variant', async () => {
    const seen: Array<number | null> = [];

    reminder.register('recording_test', ({ lastInjectedAt }) => {
      seen.push(lastInjectedAt);
      return 'recorded reminder';
    });

    await runInjectionStep();

    expect(seen).toEqual([null]);
    expect(lastText(context)).toContain('<system-reminder>');
    expect(lastText(context)).toContain('recorded reminder');
    expect(context.get().at(-1)?.origin).toEqual({
      kind: 'injection',
      variant: 'recording_test',
    });
  });

  it('persists provider disclosure metadata on the injected message origin', async () => {
    reminder.register('date_test', () => ({
      content: 'date reminder',
      disclosure: {
        kind: 'date',
        renderGeneration: 4,
        localDate: '2026-07-29',
        timeZone: 'Asia/Shanghai',
      },
    }));

    await runInjectionStep();

    expect(context.get().at(-1)?.origin).toEqual({
      kind: 'injection',
      variant: 'date_test',
      disclosure: {
        kind: 'date',
        renderGeneration: 4,
        localDate: '2026-07-29',
        timeZone: 'Asia/Shanghai',
      },
    });
  });

  it('appends provider content parts verbatim without system-reminder wrapping', async () => {
    reminder.register('media_test', () => [
      { type: 'text', text: 'caption' },
      { type: 'image_url', imageUrl: { url: 'https://example.com/a.png' } },
    ]);

    await runInjectionStep();

    const message = context.get().at(-1);
    expect(message?.content).toEqual([
      { type: 'text', text: 'caption' },
      { type: 'image_url', imageUrl: { url: 'https://example.com/a.png' } },
    ]);
    expect(message?.origin).toEqual({ kind: 'injection', variant: 'media_test' });
  });

  it('skips injection when the provider returns an empty content array', async () => {
    reminder.register('empty_test', () => []);

    await runInjectionStep();

    expect(context.get()).toHaveLength(0);
  });

  it('passes the previous injection index back to the provider', async () => {
    const seen: Array<number | null> = [];

    reminder.register('recording_test', ({ lastInjectedAt }) => {
      seen.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder' : undefined;
    });

    await runInjectionStep();
    await runInjectionStep();

    expect(seen).toEqual([null, 0]);
    expect(context.get()).toHaveLength(1);
  });

  it('defers registered providers to the next step', async () => {
    let calls = 0;
    reminder.register('target', () => {
      calls++;
      return 'target reminder';
    });

    expect(calls).toBe(0);
    expect(context.get()).toHaveLength(0);

    await runInjectionStep();

    expect(calls).toBe(1);
    expect(context.get()).toHaveLength(1);
    expect(context.get()[0]?.origin).toEqual({ kind: 'injection', variant: 'target' });
  });

  it('exposes all live injection positions alongside the newest one', async () => {
    const seen: Array<readonly number[]> = [];

    reminder.register('recording_test', ({ injectedPositions, lastInjectedAt }) => {
      seen.push(injectedPositions);
      expect(lastInjectedAt).toBe(injectedPositions.at(-1) ?? null);
      return seen.length <= 2 ? 'recorded reminder' : undefined;
    });

    await runInjectionStep();
    spliceContext(1, 0, [userMessage('between reminders')]);
    await runInjectionStep();
    await runInjectionStep();

    expect(seen).toEqual([[], [0], [0, 2]]);
  });

  it('falls back to the previous surviving copy when the newest injection is deleted', async () => {
    const seen: Array<number | null> = [];

    reminder.register('recording_test', ({ lastInjectedAt }) => {
      seen.push(lastInjectedAt);
      return seen.length <= 2 ? 'recorded reminder' : undefined;
    });

    await runInjectionStep();
    spliceContext(1, 0, [userMessage('between reminders')]);
    await runInjectionStep();
    spliceContext(2, 1, []);
    await runInjectionStep();

    expect(seen).toEqual([null, 0, 0]);
    expect(context.get().map((message) => message.origin?.kind)).toEqual(['injection', 'user']);
  });

  it('resets every stored injection index after context clear', async () => {
    const seenA: Array<number | null> = [];
    const seenB: Array<number | null> = [];

    reminder.register('recording_a', ({ lastInjectedAt }) => {
      seenA.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder A' : undefined;
    });
    reminder.register('recording_b', ({ lastInjectedAt }) => {
      seenB.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder B' : undefined;
    });

    await runInjectionStep();
    spliceContext(0, context.get().length, []);
    await runInjectionStep();

    expect(seenA).toEqual([null, null]);
    expect(seenB).toEqual([null, null]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'injection', variant: 'recording_a' },
      { kind: 'injection', variant: 'recording_b' },
    ]);
  });

  it('re-injects at the next step after compaction swallows the reminder', async () => {
    const seen: Array<number | null> = [];

    context.append(userMessage('before reminder'));
    reminder.register('recording_test', ({ lastInjectedAt }) => {
      seen.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder' : undefined;
    });

    await runInjectionStep();
    spliceContext(0, 2, [compactionSummary('Compacted summary.')]);
    await runInjectionStep();

    expect(seen).toEqual([null, null]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'compaction_summary' },
      { kind: 'injection', variant: 'recording_test' },
    ]);
  });

  it('re-injects only the variant dropped by compaction while keeping the surviving variant single-copy', async () => {
    const seenKept: Array<number | null> = [];
    const seenDropped: Array<number | null> = [];
    reminder.register('kept_variant', ({ lastInjectedAt }) => {
      seenKept.push(lastInjectedAt);
      return lastInjectedAt === null ? 'kept reminder' : undefined;
    });
    reminder.register('dropped_variant', ({ lastInjectedAt }) => {
      seenDropped.push(lastInjectedAt);
      return lastInjectedAt === null ? 'dropped reminder' : undefined;
    });

    const hasVariant = (message: ContextMessage, variant: string): boolean =>
      message.origin?.kind === 'injection' && message.origin.variant === variant;

    await runInjectionStep();
    const keptMessage = context.get().find((message) => hasVariant(message, 'kept_variant'));
    expect(keptMessage).toBeDefined();
    spliceContext(0, context.get().length, [compactionSummary('Compacted summary.'), keptMessage!]);
    await runInjectionStep();

    expect(seenKept).toEqual([null, 1]);
    expect(seenDropped).toEqual([null, null]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'compaction_summary' },
      { kind: 'injection', variant: 'kept_variant' },
      { kind: 'injection', variant: 'dropped_variant' },
    ]);
    expect(context.get().filter((message) => hasVariant(message, 'kept_variant'))).toHaveLength(1);
    expect(context.get().filter((message) => hasVariant(message, 'dropped_variant'))).toHaveLength(1);
  });

  it('keeps every injection index aligned after compaction preserves injected messages', async () => {
    const seenA: Array<number | null> = [];
    const seenB: Array<number | null> = [];

    context.append(userMessage('old request'), userMessage('old follow-up'));
    reminder.register('recording_a', ({ lastInjectedAt }) => {
      seenA.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder A' : undefined;
    });
    reminder.register('recording_b', ({ lastInjectedAt }) => {
      seenB.push(lastInjectedAt);
      return lastInjectedAt === null ? 'recorded reminder B' : undefined;
    });

    await runInjectionStep();
    spliceContext(0, 2, [compactionSummary('Compacted summary.')]);
    await runInjectionStep();

    expect(seenA).toEqual([null, 1]);
    expect(seenB).toEqual([null, 2]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'compaction_summary' },
      { kind: 'injection', variant: 'recording_a' },
      { kind: 'injection', variant: 'recording_b' },
    ]);
  });

  it('re-arms per-turn providers at the first step after a compaction splice', async () => {
    const seen: boolean[] = [];
    reminder.register('per_turn_test', ({ isNewTurn }) => {
      seen.push(isNewTurn);
      return isNewTurn ? 'per-turn reminder' : undefined;
    });

    await runInjectionStep(true);
    await runInjectionStep();
    spliceContext(0, 1, [compactionSummary('Compacted summary.')]);
    await runInjectionStep();

    expect(seen).toEqual([true, false, true]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'compaction_summary' },
      { kind: 'injection', variant: 'per_turn_test' },
    ]);
  });

  it('does not re-arm the new-turn flag for non-compaction splices', async () => {
    const seen: boolean[] = [];
    reminder.register('per_turn_test', ({ isNewTurn }) => {
      seen.push(isNewTurn);
      return undefined;
    });

    await runInjectionStep(true);
    spliceContext(0, 0, [userMessage('between steps')]);
    await runInjectionStep();

    expect(seen).toEqual([true, false]);
  });

  it('re-reconciles within the same step when compaction lands inside the step hook chain', async () => {
    const seen: boolean[] = [];
    reminder.register('per_turn_test', ({ isNewTurn }) => {
      seen.push(isNewTurn);
      return isNewTurn ? 'per-turn reminder' : undefined;
    });
    loop.hooks.onWillBeginStep.register('test-compaction', async (_ctx, next) => {
      spliceContext(0, 1, [compactionSummary('Compacted summary.')]);
      await next();
    });

    await runInjectionStep(true);

    expect(seen).toEqual([true, true]);
    expect(context.get().map((message) => message.origin)).toEqual([
      { kind: 'compaction_summary' },
      { kind: 'injection', variant: 'per_turn_test' },
    ]);
  });

  it('appends tagged raw messages verbatim with the injection origin stamped', async () => {
    reminder.register('schema_test', () => ({
      message: {
        role: 'system',
        content: [],
        tools: [{ name: 'TestTool', description: 'test tool', parameters: { type: 'object' } }],
      },
    }));

    await runInjectionStep();

    const message = context.get().at(-1);
    expect(message?.role).toBe('system');
    expect(message?.tools).toEqual([
      { name: 'TestTool', description: 'test tool', parameters: { type: 'object' } },
    ]);
    expect(message?.origin).toEqual({ kind: 'injection', variant: 'schema_test' });
  });

  it('stamps the disclosure on tagged raw messages returned through the result wrapper', async () => {
    reminder.register('schema_test', () => ({
      content: { message: { role: 'user', content: [{ type: 'text', text: 'raw' }] } },
      disclosure: { kind: 'test_receipt', id: 'r1' },
    }));

    await runInjectionStep();

    expect(context.get().at(-1)?.origin).toEqual({
      kind: 'injection',
      variant: 'schema_test',
      disclosure: { kind: 'test_receipt', id: 'r1' },
    });
  });

  it('skips tagged raw messages with neither content nor tools', async () => {
    reminder.register('empty_raw_test', () => ({ message: { role: 'system', content: [] } }));

    await runInjectionStep();

    expect(context.get()).toHaveLength(0);
  });

  it('skips a throwing step provider and still runs the rest', async () => {
    reminder.register('step_throwing', () => {
      throw new Error('boom');
    });
    reminder.register('step_surviving', () => 'surviving reminder');

    await runInjectionStep();

    expect(context.get()).toHaveLength(1);
    expect(lastText(context)).toContain('surviving reminder');
  });

  it('skips a rejecting step provider and still runs the rest', async () => {
    reminder.register('step_rejecting', () => Promise.reject(new Error('boom')));
    reminder.register('step_surviving', () => 'surviving reminder');

    await runInjectionStep();

    expect(context.get()).toHaveLength(1);
    expect(lastText(context)).toContain('surviving reminder');
  });

  it('installs effects only after restore and only once', async () => {
    const local = await openTestAgent();
    const localLoop = local.get(IAgentLoopService) as StubLoop;
    const localReminder = local.get(IAgentReminderService);
    let calls = 0;
    localReminder.register('restore_test', () => {
      calls += 1;
      return undefined;
    });

    await runWillBeginStepHooks(localLoop, false);
    expect(calls).toBe(0);

    await local.restorePersisted();
    await runWillBeginStepHooks(localLoop, false);
    expect(calls).toBe(1);

    await local.dispose();
    await runWillBeginStepHooks(localLoop, false);
    expect(calls).toBe(1);
  });

  it('cleans the registry and hook when the feature is withdrawn', async () => {
    let calls = 0;
    reminder.register('withdraw_test', () => {
      calls += 1;
      return undefined;
    });
    await runInjectionStep();
    expect(calls).toBe(1);

    await ctx.get(IFeatureManager).unprovideUnit('reminder');
    await runInjectionStep();

    expect(calls).toBe(1);
    expect(() => ctx.get(IAgentReminderService)).toThrow("unknown service 'agentReminderService'");
  });

  it('orders ambient disclosures, passive context, mode reminders, and tail anchors deterministically', async () => {
    reminder.register('goal_tail', () => 'tail anchor');
    reminder.register('plan_mode', () => 'plan reminder');
    reminder.register('knowledge', () => 'knowledge reminder');
    reminder.register('date_change', () => 'date reminder');

    await runInjectionStep();

    const expected = new Set(['date_change', 'knowledge', 'plan_mode', 'goal_tail']);
    const variants = context
      .get()
      .map((message) => (message.origin?.kind === 'injection' ? message.origin.variant : undefined))
      .filter((variant): variant is string => variant !== undefined && expected.has(variant));
    expect(variants).toEqual(['date_change', 'knowledge', 'plan_mode', 'goal_tail']);
  });
});
