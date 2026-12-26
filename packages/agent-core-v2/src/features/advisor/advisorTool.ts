import { z } from 'zod';

import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { applyToolUpdate, toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolSideEffects,
  type AgentTool,
} from '#/tool/toolContract';

import { ADVISOR_TOOL_DESCRIPTION, ADVISOR_TOOL_NAME, IAdvisorService } from './advisor';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

const AdvisorToolInputSchema = z.object({});

const FAILURE_OUTCOMES = new Set([
  'timed_out',
  'cancelled',
  'context_overflow',
  'model_unavailable',
  'limit_reached',
  'provider_error',
]);

export class AdvisorTool implements AgentTool<Record<string, never>> {
  declare readonly _serviceBrand: undefined;
  readonly name = ADVISOR_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description = ADVISOR_TOOL_DESCRIPTION;
  readonly parameters = toInputJsonSchema(AdvisorToolInputSchema);

  constructor(@IAdvisorService private readonly advisorService: IAdvisorService) {}

  prepare(context: ToolPrepareContext<Record<string, never>>): ToolPreparation<AgentToolPrepared> {
    void context;
    const alias = this.advisorService.currentModelAlias();
    return {
      type: 'execute',
      prepared: {
        description: alias === undefined ? 'Consulting advisor' : `Consulting advisor (${alias})`,
        approvalRule: this.name,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<Record<string, never>, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    const result = await this.advisorService.consult({
      turnId: ctx.context.turnId,
      toolCallId: ctx.call.id,
      signal: ctx.signal,
      steerSignal: ctx.context.steerSignal,
      onUpdate: (update) => {
        applyToolUpdate(ctx, update);
      },
    });
    ctx.set({
      advisor: {
        outcome: result.outcome,
        modelAlias: result.modelAlias,
        durationMs: result.durationMs,
        inputTokens: result.inputTokens,
        outputTokens: result.outputTokens,
        omittedMessages: result.omittedMessages,
      },
    });
    const note =
      result.omittedMessages !== undefined && result.omittedMessages > 0
        ? `${result.omittedMessages} earlier message${result.omittedMessages === 1 ? '' : 's'} omitted from advisor context`
        : undefined;
    if (note !== undefined) ctx.set({ note });
    const legacy: AgentToolResultData = FAILURE_OUTCOMES.has(result.outcome)
      ? { isError: true, output: result.text }
      : { output: result.text };
    return toolResultToReturn(legacy, this.name);
  }
}
