import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolAccesses,
  ToolSideEffects,
} from '#/tool/toolContract';

import { describeSuperAgentError, ISuperAgentService } from '../../execution/superAgentService';
import {
  SUPERAGENT_ANSWER_TOOL_NAME,
  SuperAgentAnswerInputSchema,
  type ISuperAgentAnswerTool,
  type SuperAgentAnswerInput,
} from './answer';
import DESCRIPTION from './answer.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export class SuperAgentAnswerTool implements ISuperAgentAnswerTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_ANSWER_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SuperAgentAnswerInputSchema);

  constructor(@ISuperAgentService private readonly service: ISuperAgentService) {}

  prepare({ args }: ToolPrepareContext<SuperAgentAnswerInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Answering the pending question on ticket ${args.ticketId}`,
        accesses: ToolAccesses.none(),
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SuperAgentAnswerInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async (): Promise<AgentToolResultData> => {
      try {
        const answered = await this.service.answerAttention(args.ticketId, args.answer);
        if (!answered) {
          return {
            isError: true,
            output: `Ticket ${args.ticketId} has no attention to answer or follow up on, so the message was ignored.`,
          };
        }
        return { output: `Answer delivered to ticket ${args.ticketId}.` };
      } catch (error) {
        return { isError: true, output: describeSuperAgentError(error) };
      }
    })();
    return toolResultToReturn(result, this.name);
  }
}
