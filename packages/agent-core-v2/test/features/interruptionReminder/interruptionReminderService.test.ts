import { describe, expect, it } from 'bun:test';

import type { ILogService } from '#/_base/log/log';
import { AgentInterruptionReminderService } from '#/features/interruptionReminder/interruptionReminderService';
import {
  INTERRUPTION_REMINDER_VARIANT,
  InterruptionCancellationRequested,
  InterruptionReminderRecorded,
} from '#/features/interruptionReminder/interruptionReminderOps';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { TurnCancel, TurnEnded } from '#/agent/loop/turnOps';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { IAgentStateService } from '#/agent/state/agentState';
import type { Event2 } from '#/app/event/event2';
import type { IEventBus } from '#/app/event/eventBus';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import type { IEventDispatcher } from '#/state/eventDispatcher';

interface Harness {
  readonly service: AgentInterruptionReminderService;
  readonly dispatched: Event2<any>[];
  readonly notifications: { content: string; variant?: string }[];
  readonly warnings: string[];
  cancelled(event: { readonly turnId?: number; readonly target?: 'active' | 'queued'; readonly reason?: 'user_cancelled' | 'aborted' }): void;
  ended(payload: {
    readonly reason: 'completed' | 'cancelled' | 'failed' | 'blocked';
    readonly interruptReason?: 'user_cancelled' | 'aborted';
  }): void;
}

function createHarness(history: readonly ContextMessage[] = []): Harness {
  const dispatched: Event2<any>[] = [];
  const notifications: { content: string; variant?: string }[] = [];
  const warnings: string[] = [];
  let turnEndedHandler: ((event: CoreLoopEvent) => void) | undefined;
  let turnCancelHandler: ((event: TurnCancel) => void) | undefined;

  const eventBus = {
    _serviceBrand: undefined,
    publish: () => {},
    subscribe: (_type: unknown, handler: unknown) => {
      turnEndedHandler = handler as (event: CoreLoopEvent) => void;
      return { dispose: () => {} };
    },
  } as unknown as IEventBus;
  const context = { get: () => history } as unknown as { get(): readonly ContextMessage[] };
  const reminder = {
    notify: (content: string, notification?: { variant?: string }) => {
      notifications.push({ content, variant: notification?.variant });
    },
  } as unknown as IAgentReminderService;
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
    eventBus,
    context as never,
    reminder,
    agentState,
    dispatcher,
    scope,
    log,
  );

  return {
    service,
    dispatched,
    notifications,
    warnings,
    cancelled: (payload) => {
      turnCancelHandler?.(
        new TurnCancel({ agentId: 'main', ...payload }),
      );
    },
    ended: (payload) => {
      const committed = new TurnEnded({ agentId: 'main', turnId: 3, durationMs: 5, ...payload });
      const outcome =
        payload.reason === 'completed'
          ? { type: 'done' as const }
          : payload.reason === 'cancelled'
            ? {
                type: 'aborted' as const,
                reason:
                  payload.interruptReason === 'user_cancelled'
                    ? new Error('user_cancelled')
                    : new Error('aborted'),
              }
            : payload.reason === 'blocked'
              ? { type: 'blocked' as const, at: 'turn.starting' as const, cause: { by: 'loop', reason: 'blocked' } }
              : { type: 'failed' as const, error: new Error('failed') };
      turnEndedHandler?.(
        new CoreLoopEvent({
          agentId: 'main',
          event: { type: 'turn.ended', turnId: 3, outcome , promptIds: []},
          committed,
        }),
      );
    },
  };
}

describe('AgentInterruptionReminderService', () => {
  it('records the cancellation and the consumed reminder through the dispatcher', () => {
    const h = createHarness();

    h.ended({ reason: 'cancelled', interruptReason: 'user_cancelled' });

    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    expect(h.dispatched[0]).toMatchObject({ agentId: 'main', turnId: 3 });
    expect(h.dispatched[1]).toMatchObject({ agentId: 'main', turnId: 3 });
    expect(h.notifications).toHaveLength(1);
    expect(h.notifications[0]?.variant).toBe(INTERRUPTION_REMINDER_VARIANT);
  });

  it('records nothing for a turn that was not cancelled by the user', () => {
    const h = createHarness();

    h.ended({ reason: 'completed' });
    h.ended({ reason: 'cancelled', interruptReason: 'aborted' });

    expect(h.dispatched).toEqual([]);
    expect(h.notifications).toEqual([]);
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
    expect(h.notifications).toEqual([]);
  });

  it('records active user cancellation exactly once from TurnCancel and still delivers the reminder at turn end', () => {
    const h = createHarness();

    h.cancelled({ turnId: 3, target: 'active', reason: 'user_cancelled' });
    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    h.ended({ reason: 'cancelled', interruptReason: 'user_cancelled' });

    expect(h.dispatched.map((event) => event.constructor)).toEqual([
      InterruptionCancellationRequested,
      InterruptionReminderRecorded,
    ]);
    expect(h.notifications).toHaveLength(1);
  });

  it('ignores TurnCancel for non-active targets and programmatic aborts', () => {
    const h = createHarness();

    h.cancelled({ turnId: 4, target: 'queued', reason: 'user_cancelled' });
    h.cancelled({ turnId: 5, target: 'active', reason: 'aborted' });

    expect(h.dispatched).toEqual([]);
    expect(h.notifications).toEqual([]);
  });
});
