import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { ExecutableToolErrorResult, ExecutableToolSuccessResult } from '#/tool/toolContract';
import type { ContentPart } from '#human/llm/message';

export type ToolDedupeOutput = string | ContentPart[];

export interface ToolDedupeSuccessResult extends ExecutableToolSuccessResult {
  readonly message?: string | undefined;
}

export interface ToolDedupeErrorResult extends ExecutableToolErrorResult {
  readonly message?: string | undefined;
}

export type ToolDedupeResult = ToolDedupeSuccessResult | ToolDedupeErrorResult;

export const REPEAT_BREAKER_STOP_REASON = 'repeat_breaker';

export interface IAgentToolDedupeService {
  settleResult?(toolCallId: string, toolName: string, args: unknown, data: unknown, trace?: unknown): unknown;
  readonly _serviceBrand: undefined;
}

export const IAgentToolDedupeService: ServiceIdentifier<IAgentToolDedupeService> =
  createDecorator<IAgentToolDedupeService>('agentToolDedupeService');
