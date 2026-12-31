import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  failedToolReturn,
  toolResultToReturn,
  type AgentToolResultFields,
} from '#/agent/toolExecutor/toolPrepared';
import { IAgentEnvironmentService } from '#/agent/environmentBinding/agentEnvironment';
import { IAgentPermissionRulesService } from '#/agent/permissionRules/permissionRules';
import {
  FILE_MUTATION_NOTE,
  prepareFileMutation,
  runFileMutation,
  type FileMutationPrepared,
} from '#/agent/tools/fileMutation';
import { withFileMemory } from '#/agent/tools/fileMemory';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { IFileEditService } from '#/app/edit/fileEdit';
import { IGitMemoryService } from '#/features/gitMemory/gitMemoryService';
import { IAgentPlanService } from '#/features/plan/plan';
import { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import { PathSecurityError } from '#/tool/path-access';
import { assertRealPathWriteTarget } from '#/tool/realpath-access';
import { RepoMutations, ToolAccesses, ToolSideEffects } from '#/tool/toolContract';

import { EditInputSchema, IEditTool, type EditInput } from './edit';
import editDescriptionTemplate from './edit.md?raw';

export type EditPrepared = FileMutationPrepared;

export class EditTool implements IEditTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Edit' as const;
  readonly sideEffect = ToolSideEffects.write;
  readonly repoMutation = RepoMutations.possible;
  readonly description = editDescriptionTemplate;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(EditInputSchema);

  constructor(
    @IFileEditService private readonly editor: IFileEditService,
    @IAgentEnvironmentService private readonly environment: IAgentEnvironmentService,
    @ISessionWorkspaceContext private readonly workspaceCtx: ISessionWorkspaceContext,
    @ISessionSkillCatalog private readonly skillCatalog?: ISessionSkillCatalog,
    @IGitMemoryService private readonly gitMemory?: IGitMemoryService,
    @IAgentPlanService private readonly planService?: IAgentPlanService,
    @IAgentPermissionRulesService private readonly permissionRules?: IAgentPermissionRulesService,
  ) {}

  prepare({ args }: ToolPrepareContext<EditInput>): Promise<ToolPreparation<EditPrepared>> {
    return prepareFileMutation(
      this.name,
      args.path,
      {
        accesses: (path) => ToolAccesses.readWriteFile(path),
        description: `Editing ${args.path}`,
        display: (path) => ({
          kind: 'file_io',
          operation: 'edit',
          path,
          before: args.old_string,
          after: args.new_string,
        }),
      },
      this.environment,
      this.workspaceCtx,
      this.skillCatalog,
      this.planService,
      this.permissionRules,
    );
  }

  execute(
    ctx: ToolExecuteContext<EditInput, AgentToolContext, AgentToolFields, EditPrepared>,
  ): Promise<ToolReturn> {
    const { args, prepared } = ctx;
    return runFileMutation(
      prepared,
      ctx.signal,
      this.environment,
      this.planService,
      (fs) => this.editFile(ctx, args, prepared.path, fs, prepared),
      (fs) => this.editFile(ctx, args, prepared.path, fs, prepared),
    );
  }

  private async editFile(
    ctx: { set(fields: Partial<AgentToolResultFields>): void },
    args: EditInput,
    safePath: string,
    fs: IHostFileSystem,
    prepared: EditPrepared,
  ): Promise<ToolReturn> {
    try {
      await assertRealPathWriteTarget(fs, safePath, prepared.workspace, prepared.pathClass);
    } catch (error) {
      if (error instanceof PathSecurityError) return failedToolReturn(error.message);
      throw error;
    }
    if (args.old_string === args.new_string) {
      return failedToolReturn('No changes to make: old_string and new_string are exactly the same.');
    }

    const result = await this.editor.edit({
      path: safePath,
      displayPath: args.path,
      old_string: args.old_string,
      new_string: args.new_string,
      replace_all: args.replace_all ?? false,
    }, fs);
    if (!result.ok) {
      return failedToolReturn(result.error);
    }
    const word = result.count === 1 ? 'occurrence' : 'occurrences';
    ctx.set({ note: FILE_MUTATION_NOTE });
    const memoryResult = await withFileMemory(
      { output: `Replaced ${String(result.count)} ${word} in ${args.path}` },
      args.path,
      this.gitMemory,
    );
    return toolResultToReturn(memoryResult, this.name);
  }
}

registerAgentToolService(IEditTool, EditTool, {
  name: 'Edit',
  domain: 'edit',
  requiredEnvironmentCapabilities: ['fs'],
});
