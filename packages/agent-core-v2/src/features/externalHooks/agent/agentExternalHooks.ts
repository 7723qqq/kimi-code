import { createDecorator } from '#/_base/di/instantiation';

export interface IAgentExternalHooksService {
  rewriteToolOutput?(context: unknown, signal?: AbortSignal): unknown;
  readonly _serviceBrand: undefined;
}

export const IAgentExternalHooksService = createDecorator<IAgentExternalHooksService>(
  'agentExternalHooksService',
);
