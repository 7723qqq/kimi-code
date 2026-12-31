import { describe, expect, it } from 'bun:test';

import type { ILogService } from '#/_base/log/log';
import type { ContextMessage } from '#/agent/contextMemory/types';
import type { IAgentLoopService } from '#/agent/loop/loop';
import { TurnCancel } from '#/agent/loop/turnOps';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { IAgentStateService } from '#/agent/state/agentState';
import type { Event2 } from '#/app/event/event2';
import { AgentInterruptionReminderService } from '#/features/interruptionReminder/interruptionReminderService';
import {
  INTERRUPTION_REMINDER_VARIANT,
  InterruptionCancellationRequested,
  InterruptionReminderRecorded,
} from '#/features/interruptionReminder/interruptionReminderOps';
import type { IEventDispatcher } from '#/state/eventDispatcher';

interface Harness {
  readonly service: AgentInterruptionReminderService;
  readonly dispatched: Event2<any>[];
  readonly reminders: { content: readonly { type: string; text?: string }[]; variant?: string }[];
  readonly warnings: string[];
  cancelled(event: { readonly turnId?: number; readonly target?: 'active' | 'queued'; readonly reason?: 'user_cancelled' | 'aborted' }): void;
}

function createHarness(history: readonly ContextMessage[] = []): Harness {
  const dispatched: Event2<any>[] = [];
  const reminders: { content: readonly { type: string; text?: string }[]; variant?: string }[] = [];
  const warnings: string[] = [];
  let turnCancelHandler: ((event: TurnCancel) => void) | undefined;

  const context = { get: () => history } as unknown as { get(): readonly ContextMessage[] };
  const loop = {
    snapshot: () => ({ activeTurnId: 3 }),
    remind: (message: { content: readonly { type: string; text?: string }[]; attributes?: { origin?: { variant?: string } } }) => {
      reminders.push({ content: message.content, variant: message.attributes?.origin?.variant });
    },
  } as unknown as IAgentLoopService;
  const agentState = {
    contributeState: () => ({ dispose: () => {} }),
  } as unknown as IAgentStateService;
  const dispatcher = {
    _serviceBrand: undefined,
    dispatch: (event: Event2<any>) => {
      dispatched.push(event);
      return Promise.resolve();
    },
    onDidDispatch: (_cls: unknown, handler: unknown) => {
      turnCancelHandler = handler as (event: TurnCancel) => void;
      return { dispose: () => {} };
    },
  } as unknown as IEventDispatcher;
  const scope = {
    _serviceBrand: undefined,
    agentId: 'main',
    agentContext: {},
  } as unknown as IAgentScopeContext;
  const log = {
    _serviceBrand: undefined,
    level: 'info',
    setLevel: () => {},
    flush: () => Promise.resolve(),
    error: () => {},
    info: () => {},
    debug: () => {},
    child: () => log,
    warn: (message: string) => {
      warnings.push(message);
    },
  } as unknown as ILogService;

  const service = new AgentInterruptionReminderService(
    loop,
    context as never,
    agentState,
    dispatcher,
    scope,
    log,
  );

  return {
    service,
    dispatched,
    reminders,
    warnings,
    cancelled: (payload) => {
      turnCancelHandler?.(
        new TurnCancel({ agentId: 'main', ...payload }),
      );
    },
  };
}

describe('AgentInterruptionReminderService', () => {
  it('records the cancellation and queues the interruption reminder for the active turn', () => {
    const h = createHarness();

    h.cancelled({ turnId: 3, target: 'active', reason: 'user_cancelled' });

    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    expect(h.dispatched[0]).toMatchObject({ agentId: 'main', turnId: 3 });
    expect(h.dispatched[1]).toMatchObject({ agentId: 'main', turnId: 3 });
    expect(h.reminders).toHaveLength(1);
    expect(h.reminders[0]?.variant).toBe(INTERRUPTION_REMINDER_VARIANT);
    expect(h.reminders[0]?.content[0]?.text).toContain('interrupted by the user');
  });

  it('records the cancellation through the explicit cancellation entry point', () => {
    const h = createHarness();

    h.service.notifyUserCancellation(7, new Error('cancelled'));

    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    expect(h.dispatched[0]).toMatchObject({ agentId: 'main', turnId: 7 });
    expect(h.dispatched[1]).toMatchObject({ agentId: 'main', turnId: 7 });
    expect(h.reminders).toHaveLength(1);
  });

  it('records active user cancellation exactly once from TurnCancel', () => {
    const h = createHarness();

    h.cancelled({ turnId: 3, target: 'active', reason: 'user_cancelled' });
    h.cancelled({ turnId: 3, target: 'active', reason: 'user_cancelled' });

    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    expect(h.reminders).toHaveLength(1);
  });

  it('ignores TurnCancel for non-active targets and programmatic aborts', () => {
    const h = createHarness();

    h.cancelled({ turnId: 4, target: 'queued', reason: 'user_cancelled' });
    h.cancelled({ turnId: 5, target: 'active', reason: 'aborted' });

    expect(h.dispatched).toEqual([]);
    expect(h.reminders).toEqual([]);
  });
});
