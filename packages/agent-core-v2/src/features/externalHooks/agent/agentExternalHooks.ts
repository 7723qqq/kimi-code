import { createDecorator } from '#/_base/di/instantiation';
import type { AgentToolResultData, ToolDidExecuteContext } from '#/agent/toolExecutor/toolResult';

export interface IAgentExternalHooksService {
  rewriteToolOutput?(
    context: ToolDidExecuteContext,
    signal?: AbortSignal,
  ): Promise<AgentToolResultData['output'] | undefined>;
  readonly _serviceBrand: undefined;
}

export const IAgentExternalHooksService = createDecorator<IAgentExternalHooksService>(
  'agentExternalHooksService',
);
