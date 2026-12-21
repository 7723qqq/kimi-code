import { IAgentGoalJudgeService } from '#/agent/goal/judge/goalJudgeService';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { GOAL_MAIN_AGENT_ONLY, mainAgentOnlyExecution } from '#/agent/tools/mainAgentOnly';
import { GOAL_OBJECTIVE_EDITED_TOOL_RESULT, IAgentGoalService } from '#/features/goal/goalService';
import {
  buildGoalBlockedReasonPrompt,
  buildGoalCompletionSummaryPrompt,
} from '#/features/goal/tools/outcome-prompts';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations, ToolSideEffects, type ToolExecution } from '#/tool/toolContract';

import type {
  IUpdateGoalTool} from './update-goal';
import {
  UpdateGoalToolInputSchema,
  type UpdateGoalToolInput,
} from './update-goal';
import DESCRIPTION from './update-goal.md?raw';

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

  resolveExecution(args: UpdateGoalToolInput): ToolExecution {
    const denied = mainAgentOnlyExecution(this.scopeContext, GOAL_MAIN_AGENT_ONLY);
    if (denied !== undefined) return denied;
    if (!isUpdateGoalStatus(args.status)) {
      return {
        isError: true,
        output: 'Invalid goal status. Use `active`, `complete`, or `blocked`.',
      };
    }

    const status = args.status;
    const currentGoal = this.goal.getGoal().goal;
    const goalIsActive = currentGoal?.status === 'active';

    return {
      description: `Setting goal status: ${status}`,
      stopBatchAfterThis: status !== 'active' && goalIsActive,
      approvalRule: this.name,
      execute: async ({ turnId, onUpdate }) => {
        const goalAtExecution = this.goal.getGoal().goal;
        if (goalAtExecution === null || (currentGoal === null && status === 'active')) {
          return { output: missingGoalOutput(status) };
        }
        if (
          goalAtExecution.goalId !== currentGoal?.goalId &&
          !this.goal.isGoalToolTarget(turnId, goalAtExecution.goalId)
        ) {
          return { output: changedGoalOutput(status) };
        }
        const goalCondition = (): string => {
          const trimmed = goalAtExecution.completionCriterion?.trim();
          return trimmed !== undefined && trimmed !== '' ? trimmed : goalAtExecution.objective;
        };
        if (status === 'active') {
          await this.goal.resumeGoal({}, 'model');
          return { output: 'Goal resumed.' };
        }
        if (this.goal.isObjectiveEditedSinceTurnStart(turnId)) {
          return { output: GOAL_OBJECTIVE_EDITED_TOOL_RESULT };
        }
        if (status === 'complete') {
          const verdict = await this.judge.evaluate(goalAtExecution, {
            mode: 'completion',
            onPhase: (update) => {
              this.goal.reportJudgePhase(update);
              if (update.phase === 'started') {
                onUpdate?.({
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
            },
          });
          if (!verdict.ok) {
            if (verdict.impossible) {
              const blocked = await this.goal.markBlocked({ reason: verdict.reason }, 'model');
              if (blocked === null) {
                return { output: 'Goal not blocked: no active goal.' };
              }
              return { output: buildGoalBlockedReasonPrompt(blocked), stopTurn: true };
            }
            return {
              output:
                `Goal completion rejected by the independent judge (turn ${String(goalAtExecution.turnsUsed)}): ${verdict.reason}\n` +
                `Goal condition: ${goalCondition()}\n` +
                'Continue working toward the condition. Before calling UpdateGoal again, make a concrete change that addresses the judge reason and run a relevant verification command. Do not resubmit a status update that only summarizes progress or repeats the same check without a relevant change. Do not ask the user whether to continue.',
            };
          }
          const completed = await this.goal.markComplete({ reason: verdict.reason }, 'model');
          if (completed === null) {
            return { output: 'Goal not completed: no active goal.' };
          }
          return { output: buildGoalCompletionSummaryPrompt(completed), stopTurn: true };
        }
        if (status === 'blocked') {
          const verdict = await this.judge.evaluate(goalAtExecution, {
            mode: 'completion',
            onPhase: (update) => {
              this.goal.reportJudgePhase(update);
              if (update.phase === 'started') {
                onUpdate?.({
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
            },
          });
          if (verdict.ok) {
            const completed = await this.goal.markComplete({ reason: verdict.reason }, 'model');
            if (completed === null) {
              return { output: 'Goal not completed: no active goal.' };
            }
            return { output: buildGoalCompletionSummaryPrompt(completed), stopTurn: true };
          }
          if (!verdict.impossible) {
            return {
              output:
                `Goal blocked rejected by the independent judge (turn ${String(goalAtExecution.turnsUsed)}): ${verdict.reason}\n` +
                `Goal condition: ${goalCondition()}\n` +
                'Keep working toward the condition. Before calling UpdateGoal again, make a concrete change that addresses the judge reason and run a relevant verification command. Do not resubmit a status update that only summarizes progress or repeats the same check without a relevant change. Use blocked again only after new evidence shows a concrete external blocker.',
            };
          }
          const blocked = await this.goal.markBlocked({ reason: verdict.reason }, 'model');
          if (blocked === null) {
            return { output: 'Goal not blocked: no active goal.' };
          }
          return { output: buildGoalBlockedReasonPrompt(blocked), stopTurn: true };
        }
        return {
          isError: true,
          output: 'Invalid goal status. Use `active`, `complete`, or `blocked`.',
        };
      },
    };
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
