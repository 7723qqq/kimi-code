import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolAccesses,
  ToolSideEffects,
} from '#/tool/toolContract';

import type { SuperAgentAcceptResult } from '../../engine/ports';
import { describeSuperAgentError, ISuperAgentService } from '../../execution/superAgentService';
import {
  SUPERAGENT_ACCEPT_TOOL_NAME,
  SuperAgentAcceptInputSchema,
  type ISuperAgentAcceptTool,
  type SuperAgentAcceptInput,
} from './accept';
import DESCRIPTION from './accept.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export function describeAccept(result: SuperAgentAcceptResult): string {
  if (result.accepted) {
    return `Ticket ${result.ticketId} accepted and closed as completed.`;
  }
  if (result.reason === 'not-ready') {
    return `Ticket ${result.ticketId} has no ready report, so it cannot be accepted yet.`;
  }
  if (result.reason === 'pull-request') {
    return `Ticket ${result.ticketId} follows a pull request; acceptance cannot complete it before the pull request is merged or closed.`;
  }
  if (result.reason === 'ended') {
    return `Ticket ${result.ticketId} already ended, so nothing was accepted.`;
  }
  return `Ticket ${result.ticketId} is unknown, so nothing was accepted.`;
}

export class SuperAgentAcceptTool implements ISuperAgentAcceptTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SUPERAGENT_ACCEPT_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SuperAgentAcceptInputSchema);

  constructor(@ISuperAgentService private readonly service: ISuperAgentService) {}

  prepare({ args }: ToolPrepareContext<SuperAgentAcceptInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Accepting superagent ticket ${args.ticketId}`,
        accesses: ToolAccesses.none(),
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SuperAgentAcceptInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async (): Promise<AgentToolResultData> => {
      try {
        const result = await this.service.runtime.engine.acceptTicket(args.ticketId, args.reason, {
          ...(args.outcome === undefined ? {} : { outcome: args.outcome }),
          ...(args.evidence === undefined ? {} : { evidence: args.evidence }),
        });
        const output = describeAccept(result);
        return result.accepted ? { output } : { isError: true, output };
      } catch (error) {
        return { isError: true, output: describeSuperAgentError(error) };
      }
    })();
    return toolResultToReturn(result, this.name);
  }
}
