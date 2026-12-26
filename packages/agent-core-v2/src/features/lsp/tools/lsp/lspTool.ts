import { Error2, ErrorCodes } from '#/errors';
import { ILspService, type LspQueryResult } from '#/features/lsp/lsp';
import type { LspHover, LspHoverContents, LspLocation } from '#/features/lsp/protocol';
import { uriToPath } from '#/features/lsp/translate';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import type { ILspTool } from './lsp';
import { LspInputSchema, type LspInput } from './lsp';
import DESCRIPTION from './lsp.md?raw';

const MAX_LOCATIONS = 100;
const MAX_RESULT_CHARS = 16000;

export class LspTool implements ILspTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'lsp' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(LspInputSchema);

  constructor(
    @ILspService private readonly lsp: ILspService,
    @ISessionContext private readonly sessionCtx: ISessionContext,
  ) {}

  prepare({ args }: ToolPrepareContext<LspInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Running LSP ${args.operation} at ${args.file_path}:${args.line}:${args.character}`,
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
    signal,
  }: ToolExecuteContext<LspInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    try {
      const workspaceRoot = this.sessionCtx.cwd;
      if (workspaceRoot === '') {
        throw new Error2(
          ErrorCodes.LSP_WORKSPACE_REQUIRED,
          'the session has no workspace root; the lsp tool needs a workspace to start a language server',
        );
      }
      const result = await this.lsp.query(
        {
          operation: args.operation,
          filePath: args.file_path,
          position: { line: args.line - 1, character: args.character - 1 },
          workspaceRoot,
        },
        signal,
      );
      return toolResultToReturn({ output: renderResult(result) }, this.name);
    } catch (error) {
      if (error instanceof Error2) {
        return toolResultToReturn({ isError: true, output: error.message }, this.name);
      }
      throw error;
    }
  }
}

export function renderResult(result: LspQueryResult): string {
  if (result.kind === 'hover') {
    return renderHover(result.hover);
  }
  return renderLocations(result.locations);
}

function renderLocations(locations: readonly LspLocation[]): string {
  if (locations.length === 0) {
    return 'No locations found.';
  }
  const byFile = new Map<string, string[]>();
  for (const location of locations.slice(0, MAX_LOCATIONS)) {
    const path = uriToPath(location.uri);
    const line = location.range.start.line + 1;
    const character = location.range.start.character + 1;
    const entries = byFile.get(path) ?? [];
    entries.push(`${path}:${line}:${character}`);
    byFile.set(path, entries);
  }
  const lines: string[] = [];
  for (const [path, entries] of byFile) {
    lines.push(`${path}:`);
    for (const entry of entries) {
      lines.push(`  ${entry}`);
    }
  }
  if (locations.length > MAX_LOCATIONS) {
    lines.push(`… ${locations.length - MAX_LOCATIONS} more locations omitted`);
  }
  return truncate(lines.join('\n'));
}

function renderHover(hover: LspHover | null): string {
  if (hover === null) {
    return 'No hover information available at this position.';
  }
  return truncate(hoverText(hover.contents));
}

function hoverText(contents: LspHoverContents): string {
  if (typeof contents === 'string') return contents;
  if (Array.isArray(contents)) {
    return contents.map((entry) => hoverText(entry)).join('\n');
  }
  if ('value' in contents) {
    return contents.value;
  }
  return '';
}

function truncate(text: string): string {
  if (text.length <= MAX_RESULT_CHARS) return text;
  return `${text.slice(0, MAX_RESULT_CHARS)}\n… output truncated (${text.length - MAX_RESULT_CHARS} more characters)`;
}
