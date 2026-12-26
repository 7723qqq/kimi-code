import { ISessionContext } from '#/session/sessionContext/sessionContext';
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
  SUPERAGENT_STOP_TOOL_NAME,
  SuperAgentStopInputSchema,
  type ISuperAgentStopTool,
  type SuperAgentStopInput,
} from './stop';
import DESCRIPTION from './stop.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export class SuperAgentStopTool implements ISuperAgentStopTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_STOP_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SuperAgentStopInputSchema);

  constructor(
    @ISuperAgentService private readonly service: ISuperAgentService,
    @ISessionContext private readonly sessionContext: ISessionContext,
  ) {}

  prepare({ args }: ToolPrepareContext<SuperAgentStopInput>): ToolPreparation<AgentToolPrepared> {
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
  }: ToolExecuteContext<SuperAgentStopInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async (): Promise<AgentToolResultData> => {
      try {
        const result = await this.service.runtime.stopTicketFromRouter(
          this.sessionContext.sessionId,
          args.ticketId,
          args.reason,
        );
        if (result.status === 'refused') {
          return { isError: true, output: result.detail };
        }
        return { output: `Ticket ${args.ticketId} stopped and its mandate withdrawn.` };
      } catch (error) {
        return { isError: true, output: describeSuperAgentError(error) };
      }
    })();
    return toolResultToReturn(result, this.name);
  }
}
