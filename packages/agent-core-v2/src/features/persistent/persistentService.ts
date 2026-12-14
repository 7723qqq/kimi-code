import { fromCallback, setup } from 'xstate';

import { IInstantiationService } from '#/_base/di/instantiation';
import { renderPrompt } from '#/_base/utils/render-prompt';
import {
  AgentActorService,
  type AgentActorContext,
  type AgentActorRestoreEvent,
} from '#/agent/actorService/agentActorService';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { WAIT_FOR_FLAG_ID } from '#/agent/tools/task/task-wait/flag';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IFlagService } from '#/app/flag/flag';
import { notifyUserAvailable } from '#/features/notify/notifyUserAvailability';
import { NOTIFY_USER_TOOL_NAME } from '#/features/notify/tools/notify-user/notify-user';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import type { ContextInjectionContext, ContextInjectionResult } from '#/features/reminder/types';
import { IHostClock } from '#/os/interface/hostClock';
import { IEventDispatcher } from '#/state/eventDispatcher';

import PERSISTENT_DISABLED_REMINDER from './injection/persistent-disabled.md?raw';
import PERSISTENT_REMINDER from './injection/persistent-reminder.md?raw';
import PERSISTENT_RENEWAL_REMINDER from './injection/persistent-renewal.md?raw';
import {
  IAgentPersistentService,
  planPersistentInjection,
  PERSISTENT_INJECTION_VARIANT,
  type PersistentInjectionDisclosure,
} from './persistent';

const PERSISTENT_WAIT_FOR_BULLET =
  '- When you are waiting on background work (sub-agents, bash tasks, or similar), call WaitFor instead of ending the turn, and use the waiting time for useful parallel work.\n';

const PERSISTENT_NOTIFY_USER_GUIDANCE =
  ' When a milestone is worth sharing, call NotifyUser and keep working.';

let cachedDeadlineFormat:
  | { readonly timeZone: string; readonly format: Intl.DateTimeFormat }
  | undefined;

function deadlineFormat(timeZone: string): Intl.DateTimeFormat {
  if (cachedDeadlineFormat?.timeZone !== timeZone) {
    cachedDeadlineFormat = {
      timeZone,
      format: new Intl.DateTimeFormat('en-US', {
        timeZone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        hourCycle: 'h23',
      }),
    };
  }
  return cachedDeadlineFormat.format;
}

function formatDeadline(clock: IHostClock, at: number): string {
  const timeZone = clock.timeZone();
  const parts = deadlineFormat(timeZone).formatToParts(new Date(at));
  const part = (type: Intl.DateTimeFormatPartTypes): string =>
    parts.find((candidate) => candidate.type === type)?.value ?? '';
  return `${part('year')}-${part('month')}-${part('day')} ${part('hour')}:${part('minute')} (${timeZone})`;
}

function waitForBullet(runtime: AgentActorContext<null>): string {
  const enabled =
    runtime.get(IFlagService).enabled(WAIT_FOR_FLAG_ID) &&
    runtime.get(IAgentToolRegistryService).resolve('WaitFor') !== undefined &&
    runtime.get(IAgentToolPolicyService).isToolActive('WaitFor');
  return enabled ? PERSISTENT_WAIT_FOR_BULLET : '';
}

function notifyUserGuidance(runtime: AgentActorContext<null>): string {
  try {
    const enabled =
      notifyUserAvailable(runtime.get(IFlagService), runtime.get(IBootstrapService)) &&
      runtime.get(IAgentToolRegistryService).resolve(NOTIFY_USER_TOOL_NAME) !== undefined &&
      runtime.get(IAgentToolPolicyService).isToolActive(NOTIFY_USER_TOOL_NAME);
    return enabled ? PERSISTENT_NOTIFY_USER_GUIDANCE : '';
  } catch {
    return '';
  }
}

const persistentInjection = fromCallback(({
  input,
}: {
  input: {
    readonly runtime: AgentActorContext<null>;
  };
}) => {
  const runtime = input.runtime;
  const reminder = runtime.get(IAgentReminderService);
  const profile = runtime.get(IAgentProfileService);
  const clock = runtime.get(IHostClock);
  let wasEnabled = false;
  const registration = reminder.register<PersistentInjectionDisclosure>(
    PERSISTENT_INJECTION_VARIANT,
    ({
      isNewTurn,
      lastDisclosure,
    }: ContextInjectionContext<PersistentInjectionDisclosure>):
      | ContextInjectionResult<PersistentInjectionDisclosure>
      | undefined => {
      const profilePersistent = profile.data().persistent === true;
      const activeGoal =
        runtime.agent.agentId === MAIN_AGENT_ID &&
        runtime.get(IAgentGoalService).getGoal().goal?.status === 'active';
      const enabled = profilePersistent || activeGoal;
      if (enabled) wasEnabled = true;
      const plan = planPersistentInjection({
        agentId: runtime.agent.agentId,
        enabled,
        isNewTurn,
        now: clock.now().getTime(),
        lastDisclosure,
        wasEnabled,
      });
      if (plan === undefined) return undefined;
      if (plan.kind === 'disabled') {
        return {
          content: {
            message: {
              role: 'system',
              content: [{ type: 'text', text: PERSISTENT_DISABLED_REMINDER }],
            },
          },
          disclosure: { kind: 'persistent', enabled: false },
          rearmOnCompaction: true,
        };
      }
      const deadline = formatDeadline(clock, plan.deadlineAt);
      const text =
        plan.kind === 'full'
          ? renderPrompt(PERSISTENT_REMINDER, {
              deadline,
              notify_user_guidance: notifyUserGuidance(runtime),
              wait_for_bullet: waitForBullet(runtime),
            })
          : renderPrompt(PERSISTENT_RENEWAL_REMINDER, { deadline });
      return {
        content: {
          message: {
            role: 'system',
            content: [{ type: 'text', text }],
          },
        },
        disclosure: {
          kind: 'persistent',
          enabled: true,
          renewedAt: plan.renewedAt,
          deadlineAt: plan.deadlineAt,
        },
        rearmOnCompaction: true,
      };
    },
  );
  return () => {
    registration.dispose();
  };
});

const persistentActorLogic = setup({
  types: {} as {
    context: { readonly runtime: AgentActorContext<null> };
    input: AgentActorContext<null>;
    events: AgentActorRestoreEvent;
  },
  actors: { persistentInjection },
}).createMachine({
  context: ({ input }) => ({ runtime: input }),
  initial: 'beforeRestore',
  states: {
    beforeRestore: {
      on: { 'runtime.restore': 'active' },
    },
    active: {
      invoke: {
        src: 'persistentInjection',
        input: ({ context }) => ({ runtime: context.runtime }),
      },
    },
  },
});

export class AgentPersistentService
  extends AgentActorService<null>
  implements IAgentPersistentService
{
  declare readonly _serviceBrand: undefined;

  constructor(
    @IEventDispatcher dispatcher: IEventDispatcher,
    @IAgentScopeContext scopeContext: IAgentScopeContext,
    @IInstantiationService instantiation: IInstantiationService,
  ) {
    super(dispatcher, scopeContext, instantiation);
    this.attachActor(persistentActorLogic, { id: 'persistent' });
  }
}
