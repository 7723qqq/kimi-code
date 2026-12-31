import { randomUUID } from 'node:crypto';

import { assign, fromCallback, sendTo, setup, type Snapshot } from 'xstate';

import { createDecorator, IInstantiationService } from '#/_base/di/instantiation';
import { MutableDisposable, type IDisposable } from '#/_base/di/lifecycle';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { ILogService } from '#/_base/log/log';
import { abortError } from '#/_base/utils/abort';
import { isPlainRecord } from '#/_base/utils/canonical-args';
import {
  AgentActorService,
  type AgentActorContext,
  type AgentActorRestoreEvent,
} from '#/agent/actorService/agentActorService';
import type { AgentContext } from '#/agent/agentContext/agentContext';
import { ContextAppendMessage } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import {
  IAgentGoalJudgeService,
  type GoalJudgePhaseUpdate,
  type JudgeVerdict,
} from '#/agent/goal/judge/goalJudgeService';
import { LOOP_CONTROL_SECTION, type LoopControl } from '#/agent/loop/configSection';
import {
  CoreLoopEvent,
  lastUserMessage,
  onCoreTurnLifecycle,
  turnOutcomeResult,
} from '#/agent/loop/coreLoopEvent';
import type { TurnEndedPayload } from '#/agent/loop/turnOps';
import { PromptAborted } from '#/agent/prompt/promptEvents';
import { LoopErrors } from '#/agent/loop/errors';
import {
  IAgentLoopService,
  type AfterStepContext,
  type BeforeStepContext,
} from '#/agent/loop/loop';
import { loopUserEntry } from '#/agent/loop/userEntry';
import { IAgentPermissionGate, type ToolAuthorizationDecision } from '#/agent/permissionGate/permissionGate';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import { toPermissionPolicyContext } from '#/agent/permissionPolicy/context';
import type { PermissionMode } from '#/agent/permissionPolicy/types';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentShellCommandService } from '#/agent/shellCommand/shellCommand';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService, type AgentToolDecisionContext } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigService } from '#/app/config/config';
import { registerEvent2Class } from '#/app/event/event2';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import type { GoalBudgetProperties } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { ErrorCodes, Error2, toKimiErrorPayload, type KimiErrorPayload } from '#/errors';
import { GoalInjection } from '#/features/goal/injection/goalInjection';
import { GoalPauseReason } from '#/features/interaction/engineMessages';
import { notifyUserAvailable } from '#/features/notify/notifyUserAvailability';
import { NOTIFY_USER_TOOL_NAME } from '#/features/notify/tools/notify-user/notify-user';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { specRunKey } from '#/features/spec/run/specRunOps';
import { type UsageRecordedContext } from '#/features/usage/agent/usage';
import { chargeableTokens } from '#/features/usage/agent/usage';
import { ISessionUsageService } from '#/features/usage/session/sessionUsage';
import {
  IAgentLifecycleService,
  MAIN_AGENT_ID,
  type AgentScopeCreatedEvent,
} from '#/session/agentLifecycle/agentLifecycle';
import { Forked } from '#/session/agentLifecycle/forked';
import { subagentParentAgentId } from '#/session/agentLifecycle/subagentMetadata';
import { IEventDispatcher } from '#/state/eventDispatcher';
import type { ToolCallRejection } from '@moonshot-ai/core/tool/types';

import type { GoalReasonInput, ResumeGoalInput } from './goal';
import { IGoalDeadlineScheduler } from './goalDeadlineScheduler';
import {
  GoalClear,
  GoalCreate,
  GoalUpdate,
  GoalUpdated,
  type GoalModelState,
  type GoalState,
} from './goalOps';
import {
  GOAL_BUDGET_BLOCK_PREFIX,
  type CreateGoalInput,
  type EditGoalObjectiveInput,
  type GoalActor,
  type GoalBudgetLimits,
  type GoalBudgetReport,
  type GoalChange,
  type GoalChangeStats,
  type GoalSnapshot,
  type GoalStatus,
  type GoalToolResult,
} from './types';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

registerEvent2Class(GoalCreate);
registerEvent2Class(GoalUpdate);
registerEvent2Class(GoalClear);
registerEvent2Class(Forked);

const MAX_GOAL_OBJECTIVE_LENGTH = 4000;

const MAX_GOAL_COMPLETION_CRITERION_LENGTH = MAX_GOAL_OBJECTIVE_LENGTH;

const GOAL_CANCELLED_REMINDER = [
  'The user cancelled the current goal.',
  'Ignore earlier active-goal reminders for that goal.',
  'Handle the next user request normally unless the user starts or resumes a goal.',
].join(' ');

const GOAL_FORK_CLEARED_REMINDER = [
  'This fork does not have a current goal.',
  'Ignore earlier active-goal reminders from the source session.',
  'Handle requests normally unless the user starts a new goal.',
].join(' ');

const GOAL_FORK_CLEARED_REMINDER_NAME = 'goal_fork_cleared';

const GOAL_CONTINUATION_ORIGIN: PromptOrigin = {
  kind: 'system_trigger',
  name: 'goal_continuation',
};
const GOAL_RATE_LIMIT_PAUSE_REASON = GoalPauseReason.RATE_LIMIT;
const GOAL_PROVIDER_CONNECTION_PAUSE_PREFIX = GoalPauseReason.PROVIDER_CONNECTION;
const GOAL_PROVIDER_AUTH_PAUSE_PREFIX = GoalPauseReason.PROVIDER_AUTH;
const GOAL_PROVIDER_API_PAUSE_PREFIX = GoalPauseReason.PROVIDER_API;
const GOAL_MODEL_CONFIG_PAUSE_PREFIX = GoalPauseReason.MODEL_CONFIG;
const GOAL_RUNTIME_PAUSE_PREFIX = GoalPauseReason.RUNTIME;
const GOAL_CONTINUATION_FAILURE_PAUSE_PREFIX = GoalPauseReason.CONTINUATION_FAILURE;
const GOAL_PROVIDER_FILTERED_PAUSE_REASON = GoalPauseReason.PROVIDER_FILTERED;
const LLM_NOT_SET_MESSAGE = 'LLM not set, send "/login" to login';

const GOAL_BUDGET_STOP_REMINDER_NAME = 'goal_budget_stop';

const GOAL_BUDGET_STOP_REMINDER = [
  'The goal is now blocked and this turn must stop.',
  'Stop immediately.',
  'Do not call any more tools: they will be rejected.',
  'Write a brief final status message summarizing the progress so far.',
].join(' ');

const GOAL_BUDGET_TOOLS_REJECTED_MESSAGE =
  'Tool calls are rejected. Write your final message.';
const GOAL_STALE_TOOL_RESULT =
  'Goal changed since this turn started; ignored stale goal tool call.';
export const GOAL_OBJECTIVE_EDITED_TOOL_RESULT =
  'The goal objective was edited since this turn started, so this status update was ignored. End this turn normally; the next turn receives the new objective.';

const GOAL_CONTINUATION_PROMPT = [
  'Continue working toward the active goal.',
  'Do not stop when one part is finished and do not end the turn merely to report progress.',
  'Keep working until the completion condition is met and the independent judge accepts it, or a',
  'genuine impasse needs the user, or the goal is impossible, unsafe, or contradictory.',
  'Verify assumptions against actual tool output and file contents; when an approach fails or errors,',
  'diagnose the root cause and revise your hypothesis or switch strategy rather than repeating the',
  'same failing action.',
  'The judge evaluates the completion condition after a turn and when you submit completion.',
  '`UpdateGoal complete` is a request, not a self-certification; if the judge rejects it, continue',
  'from the judge reason.',
  'Do not treat a runtime continuation as permission to stop early: when the turn ends with work',
  'remaining, the runtime continues automatically. Treat waiting on long builds, tests, or',
  'background work as valid continuation.',
  'Do not submit completion after only a plan, a summary, a first pass, or a partial result. Do not',
  'use `blocked` because the work is large, hard, slow, uncertain, or needs more turns; use it',
  'only for a genuine impasse or a safety boundary, and do not leave the goal active while',
  'repeating the same blocker.',
  'Keep persistence strictly within permission rules and safety boundaries.',
  'Report only when the goal is complete or genuinely blocked, or when the user must decide.',
].join(' ');

const GOAL_STEP_CAP_CONTINUATION_PROMPT = [
  'The previous goal turn reached the per-turn step limit before finishing its work;',
  'continue from where that turn stopped. The step limit is a runtime boundary, not a',
  'completion signal.',
  GOAL_CONTINUATION_PROMPT,
].join(' ');

const MAX_GOAL_JUDGE_REASON_LENGTH = 2000;

const GOAL_CHECKIN_LEAD = [
  'The previous turn ended, but the independent judge did not confirm that the goal condition is met.',
  'Continue from the current state and do not repeat work that is already complete.',
  'Do not ask the user whether to continue, and do not end the turn merely to report progress.',
].join(' ');

const STAGNATION_JUDGE_REJECTION_THRESHOLD = 2;
const STAGNATION_STEP_CAP_THRESHOLD = 3;

interface ContinuationDiagnostics {
  readonly consecutiveJudgeRejections: number;
  readonly consecutiveStepCaps: number;
}

function normalizeJudgeReasonKey(reason: string): string {
  return reason.trim().toLowerCase().replaceAll(/\s+/g, ' ').slice(0, 160);
}

function buildStagnationDirective(
  diagnostics: ContinuationDiagnostics | undefined,
): string | undefined {
  if (diagnostics === undefined) return undefined;
  if (diagnostics.consecutiveJudgeRejections >= STAGNATION_JUDGE_REJECTION_THRESHOLD) {
    return (
      `Repeated check failure (${String(diagnostics.consecutiveJudgeRejections)} consecutive turns for the same reason): ` +
      'stop repeating the previous approach. Re-inspect the actual files and command outputs from scratch, ' +
      'make a concrete change that addresses the reason and run a relevant verification command before the next completion attempt. ' +
      'Try a materially different fix or verification strategy, or call UpdateGoal with `blocked` only if new evidence shows a genuine external impasse prevents meeting the condition.'
    );
  }
  if (diagnostics.consecutiveStepCaps >= STAGNATION_STEP_CAP_THRESHOLD) {
    return (
      `Multiple consecutive turns hit the per-turn step limit (${String(diagnostics.consecutiveStepCaps)} in a row): ` +
      'narrow the current slice to one verifiable milestone, verify progress directly, and avoid sprawling tool loops.'
    );
  }
  return undefined;
}

export function buildContinuationPrompt(
  state: GoalState,
  stepCapped: boolean,
  judgeReason: string | undefined,
  diagnostics?: ContinuationDiagnostics,
): string {
  const base = stepCapped ? GOAL_STEP_CAP_CONTINUATION_PROMPT : GOAL_CONTINUATION_PROMPT;
  const stagnation = buildStagnationDirective(diagnostics);
  const parts: string[] = [];
  if (judgeReason !== undefined) {
    const trimmedCondition = state.completionCriterion?.trim();
    const condition =
      trimmedCondition !== undefined && trimmedCondition !== ''
        ? trimmedCondition
        : state.objective;
    parts.push(
      GOAL_CHECKIN_LEAD,
      `<untrusted_goal_condition>\n${escapeGoalData(condition)}\n</untrusted_goal_condition>`,
      `Judge reason: ${escapeGoalData(truncateGoalText(judgeReason, MAX_GOAL_JUDGE_REASON_LENGTH))}`,
    );
  }
  if (stagnation !== undefined) {
    parts.push(stagnation);
  }
  parts.push(base);
  return parts.join('\n\n');
}

function truncateGoalText(text: string, max: number): string {
  return text.length <= max ? text : `${text.slice(0, max)}\u2026`;
}

function escapeGoalData(text: string): string {
  return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

export interface GoalForkNoticeState {
  readonly goalPresent: boolean;
  readonly reminderPending: boolean;
}

export interface GoalRuntimeState {
  readonly goal: GoalModelState;
  readonly forkNotice: GoalForkNoticeState;
}

interface PendingContinuation {
  readonly promptId: string;
  readonly goalId: string;
  turnId?: number;
}

interface ResumeContinuation {
  readonly turnId: number;
  readonly goalId: string;
}

interface GoalEffectState {
  pendingContinuation?: PendingContinuation;
  checkin?: AbortController;
  liveTurnId?: number;
  readonly goalDrivenTurns: Map<number, string>;
  readonly countedGoalTurns: Set<number>;
  readonly goalStarterTurns: Set<number>;
  readonly goalOutcomeToolResultTurns: Map<number, string>;
  readonly goalOutcomeContinuationTurns: Set<number>;
  readonly budgetGraceTurns: Set<number>;
  readonly pendingContinuationGoals: Map<number, string>;
  readonly goalTurnTargets: Map<number, string>;
  readonly turnObjectiveRevisions: Map<number, number>;
  objectiveRevision: number;
  readonly exhaustedTurnBudgetGoals: Map<number, string>;
  readonly pausedGoalTurns: Set<number>;
  readonly childAgentGoals: Map<string, string>;
  liveWallClockStartedAt?: number;
  resumeContinuation?: ResumeContinuation;
  resumeAfterShell?: string;
  lastJudgeRejectionKey?: string;
  consecutiveJudgeRejections: number;
  consecutiveStepCaps: number;
}

interface GoalActorContext {
  readonly durable: GoalRuntimeState;
  readonly effects: GoalEffectState;
  readonly runtime: AgentActorContext<GoalRuntimeState>;
}

interface GoalCommitEvent {
  readonly type: 'goal.commit';
  readonly durable: GoalRuntimeState;
}

interface GoalDeadlineRefreshEvent {
  readonly type: 'goal.deadline.refresh';
}

interface GoalDeadlineClearEvent {
  readonly type: 'goal.deadline.clear';
}

type GoalEffectEvent = GoalDeadlineRefreshEvent | GoalDeadlineClearEvent;
type GoalActorEvent = GoalCommitEvent | AgentActorRestoreEvent | GoalEffectEvent;
type GoalActorSnapshot = Snapshot<unknown> & { readonly context: GoalActorContext };

function isGoalForkClearedReminder(message: ContextMessage | undefined): boolean {
  const origin = message?.origin;
  if (origin?.kind === 'injection') return origin.variant === GOAL_FORK_CLEARED_REMINDER_NAME;
  return origin?.kind === 'system_trigger' && origin.name === GOAL_FORK_CLEARED_REMINDER_NAME;
}

function isGoalContinuationOrigin(origin: PromptOrigin): boolean {
  return origin.kind === 'system_trigger' && origin.name === 'goal_continuation';
}

interface GoalOperationContext {
  readonly runtime: AgentActorContext<GoalRuntimeState>;
  readonly effects: GoalEffectState;
}

function goalOperationContext(runtime: AgentActorContext<GoalRuntimeState>): GoalOperationContext {
  return { runtime, effects: runtime.getLogicState<GoalActorContext>().effects };
}

function reminderOf(runtime: AgentActorContext<GoalRuntimeState>) {
  return runtime.get(IAgentReminderService);
}

function assertNoSpecRun(context: GoalOperationContext): void {
  const states = context.runtime.get(IAgentStateService);
  if (!states.has(specRunKey)) return;
  const run = states.get(specRunKey);
  if (run.phase !== 'implementing' && run.phase !== 'verifying') return;
  throw new Error2(
    ErrorCodes.GOAL_STATUS_INVALID,
    'A spec-goal run is active. Finish it, or cancel it with /spec off, before starting or resuming a goal.',
  );
}

function assertSupportedAgent(context: GoalOperationContext): void {
  if (context.runtime.agent.agentId === MAIN_AGENT_ID) return;
  throw new Error2(
    ErrorCodes.GOAL_UNSUPPORTED_AGENT,
    'Goals are only supported by the main agent',
    { details: { agentId: context.runtime.agent.agentId } },
  );
}

function getGoal(context: GoalOperationContext): GoalToolResult {
  assertSupportedAgent(context);
  const state = context.runtime.getState().goal;
  return { goal: state === null ? null : toSnapshot(context, state) };
}

function isGoalToolTarget(context: GoalOperationContext, turnId: number, goalId: string): boolean {
  assertSupportedAgent(context);
  return context.effects.goalTurnTargets.get(turnId) === goalId;
}

function isObjectiveEditedSinceTurnStart(context: GoalOperationContext, turnId: number): boolean {
  assertSupportedAgent(context);
  const revision = context.effects.turnObjectiveRevisions.get(turnId);
  return revision !== undefined && revision !== context.effects.objectiveRevision;
}

function assertGoalDriverAvailable(context: GoalOperationContext): void {
  const policy = context.runtime.get(IAgentToolPolicyService);
  if (policy.isToolActive('UpdateGoal') || policy.isToolActiveForDisclosure('UpdateGoal')) return;
  throw new Error2(
    ErrorCodes.VALIDATION_FAILED,
    'Goal mode requires the UpdateGoal tool; enable it before creating or resuming a goal',
  );
}

async function createGoal(
  context: GoalOperationContext,
  input: CreateGoalInput,
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  assertNoSpecRun(context);
  assertGoalDriverAvailable(context);
  const objective = validateObjective(context, input.objective);
  prepareForGoalCreation(context, input.replace === true);
  const wallClockResumedAt = Date.now();
  void context.runtime
    .dispatch(
      new GoalCreate({
        agentId: context.runtime.agent.agentId,
        goalId: randomUUID(),
        objective,
        completionCriterion: normalizeCompletionCriterion(input.completionCriterion),
        wallClockResumedAt,
        createdAt: wallClockResumedAt,
        updatedAt: wallClockResumedAt,
      }),
    )
    .catch(onUnexpectedError);
  context.effects.liveWallClockStartedAt = context.runtime.get(IGoalDeadlineScheduler).now();
  resetContinuationDiagnostics(context);
  adoptStarterTurn(context, actor);
  const state = requireState(context);
  refreshWallClockDeadline(context, state);
  emitGoalUpdated(context, toSnapshot(context, state));
  context.runtime
    .get(ITelemetryService)
    .track2('goal_created', { actor, replace: input.replace === true });
  return toSnapshot(context, state);
}

function validateObjective(context: GoalOperationContext, value: string): string {
  const objective = value.trim();
  if (objective.length === 0) {
    throw new Error2(ErrorCodes.GOAL_OBJECTIVE_EMPTY, 'Goal objective cannot be empty');
  }
  if (objective.length > MAX_GOAL_OBJECTIVE_LENGTH) {
    throw new Error2(
      ErrorCodes.GOAL_OBJECTIVE_TOO_LONG,
      `Goal objective cannot exceed ${MAX_GOAL_OBJECTIVE_LENGTH} characters. Put long content in a file and reference the file path.`,
    );
  }
  return objective;
}

async function editGoalObjective(
  context: GoalOperationContext,
  input: EditGoalObjectiveInput,
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  const state = requireState(context);
  if (state.status === 'complete') {
    throw new Error2(
      ErrorCodes.GOAL_STATUS_INVALID,
      `Cannot edit a goal in status "${state.status}"`,
    );
  }
  const objective = validateObjective(context, input.objective);
  const criterionProvided = input.completionCriterion !== undefined;
  const criterion = criterionProvided
    ? normalizeCompletionCriterion(input.completionCriterion)
    : state.completionCriterion;
  if (objective === state.objective && criterion === state.completionCriterion) {
    return toSnapshot(context, state);
  }
  void context.runtime
    .dispatch(
      new GoalUpdate({
        agentId: context.runtime.agent.agentId,
        objective,
        ...(criterionProvided ? { completionCriterion: criterion ?? '' } : {}),
        actor,
      }),
    )
    .catch(onUnexpectedError);
  context.effects.objectiveRevision += 1;
  resetContinuationDiagnostics(context);
  const snapshot = toSnapshot(context, requireState(context));
  emitGoalUpdated(context, snapshot);
  return snapshot;
}

function prepareForGoalCreation(context: GoalOperationContext, replace: boolean): void {
  if (context.runtime.getState().goal === null) return;
  if (!replace) {
    throw new Error2(
      ErrorCodes.GOAL_ALREADY_EXISTS,
      'A goal already exists; use replace to start a new one',
    );
  }
  clearInternal(context, 'system');
}

async function pauseGoal(
  context: GoalOperationContext,
  input: GoalReasonInput = {},
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  const state = requireState(context);
  if (state.status === 'paused') return toSnapshot(context, state);
  if (state.status !== 'active') {
    throw new Error2(
      ErrorCodes.GOAL_STATUS_INVALID,
      `Cannot pause a goal in status "${state.status}"`,
    );
  }
  return applyLifecycle(context, state, 'paused', input.reason, actor);
}

async function pauseActiveGoal(
  context: GoalOperationContext,
  input: GoalReasonInput = {},
  actor: GoalActor = 'runtime',
): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active') return null;
  return applyLifecycle(context, state, 'paused', input.reason, actor);
}

async function resumeGoal(
  context: GoalOperationContext,
  input: ResumeGoalInput = {},
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  assertNoSpecRun(context);
  const state = requireState(context);
  if (state.status === 'active') return toSnapshot(context, state);
  assertGoalDriverAvailable(context);
  if (state.status !== 'paused' && state.status !== 'blocked') {
    throw new Error2(
      ErrorCodes.GOAL_NOT_RESUMABLE,
      `Cannot resume a goal in status "${state.status}"`,
    );
  }
  const continuePaused =
    actor === 'user' && state.status === 'paused' && input.continueIfPaused === true;
  const shouldContinue =
    continuePaused ||
    (actor === 'user' && state.status === 'blocked' && input.continueIfBlocked === true);
  const snapshot = applyLifecycle(context, state, 'active', input.reason, actor);
  const budgetBlocked = blockIfBudgetReached(context, requireState(context));
  if (budgetBlocked !== null) return budgetBlocked;
  if (!shouldContinue) return snapshot;
  if (
    context.effects.liveTurnId === undefined &&
    context.effects.pendingContinuation === undefined &&
    context.runtime.get(IAgentShellCommandService).hasForegroundCommand()
  ) {
    context.effects.resumeAfterShell = state.goalId;
  } else if (canLaunchContinuation(context)) {
    try {
      await context.runtime.get(IAgentLoopService).ready();
      if (canLaunchContinuation(context)) launchContinuationTurn(context, state.goalId);
    } catch (error) {
      await settleGoalAfterContinuationFailure(context, error, state.goalId);
      throw error;
    }
  } else if (
    continuePaused &&
    context.effects.liveTurnId !== undefined &&
    context.effects.pausedGoalTurns.has(context.effects.liveTurnId)
  ) {
    context.effects.resumeContinuation = {
      turnId: context.effects.liveTurnId,
      goalId: state.goalId,
    };
  }
  return snapshot;
}

async function continueAfterShell(context: GoalOperationContext): Promise<void> {
  const goalId = context.effects.resumeAfterShell;
  if (goalId === undefined) return;
  if (context.runtime.get(IAgentShellCommandService).hasForegroundCommand()) return;
  if (!isActiveGoal(context, goalId)) {
    context.effects.resumeAfterShell = undefined;
    return;
  }
  if (!canLaunchContinuation(context)) return;
  context.effects.resumeAfterShell = undefined;
  if (blockIfBudgetReached(context, requireState(context)) !== null) return;
  try {
    await context.runtime.get(IAgentLoopService).ready();
    if (canLaunchContinuation(context)) launchContinuationTurn(context, goalId);
  } catch (error) {
    await settleGoalAfterContinuationFailure(context, error, goalId);
  }
}

async function setBudgetLimits(
  context: GoalOperationContext,
  input: { readonly budgetLimits: GoalBudgetLimits },
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  const state = requireState(context);
  const budgetLimits = { ...state.budgetLimits, ...input.budgetLimits };
  void context.runtime
    .dispatch(new GoalUpdate({ agentId: context.runtime.agent.agentId, budgetLimits }))
    .catch(onUnexpectedError);
  const next = requireState(context);
  emitGoalUpdated(context, toSnapshot(context, next));
  context.runtime.get(ITelemetryService).track2('goal_budget_set', {
    actor,
    ...budgetTelemetryProperties(input.budgetLimits),
  });
  const blocked = blockIfBudgetReached(context, next);
  if (blocked !== null) return blocked;
  refreshWallClockDeadline(context, next);
  return toSnapshot(context, next);
}

async function cancelGoal(
  context: GoalOperationContext,
  _input: GoalReasonInput = {},
  actor: GoalActor = 'user',
): Promise<GoalSnapshot> {
  assertSupportedAgent(context);
  const state = requireState(context);
  const snapshot = toSnapshot(context, state);
  if (state.status === 'active' && context.effects.liveTurnId !== undefined) {
    context.runtime
      .get(IAgentLoopService)
      .cancel({ turnId: context.effects.liveTurnId }, abortError('Goal cancelled'));
  }
  clearInternal(context, actor);
  if (actor === 'user') {
    reminderOf(context.runtime).notify(GOAL_CANCELLED_REMINDER, {
      variant: 'goal_cancelled',
    });
  }
  return snapshot;
}

async function markBlocked(
  context: GoalOperationContext,
  input: GoalReasonInput = {},
  actor: GoalActor = 'runtime',
): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active') return null;
  const snapshot = applyLifecycle(context, state, 'blocked', input.reason, actor, {
    preserveLiveContinuation: true,
  });
  return snapshot;
}

async function markComplete(
  context: GoalOperationContext,
  input: GoalReasonInput = {},
  actor: GoalActor = 'model',
): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active') return null;
  dispatchCompletion(context, state, input.reason, actor);
  const completed = requireState(context);
  const snapshot = toSnapshot(context, completed);
  emitCompletion(context, completed, snapshot, input.reason, actor);
  trackStatusChanged(context, completed, actor);
  clearInternal(context, actor, { preserveLiveContinuation: true });
  return snapshot;
}

function dispatchCompletion(
  context: GoalOperationContext,
  state: GoalState,
  reason: string | undefined,
  actor: GoalActor,
): void {
  const wallClockMs = settleWallClock(context, state);
  void context.runtime
    .dispatch(
      new GoalUpdate({
        agentId: context.runtime.agent.agentId,
        status: 'complete',
        reason,
        wallClockMs,
        actor,
      }),
    )
    .catch(onUnexpectedError);
}

function emitCompletion(
  context: GoalOperationContext,
  state: GoalState,
  snapshot: GoalSnapshot,
  reason: string | undefined,
  actor: GoalActor,
): void {
  emitGoalUpdated(context, snapshot, {
    kind: 'completion',
    status: 'complete',
    reason,
    stats: statsOf(context, state),
    actor,
  });
}

async function pauseOnInterrupt(
  context: GoalOperationContext,
  input: GoalReasonInput = {},
): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  return pauseActiveGoal(context, input, 'user');
}

async function recordTokenUsage(
  context: GoalOperationContext,
  tokenDelta: number,
): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  return accountTokenUsage(context, tokenDelta);
}

async function incrementTurn(context: GoalOperationContext): Promise<GoalSnapshot | null> {
  assertSupportedAgent(context);
  return incrementGoalTurn(context);
}

function accountTokenUsage(
  context: GoalOperationContext,
  tokenDelta: number,
  goalId?: string,
): GoalSnapshot | null {
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active' || !matchesGoal(state, goalId)) return null;
  const tokensUsed = state.tokensUsed + Math.max(0, tokenDelta);
  void context.runtime
    .dispatch(new GoalUpdate({ agentId: context.runtime.agent.agentId, tokensUsed }))
    .catch(onUnexpectedError);
  const next = requireState(context);
  return blockIfBudgetReached(context, next) ?? toSnapshot(context, next);
}

function incrementGoalTurn(context: GoalOperationContext, goalId?: string): GoalSnapshot | null {
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active' || !matchesGoal(state, goalId)) return null;
  const turnsUsed = state.turnsUsed + 1;
  void context.runtime
    .dispatch(new GoalUpdate({ agentId: context.runtime.agent.agentId, turnsUsed }))
    .catch(onUnexpectedError);
  const next = requireState(context);
  emitGoalUpdated(context, toSnapshot(context, next));
  context.runtime.get(ITelemetryService).track2('goal_continued', { turns_used: next.turnsUsed });
  return toSnapshot(context, next);
}

function handleTurnLaunched(
  context: GoalOperationContext,
  turnId: number,
  origin: PromptOrigin,
  promptId?: string,
): void {
  cancelCheckin(context);
  context.effects.liveTurnId = turnId;
  context.effects.resumeAfterShell = undefined;
  context.effects.goalTurnTargets.delete(turnId);
  context.effects.exhaustedTurnBudgetGoals.delete(turnId);
  const pending = context.effects.pendingContinuation;
  const matchedPending =
    pending !== undefined &&
    (pending.turnId === undefined || pending.turnId === turnId) &&
    (promptId !== undefined
      ? pending.promptId === promptId
      : pending.turnId === turnId || isGoalContinuationOrigin(origin))
      ? pending
      : undefined;
  if (matchedPending !== undefined) {
    matchedPending.turnId = turnId;
    context.effects.pendingContinuationGoals.set(turnId, matchedPending.goalId);
  }
  if (!context.effects.goalDrivenTurns.has(turnId)) {
    const state = context.runtime.getState().goal;
    const continuationGoalId = matchedPending?.goalId
      ?? (isGoalContinuationOrigin(origin) ? context.effects.pendingContinuationGoals.get(turnId) : undefined);
    if (continuationGoalId !== undefined && state?.goalId !== continuationGoalId) {
      context.effects.goalDrivenTurns.set(turnId, continuationGoalId);
    } else if (state?.status === 'active' && blockIfBudgetReached(context, state) === null) {
      context.effects.goalDrivenTurns.set(turnId, state.goalId);
    }
  }
  context.effects.pendingContinuationGoals.delete(turnId);
  context.effects.goalOutcomeToolResultTurns.delete(turnId);
  context.effects.goalOutcomeContinuationTurns.delete(turnId);
  context.effects.turnObjectiveRevisions.set(turnId, context.effects.objectiveRevision);
}

function adoptStarterTurn(context: GoalOperationContext, actor: GoalActor): void {
  const turnId = context.effects.liveTurnId;
  if (turnId === undefined) return;
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active') return;
  if (!context.effects.turnObjectiveRevisions.has(turnId)) {
    context.effects.turnObjectiveRevisions.set(turnId, context.effects.objectiveRevision);
  }
  const goalId = context.effects.goalDrivenTurns.get(turnId);
  if (actor === 'model') context.effects.goalTurnTargets.set(turnId, state.goalId);
  if (toSnapshot(context, state).budget.turnBudgetReached) {
    context.effects.exhaustedTurnBudgetGoals.set(turnId, state.goalId);
  } else {
    context.effects.exhaustedTurnBudgetGoals.delete(turnId);
  }
  if (goalId !== undefined) return;
  context.effects.goalDrivenTurns.set(turnId, state.goalId);
  context.effects.countedGoalTurns.add(turnId);
  context.effects.goalStarterTurns.add(turnId);
}

async function handleBeforeStep(
  context: GoalOperationContext,
  ctx: BeforeStepContext,
): Promise<void> {
  const goalId = context.effects.goalDrivenTurns.get(ctx.turnId);
  if (goalId === undefined) return;
  if (context.effects.countedGoalTurns.has(ctx.turnId)) return;
  context.effects.countedGoalTurns.add(ctx.turnId);
  incrementGoalTurn(context, goalId);
}

function handleUsageRecorded(context: GoalOperationContext, ctx: UsageRecordedContext): void {
  if (ctx.agent !== context.runtime.agent) {
    const childGoalId = context.effects.childAgentGoals.get(ctx.agent.agentId);
    if (childGoalId === undefined) return;
    accountTokenUsage(context, chargeableTokens(ctx.usage), childGoalId);
    return;
  }
  const source = ctx.source;
  if (source === undefined || source.turnId === undefined) return;
  const goalId = context.effects.goalDrivenTurns.get(source.turnId);
  if (goalId === undefined) return;
  accountTokenUsage(context, chargeableTokens(ctx.usage), goalId);
}

function handleAfterStep(context: GoalOperationContext, ctx: AfterStepContext): void {
  if (stopAfterBudgetReached(context, ctx)) return;
  enqueueGoalOutcomeContinuation(context, ctx);
}

function stopAfterBudgetReached(context: GoalOperationContext, ctx: AfterStepContext): boolean {
  const goalId = goalTurnTarget(context, ctx.turnId);
  const state = context.runtime.getState().goal;
  const budget = state === null ? null : toSnapshot(context, state).budget;
  const turnBudgetBlocksCurrentTurn =
    budget?.turnBudgetReached === true &&
    (context.effects.exhaustedTurnBudgetGoals.get(ctx.turnId) === goalId ||
      (state?.status === 'blocked' &&
        state.terminalReason?.startsWith(GOAL_BUDGET_BLOCK_PREFIX) === true));
  if (
    goalId === undefined ||
    state === null ||
    state.goalId !== goalId ||
    budget === null ||
    (!budget.tokenBudgetReached && !budget.wallClockBudgetReached && !turnBudgetBlocksCurrentTurn)
  ) {
    return false;
  }
  const maxSteps = context.runtime
    .get(IConfigService)
    .get<LoopControl>(LOOP_CONTROL_SECTION)?.maxStepsPerTurn;
  if (
    (ctx.finishReason === 'tool_calls' || ctx.finishReason === 'completed') &&
    (ctx.tools?.length ?? 0) > 0 &&
    !context.effects.budgetGraceTurns.has(ctx.turnId) &&
    hasStepBudgetRemaining(maxSteps, ctx.step)
  ) {
    context.effects.budgetGraceTurns.add(ctx.turnId);
    reminderOf(context.runtime).notify(GOAL_BUDGET_STOP_REMINDER, {
      variant: GOAL_BUDGET_STOP_REMINDER_NAME,
    });
    return true;
  }
  ctx.stopTurn = true;
  return true;
}

function enqueueGoalOutcomeContinuation(
  context: GoalOperationContext,
  ctx: AfterStepContext,
): void {
  if (context.effects.goalOutcomeContinuationTurns.has(ctx.turnId)) return;
  const goalId = goalTurnTarget(context, ctx.turnId);
  const outcomeGoalId = context.effects.goalOutcomeToolResultTurns.get(ctx.turnId);
  context.effects.goalOutcomeToolResultTurns.delete(ctx.turnId);
  if (goalId === undefined || outcomeGoalId !== goalId) return;
  const state = context.runtime.getState().goal;
  if (state !== null && state.goalId !== goalId) return;
  context.effects.goalOutcomeContinuationTurns.add(ctx.turnId);
  const maxSteps = context.runtime
    .get(IConfigService)
    .get<LoopControl>(LOOP_CONTROL_SECTION)?.maxStepsPerTurn;
  if (!hasStepBudgetRemaining(maxSteps, ctx.step)) {
    ctx.stopTurn = true;
    return;
  }
  context.runtime.get(IAgentLoopService).notify({ bypassMaxSteps: true });
}

async function handleTurnEnded(
  context: GoalOperationContext,
  turnId: number,
  result: Pick<TurnEndedPayload, 'reason' | 'error'>,
): Promise<void> {
  const { goalId, lifecycleGoalId, starterTurn } = clearTurnTracking(context, turnId);
  const resumeContinuation = context.effects.resumeContinuation;
  if (resumeContinuation?.turnId === turnId) context.effects.resumeContinuation = undefined;
  if (resumeContinuation?.turnId === turnId && result.reason === 'cancelled') {
    const state = context.runtime.getState().goal;
    if (state === null || state.status !== 'active' || state.goalId !== resumeContinuation.goalId) {
      return;
    }
    if (blockIfBudgetReached(context, state) !== null) return;
    launchContinuationTurn(context, resumeContinuation.goalId);
    return;
  }
  if (goalId === undefined || lifecycleGoalId === undefined) return;
  const stepCapped = isMaxStepsTurnFailure(result);
  if (
    !stepCapped &&
    (result.reason === 'blocked' || result.reason === 'cancelled' || result.reason === 'failed')
  ) {
    await settleAbnormalTurn(context, result, lifecycleGoalId);
    return;
  }
  if (starterTurn) incrementGoalTurn(context, goalId);

  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active' || state.goalId !== lifecycleGoalId) return;
  if (blockIfBudgetReached(context, state) !== null) return;
  const revision = context.effects.objectiveRevision;
  const checkin = new AbortController();
  context.effects.checkin = checkin;
  const verdict = await evaluateGoalCondition(context, state, checkin.signal);
  if (context.effects.checkin !== checkin) return;
  context.effects.checkin = undefined;
  if (!isActiveGoal(context, lifecycleGoalId) || !canLaunchContinuation(context)) return;
  if (revision !== context.effects.objectiveRevision) {
    launchContinuationTurn(context, lifecycleGoalId);
    return;
  }
  if (verdict !== null) {
    if (verdict.impossible === true) {
      resetContinuationDiagnostics(context);
      await markBlocked(context, { reason: verdict.reason }, 'runtime');
      return;
    }
    if (verdict.ok) {
      resetContinuationDiagnostics(context);
      await markComplete(context, { reason: verdict.reason }, 'runtime');
      return;
    }
  }
  const diagnostics = updateContinuationDiagnostics(context, stepCapped, verdict);
  launchContinuationTurn(context, lifecycleGoalId, stepCapped, verdict?.reason, diagnostics);
}

function cancelCheckin(context: GoalOperationContext): void {
  const checkin = context.effects.checkin;
  context.effects.checkin = undefined;
  checkin?.abort();
}

async function evaluateGoalCondition(
  context: GoalOperationContext,
  state: GoalState,
  signal: AbortSignal,
): Promise<JudgeVerdict | null> {
  let judge: IAgentGoalJudgeService;
  try {
    judge = context.runtime.get(IAgentGoalJudgeService);
  } catch (error) {
    warnJudgeUnavailable(context, state.goalId, error);
    return null;
  }
  try {
    return await judge.evaluate(toSnapshot(context, state), {
      mode: 'checkin',
      signal,
      onPhase: (update) => {
        const current = context.runtime.getState().goal;
        if (!signal.aborted && current?.goalId === state.goalId && current.objective === state.objective) {
          emitGoalJudgeChange(context, current, update);
        }
      },
    });
  } catch (error) {
    if (!signal.aborted) warnJudgeUnavailable(context, state.goalId, error);
    return null;
  }
}

function warnJudgeUnavailable(context: GoalOperationContext, goalId: string, error: unknown): void {
  try {
    context.runtime.get(ILogService).warn('goal.judge.unavailable', {
      goalId,
      error: normalizeGoalErrorPayload(error).message,
    });
  } catch {
    onUnexpectedError(error);
  }
}

function clearTurnTracking(
  context: GoalOperationContext,
  turnId: number,
): {
  readonly goalId?: string;
  readonly lifecycleGoalId?: string;
  readonly starterTurn: boolean;
} {
  if (context.effects.pendingContinuation?.turnId === turnId) {
    context.effects.pendingContinuation = undefined;
  }
  if (context.effects.liveTurnId === turnId) context.effects.liveTurnId = undefined;
  const goalId = context.effects.goalDrivenTurns.get(turnId);
  const lifecycleGoalId = goalTurnTarget(context, turnId);
  const starterTurn = context.effects.goalStarterTurns.delete(turnId);
  context.effects.goalDrivenTurns.delete(turnId);
  context.effects.countedGoalTurns.delete(turnId);
  context.effects.goalOutcomeToolResultTurns.delete(turnId);
  context.effects.goalOutcomeContinuationTurns.delete(turnId);
  context.effects.budgetGraceTurns.delete(turnId);
  context.effects.pendingContinuationGoals.delete(turnId);
  context.effects.goalTurnTargets.delete(turnId);
  context.effects.turnObjectiveRevisions.delete(turnId);
  context.effects.exhaustedTurnBudgetGoals.delete(turnId);
  context.effects.pausedGoalTurns.delete(turnId);
  return { goalId, lifecycleGoalId, starterTurn };
}

async function settleAbnormalTurn(
  context: GoalOperationContext,
  result: Pick<TurnEndedPayload, 'reason' | 'error'>,
  goalId: string,
): Promise<boolean> {
  if (!isActiveGoal(context, goalId)) return false;
  if (result.reason === 'blocked') {
    await markBlocked(context, { reason: 'Blocked by UserPromptSubmit hook' });
    return true;
  }
  if (result.reason === 'cancelled') {
    await pauseOnInterrupt(context, { reason: GoalPauseReason.INTERRUPTION });
    return true;
  }
  if (result.reason === 'failed') {
    await pauseActiveGoal(context, { reason: goalFailurePauseReason(result.error) });
    return true;
  }
  return false;
}

async function settleGoalAfterContinuationFailure(
  context: GoalOperationContext,
  error: unknown,
  goalId: string | undefined,
): Promise<void> {
  if (goalId === undefined || !isActiveGoal(context, goalId)) return;
  try {
    const reason = pauseReasonWithMessage(
      GOAL_CONTINUATION_FAILURE_PAUSE_PREFIX,
      normalizeGoalErrorPayload(error).message,
    );
    await pauseActiveGoal(context, { reason }, 'system');
  } catch {}
}

function isTaskOutputAvailable(context: GoalOperationContext): boolean {
  return (
    context.runtime.get(IAgentToolRegistryService).resolve('TaskOutput') !== undefined &&
    context.runtime.get(IAgentToolPolicyService).isToolActive('TaskOutput')
  );
}

function isNotifyUserAvailable(context: GoalOperationContext): boolean {
  try {
    return (
      notifyUserAvailable(
        context.runtime.get(IFlagService),
        context.runtime.get(IBootstrapService),
      ) &&
      context.runtime.get(IAgentToolRegistryService).resolve(NOTIFY_USER_TOOL_NAME) !== undefined &&
      context.runtime.get(IAgentToolPolicyService).isToolActive(NOTIFY_USER_TOOL_NAME)
    );
  } catch {
    return false;
  }
}

function resetContinuationDiagnostics(context: GoalOperationContext): void {
  context.effects.lastJudgeRejectionKey = undefined;
  context.effects.consecutiveJudgeRejections = 0;
  context.effects.consecutiveStepCaps = 0;
}

function updateContinuationDiagnostics(
  context: GoalOperationContext,
  stepCapped: boolean,
  verdict: JudgeVerdict | null,
): ContinuationDiagnostics {
  context.effects.consecutiveStepCaps = stepCapped ? context.effects.consecutiveStepCaps + 1 : 0;
  if (verdict !== null && !verdict.ok && verdict.impossible !== true) {
    const key = normalizeJudgeReasonKey(verdict.reason);
    if (key.length > 0 && key === context.effects.lastJudgeRejectionKey) {
      context.effects.consecutiveJudgeRejections += 1;
    } else {
      context.effects.lastJudgeRejectionKey = key;
      context.effects.consecutiveJudgeRejections = 1;
    }
  } else {
    context.effects.lastJudgeRejectionKey = undefined;
    context.effects.consecutiveJudgeRejections = 0;
  }
  return {
    consecutiveJudgeRejections: context.effects.consecutiveJudgeRejections,
    consecutiveStepCaps: context.effects.consecutiveStepCaps,
  };
}

function launchContinuationTurn(
  context: GoalOperationContext,
  goalId: string,
  stepCapped = false,
  judgeReason?: string,
  diagnostics?: ContinuationDiagnostics,
): void {
  if (!isActiveGoal(context, goalId)) return;
  if (context.effects.pendingContinuation !== undefined) return;
  const state = context.runtime.getState().goal;
  const prompt =
    state === null
      ? stepCapped
        ? GOAL_STEP_CAP_CONTINUATION_PROMPT
        : GOAL_CONTINUATION_PROMPT
      : buildContinuationPrompt(state, stepCapped, judgeReason, diagnostics);
  const message: ContextMessage = {
    role: 'user',
    content: [
      {
        type: 'text',
        text: prompt,
      },
    ],
    toolCalls: [],
    origin: GOAL_CONTINUATION_ORIGIN,
  };
  const loop = context.runtime.get(IAgentLoopService);
  const { id } = loop.submit(
    loopUserEntry({
      message: { role: 'user', content: message.content },
      meta: { origin: message.origin },
    }),
  );
  const pending: PendingContinuation = { promptId: id, goalId };
  context.effects.pendingContinuation = pending;
}

function canLaunchContinuation(context: GoalOperationContext): boolean {
  if (context.effects.liveTurnId !== undefined || context.effects.pendingContinuation !== undefined)
    return false;
  const status = context.runtime.get(IAgentLoopService).snapshot();
  return status.state === 'idle' && !status.paused && !status.hasPendingRequests && status.queue.length === 0;
}

function isActiveGoal(context: GoalOperationContext, goalId: string): boolean {
  const state = context.runtime.getState().goal;
  return state?.status === 'active' && state.goalId === goalId;
}

function isStaleGoalToolCall(context: GoalOperationContext, ctx: AgentToolDecisionContext): boolean {
  const toolName = ctx.call.name;
  if (!isGoalMutationTool(toolName)) return false;
  const goalId = goalTurnTarget(context, ctx.context.turnId);
  if (goalId === undefined) return false;
  return context.runtime.getState().goal?.goalId !== goalId;
}

function goalTurnTarget(context: GoalOperationContext, turnId: number): string | undefined {
  return context.effects.goalTurnTargets.get(turnId) ?? context.effects.goalDrivenTurns.get(turnId);
}

function cancelPendingContinuation(
  context: GoalOperationContext,
  preserveLiveContinuation = false,
  reason?: unknown,
): void {
  cancelCheckin(context);
  const pending = context.effects.pendingContinuation;
  if (preserveLiveContinuation && pending?.turnId === context.effects.liveTurnId) return;
  context.effects.pendingContinuation = undefined;
  if (pending === undefined) return;
  const cancellation = reason ?? abortError('Goal continuation cancelled');
  context.runtime
    .get(IAgentLoopService)
    .cancel(
      pending.turnId !== undefined ? { turnId: pending.turnId } : { promptId: pending.promptId },
      cancellation,
    );
}

async function normalizeAfterReplay(context: GoalOperationContext): Promise<void> {
  appendForkClearedReminder(context);
  context.runtime.send({ type: 'goal.deadline.clear' });
  context.effects.liveWallClockStartedAt = undefined;
  const state = context.runtime.getState().goal;
  if (state === null) return;
  if (state.status === 'complete') {
    clearInternal(context, 'runtime', { emit: false, track: false });
    return;
  }
  if (state.status !== 'active') return;

  const reason = 'Paused after agent resume';
  await context.runtime
    .dispatch(
      new GoalUpdate({
        agentId: context.runtime.agent.agentId,
        status: 'paused',
        reason,
        wallClockMs: settleWallClock(context, state),
        actor: 'runtime',
      }),
    )
    .catch(onUnexpectedError);
  trackStatusChanged(context, requireState(context), 'runtime');
}

function appendForkClearedReminder(context: GoalOperationContext): void {
  if (!context.runtime.getState().forkNotice.reminderPending) return;
  reminderOf(context.runtime).notify(GOAL_FORK_CLEARED_REMINDER, {
    variant: GOAL_FORK_CLEARED_REMINDER_NAME,
  });
}

function clearInternal(
  context: GoalOperationContext,
  actor: GoalActor,
  opts: {
    readonly emit?: boolean;
    readonly track?: boolean;
    readonly preserveLiveContinuation?: boolean;
  } = {},
): void {
  if (context.runtime.getState().goal === null) return;
  context.effects.resumeContinuation = undefined;
  context.effects.resumeAfterShell = undefined;
  cancelPendingContinuation(context, opts.preserveLiveContinuation === true);
  context.runtime.send({ type: 'goal.deadline.clear' });
  context.effects.liveWallClockStartedAt = undefined;
  context.effects.turnObjectiveRevisions.clear();
  resetContinuationDiagnostics(context);
  void context.runtime
    .dispatch(new GoalClear({ agentId: context.runtime.agent.agentId }))
    .catch(onUnexpectedError);
  if (opts.emit !== false) emitGoalUpdated(context, null);
  if (opts.track !== false)
    context.runtime.get(ITelemetryService).track2('goal_cleared', { actor });
}

function applyLifecycle(
  context: GoalOperationContext,
  state: GoalState,
  status: GoalStatus,
  reason: string | undefined,
  actor: GoalActor,
  opts: {
    readonly preserveLiveContinuation?: boolean;
    readonly cancellationReason?: unknown;
  } = {},
): GoalSnapshot {
  const wallClockMs = settleWallClock(context, state);
  const wallClockResumedAt = status === 'active' ? Date.now() : undefined;
  if (status === 'active') {
    context.effects.liveWallClockStartedAt = context.runtime.get(IGoalDeadlineScheduler).now();
    resetContinuationDiagnostics(context);
  } else if (state.status === 'active') {
    resetContinuationDiagnostics(context);
    context.effects.resumeContinuation = undefined;
    context.effects.resumeAfterShell = undefined;
    const liveTurnId = context.effects.liveTurnId;
    if (
      status === 'paused' &&
      liveTurnId !== undefined &&
      (context.effects.goalDrivenTurns.has(liveTurnId) ||
        context.effects.pendingContinuation?.turnId === liveTurnId)
    ) {
      context.effects.pausedGoalTurns.add(liveTurnId);
    }
    cancelPendingContinuation(
      context,
      opts.preserveLiveContinuation === true,
      opts.cancellationReason,
    );
    context.runtime.send({ type: 'goal.deadline.clear' });
    context.effects.liveWallClockStartedAt = undefined;
  }
  void context.runtime
    .dispatch(
      new GoalUpdate({
        agentId: context.runtime.agent.agentId,
        status,
        reason,
        wallClockMs,
        wallClockResumedAt,
        actor,
      }),
    )
    .catch(onUnexpectedError);
  const next = requireState(context);
  if (status === 'active') adoptStarterTurn(context, actor);
  if (status === 'active') refreshWallClockDeadline(context, next);
  emitGoalUpdated(context, toSnapshot(context, next), { kind: 'lifecycle', status, reason, actor });
  trackStatusChanged(context, next, actor);
  return toSnapshot(context, next);
}

function trackStatusChanged(
  context: GoalOperationContext,
  state: GoalState,
  actor: GoalActor,
): void {
  context.runtime.get(ITelemetryService).track2('goal_status_changed', {
    actor,
    status: state.status,
    turns_used: state.turnsUsed,
    tokens_used: state.tokensUsed,
    wall_clock_ms: liveWallClockMs(context, state),
    ...budgetTelemetryProperties(state.budgetLimits),
  });
}

function requireState(context: GoalOperationContext): GoalState {
  const state = context.runtime.getState().goal;
  if (state === null) {
    throw new Error2(ErrorCodes.GOAL_NOT_FOUND, 'No current goal');
  }
  return state;
}

function emitGoalJudgeChange(
  context: GoalOperationContext,
  state: GoalState,
  update: GoalJudgePhaseUpdate,
): void {
  emitGoalUpdated(context, toSnapshot(context, state), {
    kind: 'judge',
    judgePhase: update.phase,
    judgeMode: update.mode,
    judgePath: update.path,
    judgeOk: update.ok,
    judgeImpossible: update.impossible,
    judgeAgentId: update.agentId,
    reason: update.reason,
  });
}

function emitGoalUpdated(
  context: GoalOperationContext,
  snapshot: GoalSnapshot | null,
  change?: GoalChange,
): void {
  void context.runtime
    .dispatch(new GoalUpdated({ agentId: context.runtime.agent.agentId, snapshot, change }))
    .catch(onUnexpectedError);
}

function settleWallClock(context: GoalOperationContext, state: GoalState): number {
  if (state.status === 'active' && context.effects.liveWallClockStartedAt !== undefined) {
    return (
      state.wallClockMs +
      Math.max(
        0,
        context.runtime.get(IGoalDeadlineScheduler).now() - context.effects.liveWallClockStartedAt,
      )
    );
  }
  return state.wallClockMs;
}

function liveWallClockMs(context: GoalOperationContext, state: GoalState): number {
  if (state.status === 'active' && context.effects.liveWallClockStartedAt !== undefined) {
    return (
      state.wallClockMs +
      Math.max(
        0,
        context.runtime.get(IGoalDeadlineScheduler).now() - context.effects.liveWallClockStartedAt,
      )
    );
  }
  return state.wallClockMs;
}

function statsOf(context: GoalOperationContext, state: GoalState): GoalChangeStats {
  return {
    turnsUsed: state.turnsUsed,
    tokensUsed: state.tokensUsed,
    wallClockMs: liveWallClockMs(context, state),
  };
}

function toSnapshot(context: GoalOperationContext, state: GoalState): GoalSnapshot {
  const wallClockMs = liveWallClockMs(context, state);
  return {
    goalId: state.goalId,
    objective: state.objective,
    completionCriterion: state.completionCriterion,
    status: state.status,
    turnsUsed: state.turnsUsed,
    tokensUsed: state.tokensUsed,
    inputTokensUsed: state.inputTokensUsed,
    outputTokensUsed: state.outputTokensUsed,
    wallClockMs,
    budget: computeBudgetReport(state, wallClockMs),
    terminalReason: state.terminalReason,
    createdAt: state.createdAt,
    updatedAt: state.updatedAt,
  };
}

function blockIfBudgetReached(
  context: GoalOperationContext,
  state: GoalState,
): GoalSnapshot | null {
  if (state.status !== 'active') return null;
  const reason = goalBudgetBlockReason(toSnapshot(context, state).budget);
  if (reason === undefined) return null;
  return applyLifecycle(context, state, 'blocked', reason, 'runtime', {
    preserveLiveContinuation: true,
  });
}

function refreshWallClockDeadline(context: GoalOperationContext, _state: GoalState): void {
  context.runtime.send({ type: 'goal.deadline.refresh' });
}

function wallClockDeadlineDelay(context: GoalOperationContext): number | undefined {
  const state = context.runtime.getState().goal;
  const budgetMs = state?.budgetLimits.wallClockBudgetMs;
  if (
    state === null ||
    state.status !== 'active' ||
    budgetMs === undefined ||
    context.effects.liveWallClockStartedAt === undefined
  )
    return undefined;
  return Math.min(2_147_483_647, Math.max(0, budgetMs - liveWallClockMs(context, state)));
}

function handleWallClockDeadline(context: GoalOperationContext): void {
  context.runtime.send({ type: 'goal.deadline.clear' });
  const state = context.runtime.getState().goal;
  if (state === null || state.status !== 'active') return;
  const budgetMs = state.budgetLimits.wallClockBudgetMs;
  if (budgetMs === undefined) return;
  if (liveWallClockMs(context, state) < budgetMs) {
    refreshWallClockDeadline(context, state);
    return;
  }
  const reason = goalBudgetBlockReason(toSnapshot(context, state).budget);
  if (reason === undefined) return;
  const cancellation = abortError(reason);
  const liveTurnId = context.effects.liveTurnId;
  const pendingTurnId = context.effects.pendingContinuation?.turnId;
  applyLifecycle(context, state, 'blocked', reason, 'runtime', {
    cancellationReason: cancellation,
  });
  if (liveTurnId !== undefined && liveTurnId !== pendingTurnId) {
    context.runtime.get(IAgentLoopService).cancel({ turnId: liveTurnId }, cancellation);
  }
}

function computeBudgetReport(state: GoalState, wallClockMs: number): GoalBudgetReport {
  const tokenBudget = state.budgetLimits.tokenBudget ?? null;
  const turnBudget = state.budgetLimits.turnBudget ?? null;
  const wallClockBudgetMs = state.budgetLimits.wallClockBudgetMs ?? null;

  const tokenBudgetReached = tokenBudget !== null && state.tokensUsed >= tokenBudget;
  const turnBudgetReached = turnBudget !== null && state.turnsUsed >= turnBudget;
  const wallClockBudgetReached = wallClockBudgetMs !== null && wallClockMs >= wallClockBudgetMs;

  return {
    tokenBudget,
    turnBudget,
    wallClockBudgetMs,
    remainingTokens: tokenBudget === null ? null : Math.max(0, tokenBudget - state.tokensUsed),
    remainingTurns: turnBudget === null ? null : Math.max(0, turnBudget - state.turnsUsed),
    remainingWallClockMs:
      wallClockBudgetMs === null ? null : Math.max(0, wallClockBudgetMs - wallClockMs),
    tokenBudgetReached,
    turnBudgetReached,
    wallClockBudgetReached,
    overBudget: tokenBudgetReached || turnBudgetReached || wallClockBudgetReached,
    inputTokensUsed: state.inputTokensUsed,
    outputTokensUsed: state.outputTokensUsed,
  };
}

function matchesGoal(state: GoalState, goalId: string | undefined): boolean {
  return goalId === undefined || state.goalId === goalId;
}

function isGoalMutationTool(toolName: string): boolean {
  return toolName === 'CreateGoal' || toolName === 'UpdateGoal' || toolName === 'SetGoalBudget';
}

function toGoalStartReviewPermissionMode(label: string | undefined): PermissionMode | undefined {
  if (label === 'auto' || label === 'yolo' || label === 'manual') return label;
  return undefined;
}

function goalBudgetBlockReason(budget: GoalBudgetReport): string | undefined {
  const reached: string[] = [];
  if (budget.turnBudgetReached) {
    reached.push(`turn budget ${budget.turnBudget ?? ''}`.trim());
  }
  if (budget.tokenBudgetReached) {
    reached.push(`token budget ${budget.tokenBudget ?? ''}`.trim());
  }
  if (budget.wallClockBudgetReached) {
    reached.push(`wall-clock budget ${budget.wallClockBudgetMs ?? ''}ms`.trim());
  }
  return reached.length === 0 ? undefined : `${GOAL_BUDGET_BLOCK_PREFIX}: ${reached.join(', ')}`;
}

function budgetTelemetryProperties(limits: GoalBudgetLimits): GoalBudgetProperties {
  return {
    has_token_budget: limits.tokenBudget !== undefined,
    has_turn_budget: limits.turnBudget !== undefined,
    has_wall_clock_budget: limits.wallClockBudgetMs !== undefined,
  };
}

function normalizeCompletionCriterion(value: string | undefined): string | undefined {
  const trimmed = value?.trim();
  if (!trimmed?.length) return undefined;
  return trimmed.length > MAX_GOAL_COMPLETION_CRITERION_LENGTH
    ? trimmed.slice(0, MAX_GOAL_COMPLETION_CRITERION_LENGTH)
    : trimmed;
}

function hasStepBudgetRemaining(maxSteps: number | undefined, currentStep: number): boolean {
  return maxSteps === undefined || maxSteps <= 0 || currentStep < maxSteps;
}

function isTerminalUpdateGoalResult(
  toolName: string,
  args: unknown,
  result: AgentToolResultData,
): boolean {
  if (toolName !== 'UpdateGoal' || result.isError === true || result.stopTurn !== true) {
    return false;
  }
  if (!isPlainRecord(args)) return false;
  const status = args['status'];
  return status === 'complete' || status === 'blocked';
}

function isMaxStepsTurnFailure(result: Pick<TurnEndedPayload, 'reason' | 'error'>): boolean {
  return (
    result.reason === 'failed' &&
    normalizeGoalErrorPayload(result.error).code === LoopErrors.codes.LOOP_MAX_STEPS_EXCEEDED
  );
}

function goalFailurePauseReason(error: unknown): string {
  const payload = normalizeGoalErrorPayload(error);
  switch (payload.code) {
    case ErrorCodes.PROVIDER_RATE_LIMIT:
      return GOAL_RATE_LIMIT_PAUSE_REASON;
    case ErrorCodes.PROVIDER_CONNECTION_ERROR:
      return pauseReasonWithMessage(GOAL_PROVIDER_CONNECTION_PAUSE_PREFIX, payload.message);
    case ErrorCodes.PROVIDER_AUTH_ERROR:
      return pauseReasonWithMessage(GOAL_PROVIDER_AUTH_PAUSE_PREFIX, payload.message);
    case ErrorCodes.PROVIDER_FILTERED:
      return GOAL_PROVIDER_FILTERED_PAUSE_REASON;
    case ErrorCodes.PROVIDER_API_ERROR:
      return pauseReasonWithMessage(GOAL_PROVIDER_API_PAUSE_PREFIX, payload.message);
    case ErrorCodes.MODEL_NOT_CONFIGURED:
      return pauseReasonWithMessage(GOAL_MODEL_CONFIG_PAUSE_PREFIX, LLM_NOT_SET_MESSAGE);
    case ErrorCodes.MODEL_CONFIG_INVALID:
      return pauseReasonWithMessage(GOAL_MODEL_CONFIG_PAUSE_PREFIX, payload.message);
    default:
      return pauseReasonWithMessage(GOAL_RUNTIME_PAUSE_PREFIX, payload.message);
  }
}

function normalizeGoalErrorPayload(error: unknown): KimiErrorPayload {
  const payload = toKimiErrorPayload(error);
  if (payload.code === ErrorCodes.MODEL_NOT_CONFIGURED) {
    return { ...payload, message: LLM_NOT_SET_MESSAGE };
  }
  return payload;
}

function pauseReasonWithMessage(prefix: string, message: string | undefined): string {
  const trimmed = message?.trim();
  return trimmed === undefined || trimmed.length === 0 ? prefix : `${prefix}: ${trimmed}`;
}

function createGoalEffectHandlers(runtime: AgentActorContext<GoalRuntimeState>) {
  const context = goalOperationContext(runtime);
  return {
    deadlineDelay: () => wallClockDeadlineDelay(context),
    deadlineFired: () => {
      handleWallClockDeadline(context);
    },
    injection: {
      getGoal: () => getGoal(context).goal,
      isTaskOutputEnabled: () => isTaskOutputAvailable(context),
      isNotifyUserEnabled: () => isNotifyUserAvailable(context),
    },
    normalize: () => normalizeAfterReplay(context),
    closing: (agent: AgentContext) => {
      if (agent !== runtime.agent) return;
      const state = runtime.getState().goal;
      if (state === null || state.status !== 'active') return;
      applyLifecycle(context, state, 'paused', 'Paused after agent closed', 'runtime');
    },
    childCreated: ({ context: childContext, meta }: AgentScopeCreatedEvent) => {
      if (
        childContext.agentId === runtime.agent.agentId ||
        meta === undefined ||
        subagentParentAgentId(meta) !== runtime.agent.agentId
      ) {
        return;
      }
      const liveTurnId = context.effects.liveTurnId;
      const turnGoalId =
        liveTurnId === undefined ? undefined : context.effects.goalDrivenTurns.get(liveTurnId);
      const state = runtime.getState().goal;
      const goalId = turnGoalId ?? (state?.status === 'active' ? state.goalId : undefined);
      if (goalId !== undefined) {
        context.effects.childAgentGoals.set(childContext.agentId, goalId);
      }
    },
    childClosed: (agent: AgentContext) => {
      context.effects.childAgentGoals.delete(agent.agentId);
    },
    turnStarted: (turnId: number, origin: PromptOrigin, promptId?: string) => {
      handleTurnLaunched(context, turnId, origin, promptId);
    },
    foregroundCommandFinished: () => {
      if (context.effects.resumeAfterShell === undefined) return;
      void continueAfterShell(context);
    },
    usageRecorded: (usage: UsageRecordedContext) => {
      handleUsageRecorded(context, usage);
    },
    beforeStep: (step: BeforeStepContext) => handleBeforeStep(context, step),
    afterStep: (step: AfterStepContext) => {
      handleAfterStep(context, step);
    },
    approval: async (decisionContext: AgentToolDecisionContext): Promise<ToolAuthorizationDecision | void> => {
      const permissionMode = runtime.get(IAgentPermissionModeService);
      if (
        decisionContext.call.name !== 'CreateGoal' ||
        permissionMode.mode === 'auto' ||
        toolExecutionMetadata(decisionContext.prepared, decisionContext.call.name)?.display?.kind !== 'goal_start'
      ) return undefined;
      const decision = await runtime.get(IAgentToolApprovalService).requestToolApproval(
        toPermissionPolicyContext(decisionContext),
        {
          kind: 'ask',
          reviewable: 'never',
          resolveApproval: (approval) => {
            if (approval.decision !== 'approved') return;
            const mode = toGoalStartReviewPermissionMode(approval.selectedLabel);
            if (mode !== undefined && mode !== permissionMode.mode) permissionMode.setMode(mode);
            return;
          },
        },
        'goal-start-review-ask',
      );
      if (decision?.kind === 'deny') return decision;
      return { kind: 'approve' };
    },
    veto: (decisionContext: AgentToolDecisionContext): ToolCallRejection | void => {
      if (isStaleGoalToolCall(context, decisionContext)) {
        return rejectToolCall(decisionContext, { output: GOAL_STALE_TOOL_RESULT });
      }
      if (context.effects.budgetGraceTurns.has(decisionContext.context.turnId)) {
        return rejectToolCall(decisionContext, { output: GOAL_BUDGET_TOOLS_REJECTED_MESSAGE });
      }
      return undefined;
    },
    toolCompleted: (tool: {
      readonly turnId: number;
      readonly toolName: string;
      readonly args: unknown;
      readonly result: AgentToolResultData;
    }) => {
      const goalId = goalTurnTarget(context, tool.turnId);
      if (goalId !== undefined && isTerminalUpdateGoalResult(tool.toolName, tool.args, tool.result)) {
        context.effects.goalOutcomeToolResultTurns.set(tool.turnId, goalId);
      }
    },
    turnEnded: (turnId: number, result: Pick<TurnEndedPayload, 'reason' | 'error'>) => {
      const goalId = goalTurnTarget(context, turnId);
      void handleTurnEnded(context, turnId, result).catch((error) =>
        settleGoalAfterContinuationFailure(context, error, goalId),
      );
    },
    turnAnnounced: (turnId: number, promptIds: readonly string[]) => {
      const pending = context.effects.pendingContinuation;
      if (pending !== undefined && pending.turnId === undefined && promptIds.includes(pending.promptId)) {
        pending.turnId = turnId;
      }
    },
    pendingCanceled: (promptId: string) => {
      if (context.effects.pendingContinuation?.promptId === promptId) {
        context.effects.pendingContinuation = undefined;
      }
    },
  };
}

const goalEffects = fromCallback(
  ({
    input,
    receive,
  }: {
    input: {
      readonly runtime: AgentActorContext<GoalRuntimeState>;
      readonly restore: AgentActorRestoreEvent;
    };
    receive: (listener: (event: GoalEffectEvent) => void) => void;
  }) => {
    const handlers = createGoalEffectHandlers(input.runtime);
    const deadline = new MutableDisposable<IDisposable>();
    receive((event) => {
      deadline.clear();
      if (event.type === 'goal.deadline.refresh') {
        const delay = handlers.deadlineDelay();
        if (delay !== undefined) {
          deadline.value = input.runtime
            .get(IGoalDeadlineScheduler)
            .schedule(delay, handlers.deadlineFired);
        }
      }
    });
    const disposables: IDisposable[] = [deadline];
    if (input.runtime.agent.agentId === MAIN_AGENT_ID) {
      const lifecycle = input.runtime.get(IAgentLifecycleService);
      disposables.push(lifecycle.onWillClose(handlers.closing));
      if (typeof lifecycle.onDidCreateScope === 'function') {
        disposables.push(lifecycle.onDidCreateScope(handlers.childCreated));
      }
      if (typeof lifecycle.onDidClose === 'function') {
        disposables.push(lifecycle.onDidClose(handlers.childClosed));
      }
      disposables.push(
        new GoalInjection(
          handlers.injection,
          reminderOf(input.runtime),
          input.runtime.get(IAgentContextMemoryService),
        ),
      );
      disposables.push(
        input.runtime
          .get(IAgentShellCommandService)
          .onDidFinishForegroundCommand(handlers.foregroundCommandFinished),
      );
      disposables.push(input.runtime.get(ISessionUsageService).onDidRecord(handlers.usageRecorded));
      const loop = input.runtime.get(IAgentLoopService);
      const bus = input.runtime.get(IEventBus);
      disposables.push(
        onCoreTurnLifecycle(
          bus,
          {
            onStarted: (turnId, envelope, started) => {
              void envelope;
              handlers.turnStarted(turnId, started.origin, started.promptId);
            },
            onEnded: (event, envelope) => {
              handlers.turnEnded(
                event.turnId,
                turnOutcomeResult(event.outcome, envelope.committed),
              );
            },
          },
          {
            fallbackMessage: () =>
              typeof loop.rawHistory === 'function'
                ? lastUserMessage(loop.rawHistory())
                : undefined,
          },
        ),
      );
      disposables.push(bus.subscribe(CoreLoopEvent, (envelope) => {
        const event = envelope.event;
        if (event.type === 'turn.started') {
          handlers.turnAnnounced(event.turnId, event.promptIds);
          return;
        }
        if (event.type === 'prompt.canceled') {
          if (event.canceled) handlers.pendingCanceled(event.promptId);
          return;
        }
        if (event.type !== 'turn.ended') return;
        if (event.outcome.type !== 'blocked' && event.outcome.type !== 'failed') return;
        for (const id of event.promptIds) handlers.pendingCanceled(id);
      }));
      disposables.push(bus.subscribe(PromptAborted, (event) => {
        handlers.pendingCanceled(event.promptId);
      }));
      disposables.push(
        loop.hooks.onWillBeginStep.register('goal-count-turn', async (context, next) => {
          await handlers.beforeStep(context);
          await next();
        }),
      );
      disposables.push(
        loop.hooks.onDidFinishStep.register('goal-outcome-continuation', async (context, next) => {
          handlers.afterStep(context);
          await next();
        }),
      );
      const tools = input.runtime.get(IAgentToolExecutorService);
      disposables.push(tools.registerHook({ starting: handlers.veto }));
      disposables.push(input.runtime.get(IAgentPermissionGate).registerAuthorization(handlers.approval));
      disposables.push(
        tools.registerHook({
          afterExecute: (context) => {
            const content = context.result.content;
            const output = content.every((part) => part.type === 'text')
              ? content.map((part) => (part.type === 'text' ? part.text : '')).join('')
              : content;
            const result: AgentToolResultData = {
              output,
              ...(context.result.outcome.type === 'success' ? {} : { isError: true as const }),
              ...(context.result.stopTurn === true ? { stopTurn: true } : {}),
            };
            handlers.toolCompleted({
              turnId: context.context.turnId,
              toolName: context.call.name,
              args: context.args,
              result,
            });
          },
        }),
      );
      input.restore.waitUntil(handlers.normalize());
    }
    return () => {
      for (let index = disposables.length - 1; index >= 0; index -= 1) {
        disposables[index]!.dispose();
      }
    };
  },
);

const goalActorLogic = setup({
  types: {} as {
    context: GoalActorContext;
    input: AgentActorContext<GoalRuntimeState>;
    events: GoalActorEvent;
  },
  actors: { goalEffects },
}).createMachine({
  context: ({ input }) => ({
    durable: {
      goal: null,
      forkNotice: { goalPresent: false, reminderPending: false },
    },
    effects: {
      goalDrivenTurns: new Map(),
      countedGoalTurns: new Set(),
      goalStarterTurns: new Set(),
      goalOutcomeToolResultTurns: new Map(),
      goalOutcomeContinuationTurns: new Set(),
      budgetGraceTurns: new Set(),
      pendingContinuationGoals: new Map(),
      goalTurnTargets: new Map(),
      turnObjectiveRevisions: new Map(),
      objectiveRevision: 0,
      exhaustedTurnBudgetGoals: new Map(),
      pausedGoalTurns: new Set(),
      childAgentGoals: new Map(),
      consecutiveJudgeRejections: 0,
      consecutiveStepCaps: 0,
    },
    runtime: input,
  }),
  initial: 'beforeRestore',
  states: {
    beforeRestore: {
      on: { 'runtime.restore': 'active' },
    },
    active: {
      invoke: {
        id: 'goalEffects',
        src: 'goalEffects',
        input: ({ context, event }) => ({
          runtime: context.runtime,
          restore: event as AgentActorRestoreEvent,
        }),
      },
      on: {
        'goal.deadline.refresh': { actions: sendTo('goalEffects', ({ event }) => event) },
        'goal.deadline.clear': { actions: sendTo('goalEffects', ({ event }) => event) },
      },
    },
  },
  on: {
    'goal.commit': {
      actions: assign({ durable: ({ event }) => event.durable }),
    },
  },
});

export interface IAgentGoalService {
  readonly _serviceBrand: undefined;
  getGoal(): GoalToolResult;
  isGoalToolTarget(turnId: number, goalId: string): boolean;
  isObjectiveEditedSinceTurnStart(turnId: number): boolean;
  createGoal(input: CreateGoalInput, actor?: GoalActor): Promise<GoalSnapshot>;
  editGoalObjective(input: EditGoalObjectiveInput, actor?: GoalActor): Promise<GoalSnapshot>;
  pauseGoal(input?: GoalReasonInput, actor?: GoalActor): Promise<GoalSnapshot>;
  resumeGoal(input?: ResumeGoalInput, actor?: GoalActor): Promise<GoalSnapshot>;
  setBudgetLimits(
    input: { readonly budgetLimits: GoalBudgetLimits },
    actor?: GoalActor,
  ): Promise<GoalSnapshot>;
  cancelGoal(input?: GoalReasonInput, actor?: GoalActor): Promise<GoalSnapshot>;
  markBlocked(input?: GoalReasonInput, actor?: GoalActor): Promise<GoalSnapshot | null>;
  markComplete(input?: GoalReasonInput, actor?: GoalActor): Promise<GoalSnapshot | null>;
  pauseOnInterrupt(input?: GoalReasonInput): Promise<GoalSnapshot | null>;
  reportJudgePhase(update: GoalJudgePhaseUpdate): void;
  recordTokenUsage(tokenDelta: number): Promise<GoalSnapshot | null>;
  incrementTurn(): Promise<GoalSnapshot | null>;
}

export const IAgentGoalService = createDecorator<IAgentGoalService>('agentGoalService');

export class AgentGoalService
  extends AgentActorService<GoalRuntimeState>
  implements IAgentGoalService
{
  declare readonly _serviceBrand: undefined;

  private readonly actor: AgentActorContext<GoalRuntimeState>;

  constructor(
    @IEventDispatcher dispatcher: IEventDispatcher,
    @IAgentScopeContext scopeContext: IAgentScopeContext,
    @IInstantiationService instantiation: IInstantiationService,
  ) {
    super(dispatcher, scopeContext, instantiation);
    this.actor = this.attachActor(goalActorLogic, {
      id: 'goal',
      durable: {
        events: [GoalCreate, GoalUpdate, GoalClear, Forked, ContextAppendMessage],
        undoable: false,
        transition: (state, event) => {
          if (event instanceof GoalCreate) {
            state.goal = {
              goalId: event.goalId,
              objective: event.objective,
              completionCriterion: event.completionCriterion,
              status: 'active',
              turnsUsed: 0,
              tokensUsed: 0,
              inputTokensUsed: 0,
              outputTokensUsed: 0,
              wallClockMs: 0,
              wallClockResumedAt: event.wallClockResumedAt,
              budgetLimits: {},
              createdAt: event.createdAt ?? event.wallClockResumedAt ?? 0,
              updatedAt: event.updatedAt ?? event.createdAt ?? 0,
            };
            state.forkNotice.goalPresent = true;
            return;
          }
          if (event instanceof GoalUpdate) {
            const s = state.goal;
            if (s !== null) {
              let changed = false;
              if (event.objective !== undefined && event.objective !== s.objective) {
                s.objective = event.objective;
                changed = true;
              }
              if (event.completionCriterion !== undefined) {
                const nextCriterion =
                  event.completionCriterion.trim().length === 0
                    ? undefined
                    : event.completionCriterion;
                if (nextCriterion !== s.completionCriterion) {
                  s.completionCriterion = nextCriterion;
                  changed = true;
                }
              }
              if (event.status !== undefined && event.status !== s.status) {
                s.status = event.status;
                s.terminalReason = event.status === 'active' ? undefined : event.reason;
                s.wallClockResumedAt =
                  event.status === 'active' ? event.wallClockResumedAt : undefined;
                changed = true;
              }
              if (event.turnsUsed !== undefined && event.turnsUsed !== s.turnsUsed) {
                s.turnsUsed = event.turnsUsed;
                changed = true;
              }
              if (event.tokensUsed !== undefined && event.tokensUsed !== s.tokensUsed) {
                s.tokensUsed = event.tokensUsed;
                changed = true;
              }
              if (
                event.inputTokensUsed !== undefined &&
                event.inputTokensUsed !== s.inputTokensUsed
              ) {
                s.inputTokensUsed = event.inputTokensUsed;
                changed = true;
              }
              if (
                event.outputTokensUsed !== undefined &&
                event.outputTokensUsed !== s.outputTokensUsed
              ) {
                s.outputTokensUsed = event.outputTokensUsed;
                changed = true;
              }
              if (event.wallClockMs !== undefined && event.wallClockMs !== s.wallClockMs) {
                s.wallClockMs = event.wallClockMs;
                changed = true;
              }
              if (
                event.wallClockResumedAt !== undefined &&
                (event.status ?? s.status) === 'active' &&
                event.wallClockResumedAt !== s.wallClockResumedAt
              ) {
                s.wallClockResumedAt = event.wallClockResumedAt;
                changed = true;
              }
              if (event.budgetLimits !== undefined && event.budgetLimits !== s.budgetLimits) {
                s.budgetLimits = event.budgetLimits;
                changed = true;
              }
              if (changed) s.updatedAt = event.updatedAt ?? Date.now();
            }
            return;
          }
          if (event instanceof GoalClear) {
            state.goal = null;
            state.forkNotice.goalPresent = false;
            return;
          }
          if (event instanceof Forked) {
            state.goal = null;
            state.forkNotice.reminderPending =
              state.forkNotice.goalPresent || state.forkNotice.reminderPending;
            state.forkNotice.goalPresent = false;
            return;
          }
          if (event instanceof ContextAppendMessage) {
            if (state.forkNotice.reminderPending && isGoalForkClearedReminder(event.message)) {
              state.forkNotice.reminderPending = false;
            }
          }
        },
        read: (snapshot) => (snapshot as GoalActorSnapshot).context.durable,
        commit: (actor, durable) => {
          actor.send({ type: 'goal.commit', durable });
        },
      },
    });
  }

  getGoal(): GoalToolResult {
    return getGoal(goalOperationContext(this.actor));
  }

  isGoalToolTarget(turnId: number, goalId: string): boolean {
    return isGoalToolTarget(goalOperationContext(this.actor), turnId, goalId);
  }

  isObjectiveEditedSinceTurnStart(turnId: number): boolean {
    return isObjectiveEditedSinceTurnStart(goalOperationContext(this.actor), turnId);
  }

  async createGoal(input: CreateGoalInput, actor: GoalActor = 'user'): Promise<GoalSnapshot> {
    return createGoal(goalOperationContext(this.actor), input, actor);
  }

  async editGoalObjective(
    input: EditGoalObjectiveInput,
    actor: GoalActor = 'user',
  ): Promise<GoalSnapshot> {
    return editGoalObjective(goalOperationContext(this.actor), input, actor);
  }

  async pauseGoal(input: GoalReasonInput = {}, actor: GoalActor = 'user'): Promise<GoalSnapshot> {
    return pauseGoal(goalOperationContext(this.actor), input, actor);
  }

  async resumeGoal(input: ResumeGoalInput = {}, actor: GoalActor = 'user'): Promise<GoalSnapshot> {
    return resumeGoal(goalOperationContext(this.actor), input, actor);
  }

  async setBudgetLimits(
    input: { readonly budgetLimits: GoalBudgetLimits },
    actor: GoalActor = 'user',
  ): Promise<GoalSnapshot> {
    return setBudgetLimits(goalOperationContext(this.actor), input, actor);
  }

  async cancelGoal(_input: GoalReasonInput = {}, actor: GoalActor = 'user'): Promise<GoalSnapshot> {
    return cancelGoal(goalOperationContext(this.actor), _input, actor);
  }

  async markBlocked(
    input: GoalReasonInput = {},
    actor: GoalActor = 'runtime',
  ): Promise<GoalSnapshot | null> {
    return markBlocked(goalOperationContext(this.actor), input, actor);
  }

  async markComplete(
    input: GoalReasonInput = {},
    actor: GoalActor = 'model',
  ): Promise<GoalSnapshot | null> {
    return markComplete(goalOperationContext(this.actor), input, actor);
  }

  async pauseOnInterrupt(input: GoalReasonInput = {}): Promise<GoalSnapshot | null> {
    return pauseOnInterrupt(goalOperationContext(this.actor), input);
  }

  reportJudgePhase(update: GoalJudgePhaseUpdate): void {
    const context = goalOperationContext(this.actor);
    const state = context.runtime.getState().goal;
    if (state === null) return;
    emitGoalJudgeChange(context, state, update);
  }

  async recordTokenUsage(tokenDelta: number): Promise<GoalSnapshot | null> {
    return recordTokenUsage(goalOperationContext(this.actor), tokenDelta);
  }

  async incrementTurn(): Promise<GoalSnapshot | null> {
    return incrementTurn(goalOperationContext(this.actor));
  }
}
