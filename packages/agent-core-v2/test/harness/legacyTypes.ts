import type { ContentPart, ToolCall } from '@moonshot-ai/core/llm/message';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';
import type { ToolAccesses, ToolExecutionOrigin } from '#/tool/toolContract';
import type { AgentToolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';

import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';

export type ExecutableToolOutput = string | ContentPart[];

export type ExecutableToolResult = AgentToolResultData & { readonly delivery?: unknown };

export interface ToolUpdate {
  readonly kind: 'stdout' | 'stderr' | 'progress' | 'status' | 'custom';
  readonly text?: string | undefined;
  readonly percent?: number | undefined;
  readonly customKind?: string | undefined;
  readonly customData?: unknown;
  readonly replace?: boolean;
  readonly fields?: Readonly<Record<string, unknown>>;
}

export interface ExecutableToolContext {
  readonly turnId: number;
  readonly toolCallId: string;
  readonly trace?: LLMRequestTrace;
  readonly metadata?: unknown;
  readonly signal: AbortSignal;
  readonly steerSignal?: AbortSignal;
  readonly onUpdate?: ((update: ToolUpdate) => void) | undefined;
  readonly onForegroundTaskStart?: ((taskId: string) => void) | undefined;
  readonly detach?: (text: string, brief?: string) => void;
  readonly onDetach?: (
    acknowledge: (reason: unknown) => { readonly content: readonly ContentPart[]; readonly brief?: string },
  ) => void;
  readonly origin?: ToolExecutionOrigin;
  readonly remind?: (message: unknown) => void;
  readonly set?: (fields: Readonly<Record<string, unknown>>) => void;
  readonly taskId?: string;
  readonly write?: (text: string) => number | undefined;
  readonly useOutputFile?: () => unknown;
}

export interface RunnableToolExecution {
  readonly isError?: false;
  readonly accesses?: ToolAccesses;
  readonly concurrencySafe?: boolean;
  readonly display?: ToolInputDisplay;
  readonly description?: string;
  readonly stopBatchAfterThis?: boolean;
  readonly approvalRule: string;
  readonly matchesRule?: (ruleArgs: string) => boolean;
  readonly execute: (ctx: ExecutableToolContext) => Promise<ExecutableToolResult>;
  readonly stopping?: (context: {
    readonly reason: unknown;
    readonly abandon: (result?: ExecutableToolResult) => void;
  }) => void;
}

export type ToolExecution = RunnableToolExecution | ExecutableToolResult;

export type ToolResult = ExecutableToolResult & {
  readonly description?: string;
  readonly display?: ToolInputDisplay;
  readonly approvalRule?: string;
  readonly stopBatchAfterThis?: boolean;
};

export interface ToolResolveContext {
  readonly signal: AbortSignal;
}

export interface ToolExecutionView extends AgentToolExecutionMetadata {
  readonly stopBatchAfterThis?: boolean;
  readonly execute?: unknown;
}

export interface ToolExecutionHookContext {
  readonly turnId: number;
  readonly signal: AbortSignal;
  readonly trace?: LLMRequestTrace;
  readonly toolCall: ToolCall;
  readonly toolCalls: readonly ToolCall[];
  readonly tool?: unknown;
  readonly args: unknown;
}

export interface ResolvedToolExecutionHookContext extends ToolExecutionHookContext {
  readonly execution: ToolExecutionView;
  readonly origin?: ToolExecutionOrigin;
}

export interface BeforeExecuteDecision {
  readonly veto?: ExecutableToolResult;
  readonly executionMetadata?: unknown;
  readonly allow?: true;
}

export interface BeforeToolExecuteEvent extends ResolvedToolExecutionHookContext {
  veto(result: ExecutableToolResult): void;
  allow(): void;
  pass(metadata?: unknown): void;
  waitUntil(factory: () => Promise<BeforeExecuteDecision | undefined>): void;
}

export interface WillExecuteToolEvent {
  readonly turnId: number;
  readonly toolCall: ToolCall;
  readonly execution: ToolExecutionView;
  readonly args: unknown;
  waitUntil(promise: Promise<void>): void;
}

export type ToolExecutionOutcome =
  | 'executed'
  | 'preflight-rejected'
  | 'resolution-failed'
  | 'vetoed'
  | 'aborted'
  | 'synthetic'
  | 'skipped';

export interface ToolDidExecuteContext extends ToolExecutionHookContext {
  readonly outcome: ToolExecutionOutcome;
  readonly accesses?: ToolAccesses;
  result: ExecutableToolResult;
  stopTurn?: boolean;
  stopTurnReason?: string;
}

export type LegacyDecisionContext = unknown;
export type LegacyAfterContext = unknown;
