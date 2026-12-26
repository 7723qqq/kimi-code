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
  SUPERAGENT_STOP_TICKET_TOOL_NAME,
  SuperAgentStopTicketInputSchema,
  type ISuperAgentStopTicketTool,
  type SuperAgentStopTicketInput,
} from './stopTicket';
import DESCRIPTION from './stopTicket.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export class SuperAgentStopTicketTool implements ISuperAgentStopTicketTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_STOP_TICKET_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(
    SuperAgentStopTicketInputSchema,
  );

  constructor(@ISuperAgentService private readonly service: ISuperAgentService) {}

  prepare({ args }: ToolPrepareContext<SuperAgentStopTicketInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Stopping superagent ticket ${args.ticketId}`,
        accesses: ToolAccesses.none(),
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SuperAgentStopTicketInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async (): Promise<AgentToolResultData> => {
      try {
        const stopped = await this.service.stopTicket(args.ticketId, args.reason);
        if (!stopped) {
          return {
            isError: true,
            output: `Ticket ${args.ticketId} could not be stopped; it may already have ended.`,
          };
        }
        return { output: `Ticket ${args.ticketId} stopped and its mandate withdrawn.` };
      } catch (error) {
        return { isError: true, output: describeSuperAgentError(error) };
      }
    })();
    return toolResultToReturn(result, this.name);
  }
}
