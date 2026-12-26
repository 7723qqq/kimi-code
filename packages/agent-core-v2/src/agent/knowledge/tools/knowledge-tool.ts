import { z } from 'zod';

import { createDecorator } from '#/_base/di/instantiation';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { toInputJsonSchema } from '#/tool/input-schema';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import {
  RepoMutations,
  ToolSideEffects,
  type AgentTool,
} from '#/tool/toolContract';

import { IAgentKnowledgeService } from '../knowledge';
import { BTW_AGENT_LABEL } from '#/features/btw/btw';
import TOOL_DESCRIPTION from './knowledge-tool.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

const KnowledgeInputSchema = z.object({
  action: z.enum(['search', 'add', 'confirm', 'reject']),
  query: z.string().optional(),
  scope: z.string().optional(),
  tags: z.string().optional(),
  id: z.string().optional(),
  title: z.string().optional(),
  category: z.enum(['coding-style', 'pitfall', 'architecture', 'workflow']).optional(),
  content: z.string().optional(),
});

type KnowledgeInput = z.infer<typeof KnowledgeInputSchema>;

export interface IKnowledgeTool extends AgentTool<KnowledgeInput> {
  readonly _serviceBrand: undefined;
}

export const IKnowledgeTool = createDecorator<IKnowledgeTool>('knowledgeTool');

export class KnowledgeTool implements IKnowledgeTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Knowledge' as const;
  readonly sideEffect = ToolSideEffects.write;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = TOOL_DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(KnowledgeInputSchema);

  constructor(@IAgentKnowledgeService private readonly knowledge: IAgentKnowledgeService) {}

  prepare({ args }: ToolPrepareContext<KnowledgeInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Knowledge: ${args.action}`,
        approvalRule: this.name,
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<KnowledgeInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    return toolResultToReturn(await this.runAction(args), this.name);
  }

  private async runAction(input: KnowledgeInput): Promise<AgentToolResultData> {
    switch (input.action) {
      case 'search': {
        const query = input.query ?? '';
        const tags = input.tags?.split(',').filter(Boolean);
        const results = this.knowledge.search(query, input.scope, tags);
        if (results.length === 0) return { output: 'No matching knowledge entries found.' };
        return {
          output: results
            .map(
              (r, i) =>
                `${i + 1}. [${r.entry.category}] ${r.entry.title} (confidence: ${r.entry.confidence})\n   ${r.entry.content.split('\n')[0]}`,
            )
            .join('\n\n'),
        };
      }

      case 'add': {
        if (!input.title || !input.content || !input.category) {
          return {
            output: 'Error: title, content, and category are required for add action.',
            isError: true,
          };
        }
        const entry = this.knowledge.add({
          title: input.title,
          category: input.category,
          content: input.content,
          tags: input.tags?.split(',').filter(Boolean),
          scope: input.scope,
          source: 'ai-learned',
          confidence: 0.7,
        });
        return {
          output: entry
            ? `Learned: [${entry.category}] ${entry.title} (id: ${entry.id}, confidence: 0.7)`
            : 'Failed to add knowledge entry.',
          isError: entry === null,
        };
      }

      case 'confirm': {
        if (!input.id)
          return { output: 'Error: id is required for confirm action.', isError: true };
        const ok = this.knowledge.confirm(input.id);
        return {
          output: ok
            ? `Confirmed entry ${input.id} (confidence → 1.0)`
            : `Entry ${input.id} not found.`,
          isError: !ok,
        };
      }

      case 'reject': {
        if (!input.id) return { output: 'Error: id is required for reject action.', isError: true };
        const ok = this.knowledge.remove(input.id);
        return {
          output: ok ? `Rejected and removed entry ${input.id}` : `Entry ${input.id} not found.`,
          isError: !ok,
        };
      }
    }
  }
}

registerAgentToolService(IKnowledgeTool, KnowledgeTool, {
  name: 'Knowledge',
  domain: 'knowledge',
  when: (accessor) => {
    const scope = accessor.get(IAgentScopeContext);
    return scope.agentId === 'main' || scope.meta?.labels?.[BTW_AGENT_LABEL] === 'true';
  },
});
