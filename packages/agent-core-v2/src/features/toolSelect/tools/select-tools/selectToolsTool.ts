import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  failedToolReturn,
  okTextToolReturn,
  type AgentToolPrepared,
} from '#/agent/toolExecutor/toolPrepared';
import { matchMcpServerQuery } from '#/features/toolSelect/toolRetriever';
import { IAgentToolSelectService, SELECT_TOOLS_TOOL_NAME } from '#/features/toolSelect/toolSelect';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations } from '#/tool/toolContract';

import { type ISelectToolsTool, SelectToolsInputSchema, type SelectToolsInput } from './select-tools';

const DESCRIPTION =
  'Load deferred tools by exact names. Call available tools directly. ' +
  'Apply <tools_removed> then <tools_added> in each runtime announcement in order. ' +
  'Only the latest <tools_relevant> shortlist applies; it is not the full catalog. ' +
  'If you have not seen a loadable-tools announcement in this session, no tools are currently loadable. ' +
  'Use query alone to search by capability; results are candidates only. ' +
  'Pass names alone to load. Wait for the definitions before calling the selected tools.';

export class SelectToolsTool implements ISelectToolsTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SELECT_TOOLS_TOOL_NAME;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SelectToolsInputSchema);

  constructor(@IAgentToolSelectService private readonly toolSelect: IAgentToolSelectService) {}

  prepare({ args }: ToolPrepareContext<SelectToolsInput>): ToolPreparation<AgentToolPrepared> {
    const description =
      args.names === undefined
        ? `Searching tools for "${args.query ?? ''}"`
        : `Loading ${args.names.join(', ')}`;
    return {
      type: 'execute',
      prepared: {
        description,
        approvalRule: this.name,
      },
    };
  }

  execute(
    ctx: ToolExecuteContext<SelectToolsInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): ToolReturn {
    const { args } = ctx;
    if (args.names === undefined) {
      const query = args.query ?? '';
      if (!this.toolSelect.enabled()) {
        return failedToolReturn('select_tools is not available for the current model.');
      }
      if (query.length === 0) {
        return failedToolReturn('Provide names to load or a query to search.');
      }
      const limit = matchMcpServerQuery(query) !== undefined ? 20 : 10;
      const hits = this.toolSelect.search(query, limit);
      if (hits.length === 0) {
        return okTextToolReturn(
          ctx,
          `No loadable tools matched "${query}". Try a different capability description ` +
            'or use a tool you already have.',
        );
      }
      const lines = [`Search results for "${query}":`];
      for (const hit of hits) {
        const description = hit.description.replace(/\s+/g, ' ').trim().slice(0, 120);
        lines.push(description.length === 0 ? hit.name : `${hit.name} — ${description}`);
      }
      lines.push(
        'These are candidates. Tools you already have can be called directly; ' +
          'call select_tools with exact names to load the others.',
      );
      return okTextToolReturn(ctx, lines.join('\n'));
    }
    if (!this.toolSelect.enabled()) {
      return failedToolReturn('select_tools is not available for the current model.');
    }
    const {
      toLoad,
      alreadyAvailable,
      alreadyCallable,
      staleLoaded,
      policyDenied,
      unknown,
      escalated,
      consecutiveFailures,
      suggestions,
      loadable,
    } = this.toolSelect.load(args.names ?? []);

    const lines: string[] = [];
    if (toLoad.length > 0) lines.push(`Loaded: ${toLoad.join(', ')}`);
    if (alreadyAvailable.length > 0) {
      lines.push(`Already available: ${alreadyAvailable.join(', ')}`);
    }
    for (const name of alreadyCallable) {
      lines.push(
        `"${name}" is already available — call it directly; ` +
          'select_tools loads deferred tools, including names from current announcements or search results.',
      );
    }
    for (const name of staleLoaded) {
      lines.push(
        `"${name}" was previously selected or loaded but is no longer registered. ` +
          'select_tools cannot restore it. Do not select it again unless a new ' +
          '<tools_added> announcement lists it.',
      );
    }
    for (const name of policyDenied) {
      lines.push(
        `"${name}" is disabled by the current tool policy. select_tools cannot enable it. ` +
          'Do not retry unless the policy changes; use an available tool instead.',
      );
    }
    for (const name of unknown) {
      const reason =
        `Unknown tool: ${name}. This name is not in the current loadable tool list. ` +
        'Call select_tools with a query to search by capability, then load an exact name; ' +
        'or use an available tool. ';
      const candidates = suggestions[name];
      if (candidates !== undefined && candidates.length > 0) {
        lines.push(
          `${reason}Did you mean: ${candidates.join(', ')}? Use an exact listed name.`,
        );
      } else {
        const available =
          loadable.length === 0
            ? 'No additional tools can be loaded right now; use the tools you already have.'
            : loadable.length <= 5
              ? `Loadable tools: ${loadable.join(', ')}.`
              : 'Select only exact names from the current announcements.';
        lines.push(
          `${reason}${available} Do not guess aliases; use an available tool ` +
            'or tell the user what capability is missing.',
        );
      }
    }
    for (const [name, attempts] of Object.entries(escalated)) {
      lines.push(
        `"${name}" has already failed selection ${attempts} times. ` +
          'Stop retrying this name until its availability changes.',
      );
    }
    if (consecutiveFailures >= 3) {
      lines.push(
        `${consecutiveFailures} consecutive select_tools calls failed without making any tool available. ` +
          'Stop guessing names or retrying unavailable tools. Use only exact names from the current ' +
          'announcements, use tools already available, or tell the user what capability is missing.',
      );
    }
    const output = lines.join('\n');
    const isError =
      toLoad.length === 0 && alreadyAvailable.length === 0 && alreadyCallable.length === 0;
    return isError ? failedToolReturn(output) : okTextToolReturn(ctx, output);
  }
}
