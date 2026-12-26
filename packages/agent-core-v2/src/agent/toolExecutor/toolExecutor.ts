import { createDecorator } from '#/_base/di/instantiation';
import type { IDisposable } from '#/_base/di/lifecycle';
import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';
import type { AnyNativeExecutableTool, ToolExecutionOrigin, ToolSource, ToolResultSpill } from '#/tool/toolContract';
import type { ContentPart } from '@moonshot-ai/core/llm/message';
import type { ToolCall } from '#human/llm/message';
import type { SystemMessage, UserMessage } from '#human/llm/message';
import type {
  AfterExecuteHookContext,
  ExecutableTool as CoreExecutableTool,
  ToolArgsRewriteHook,
  ToolDecisionContext,
  ToolExecutionHandler,
  ToolExecutorHook,
  ToolPermitHook,
  ToolResult,
  ToolResultSettleHook,
} from '@moonshot-ai/core/tool/types';
import type { ToolExecutor } from '@moonshot-ai/core/tool/tool-executor';
import type { AgentTaskFields } from '#/features/task/agent/handler';
import type { AgentToolPrepared, AgentToolPreparation, AgentToolResultFields } from './toolPrepared';

export type { AgentToolPrepared, AgentToolPreparation, AgentToolResultFields } from './toolPrepared';

export interface ToolCallStartedPayload {
  readonly toolCallId: string;
  readonly name: string;
  readonly args: unknown;
  readonly display?: ToolInputDisplay;
}

export interface ToolExecutorExecuteOptions {
  readonly signal: AbortSignal;
  readonly steerSignal?: AbortSignal;
  readonly turnId: number;
  readonly origin?: ToolExecutionOrigin;
  readonly trace?: LLMRequestTrace;
  readonly onToolCall?: (payload: ToolCallStartedPayload) => void;
}

export interface ToolExecutionResult {
  readonly toolCallId: string;
  readonly toolName: string;
  readonly result: ToolResult & {
    readonly output: string | ContentPart[];
    readonly isError?: boolean;
    readonly note?: string;
    readonly brief?: string;
    readonly truncated?: boolean;
    readonly spill?: ToolResultSpill;
    readonly description?: string;
    readonly display?: ToolInputDisplay;
    readonly approvalRule?: string;
    readonly stopBatchAfterThis?: boolean;
  };
  readonly durationMs: number;
}

export type MissingToolDescriber = (toolName: string) => string | undefined;
export type UnavailableToolDescriber = (toolName: string) => string | undefined;
export type ToolCallGuard = (tool: {
  readonly name: string;
  readonly source: ToolSource;
}) => string | undefined;

export type ToolCallDupType = 'same_step' | 'cross_step';

export interface AgentToolContext {
  readonly origin: ToolExecutionOrigin;
  readonly turnId: number;
  readonly step?: number | undefined;
  readonly trace?: LLMRequestTrace | undefined;
  readonly metadata?: unknown;
  readonly steerSignal?: AbortSignal | undefined;
  readonly remind?: ((message: SystemMessage | UserMessage) => void) | undefined;
}

export interface AgentToolFields extends AgentToolResultFields {
  [key: string]: unknown;
  readonly status?: string;
  readonly statusReplace?: boolean;
  readonly progress?: {
    readonly text?: string;
    readonly percent?: number;
    readonly replace?: boolean;
  };
  readonly task?: AgentTaskFields;
}

export type AgentCoreTool<Input = unknown, TPrepared = AgentToolPrepared> = CoreExecutableTool<
  Input,
  AgentToolContext,
  AgentToolFields,
  TPrepared
>;

export type NativeAgentTool<Input = unknown, TPrepared = AgentToolPrepared> = AgentCoreTool<
  Input,
  TPrepared
> & {
  readonly _serviceBrand: undefined;
};

export type AgentToolDecisionContext = ToolDecisionContext<
  unknown,
  AgentToolContext,
  AgentToolPreparation
>;
export type AgentToolAfterContext = AfterExecuteHookContext<
  unknown,
  AgentToolContext,
  AgentToolPreparation
>;

export type AgentToolHook = ToolExecutorHook<AgentToolContext, AgentToolPreparation>;
export type AgentToolArgsRewriteHook = ToolArgsRewriteHook<AgentToolContext>;
export type AgentToolPermitHook = ToolPermitHook<AgentToolContext, AgentToolPreparation>;
export type AgentToolResultSettleHook = ToolResultSettleHook<AgentToolContext, AgentToolPreparation>;
export type AgentToolExecutionHandler = ToolExecutionHandler<AgentToolFields, AgentToolPreparation>;
export type AgentToolExecutor = ToolExecutor<AgentToolContext>;

export interface IAgentToolExecutorService {
  readonly _serviceBrand: undefined;

  execute(
    calls: ToolCall[],
    options: ToolExecutorExecuteOptions,
  ): AsyncIterable<ToolExecutionResult>;

  recordDupType(toolCallId: string, dupType: ToolCallDupType): void;

  registerResultSettler(hook: AgentToolResultSettleHook): IDisposable;
  registerArgumentRewriter(hook: AgentToolArgsRewriteHook): IDisposable;
  registerPermitting(hook: AgentToolPermitHook): IDisposable;
  registerToolCallGuard(guard: ToolCallGuard): IDisposable;
  registerUnavailableToolDescriber(describer: UnavailableToolDescriber): IDisposable;
  registerMissingToolDescriber(describer: MissingToolDescriber): IDisposable;
  readonly executor: AgentToolExecutor;
  registerHook(hook: AgentToolHook): IDisposable;
  registerRetiredTool(tool: AnyNativeExecutableTool): IDisposable;
  handlers(): readonly AgentToolExecutionHandler[];
  handler(taskId: string): AgentToolExecutionHandler | undefined;
  handlerForCall(toolCallId: string): AgentToolExecutionHandler | undefined;
  release(taskId: string): void;
}

export const IAgentToolExecutorService = createDecorator<IAgentToolExecutorService>(
  'agentToolExecutorService',
);
