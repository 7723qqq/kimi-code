import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { contextMemoryKey } from '#/agent/contextMemory/contextOps';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IEventBus } from '#/app/event/eventBus';
import { IHostClock } from '#/os/interface/hostClock';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';

import {
  IAgentPersistentService,
  PERSISTENT_DEADLINE_MS,
  PERSISTENT_INJECTION_VARIANT,
  PERSISTENT_RENEWAL_INTERVAL_MS,
  planPersistentInjection,
  type PersistentInjectionDisclosure,
} from '#/features/persistent/persistent';
import { AgentPersistentService } from '#/features/persistent/persistentService';

import { runWillBeginStepHooks } from '../../agent/loop/stubs';
import { appService, createTestAgent, type TestAgentContext } from '../../harness';

const TEST_TIME_ZONE = 'Asia/Shanghai';
const INITIAL_INSTANT = '2026-07-29T04:00:00.000Z';
const INITIAL_MS = Date.parse(INITIAL_INSTANT);

function disclosureAt(renewedAt: number): PersistentInjectionDisclosure {
  return {
    kind: 'persistent',
    renewedAt,
    deadlineAt: renewedAt + PERSISTENT_DEADLINE_MS,
  };
}

interface TestHostClock extends IHostClock {
  set(iso: string): void;
}

function testHostClock(initialIso: string): TestHostClock {
  let current = new Date(initialIso);
  return {
    _serviceBrand: undefined,
    now: () => new Date(current),
    timeZone: () => TEST_TIME_ZONE,
    set: (iso) => {
      current = new Date(iso);
    },
  };
}

function persistentReminders(context: IAgentContextMemoryService): readonly ContextMessage[] {
  return context
    .get()
    .filter(
      (message) =>
        message.origin?.kind === 'injection' &&
        message.origin.variant === PERSISTENT_INJECTION_VARIANT,
    );
}

function messageText(message: ContextMessage): string {
  return message.content.map((part) => (part.type === 'text' ? part.text : '')).join('');
}

describe('planPersistentInjection', () => {
  const base = {
    agentId: MAIN_AGENT_ID,
    enabled: true,
    now: INITIAL_MS,
  } as const;

  it('stays quiet when persistent mode is off', () => {
    expect(planPersistentInjection({ ...base, enabled: false, isNewTurn: true })).toBeUndefined();
  });

  it('stays quiet for sub-agents', () => {
    expect(
      planPersistentInjection({ ...base, agentId: 'sub-1', isNewTurn: true }),
    ).toBeUndefined();
  });

  it('injects the full reminder with a 24h deadline at the start of a turn', () => {
    expect(planPersistentInjection({ ...base, isNewTurn: true })).toEqual({
      kind: 'full',
      renewedAt: INITIAL_MS,
      deadlineAt: INITIAL_MS + PERSISTENT_DEADLINE_MS,
    });
  });

  it('injects the full reminder when no disclosure was recorded yet', () => {
    expect(planPersistentInjection({ ...base, isNewTurn: false })).toEqual({
      kind: 'full',
      renewedAt: INITIAL_MS,
      deadlineAt: INITIAL_MS + PERSISTENT_DEADLINE_MS,
    });
  });

  it('does not renew just before the 12h mark', () => {
    const plan = planPersistentInjection({
      ...base,
      isNewTurn: false,
      now: INITIAL_MS + PERSISTENT_RENEWAL_INTERVAL_MS - 1,
      lastDisclosure: disclosureAt(INITIAL_MS),
    });
    expect(plan).toBeUndefined();
  });

  it('renews the deadline once 12h have elapsed inside the turn', () => {
    const now = INITIAL_MS + PERSISTENT_RENEWAL_INTERVAL_MS;
    expect(
      planPersistentInjection({
        ...base,
        isNewTurn: false,
        now,
        lastDisclosure: disclosureAt(INITIAL_MS),
      }),
    ).toEqual({ kind: 'renewal', renewedAt: now, deadlineAt: now + PERSISTENT_DEADLINE_MS });
  });

  it('waits for the next 12h window after a renewal', () => {
    const renewedAt = INITIAL_MS + PERSISTENT_RENEWAL_INTERVAL_MS;
    expect(
      planPersistentInjection({
        ...base,
        isNewTurn: false,
        now: renewedAt + PERSISTENT_RENEWAL_INTERVAL_MS - 1,
        lastDisclosure: disclosureAt(renewedAt),
      }),
    ).toBeUndefined();
  });

  it('restarts the deadline on a new turn even after a renewal', () => {
    const now = INITIAL_MS + 2 * PERSISTENT_RENEWAL_INTERVAL_MS;
    expect(
      planPersistentInjection({
        ...base,
        isNewTurn: true,
        now,
        lastDisclosure: disclosureAt(INITIAL_MS + PERSISTENT_RENEWAL_INTERVAL_MS),
      }),
    ).toEqual({ kind: 'full', renewedAt: now, deadlineAt: now + PERSISTENT_DEADLINE_MS });
  });
});

describe('AgentPersistentService', () => {
  let ctx: TestAgentContext;
  let context: IAgentContextMemoryService;
  let clock: TestHostClock;
  let loop: IAgentLoopService;
  let profile: IAgentProfileService;

  beforeEach(async () => {
    clock = testHostClock(INITIAL_INSTANT);
    ctx = createTestAgent({ autoConfigure: false }, appService(IHostClock, clock));
    await ctx.open();
    context = ctx.get(IAgentContextMemoryService);
    loop = ctx.get(IAgentLoopService);
    profile = ctx.get(IAgentProfileService);
    await ctx.restorePersisted();
    ctx.configure();
  });

  afterEach(async () => {
    await ctx.dispose();
  });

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

  it('injects the full persistent reminder as a system message on the first step of a turn', async () => {
    expect(ctx.get(IAgentPersistentService)).toBeInstanceOf(AgentPersistentService);
    profile.setPersistent(true);

    await runWillBeginStepHooks(loop, true);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
    expect(reminders[0]?.role).toBe('system');
    const text = messageText(reminders[0] as ContextMessage);
    expect(text).toContain('running in persistent mode');
    expect(text).toContain('2026-07-30 12:00 (Asia/Shanghai)');
    expect(reminders[0]?.origin).toMatchObject({
      kind: 'injection',
      variant: PERSISTENT_INJECTION_VARIANT,
      disclosure: {
        kind: 'persistent',
        renewedAt: INITIAL_MS,
        deadlineAt: INITIAL_MS + PERSISTENT_DEADLINE_MS,
      },
    });
  });

  it('stays quiet when persistent mode is off', async () => {
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(0);

    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    profile.setPersistent(false);
    clock.set('2026-07-30T18:00:00.000Z');
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);
  });

  it('does not renew inside the turn before 12h have elapsed', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    clock.set('2026-07-29T15:59:00.000Z');
    await runWillBeginStepHooks(loop);
    expect(persistentReminders(context)).toHaveLength(1);
  });

  it('renews the deadline and restates it once 12h have elapsed inside the turn', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);

    clock.set('2026-07-29T16:00:00.000Z');
    await runWillBeginStepHooks(loop);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(2);
    expect(reminders[1]?.role).toBe('system');
    const text = messageText(reminders[1] as ContextMessage);
    expect(text).toContain('deadline has been extended to 2026-07-31 00:00');
    expect(text).not.toContain('running in persistent mode');
    expect(reminders[1]?.origin).toMatchObject({
      disclosure: {
        kind: 'persistent',
        renewedAt: Date.parse('2026-07-29T16:00:00.000Z'),
        deadlineAt: Date.parse('2026-07-29T16:00:00.000Z') + PERSISTENT_DEADLINE_MS,
      },
    });

    await runWillBeginStepHooks(loop);
    expect(persistentReminders(context)).toHaveLength(2);
  });

  it('restarts the 24h deadline when a new turn begins after a renewal', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);

    clock.set('2026-07-29T16:00:00.000Z');
    await runWillBeginStepHooks(loop);
    expect(persistentReminders(context)).toHaveLength(2);

    clock.set('2026-07-29T17:00:00.000Z');
    await runWillBeginStepHooks(loop, true);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(3);
    expect(messageText(reminders[2] as ContextMessage)).toContain('running in persistent mode');
    expect(reminders[2]?.origin).toMatchObject({
      disclosure: {
        renewedAt: Date.parse('2026-07-29T17:00:00.000Z'),
        deadlineAt: Date.parse('2026-07-29T17:00:00.000Z') + PERSISTENT_DEADLINE_MS,
      },
    });
  });

  it('re-injects the full reminder after compaction swallows the injected message', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    spliceContext(0, context.get().length, [
      {
        role: 'user',
        content: [{ type: 'text', text: 'Compacted summary.' }],
        toolCalls: [],
        origin: { kind: 'compaction_summary' },
      },
    ]);
    clock.set('2026-07-29T05:00:00.000Z');
    await runWillBeginStepHooks(loop);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
    expect(messageText(reminders[0] as ContextMessage)).toContain('running in persistent mode');
    expect(reminders[0]?.origin).toMatchObject({
      disclosure: {
        renewedAt: Date.parse('2026-07-29T05:00:00.000Z'),
        deadlineAt: Date.parse('2026-07-29T05:00:00.000Z') + PERSISTENT_DEADLINE_MS,
      },
    });
  });
});
