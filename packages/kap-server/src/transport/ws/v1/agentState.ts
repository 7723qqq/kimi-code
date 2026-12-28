import {
  IAgentFullCompactionService,
  IAgentGoalService,
  IAgentHelloWorldService,
  IAgentLoopService,
  IAgentPermissionModeService,
  IAgentProfileService,
  IAgentStateService,
  IAgentSwarmService,
  IAgentTodoService,
  IAgentToolPolicyService,
  IAgentTowerService,
  MAIN_AGENT_ID,
  planKey,
  specKey,
  specRunKey,
  type IAgentScopeHandle,
  type PromptOrigin,
  type ServiceIdentifier,
} from '@moonshot-ai/agent-core-v2';

import type {
  AgentState,
  GoalState,
  QueuedInput,
  TodoItemState,
  UsageState,
} from '../../../protocol/ws-agent';
import {
  missingConfiguredModelAlias,
  readLegacyStatus,
} from '../../../services/legacyStatus/legacyStatus';
import { projectPromptContentParts } from '../../../services/messages/messageProjection';

interface ProfileSnapshot {
  readonly key: string;
  readonly revision: number;
}

const profileSnapshots = new WeakMap<IAgentScopeHandle, ProfileSnapshot>();
let lastProfileRevision = 0;

export function readAgentState(
  handle: IAgentScopeHandle | undefined,
  running: boolean,
): AgentState {
  if (handle === undefined) {
    return {
      status: running ? 'running' : 'idle',
      compacting: false,
      plan_mode: false,
      swarm_mode: false,
      tower_mode: false,
      plan_mode_available: false,
      swarm_mode_available: false,
      tower_mode_available: false,
      goal_mode_available: false,
    };
  }
  const profile = optionalService(handle, IAgentProfileService);
  let model = profile?.getModel() ?? '';
  const isMain = handle.id === MAIN_AGENT_ID;
  const missingModel = isMain && model !== '' ? missingConfiguredModelAlias(handle) : undefined;
  if (missingModel !== undefined) model = '';
  const toolPolicy = optionalService(handle, IAgentToolPolicyService);
  const settings = {
    model: text(model),
    missing_model: missingModel,
    thinking: model === '' ? undefined : text(profile?.getEffectiveThinkingLevel()),
    permission_mode: optionalService(handle, IAgentPermissionModeService)?.mode,
    plan_mode: planActive(handle),
    spec_mode: specActive(handle),
    spec_goal: specGoal(handle),
    swarm_mode: optionalService(handle, IAgentSwarmService)?.isActive === true,
    hello_world_mode: optionalService(handle, IAgentHelloWorldService)?.isActive === true,
    tower_mode: optionalService(handle, IAgentTowerService)?.isActive === true,
    plan_mode_available: isMain && toolPolicy?.isToolActive('ExitPlanMode') === true,
    swarm_mode_available: toolPolicy?.isToolActive('AgentSwarm') === true,
    tower_mode_available:
      isMain && optionalService(handle, IAgentTowerService)?.toolsAvailable === true,
    goal_mode_available: isMain && toolPolicy?.isToolActive('UpdateGoal') === true,
  };
  const compaction = optionalService(handle, IAgentFullCompactionService);
  const compacting = compaction?.compacting ?? null;
  const pendingManual = compaction?.pendingManual ?? null;
  return {
    status: running ? 'running' : 'idle',
    compacting: compacting !== null,
    ...(compacting === null
      ? {}
      : { compacting_started_at: new Date(compacting.startedAt).toISOString() }),
    ...(pendingManual === null
      ? {}
      : {
          pending_compaction: {
            prompt_id: pendingManual.promptId,
            ...(pendingManual.instruction === undefined
              ? {}
              : { instruction: pendingManual.instruction }),
          },
        }),
    ...settings,
    profile_revision: profileRevision(handle, JSON.stringify(settings)),
    plan_mode_available: isMain && toolPolicy?.isToolActive('ExitPlanMode') === true,
    swarm_mode_available: toolPolicy?.isToolActive('AgentSwarm') === true,
    tower_mode_available:
      isMain && optionalService(handle, IAgentTowerService)?.toolsAvailable === true,
    goal_mode_available: isMain && toolPolicy?.isToolActive('UpdateGoal') === true,
  };
}

export function readUsageState(handle: IAgentScopeHandle): UsageState | undefined {
  const status = readLegacyStatus(handle);
  if (status === undefined) return undefined;
  return {
    context_tokens: Math.max(0, Math.round(status.contextTokens)),
    max_context_tokens:
      status.maxContextTokens === undefined ? undefined : Math.round(status.maxContextTokens),
  };
}

function projectGoalStatus(status: GoalState['status']): GoalState['status'] {
  return status === 'budget_limited' || status === 'usage_limited' ? 'blocked' : status;
}

export function readGoalState(handle: IAgentScopeHandle): GoalState | undefined {
  const goal = optionalService(handle, IAgentGoalService)?.getGoal().goal ?? undefined;
  if (goal === undefined) return undefined;
  return {
    goal_id: goal.goalId,
    objective: goal.objective,
    status: projectGoalStatus(goal.status),
    budget: goal.budget,
    terminal_reason: goal.terminalReason,
    completion_criterion: text(goal.completionCriterion),
    turns_used: goal.turnsUsed,
    tokens_used: goal.tokensUsed,
    wall_clock_ms: Math.max(0, Math.round(goal.wallClockMs)),
  };
}

export function readTodoItems(handle: IAgentScopeHandle): TodoItemState[] {
  const todos = optionalService(handle, IAgentTodoService)?.get() ?? [];
  return todos.map((todo) => ({ title: todo.title, status: todo.status }));
}

export function readQueueItems(handle: IAgentScopeHandle): QueuedInput[] {
  const loop = optionalService(handle, IAgentLoopService)?.loop;
  if (loop === undefined) return [];
  return loop.state.inbox.normal.flatMap((message): QueuedInput[] => {
    const promptId = text(message.attributes?.promptId);
    if (promptId === undefined) return [];
    const origin = message.attributes?.origin as PromptOrigin | undefined;
    const user = origin?.kind === 'user' ? origin : undefined;
    const skills = user?.skillActivations?.map((activation) => ({
      name: activation.skillName,
      ...(activation.skillPath === undefined ? {} : { path: activation.skillPath }),
      ...(activation.skillArgs === undefined ? {} : { args: activation.skillArgs }),
    }));
    const clientMetadata = user?.clientMetadata?.[0];
    const userMessageId = text(message.attributes?.userMessageId);
    const createdAt = text(message.attributes?.createdAt);
    return [
      {
        prompt_id: promptId,
        user_message_id: userMessageId ?? promptId,
        content: projectPromptContentParts(message.content),
        ...(skills === undefined || skills.length === 0 ? {} : { skills }),
        ...(clientMetadata === undefined ? {} : { client_metadata: clientMetadata }),
        created_at: createdAt ?? new Date().toISOString(),
      },
    ];
  });
}

function profileRevision(handle: IAgentScopeHandle, key: string): number {
  const previous = profileSnapshots.get(handle);
  if (previous?.key === key) return previous.revision;
  lastProfileRevision = Math.max(lastProfileRevision + 1, Date.now());
  profileSnapshots.set(handle, { key, revision: lastProfileRevision });
  return lastProfileRevision;
}

function planActive(handle: IAgentScopeHandle): boolean {
  const states = optionalService(handle, IAgentStateService);
  return states?.has(planKey) === true && states.get(planKey).active;
}

function specActive(handle: IAgentScopeHandle): boolean {
  const states = optionalService(handle, IAgentStateService);
  return states?.has(specKey) === true && states.get(specKey).active;
}

function specGoal(
  handle: IAgentScopeHandle,
): { phase: 'implementing' | 'verifying' | 'blocked' | 'complete'; round: number } | undefined {
  const states = optionalService(handle, IAgentStateService);
  if (states?.has(specRunKey) !== true) return undefined;
  const run = states.get(specRunKey);
  if (
    run.phase !== 'implementing' &&
    run.phase !== 'verifying' &&
    run.phase !== 'blocked' &&
    run.phase !== 'complete'
  ) {
    return undefined;
  }
  return { phase: run.phase, round: run.round };
}

export function optionalService<T>(
  handle: IAgentScopeHandle,
  id: ServiceIdentifier<T>,
): T | undefined {
  try {
    return handle.accessor.get(id) as T | undefined;
  } catch {
    return undefined;
  }
}

function text(value: string | undefined): string | undefined {
  return value === undefined || value.length === 0 ? undefined : value;
}
