import { IAgentSpecRunService } from '#/features/spec/run/specRun';
import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolSideEffects,
} from '#/tool/toolContract';

import {
  SpecSubmitForReviewInputSchema,
  type ISpecSubmitForReviewTool,
  type SpecSubmitForReviewInput,
} from './spec-submit-for-review';
import DESCRIPTION from './spec-submit-for-review.md?raw';

export class SpecSubmitForReviewTool implements ISpecSubmitForReviewTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'SpecSubmitForReview' as const;
  readonly sideEffect = ToolSideEffects.write;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(
    SpecSubmitForReviewInputSchema,
  );

  constructor(@IAgentSpecRunService private readonly run: IAgentSpecRunService) {}

  prepare(context: ToolPrepareContext<SpecSubmitForReviewInput>): ToolPreparation<AgentToolPrepared> {
    void context;
    return {
      type: 'execute',
      prepared: {
        description: 'Submitting spec for independent verification',
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
    signal,
  }: ToolExecuteContext<SpecSubmitForReviewInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    try {
      const result = await this.run.submitForReview(args.acceptanceReport, signal);
      return toolResultToReturn({ isError: !result.ok, output: result.output }, this.name);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      return toolResultToReturn(
        { isError: true, output: `Spec verification failed to run: ${message}` },
        this.name,
      );
    }
  }
}