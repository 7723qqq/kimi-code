import type { ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import { textToolReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { toInputJsonSchema } from '#/tool/input-schema';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { GOAL_MAIN_AGENT_ONLY, mainAgentOnlyPreparation } from '#/agent/tools/mainAgentOnly';
import { IAgentGoalService } from '#/features/goal/goalService';
import { goalResultForModel } from '#/features/goal/tools/serialize';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import { GetGoalToolInputSchema, IGetGoalTool, type GetGoalToolInput } from './get-goal';
import DESCRIPTION from './get-goal.md?raw';

export class GetGoalTool implements IGetGoalTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'GetGoal' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(GetGoalToolInputSchema);

  constructor(
    @IAgentGoalService private readonly goal: IAgentGoalService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
  ) {}

  prepare(context: ToolPrepareContext<GetGoalToolInput>): ToolPreparation<AgentToolPrepared> {
    void context;
    const denied = mainAgentOnlyPreparation(this.scopeContext, GOAL_MAIN_AGENT_ONLY, {
      approvalRule: this.name,
    });
    if (denied !== undefined) return denied;
    return {
      type: 'execute',
      prepared: {
        description: 'Reading the current goal',
        approvalRule: this.name,
      },
    };
  }

  execute(): ToolReturn {
    const result = this.goal.getGoal();
    return textToolReturn(JSON.stringify(goalResultForModel(result), null, 2));
  }
}
