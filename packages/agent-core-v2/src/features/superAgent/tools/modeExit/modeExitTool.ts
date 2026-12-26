import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { textToolReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolAccesses,
  ToolSideEffects,
} from '#/tool/toolContract';

import { IAgentSuperAgentModeService } from '../../mode/superAgentMode';
import {
  SUPERAGENT_MODE_EXIT_TOOL_NAME,
  SuperAgentModeExitInputSchema,
  type ISuperAgentModeExitTool,
  type SuperAgentModeExitInput,
} from './modeExit';
import DESCRIPTION from './modeExit.md?raw';

export class SuperAgentModeExitTool implements ISuperAgentModeExitTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_MODE_EXIT_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SuperAgentModeExitInputSchema);

  constructor(
    @IAgentSuperAgentModeService private readonly mode: IAgentSuperAgentModeService,
  ) {}

  prepare(context: ToolPrepareContext<SuperAgentModeExitInput>): ToolPreparation<AgentToolPrepared> {
    void context;
    return {
      type: 'execute',
      prepared: {
        description: 'Leaving SuperAgent mode',
        accesses: ToolAccesses.none(),
        approvalRule: this.name,
      },
    };
  }

  async execute(
    context: ToolExecuteContext<SuperAgentModeExitInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    void context;
    await this.mode.exit();
    return textToolReturn(
      'SuperAgent mode is off. Normal tools are restored; tickets and workers keep running.',
    );
  }
}
