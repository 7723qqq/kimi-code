import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { IFlagService } from '#/app/flag/flag';
import { GIT_MEMORY_FLAG_ID } from '#/features/gitMemory/flag';
import { IGitMemoryService } from '#/features/gitMemory/gitMemoryService';
import { GIT_MEMORY_TREE_DEPTH } from '#/features/gitMemory/types';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations } from '#/tool/toolContract';
import { ToolAccesses } from '#/tool/toolContract';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  IRepoMapTool,
  REPO_MAP_TOOL_NAME,
  RepoMapInputSchema,
  type RepoMapInput,
} from './repo-map';
import DESCRIPTION from './repo-map.md?raw';

export const REPO_MAP_EMPTY_OUTPUT =
  'No tracked paths matched. Check the path prefix against the repository layout, or raise the depth.';

export class RepoMapTool implements IRepoMapTool {
  declare readonly _serviceBrand: undefined;
  readonly name = REPO_MAP_TOOL_NAME;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(RepoMapInputSchema);

  constructor(@IGitMemoryService private readonly gitMemory: IGitMemoryService) {}

  prepare({ args: _args }: ToolPrepareContext<RepoMapInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: 'Reading the repository map',
        accesses: ToolAccesses.none(),
        approvalRule: this.name
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<RepoMapInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const path = args.path;
    const depth = args.depth ?? GIT_MEMORY_TREE_DEPTH;
    const result = await (async () => {
      const output = await this.gitMemory.repoMap(path, depth);
      if (output.length === 0) {
        return { isError: true, output: REPO_MAP_EMPTY_OUTPUT };
      }
      return { output };
    })();
    return toolResultToReturn(result, this.name);
  }
}

registerAgentToolService(IRepoMapTool, RepoMapTool, {
  name: REPO_MAP_TOOL_NAME,
  domain: 'gitMemory',
  when: (accessor) => accessor.get(IFlagService).enabled(GIT_MEMORY_FLAG_ID),
});
