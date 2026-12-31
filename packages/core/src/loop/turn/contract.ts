import type { AssistantMessage, ContentPart, Message, ToolCall } from '#/llm/message';
import type { PolicyRegistry } from '#/llm/policy/registry';
import type { LlmOutcome } from '#/llm/response';
import type { LoopEmitted } from '../contract/emitted';
import type { HookPoint, HookToolResult, LoopHooks } from '../contract/hook';
import type { QueuedItem, TurnTrigger } from '../contract/inbox';
import type { Cause, LoopLlmSettlement, RawToolOutcome, StepOutcome, ToolCallOutcome, TurnOutcome } from '../contract/outcome';
import type { LoopProfile } from '../contract/profile';
import type { HookFailure, HookFailureReport } from '#/hook/loop/failure';
import type { StepEndingRun } from '#/hook/loop/run';
import type { LoopRequester, LoopLlmRunObserver } from '../request';

export type TurnMessage = QueuedItem & {
  readonly blocked?: Cause;
  readonly failure?: HookFailure;
};

export interface TurnPoint {
  readonly turnId: number;
  readonly step: number;
}

export type TurnPhase =
  | 'starting'
  | 'appending'
  | 'stepStarting'
  | 'requesting'
  | 'batching'
  | 'acting'
  | 'aborting'
  | 'ending'
  | 'finishing'
  | 'finished';

export interface TurnEnding {
  readonly turn: TurnState & { readonly outcome: TurnOutcome };
  readonly at: 'created' | TurnPhase;
}

export interface TurnHookContext {
  readonly signal: AbortSignal;
  append(...messages: readonly TurnMessage[]): void;
}

export interface TurnHooks {
  readonly starting: (
    turn: TurnState,
    ctx: TurnHookContext,
  ) => Promise<Extract<TurnOutcome, { type: 'done' | 'blocked' }> | void>;
  readonly requesting: (
    turn: TurnState,
    ctx: TurnHookContext,
  ) => Promise<Extract<TurnOutcome, { type: 'done' }> | void>;
  readonly continuing: (
    turn: TurnState,
    ctx: TurnHookContext,
  ) => Promise<Extract<TurnOutcome, { type: 'done' }> | void>;
  readonly ending: (event: TurnEnding, ctx: Pick<TurnHookContext, 'append'>) => Promise<void>;
}

type TurnOnlyEvent = {
  type:
    | 'prompt.submitted'
    | 'prompt.notified'
    | 'prompt.reminded'
    | 'prompt.steered'
    | 'prompt.canceled'
    | 'turn.started'
    | 'turn.resumed'
    | 'tool.async_ended';
};

export type TurnEmitted = Exclude<LoopEmitted, TurnOnlyEvent>;

export interface StepCall {
  readonly key: string;
  readonly toolCall: ToolCall;
}

export interface TurnToolBatch extends TurnPoint {
  readonly calls: StepCall[];
  readonly signal: AbortSignal;
  blocked?: { readonly cause: Cause; readonly result?: HookToolResult };
  aborted?: { readonly reason: unknown };
}

export interface TurnToolCallResult {
  readonly outcome: ToolCallOutcome | null;
  readonly raw: RawToolOutcome | null;
}

export interface TurnToolBatchResult {
  readonly results: readonly TurnToolCallResult[];
  readonly failure?: unknown;
}

export interface TurnStepResolution {
  readonly outcome: StepOutcome;
  readonly bypassMaxSteps?: boolean;
  readonly bypassStep?: number;
}

export interface TurnRuntime {
  requester(): LoopRequester | undefined;
  readonly llmObserver?: LoopLlmRunObserver;
  readonly policy: PolicyRegistry;
  executeBatch(batch: TurnToolBatch): TurnToolBatchResult | Promise<TurnToolBatchResult>;
  abortBatch(
    batch: TurnToolBatch,
    reason: unknown,
    options?: { readonly force?: boolean },
  ): TurnToolBatchResult | undefined;
  read(): { readonly messages: readonly Message[]; readonly profile: LoopProfile };
  requestMessages?(): readonly Message[];
  readRevision?(): number;
  onStepRewritten?(
    messages: readonly Message[],
    reason: string,
    rewrittenFrom: readonly unknown[] | undefined,
    snapshotMessages: readonly Message[],
    snapshotRevision: number,
  ): void;
  shouldContinueSteer?(turnId: number): boolean;
  resolveStepEnding?(turn: TurnState, step: TurnStep, draft: StepOutcome): TurnStepResolution;
  retractIfUnannounced?(turnId: number, outcome: TurnOutcome): boolean;
  emit(event: TurnEmitted): void;
  transition<T>(run: () => T): T;
  report(
    point: HookPoint,
    event: TurnPoint,
    reports: readonly HookFailureReport[],
    notify: boolean,
  ): void;
  peekInput(turnId: number): TurnMessage | undefined;
  queueInput(turnId: number, items: readonly TurnMessage[], at: 'head' | 'tail'): void;
  committed(turnId: number, item: TurnMessage): void;
  readonly hooks: Partial<TurnHooks>;
  readonly extensions: Partial<LoopHooks>;
  readonly signal: AbortSignal;
  readonly abortGraceMs?: number;
}

export interface TurnState {
  readonly id: number;
  readonly kind: 'prompt' | 'continue' | 'resume';
  readonly trigger: TurnTrigger;
  readonly initialPending: readonly QueuedItem[];
  readonly promptOnly: boolean;
  readonly bypassMaxSteps: boolean;
  readonly bypassStep?: number;
  readonly phase: 'created' | TurnPhase;
  readonly step: number;
  readonly outcome?: TurnOutcome;
}

export type TurnInput = Omit<TurnState, 'phase' | 'outcome'>;

export interface Turn {
  readonly id: number;
  readonly state: TurnState;
  readonly done: Promise<TurnOutcome>;
  start(): void;
  interrupt(cause?: Cause): void;
  abort(reason?: unknown, options?: { readonly force?: boolean }): void;
}

export interface TurnStep {
  readonly id: string;
  readonly number: number;
  readonly scope: { readonly signal: AbortSignal; abort(reason?: unknown): void };
  readonly batch: TurnToolBatch;
  steerRequested: boolean;
  toolCallStreaming: boolean;
  llm?: LlmOutcome;
  settlement?: LoopLlmSettlement;
  tools?: { toolCall: ToolCall; outcome: RawToolOutcome }[];
  partialMessage?: AssistantMessage | null;
  partialContent?: ContentPart[];
  ending?: Promise<StepEndingRun>;
  outcome?: StepOutcome;
  stopTurn?: boolean;
  stopTurnReason?: string;
}
