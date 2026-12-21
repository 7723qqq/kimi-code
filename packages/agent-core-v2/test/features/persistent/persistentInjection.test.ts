import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { contextMemoryKey } from '#/agent/contextMemory/contextOps';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IEventBus } from '#/app/event/eventBus';
import { IHostClock } from '#/os/interface/hostClock';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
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
    enabled: true,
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

  it('stays quiet when persistent mode is off before any reminder was sent', () => {
    expect(planPersistentInjection({ ...base, enabled: false, isNewTurn: true })).toBeUndefined();
  });

  it('withdraws an active reminder once persistent mode is turned off', () => {
    expect(
      planPersistentInjection({
        ...base,
        enabled: false,
        isNewTurn: false,
        lastDisclosure: disclosureAt(INITIAL_MS),
      }),
    ).toEqual({ kind: 'disabled' });
  });

  it('withdraws after compaction cleared the disclosure but the provider remembers enabled state', () => {
    expect(
      planPersistentInjection({
        ...base,
        enabled: false,
        isNewTurn: true,
        wasEnabled: true,
      }),
    ).toEqual({ kind: 'disabled' });
  });

  it('stays quiet after persistent instructions were withdrawn, including after prior activation', () => {
    expect(
      planPersistentInjection({
        ...base,
        enabled: false,
        isNewTurn: false,
        lastDisclosure: { kind: 'persistent', enabled: false },
        wasEnabled: true,
      }),
    ).toBeUndefined();
  });

  it('sends a full reminder when persistent mode is re-enabled', () => {
    expect(
      planPersistentInjection({
        ...base,
        isNewTurn: false,
        lastDisclosure: { kind: 'persistent', enabled: false },
      }),
    ).toEqual({
      kind: 'full',
      renewedAt: INITIAL_MS,
      deadlineAt: INITIAL_MS + PERSISTENT_DEADLINE_MS,
    });
  });

  it('withdraws legacy reminders that predate the enabled disclosure field', () => {
    expect(
      planPersistentInjection({
        ...base,
        enabled: false,
        isNewTurn: false,
        lastDisclosure: {
          kind: 'persistent',
          renewedAt: INITIAL_MS,
          deadlineAt: INITIAL_MS + PERSISTENT_DEADLINE_MS,
        },
      }),
    ).toEqual({ kind: 'disabled' });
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
    expect(text).toContain('Before handing a result to the user, do a final self-review');
    expect(text).not.toContain('deadline');
    expect(text).not.toContain('2026-07-30');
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
  });

  it('withdraws persistent instructions once after persistent mode is turned off', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    profile.setPersistent(false);
    await runWillBeginStepHooks(loop);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(2);
    expect(messageText(reminders[1] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );
    expect(reminders[1]?.origin).toMatchObject({
      disclosure: { kind: 'persistent', enabled: false },
    });

    await runWillBeginStepHooks(loop);
    expect(persistentReminders(context)).toHaveLength(2);
  });

  it('withdraws persistent instructions when compaction clears their disclosure before mode is turned off', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    spliceContext(0, context.get().length, [
      {
        role: 'user',
        content: [{ type: 'text', text: 'Compacted summary retaining the persistent-mode instruction.' }],
        toolCalls: [],
        origin: { kind: 'compaction_summary' },
      },
    ]);
    profile.setPersistent(false);

    await runWillBeginStepHooks(loop, true);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
    expect(messageText(reminders[0] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );
    expect(context.get().some((message) => message.origin?.kind === 'compaction_summary')).toBe(true);
  });

  it('re-arms the withdrawal notice if compaction removes it but retains the old reminder', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    profile.setPersistent(false);
    await runWillBeginStepHooks(loop);

    const reminders = persistentReminders(context);
    const withdrawn = reminders[1];
    expect(withdrawn).toBeDefined();
    const withdrawnIndex = context.get().indexOf(withdrawn as ContextMessage);
    expect(withdrawnIndex).toBeGreaterThanOrEqual(0);
    spliceContext(withdrawnIndex, 1, []);

    await runWillBeginStepHooks(loop);

    const rearmedReminders = persistentReminders(context);
    expect(rearmedReminders).toHaveLength(2);
    expect(messageText(rearmedReminders[1] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );
  });

  it('forces persistent reminders for active Goal without changing the profile setting', async () => {
    const goals = ctx.get(IAgentGoalService);
    await goals.createGoal({ objective: 'finish the task' });
    expect(goals.getGoal().goal?.status).toBe('active');
    expect(ctx.get(IAgentScopeContext).agentId).toBe(MAIN_AGENT_ID);
    expect(profile.data().persistent).toBe(false);

    await runWillBeginStepHooks(loop, true);

    let reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
    expect(messageText(reminders[0] as ContextMessage)).toContain('running in persistent mode');
    expect(messageText(reminders[0] as ContextMessage)).toContain(
      'Before handing a result to the user, do a final self-review',
    );
    expect(profile.data().persistent).toBe(false);

    await goals.pauseGoal();
    clock.set('2026-07-29T16:00:00.000Z');
    await runWillBeginStepHooks(loop);
    reminders = persistentReminders(context);
    expect(reminders).toHaveLength(2);
    expect(messageText(reminders[1] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );

    await goals.resumeGoal();
    clock.set('2026-07-29T17:00:00.000Z');
    await runWillBeginStepHooks(loop, true);
    reminders = persistentReminders(context);
    expect(reminders).toHaveLength(3);
    expect(messageText(reminders[2] as ContextMessage)).toContain('running in persistent mode');
    expect(profile.data().persistent).toBe(false);
  });

  it('withdraws Goal-forced persistence when a Goal completes and re-enables it for a new Goal', async () => {
    const goals = ctx.get(IAgentGoalService);
    await goals.createGoal({ objective: 'finish the first task' });
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    await goals.markComplete({ reason: 'done' });
    await runWillBeginStepHooks(loop);

    let reminders = persistentReminders(context);
    expect(reminders).toHaveLength(2);
    expect(messageText(reminders[1] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );

    await goals.createGoal({ objective: 'finish the next task', replace: true });
    await runWillBeginStepHooks(loop, true);

    reminders = persistentReminders(context);
    expect(reminders).toHaveLength(3);
    expect(messageText(reminders[2] as ContextMessage)).toContain('running in persistent mode');
    expect(profile.data().persistent).toBe(false);
  });

  it('does not renew inside the turn before 12h have elapsed', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    expect(persistentReminders(context)).toHaveLength(1);

    clock.set('2026-07-29T15:59:00.000Z');
    await runWillBeginStepHooks(loop);
    expect(persistentReminders(context)).toHaveLength(1);
  });

  it('reissues a withdrawal after compaction removed both the prior reminder and withdrawal notice', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);
    profile.setPersistent(false);
    await runWillBeginStepHooks(loop);
    await runWillBeginStepHooks(loop);

    spliceContext(0, context.get().length, [
      {
        role: 'user',
        content: [{ type: 'text', text: 'Compacted summary retaining the earlier persistent instructions.' }],
        toolCalls: [],
        origin: { kind: 'compaction_summary' },
      },
    ]);
    await runWillBeginStepHooks(loop, true);

    let reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
    expect(messageText(reminders[0] as ContextMessage)).toContain(
      'previously provided persistent-mode instructions no longer apply',
    );

    await runWillBeginStepHooks(loop);
    reminders = persistentReminders(context);
    expect(reminders).toHaveLength(1);
  });

  it('reissues a renewal reminder once 12h have elapsed inside the turn without disclosing a deadline', async () => {
    profile.setPersistent(true);
    await runWillBeginStepHooks(loop, true);

    clock.set('2026-07-29T16:00:00.000Z');
    await runWillBeginStepHooks(loop);

    const reminders = persistentReminders(context);
    expect(reminders).toHaveLength(2);
    expect(reminders[1]?.role).toBe('system');
    const text = messageText(reminders[1] as ContextMessage);
    expect(text).not.toContain('deadline');
    expect(text).not.toContain('2026-07-31');
    expect(text).toContain('Keep working autonomously toward the request');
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
