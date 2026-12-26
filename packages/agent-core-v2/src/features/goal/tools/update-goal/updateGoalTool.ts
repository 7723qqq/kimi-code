import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import { BugIndicatingError } from '#/errors';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  applyToolUpdate,
  failedToolReturn,
  syntheticToolFailure,
  textToolReturn,
  type AgentToolPrepared,
} from '#/agent/toolExecutor/toolPrepared';
import { IAgentGoalJudgeService } from '#/agent/goal/judge/goalJudgeService';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { GOAL_MAIN_AGENT_ONLY, mainAgentOnlyPreparation } from '#/agent/tools/mainAgentOnly';
import { GOAL_OBJECTIVE_EDITED_TOOL_RESULT, IAgentGoalService } from '#/features/goal/goalService';
import type { GoalJudgePhaseUpdate } from '#/features/goal/types';
import {
  buildGoalBlockedReasonPrompt,
  buildGoalCompletionSummaryPrompt,
} from '#/features/goal/tools/outcome-prompts';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import type { IUpdateGoalTool } from './update-goal';
import {
  UpdateGoalToolInputSchema,
  type UpdateGoalToolInput,
} from './update-goal';
import DESCRIPTION from './update-goal.md?raw';

const INVALID_STATUS_MESSAGE = 'Invalid goal status. Use `active`, `complete`, or `blocked`.';

export interface UpdateGoalPrepared extends AgentToolPrepared {
  readonly status: UpdateGoalToolInput['status'] | null;
  readonly goalId: string | undefined;
}

export class UpdateGoalTool implements IUpdateGoalTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'UpdateGoal' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(UpdateGoalToolInputSchema);

  constructor(
    @IAgentGoalService private readonly goal: IAgentGoalService,
    @IAgentGoalJudgeService private readonly judge: IAgentGoalJudgeService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
  ) {}

  prepare({ args }: ToolPrepareContext<UpdateGoalToolInput>): ToolPreparation<UpdateGoalPrepared> {
    const base: UpdateGoalPrepared = {
      approvalRule: this.name,
      status: null,
      goalId: this.goal.getGoal().goal?.goalId,
    };
    const denied = mainAgentOnlyPreparation(this.scopeContext, GOAL_MAIN_AGENT_ONLY, base);
    if (denied !== undefined) return denied;
    if (!isUpdateGoalStatus(args.status)) {
      return syntheticToolFailure(INVALID_STATUS_MESSAGE, base);
    }

    const status = args.status;
    const currentGoal = this.goal.getGoal().goal;
    const goalIsActive = currentGoal?.status === 'active';
    return {
      type: 'execute',
      prepared: {
        ...base,
        description: `Setting goal status: ${status}`,
        status,
        stopBatchAfterThis: status !== 'active' && goalIsActive,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<UpdateGoalToolInput, AgentToolContext, AgentToolFields, UpdateGoalPrepared>,
  ): Promise<ToolReturn> {
    const { prepared, context } = ctx;
    const { status, goalId } = prepared;
    if (status === null) throw new BugIndicatingError('UpdateGoal execution requires a validated status');
    const { turnId } = context;
    const goalAtExecution = this.goal.getGoal().goal;
    if (goalAtExecution === null || (goalId === undefined && status === 'active')) {
      return textToolReturn(missingGoalOutput(status));
    }
    if (
      goalAtExecution.goalId !== goalId &&
      !this.goal.isGoalToolTarget(turnId, goalAtExecution.goalId)
    ) {
      return textToolReturn(changedGoalOutput(status));
    }
    const goalCondition = (): string => {
      const trimmed = goalAtExecution.completionCriterion?.trim();
      return trimmed !== undefined && trimmed !== '' ? trimmed : goalAtExecution.objective;
    };
    const onPhase = (update: GoalJudgePhaseUpdate): void => {
      this.goal.reportJudgePhase(update);
      if (update.phase === 'started') {
        applyToolUpdate(ctx, {
          kind: 'status',
          customKind: 'goal.judge',
          customData: {
            phase: update.phase,
            mode: update.mode,
            path: update.path,
            agentId: update.agentId,
          },
          replace: true,
        });
      }
    };
    if (status === 'active') {
      await this.goal.resumeGoal({}, 'model');
      return textToolReturn('Goal resumed.');
    }
    if (this.goal.isObjectiveEditedSinceTurnStart(turnId)) {
      return textToolReturn(GOAL_OBJECTIVE_EDITED_TOOL_RESULT);
    }
    if (status === 'complete') {
      const verdict = await this.judge.evaluate(goalAtExecution, {
        mode: 'completion',
        onPhase,
      });
      if (!verdict.ok) {
        if (verdict.impossible) {
          const blocked = await this.goal.markBlocked({ reason: verdict.reason }, 'model');
          if (blocked === null) {
            return textToolReturn('Goal not blocked: no active goal.');
          }
          return textToolReturn(buildGoalBlockedReasonPrompt(blocked), { stopTurn: true });
        }
        return textToolReturn(
          `Goal completion rejected by the independent judge (turn ${String(goalAtExecution.turnsUsed)}): ${verdict.reason}\n` +
            `Goal condition: ${goalCondition()}\n` +
            'Continue working toward the condition. Before calling UpdateGoal again, make a concrete change that addresses the judge reason and run a relevant verification command. Do not resubmit a status update that only summarizes progress or repeats the same check without a relevant change. Do not ask the user whether to continue.',
        );
      }
      const completed = await this.goal.markComplete({ reason: verdict.reason }, 'model');
      if (completed === null) {
        return textToolReturn('Goal not completed: no active goal.');
      }
      return textToolReturn(buildGoalCompletionSummaryPrompt(completed), { stopTurn: true });
    }
    if (status === 'blocked') {
      const verdict = await this.judge.evaluate(goalAtExecution, {
        mode: 'completion',
        onPhase,
      });
      if (verdict.ok) {
        const completed = await this.goal.markComplete({ reason: verdict.reason }, 'model');
        if (completed === null) {
          return textToolReturn('Goal not completed: no active goal.');
        }
        return textToolReturn(buildGoalCompletionSummaryPrompt(completed), { stopTurn: true });
      }
      if (!verdict.impossible) {
        return textToolReturn(
          `Goal blocked rejected by the independent judge (turn ${String(goalAtExecution.turnsUsed)}): ${verdict.reason}\n` +
            `Goal condition: ${goalCondition()}\n` +
            'Keep working toward the condition. Before calling UpdateGoal again, make a concrete change that addresses the judge reason and run a relevant verification command. Do not resubmit a status update that only summarizes progress or repeats the same check without a relevant change. Use blocked again only after new evidence shows a concrete external blocker.',
        );
      }
      const blocked = await this.goal.markBlocked({ reason: verdict.reason }, 'model');
      if (blocked === null) {
        return textToolReturn('Goal not blocked: no active goal.');
      }
      return textToolReturn(buildGoalBlockedReasonPrompt(blocked), { stopTurn: true });
    }
    return failedToolReturn(INVALID_STATUS_MESSAGE);
  }
}

function isUpdateGoalStatus(status: unknown): status is UpdateGoalToolInput['status'] {
  return status === 'active' || status === 'complete' || status === 'blocked';
}

function missingGoalOutput(status: UpdateGoalToolInput['status']): string {
  if (status === 'active') return 'Goal not resumed: no current goal.';
  if (status === 'complete') return 'Goal not completed: no active goal.';
  return 'Goal not blocked: no active goal.';
}

function changedGoalOutput(status: UpdateGoalToolInput['status']): string {
  if (status === 'active') return 'Goal not resumed: the current goal changed.';
  if (status === 'complete') return 'Goal not completed: the current goal changed.';
  return 'Goal not blocked: the current goal changed.';
}
