import { IAgentSpecRunService } from '#/features/spec/run/specRun';
import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { ToolSideEffects } from '#/tool/toolContract';

import {
  SpecRequestInstallInputSchema,
  type ISpecRequestInstallTool,
  type SpecRequestInstallInput,
} from './spec-request-install';

export class SpecRequestInstallTool implements ISpecRequestInstallTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'SpecRequestInstall' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly description = 'Block the spec run until the built TUI and desktop installer are installed.';
  readonly parameters: Record<string, unknown> = toInputJsonSchema(
    SpecRequestInstallInputSchema,
  );

  constructor(@IAgentSpecRunService private readonly run: IAgentSpecRunService) {}

  prepare(context: ToolPrepareContext<SpecRequestInstallInput>): ToolPreparation<AgentToolPrepared> {
    void context;
    return {
      type: 'execute',
      prepared: {
        description: 'Requesting the local install step',
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SpecRequestInstallInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async () => {
        const reason =
          args.reason?.trim() === undefined || args.reason.trim() === ''
            ? 'Install the built TUI and desktop app, then resume the spec run.'
            : args.reason.trim();
        await this.run.block('install_pending', reason);
        return {
          output: [
            'The spec run is blocked with install_pending.',
            'Stop this session, run `bun scripts/install-local.mjs --install` in a new shell, then restart and run `/spec resume`.',
          ].join('\n'),
        };
    })();
    return toolResultToReturn(result, this.name);
  }
}
