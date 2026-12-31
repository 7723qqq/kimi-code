import { dirname } from 'pathe';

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
import { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import { IGitMemoryService } from '#/features/gitMemory/gitMemoryService';
import { IAgentPlanService } from '#/features/plan/plan';
import type { HostFileStat, IHostFileSystem } from '#/os/interface/hostFileSystem';
import { isHostFsNotDirectory, isHostFsNotFound } from '#/os/interface/hostFsErrors';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import { PathSecurityError } from '#/tool/path-access';
import { assertRealPathWriteTarget } from '#/tool/realpath-access';
import { RepoMutations, ToolAccesses, ToolSideEffects } from '#/tool/toolContract';

import { IWriteTool, WriteInputSchema, type WriteInput } from './write';
import WRITE_DESCRIPTION from './write.md?raw';

export type WritePrepared = FileMutationPrepared;

export class WriteTool implements IWriteTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Write' as const;
  readonly sideEffect = ToolSideEffects.write;
  readonly repoMutation = RepoMutations.possible;
  readonly description = WRITE_DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(WriteInputSchema);

  constructor(
    @IAgentEnvironmentService private readonly environment: IAgentEnvironmentService,
    @ISessionWorkspaceContext private readonly workspaceCtx: ISessionWorkspaceContext,
    @ISessionSkillCatalog private readonly skillCatalog?: ISessionSkillCatalog,
    @IGitMemoryService private readonly gitMemory?: IGitMemoryService,
    @IAgentPlanService private readonly planService?: IAgentPlanService,
    @IAgentPermissionRulesService private readonly permissionRules?: IAgentPermissionRulesService,
  ) {}

  prepare({ args }: ToolPrepareContext<WriteInput>): Promise<ToolPreparation<WritePrepared>> {
    return prepareFileMutation(
      this.name,
      args.path,
      {
        accesses: (path) => ToolAccesses.writeFile(path),
        description: `Writing ${args.path}`,
        display: (path) => ({ kind: 'file_io', operation: 'write', path, content: args.content }),
      },
      this.environment,
      this.workspaceCtx,
      this.skillCatalog,
      this.planService,
      this.permissionRules,
    );
  }

  execute(
    ctx: ToolExecuteContext<WriteInput, AgentToolContext, AgentToolFields, WritePrepared>,
  ): Promise<ToolReturn> {
    const { args, prepared } = ctx;
    return runFileMutation(
      prepared,
      ctx.signal,
      this.environment,
      this.planService,
      (fs) => this.writeFile(ctx, fs, args, prepared.path, dirname(prepared.path), prepared),
      (fs) => this.writeFile(ctx, fs, args, prepared.path, dirname(prepared.path), prepared),
    );
  }

  private async writeFile(
    ctx: { set(fields: Partial<AgentToolResultFields>): void },
    fs: IHostFileSystem,
    args: WriteInput,
    safePath: string,
    parent: string,
    prepared: WritePrepared,
  ): Promise<ToolReturn> {
    try {
      await assertRealPathWriteTarget(fs, safePath, prepared.workspace, prepared.pathClass);
    } catch (error) {
      if (error instanceof PathSecurityError) return failedToolReturn(error.message);
      throw error;
    }
    const mode = args.mode ?? 'overwrite';
    const write = () =>
      mode === 'append' ? fs.appendText(safePath, args.content) : fs.writeText(safePath, args.content);
    try {
      try {
        await write();
      } catch (error) {
        if (!isHostFsNotFound(error) && !isHostFsNotDirectory(error)) throw error;
        const parentError = await this.ensureParentDirectory(fs, parent);
        if (parentError !== undefined) {
          return failedToolReturn(parentError);
        }
        await write();
      }
      const bytesWritten = Buffer.byteLength(args.content, 'utf8');
      ctx.set({ note: FILE_MUTATION_NOTE });
      const result = await withFileMemory(
        {
          output: `${mode === 'append' ? 'Appended' : 'Wrote'} ${String(bytesWritten)} bytes to ${args.path}`,
        },
        args.path,
        this.gitMemory,
      );
      return toolResultToReturn(result, this.name);
    } catch (error) {
      if (isHostFsNotFound(error)) {
        return failedToolReturn(`Failed to write ${args.path}: parent directory does not exist.`);
      }
      return failedToolReturn(error instanceof Error ? error.message : String(error));
    }
  }

  private async ensureParentDirectory(fs: IHostFileSystem, parent: string): Promise<string | undefined> {
    let stat: HostFileStat;
    try {
      stat = await fs.stat(parent);
    } catch (error) {
      if (isHostFsNotFound(error)) {
        try {
          await fs.mkdir(parent, { recursive: true });
          return undefined;
        } catch (mkdirError) {
          return mkdirError instanceof Error ? mkdirError.message : String(mkdirError);
        }
      }
      return undefined;
    }
    if (!stat.isDirectory) {
      return `Parent path is not a directory: ${parent}.`;
    }
    return undefined;
  }
}

registerAgentToolService(IWriteTool, WriteTool, {
  name: 'Write',
  domain: 'os/backends',
  requiredEnvironmentCapabilities: ['fs'],
});
