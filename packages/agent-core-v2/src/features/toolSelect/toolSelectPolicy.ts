import type { LlmResolver } from '@moonshot-ai/core/llm/policy/resolver';
import type { ToolDescription } from '@moonshot-ai/core/llm/message';
import { withProtocolCapabilities } from '@moonshot-ai/core/llm/protocol/rules/model';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { contextFromHistoryEntry, historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import { IAgentToolSelectService } from '#/features/toolSelect/toolSelect';

function shapeToolSelectRequest(
  toolSelect: IAgentToolSelectService,
  base: readonly ToolDescription[] | undefined,
  messages: readonly ContextMessage[],
  disclosure: boolean,
): { readonly tools: readonly ToolDescription[]; readonly messages: readonly ContextMessage[] } {
  const deferred = disclosure
    ? (base ?? []).filter((tool) => tool.deferred === true)
    : undefined;
  const tools = toolSelect.requestTools(base, disclosure);
  return {
    tools,
    messages: toolSelect.shapeHistory(messages, disclosure, tools, deferred),
  };
}

export function createToolSelectResolver(
  toolSelect: IAgentToolSelectService | (() => IAgentToolSelectService),
): LlmResolver {
  return {
    id: 'tool-select',
    recoveryRequest: 'resolved',
    resolve: async (request, ctl) => {
      const service = typeof toolSelect === 'function' ? toolSelect() : toolSelect;
      await service.prepareForRequest(ctl.signal);
      const capabilities =
        withProtocolCapabilities(request.model.spec, request.protocol.base).capability ?? {};
      const modelKey = `${request.model.spec.provider}:${request.model.spec.name}:${request.attributes?.modelAlias ?? ''}`;
      const disclosure = service.pinDisclosureForRequest(modelKey, capabilities);
      const view = shapeToolSelectRequest(
        service,
        request.profile?.tools,
        request.content.messages.map((message) => contextFromHistoryEntry(message)),
        disclosure,
      );
      return {
        ...request,
        profile: {
          ...request.profile,
          tools: view.tools,
        },
        content: {
          ...request.content,
          messages: historyFromContextPreservingToolNotes(view.messages),
        },
      };
    },
  };
}
