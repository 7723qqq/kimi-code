import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';
import type { ContentPart } from '#human/llm/message';

export type ToolDedupeOutput = string | ContentPart[];

export type ToolDedupeSuccessResult = AgentToolResultData & {
  readonly isError?: false | undefined;
  readonly message?: string | undefined;
};

export type ToolDedupeErrorResult = AgentToolResultData & {
  readonly isError: true;
  readonly message?: string | undefined;
};

export type ToolDedupeResult = ToolDedupeSuccessResult | ToolDedupeErrorResult;

export const REPEAT_BREAKER_STOP_REASON = 'repeat_breaker';

export interface IAgentToolDedupeService {
  settleResult?(toolCallId: string, toolName: string, args: unknown, data: unknown, trace?: unknown): unknown;
  markResultPipelineActive?(): void;
  readonly _serviceBrand: undefined;
}

export const IAgentToolDedupeService: ServiceIdentifier<IAgentToolDedupeService> =
  createDecorator<IAgentToolDedupeService>('agentToolDedupeService');
