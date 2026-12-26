import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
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
import { boundAssignmentId, boundTicketId, SUPERAGENT_NO_TICKET_BINDING } from '../shared';
import {
  SUPERAGENT_HANDBACK_TOOL_NAME,
  SuperAgentHandbackInputSchema,
  type ISuperAgentHandbackTool,
  type SuperAgentHandbackInput,
} from './handback';
import DESCRIPTION from './handback.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export class SuperAgentHandbackTool implements ISuperAgentHandbackTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_HANDBACK_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SuperAgentHandbackInputSchema);

  constructor(
    @ISuperAgentService private readonly service: ISuperAgentService,
    @ISessionMetadata private readonly metadata: ISessionMetadata,
    @ISessionContext private readonly sessionContext: ISessionContext,
  ) {}

  prepare({ args: _args }: ToolPrepareContext<SuperAgentHandbackInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: 'Handing the bound superagent ticket back',
        accesses: ToolAccesses.none(),
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SuperAgentHandbackInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async (): Promise<AgentToolResultData> => {
      const ticketId = await boundTicketId(this.metadata);
      if (ticketId === undefined) return { isError: true, output: SUPERAGENT_NO_TICKET_BINDING };
      const assignmentId = await boundAssignmentId(this.metadata);
      try {
        const accepted = await this.service.runtime.engine.closeTicket(
          ticketId,
          {
            outcome: 'dropped',
            reason: args.reason,
          },
          assignmentId,
          this.sessionContext.sessionId,
        );
        if (!accepted) {
          return {
            isError: true,
            output: `Ticket ${ticketId} is already ended; the handback was ignored.`,
          };
        }
        return { output: `Ticket ${ticketId} handed back and closed; the thread will hear why.` };
      } catch (error) {
        return { isError: true, output: describeSuperAgentError(error) };
      }
    })();
    return toolResultToReturn(result, this.name);
  }
}
