import type { ToolDescription } from '@moonshot-ai/core/llm/message';
import type { LlmResolver } from '@moonshot-ai/core/llm/policy/resolver';

const AGENT_TOOL_NAME = 'Agent';

const RESTRICTED_MODELS: ReadonlySet<string> = new Set(['k3.1-pro', 'k3.1-pro-highspeed']);

export const SUBAGENT_SP_RESTRICTION =
  'Do not launch subagents with Agent unless the user, AGENTS.md, or a skill asks for them, or the user turned on a multi-agent mode such as swarm or tower mode.';

export const SUBAGENT_TOOL_RESTRICTION =
  'Do not launch a subagent unless the user explicitly asks for one, including delegation, parallel agents, or a named agent type. Explicit instructions in AGENTS.md or a skill, and user-enabled multi-agent modes, also authorize launching. Large or multi-part tasks and requests for depth, thoroughness, research, or investigation do not; do that work yourself. Agent type descriptions below guide selection only after authorization. Resuming already-authorized work needs no new request. Each subagent starts cold and re-derives context, costing time and tokens.';

const SP_ANCHORS = [
  'Make independent tool calls in parallel in one response.',
  '# Tool use',
] as const;

const TOOL_ANCHOR = 'Launch a subagent to handle a task in its own context.';

function withSystemRestriction(systemPrompt: string | undefined): string | undefined {
  if (systemPrompt === undefined || systemPrompt.includes(SUBAGENT_SP_RESTRICTION)) {
    return systemPrompt;
  }
  for (const anchorLine of SP_ANCHORS) {
    const anchor = `${anchorLine}\n\n`;
    if (!systemPrompt.includes(anchor)) continue;
    return systemPrompt.replace(anchor, () => `${anchor}${SUBAGENT_SP_RESTRICTION}\n\n`);
  }
  return systemPrompt;
}

function withToolRestriction(
  tools: readonly ToolDescription[] | undefined,
): readonly ToolDescription[] | undefined {
  if (tools === undefined) return tools;
  let changed = false;
  const nextTools = tools.map((tool) => {
    if (tool.name !== AGENT_TOOL_NAME) return tool;
    const anchor = `${TOOL_ANCHOR}\n\n`;
    if (!tool.description.includes(anchor) || tool.description.includes(SUBAGENT_TOOL_RESTRICTION)) {
      return tool;
    }
    changed = true;
    return {
      ...tool,
      description: tool.description.replace(anchor, () => `${anchor}${SUBAGENT_TOOL_RESTRICTION}\n\n`),
    };
  });
  return changed ? nextTools : tools;
}

export function createSubagentRestrictionResolver(): LlmResolver {
  return {
    id: 'subagent-restriction',
    resolve: (request) => {
      if (!RESTRICTED_MODELS.has(request.model.spec.name) || request.profile === undefined) {
        return Promise.resolve(request);
      }
      const systemPrompt = withSystemRestriction(request.profile.systemPrompt);
      const tools = withToolRestriction(request.profile.tools);
      if (systemPrompt === request.profile.systemPrompt && tools === request.profile.tools) {
        return Promise.resolve(request);
      }
      return Promise.resolve({
        ...request,
        profile: {
          ...request.profile,
          ...(systemPrompt === undefined ? {} : { systemPrompt }),
          ...(tools === undefined ? {} : { tools }),
        },
      });
    },
  };
}
