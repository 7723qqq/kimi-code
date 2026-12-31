import { randomUUID } from 'node:crypto';
import { EventEmitter } from 'node:events';

import { createControlledPromise } from '@antfu/utils';

import { abortError, isAbortError, userCancellationReason } from '#/_base/utils/abort';
import { toErrorMessage } from '#/_base/errors/errorMessage';
import { retryErrorFields } from '#/_base/utils/retry';
import type { IEventDispatcher } from '#/state/eventDispatcher';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import type {
  TurnEndedEvent as TurnEndedTelemetryEvent,
  TurnInterruptedEvent,
  TurnStartedEvent as TurnStartedTelemetryEvent,
} from '#/app/telemetry/events';
import type { IPluginService } from '#/features/plugin/app/plugin';
import type { ILogService } from '#/_base/log/log';
import type { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { AgentLoopService } from './loopService';
import type { ActiveTurnPrompts, AgentPromptProjection, PendingTurn } from './promptProjection';
import {
  pairedRequestMessages,
  type Loop,
  type LoopEmitted,
  type StepStartingDecision,
  type StepStartingEvent,
  type StepStoppingEvent,
  type StepStoppingVerdict,
  type TerminalTurnOutcome,
  type TurnTrigger,
} from '@moonshot-ai/core/loop/index';
import { apiRequestId, type LLMRequestTrace } from '#/agent/loop/requestObservation';
import type { FinishReason, LlmTiming } from '@moonshot-ai/core/llm/response';
import type { ThinkingEffort } from '@moonshot-ai/core/llm/request';
import {
  emptyUsage,
  mergeUsagePatch,
  toPublicUsage,
  type TokenUsage,
} from '@moonshot-ai/core/llm/usage';
import type { AssistantMessage, Message, UserMessage } from '@moonshot-ai/core/llm/message';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { contextFromHistoryEntry, EMPTY_LOOP_PROMPT } from './history';
import { AgentErrorEvent } from '#/features/mcp/agent/mcpEvents';
import type { TurnEndedCommit } from './journal';
import { turnInterruptReason, type TurnReplyModel } from './turnOps';
import { ErrorCodes, Error2, fromErrorPayload, isCodedError, isError2, toKimiErrorPayload } from '#/errors';
import { isTurnStartingBlocked, turnStartingBlockedError } from './coreLoopEvent';
import { ChatProviderError, errorFromLlmMessage } from '#/features/providerCatalog/catalog/errors';
import type {
  AfterStepContext,
  AfterStepTool,
  LoopErrorContext,
  LoopErrorHandler,
  LoopRunResult,
  LoopSnapshot,
  LoopStepTool,
  Turn,
  TurnResult,
} from './loop';

const MAX_STEP_SIGNAL_LISTENERS = 64;

interface CoreStepState {
  readonly number: number;
  readonly uuid: string;
  readonly signal: AbortSignal;
  entry?: AssistantMessage;
  usage?: TokenUsage;
  timing?: LlmTiming;
  providerFinishReason?: FinishReason;
  rawFinishReason?: string;
  pendingToolIds: Set<string>;
  tools: AfterStepTool[];
}

interface ActiveTurn {
  readonly id: number;
  readonly prompt: ActiveTurnPrompts;
  readonly controller: AbortController;
  steerController: AbortController;
  readonly turn: MutableTurn;
  readonly ready: ReturnType<typeof createControlledPromise<void>>;
  readonly result: ReturnType<typeof createControlledPromise<TurnResult>>;
  readonly startedAt: number;
  steps: number;
  gatedSteps: number;
  readonly steeredPromptIds: Set<string>;
  readonly consumedSteerIds: Set<string>;
  readonly stepIds: Map<number, string>;
  current: CoreStepState | undefined;
  lastStopReason: FinishReason | undefined;
  retryRequested: boolean;
  retry: { failedAttempt: number; nextAttempt: number; maxAttempts: number; delayMs: number; errorName?: string; statusCode?: number } | undefined;
  streamPartCount: number;
  readyResolved: boolean;
  mode: 'agent' | 'plan' | 'spec' | undefined;
  providerType: string | undefined;
  protocol: string | undefined;
  replyModel?: { requestId?: string; model: TurnReplyModel };
}

type MutableTurn = {
  -readonly [K in keyof Turn]: Turn[K];
};

export interface TurnProjectionOptions {
  readonly commitTurnEnded: (commit: TurnEndedCommit) => Promise<void>;
  readonly dispatcher: IEventDispatcher;
  readonly scopeContext: IAgentScopeContext;
  readonly telemetry: ITelemetryService;
  readonly plugins: IPluginService;
  readonly logger: ILogService;
  readonly prompts: AgentPromptProjection;
  readonly hooks: AgentLoopService['hooks'];
  readonly errorHandlers: readonly LoopErrorHandler[];
  readonly cancel: (turnId: number, reason: unknown) => boolean;
  readonly recordStreamPart: (turnId: number, step: number, block: number) => void;
}

export class AgentTurnProjection {
  private active: ActiveTurn | undefined;
  private lastResultValue: TurnResult | undefined;
  private activeRequestId: string | undefined;
  private rawFailureError: Error | undefined;
  private turnWatch: { timer: NodeJS.Timeout; signature: string; since: number; lastWarnAt: number } | undefined;
  private readonly promptOnlyTurnIds = new Set<number>();
  private readonly turnTriggers = new Map<number, TurnTrigger>();
  private readonly ending = new Set<Promise<void>>();
  private historyView: {
    readonly source: readonly Message[];
    readonly danglingToolCallIds: ReadonlySet<string> | undefined;
    readonly messages: readonly ContextMessage[];
  } | undefined;

  constructor(private readonly options: TurnProjectionOptions) {}

  get lastResult(): TurnResult | undefined {
    return this.lastResultValue;
  }

  get requestTrace(): LLMRequestTrace | undefined {
    return this.activeRequestId === undefined ? undefined : { requestId: this.activeRequestId };
  }

  thinkingEffort: ThinkingEffort | undefined;

  get steerSignal(): AbortSignal | undefined {
    return this.active?.steerController.signal;
  }

  isActive(turnId: number): boolean {
    return this.active?.id === turnId;
  }

  get hasActiveTurn(): boolean {
    return this.active !== undefined;
  }

  stepTools(): readonly LoopStepTool[] {
    return this.active?.current?.tools ?? [];
  }

  abort(turnId: number, reason: unknown): void {
    const active = this.active;
    if (active?.id !== turnId || active.controller.signal.aborted) return;
    active.controller.abort(reason);
  }

  history(source: readonly Message[], danglingToolCallIds?: ReadonlySet<string>): readonly ContextMessage[] {
    const previous = this.historyView;
    if (previous?.source === source && previous.danglingToolCallIds === danglingToolCallIds) return previous.messages;
    const paired = pairedRequestMessages(source, danglingToolCallIds);
    const messages = paired.map((entry, index) => {
      if (previous?.source[index] === entry) return previous.messages[index]!;
      return this.contextForHistory(entry);
    });
    this.historyView = { source, danglingToolCallIds, messages };
    return messages;
  }

  private contextForHistory(entry: Message): ContextMessage {
    return contextFromHistoryEntry(entry);
  }

  invalidateHistory(): void {
    this.historyView = undefined;
  }

  snapshot(loop: Loop | undefined, queue: readonly UserMessage[], notificationCount: number, paused: boolean, hasPendingRequests: boolean): LoopSnapshot {
    const active = this.active;
    const current = active?.current;
    const retry = active?.retry;
    const step = current?.number ?? active?.gatedSteps;
    return {
      state: loop?.state.status === 'running' || active !== undefined ? 'running' : 'idle',
      activeTurnId: loop?.state.turn?.id ?? active?.id,
      activePromptId: this.options.prompts.activePrompt()?.id,
      queue,
      notificationCount,
      paused,
      hasPendingRequests,
      turn: active === undefined || step === undefined
        ? undefined
        : {
            turnId: active.id,
            phase: retry !== undefined ? 'retrying' : (current?.pendingToolIds.size ?? 0) > 0 ? 'tool_call' : 'running',
            step,
            stepId: active.stepIds.get(step),
            ending: active.controller.signal.aborted,
            endingReason: active.controller.signal.aborted ? 'aborted' : undefined,
            retry,
            activeToolCalls: (loop?.state.calls ?? []).map((call) => ({ toolCallId: call.toolCall.id, name: call.toolCall.name })),
            usage: current?.usage,
            timing: current?.timing,
            providerFinishReason: current?.providerFinishReason,
            rawFinishReason: current?.rawFinishReason,
            since: active.startedAt,
          },
      activeRequestId: this.activeRequestId,
    };
  }

  stepStarting(event: StepStartingEvent): StepStartingDecision | Promise<StepStartingDecision | undefined> | undefined {
    const turn = this.active;
    if (turn === undefined) return undefined;
    if (turn.steerController.signal.aborted) turn.steerController = new AbortController();
    turn.gatedSteps = event.step;
    if (!this.promptOnlyTurnIds.has(turn.id)) turn.steps = Math.max(turn.steps, event.step);
    turn.retry = undefined;
    this.activeRequestId = undefined;
    this.options.telemetry.setContext({ trace_id: undefined, request_id: undefined });
    const step = turn.current ?? createStepState(event.step, turn.controller.signal);
    turn.current = step;
    turn.stepIds.set(step.number, step.uuid);
    EventEmitter.setMaxListeners(MAX_STEP_SIGNAL_LISTENERS, turn.controller.signal);
    return this.runStepStarting(turn, step, event);
  }

  private async runStepStarting(
    turn: ActiveTurn,
    step: CoreStepState,
    event: StepStartingEvent,
  ): Promise<StepStartingDecision | undefined> {
    const stale = (): boolean => this.active !== turn || turn.current !== step;
    try {
      await this.options.hooks.onWillBeginStep.run({
        turnId: turn.id,
        step: event.step,
        firstStepOfTurn: event.step === 1,
        signal: step.signal,
      });
    } catch (error) {
      if (stale()) return undefined;
      const blocked = { by: 'step', reason: 'step_hook_failed', message: toErrorMessage(error) };
      if (isAbortError(error) || step.signal.aborted) {
        const reason = turn.controller.signal.aborted ? signalReason(turn.controller.signal) : error;
        return { blocked, turnOutcome: { type: 'aborted', reason } };
      }
      return { blocked, turnOutcome: { type: 'failed', error } };
    }
    if (stale()) return undefined;
    if (step.signal.aborted) {
      return {
        blocked: { by: 'step', reason: 'aborted' },
        turnOutcome: { type: 'aborted', reason: step.signal.reason ?? abortError('Step aborted') },
      };
    }
    return undefined;
  }

  async stepStopping(event: StepStoppingEvent): Promise<StepStoppingVerdict | undefined> {
    const turn = this.active;
    if (turn === undefined) return undefined;
    const step = turn.current;
    if (step === undefined) return undefined;
    if (event.draft.type === 'aborted') return undefined;
    if (event.draft.type !== 'failed') {
      const finishReason = step.providerFinishReason ?? 'completed';
      const context: AfterStepContext = {
        turnId: turn.id,
        step: step.number,
        firstStepOfTurn: step.number === 1,
        signal: step.signal,
        usage: step.usage ?? emptyUsage(),
        finishReason,
        tools: step.tools,
        stopTurn: step.tools.some((tool) => tool.result?.stopTurn === true),
        stopReason: step.tools.find((tool) => tool.result?.stopTurnReason !== undefined)?.result?.stopTurnReason,
      };
      let turnOutcome: TerminalTurnOutcome | undefined;
      try {
        await this.options.hooks.onDidFinishStep.run(context);
      } catch (error) {
        turnOutcome = isAbortError(error) || step.signal.aborted
          ? { type: 'aborted', reason: turn.controller.signal.aborted ? signalReason(turn.controller.signal) : error }
          : { type: 'failed', error };
      }
      if (turnOutcome !== undefined) {
        return { type: 'done', cause: { by: 'afterStep', reason: 'step_hook_failed' }, turnOutcome };
      }
      if (context.stopTurn) {
        return { type: 'done', cause: { by: 'afterStep', reason: 'stop_turn', message: context.stopReason } };
      }
      return undefined;
    }
    const failure = {
      number: step.number,
      uuid: step.uuid,
      error: this.rawFailureError ?? event.draft.error,
    };
    if (turn.controller.signal.aborted || isAbortError(failure.error)) {
      this.rawFailureError = undefined;
      const reason = turn.controller.signal.aborted ? signalReason(turn.controller.signal) : failure.error;
      return {
        type: 'done',
        cause: { by: 'afterStep', reason: 'step_hook_failed' },
        turnOutcome: { type: 'aborted', reason },
      };
    }
    const context: LoopErrorContext = {
      turnId: turn.id,
      step: failure.number,
      stepId: failure.uuid,
      signal: turn.controller.signal,
      error: isError2(failure.error) && failure.error.code === ErrorCodes.INTERNAL && failure.error.cause !== undefined
        ? failure.error.cause
        : failure.error,
      retry: () => {
        turn.retryRequested = true;
      },
    };
    const handler = this.options.errorHandlers.find((entry) => entry.match(context));
    if (handler !== undefined) {
      this.rawFailureError = undefined;
      try {
        if (await handler.handle(context)) {
          if (turn.retryRequested) {
            turn.retryRequested = false;
            return { type: 'continue', cause: { by: handler.id, reason: 'retry' } };
          }
          return undefined;
        }
      } catch (handlerError) {
        const turnOutcome: TerminalTurnOutcome = isAbortError(handlerError) || turn.controller.signal.aborted
          ? { type: 'aborted', reason: turn.controller.signal.aborted ? signalReason(turn.controller.signal) : handlerError }
          : { type: 'failed', error: handlerError };
        return { type: 'done', cause: { by: 'afterStep', reason: 'step_hook_failed' }, turnOutcome };
      }
    }
    return undefined;
  }

  project(event: LoopEmitted, loop: Loop): void {
    if (event.type === 'turn.started') this.turnTriggers.set(event.turnId, event.trigger);
    if (event.type === 'turn.started' && event.promptOnly === true) this.promptOnlyTurnIds.add(event.turnId);
    const ending = this.projectNow(event, loop);
    if (ending !== undefined) {
      this.ending.add(ending);
      void ending.finally(() => this.ending.delete(ending));
    }
    if (event.type === 'turn.ended') {
      this.promptOnlyTurnIds.delete(event.turnId);
      this.turnTriggers.delete(event.turnId);
      this.options.prompts.releaseTurn(event.turnId);
    }
  }

  private projectNow(event: LoopEmitted, loop: Loop): Promise<void> | void {
    switch (event.type) {
      case 'turn.started': {
        if (event.promptOnly === true) {
          const pending = this.options.prompts.activatePromptOnly(event);
          if (pending !== undefined) this.activate(pending, event.turnId);
        }
        return;
      }
      case 'turn.resumed': {
        if (this.active !== undefined) return;
        const entry = loop.state.messages.findLast((item): item is UserMessage => item.role === 'user') ?? EMPTY_LOOP_PROMPT;
        this.activate({ entry, trigger: 'continue', message: entry }, event.turnId);
        return;
      }
      case 'step.started': {
        if (this.active === undefined) {
          const trigger = this.turnTriggers.get(event.turnId) ?? 'continue';
          const pending = this.options.prompts.activatePending(event.turnId);
          const startedMessage = this.options.prompts.entryForTurn(event.turnId);
          const entry = pending?.entry ?? startedMessage ?? EMPTY_LOOP_PROMPT;
          const waiter = pending?.waiter
            ?? (trigger !== 'continue' && startedMessage !== undefined
              ? this.options.prompts.ensure(startedMessage, false)
              : undefined);
          this.activate(
            { entry, waiter, trigger, message: pending?.message ?? startedMessage ?? entry },
            event.turnId,
          );
        }
        const turn = this.active;
        if (turn === undefined) return;
        const step = createStepState(event.step, turn.controller.signal, event.stepId);
        turn.current = step;
        turn.stepIds.set(step.number, step.uuid);
        turn.streamPartCount = 0;
        if (!turn.readyResolved) {
          turn.readyResolved = true;
          turn.ready.resolve();
        }
        return;
      }
      case 'llm.requested': {
        const turn = this.active;
        if (turn === undefined) return;
        for (const message of loop.state.messages) {
          if (message.role !== 'user') continue;
          const promptId = (message.attributes as { promptId?: string } | undefined)?.promptId;
          if (promptId !== undefined) turn.consumedSteerIds.add(promptId);
        }
        if (turn.steerController.signal.aborted) turn.steerController = new AbortController();
        this.activeRequestId = undefined;
        if (turn.retry === undefined && turn.current !== undefined) return;
        const stepNumber = turn.current?.number ?? turn.gatedSteps;
        const step = createStepState(stepNumber, turn.controller.signal, turn.stepIds.get(stepNumber));
        turn.current = step;
        turn.stepIds.set(step.number, step.uuid);
        turn.retry = undefined;
        return;
      }
      case 'llm.delta.part': {
        const turn = this.active;
        if (turn === undefined) return;
        const step = turn.current;
        if (event.block !== undefined && step !== undefined) this.options.recordStreamPart(turn.id, step.number, event.block);
        turn.streamPartCount += 1;
        return;
      }
      case 'llm.delta.request_id': {
        this.activeRequestId = event.requestId;
        return;
      }
      case 'llm.ended': {
        const active = this.active;
        if (active !== undefined && active.steerController.signal.aborted) {
          active.steerController = new AbortController();
        }
        const outcome = event.outcome;
        const errorRequestId = outcome.type === 'failed' ? apiRequestId(outcome.error) : undefined;
        this.activeRequestId = outcome.requestId ?? errorRequestId ?? this.activeRequestId;
        this.rawFailureError =
          outcome.type === 'failed' &&
          outcome.error.kind === 'provider' &&
          outcome.rawError instanceof Error &&
          !(outcome.rawError instanceof ChatProviderError)
            ? outcome.rawError
            : undefined;
        const step = this.active?.current;
        if (step !== undefined && outcome.type === 'done') {
          step.timing = outcome.timing;
          step.usage = toPublicUsage(outcome.usage);
        }
        return;
      }
      case 'llm.delta.usage': {
        const step = this.active?.current;
        if (step !== undefined) step.usage = toPublicUsage(mergeUsagePatch(step.usage, event.usage));
        return;
      }
      case 'llm.delta.finish': {
        const step = this.active?.current;
        if (step !== undefined) {
          step.providerFinishReason = event.finish.finishReason ?? undefined;
          step.rawFinishReason = event.finish.rawFinishReason ?? undefined;
        }
        return;
      }
      case 'llm.retry': {
        const turn = this.active;
        if (turn === undefined) return;
        if (event.reason === 'recovery') {
          turn.current = undefined;
          return;
        }
        const fields = retryErrorFields(
          errorFromLlmMessage(event.error as Parameters<typeof errorFromLlmMessage>[0]),
        );
        turn.retry = {
          failedAttempt: event.failedAttempt,
          nextAttempt: event.nextAttempt,
          maxAttempts: event.maxAttempts,
          delayMs: event.delayMs,
          errorName: fields.errorName,
          statusCode: fields.statusCode,
        };
        turn.current = undefined;
        return;
      }
      case 'message.appended': {
        const message = event.message;
        if (message === undefined) return;
        const history = loop.state.messages;
        const index = history.lastIndexOf(message);
        const start = index >= 0 ? index : Math.max(0, history.length - 1);
        void this.options.dispatcher.dispatch(new ContextSpliced({
          agentId: this.options.scopeContext.agentId,
          start,
          deleteCount: 0,
          messages: [contextFromHistoryEntry(message)],
        }));
        this.options.prompts.appended(event);
        if (this.active !== undefined) this.options.prompts.materialized(this.active.turn);
        if (event.source !== 'llm') return;
        const turn = this.active;
        const step = turn?.current;
        if (turn === undefined || step === undefined) return;
        step.entry = message as AssistantMessage;
        const attributes = step.entry.attributes;
        step.usage = attributes?.usage ?? step.usage;
        step.providerFinishReason = attributes?.finish?.finishReason ?? step.providerFinishReason;
        step.rawFinishReason = attributes?.finish?.rawFinishReason ?? step.rawFinishReason;
        const requestId = this.activeRequestId;
        turn.replyModel = attributes?.model === undefined ? undefined : { requestId, model: attributes.model };
        const toolCalls = step.entry.toolCalls;
        if (toolCalls.length > 0) {
          step.pendingToolIds = new Set(toolCalls.map((call) => call.id));
          return;
        }
        if (attributes?.partial === true) return;
        if (turn.controller.signal.aborted) {
          turn.current = undefined;
          return;
        }
        turn.lastStopReason = step.providerFinishReason ?? 'completed';
        return;
      }
      case 'tool.ended': {
        const turn = this.active;
        const step = turn?.current;
        if (turn === undefined || step === undefined) return;
        step.pendingToolIds.delete(event.toolCallId);
        const toolCall = step.entry?.toolCalls.find((call) => call.id === event.toolCallId);
        if (toolCall !== undefined) step.tools.push({ toolCall, outcome: event.outcome, result: event.result });
        if (step.pendingToolIds.size > 0) return;
        if (turn.controller.signal.aborted) {
          turn.current = undefined;
          return;
        }
        turn.lastStopReason = 'tool_calls';
        return;
      }
      case 'tool.async_ended':
        return;
      case 'step.ended': {
        if (this.active?.current !== undefined) this.active.current = undefined;
        return;
      }
      case 'turn.ended': {
        const turn = this.active;
        if (turn !== undefined && turn.id === event.turnId) return this.finishTurn(turn, event);
        if (!isTurnStartingBlocked(event.outcome)) return;
        return this.endBlockedTurn(event, event.outcome);
      }
      case 'prompt.notified':
      case 'prompt.steered': {
        if (event.type === 'prompt.notified' && (event.message.attributes as { origin?: { kind?: string } } | undefined)?.origin?.kind === 'task') return;
        if (this.options.prompts.projectSteered(event, this.active?.turn)) {
          const turn = this.active;
          const ids = event.type === 'prompt.steered' ? event.promptIds : [];
          const consumed = ids.length > 0 && ids.every((id) => turn?.consumedSteerIds.has(id) === true);
          if (consumed) return;
          turn?.steerController.abort(abortError('Steered by new input'));
        }
        return;
      }
      default:
        return;
    }
  }

  private activate(pending: PendingTurn, turnId: number): void {
    if (this.active !== undefined) return;
    const prompt = pending.waiter === undefined
      ? this.options.prompts.beginWithoutPrompt()
      : this.options.prompts.begin(pending.waiter, { ...pending.entry, content: pending.message.content });
    const controller = new AbortController();
    const ready = createControlledPromise<void>();
    const startedSignal = createControlledPromise<void>();
    const result = createControlledPromise<TurnResult>();
    void ready.catch(() => undefined);
    void startedSignal.catch(() => undefined);
    const turn: MutableTurn = {
      id: turnId,
      state: 'queued',
      signal: controller.signal,
      ready,
      started: startedSignal,
      result,
      cancel: (reason) => this.options.cancel(turnId, reason ?? userCancellationReason()),
    };
    const active: ActiveTurn = {
      id: turnId,
      prompt,
      controller,
      steerController: new AbortController(),
      consumedSteerIds: new Set(),
      turn,
      ready,
      result,
      startedAt: Date.now(),
      steps: 0,
      gatedSteps: 0,
      steeredPromptIds: new Set(),
      stepIds: new Map(),
      current: undefined,
      lastStopReason: undefined,
      retryRequested: false,
      retry: undefined,
      streamPartCount: 0,
      readyResolved: false,
      mode: undefined,
      providerType: undefined,
      protocol: undefined,
    };
    this.active = active;
    this.armTurnWatch(active);
    active.readyResolved = true;
    ready.resolve();
    active.mode = this.options.telemetry.getContext().mode;
    const { provider_type, protocol } = this.options.telemetry.getContext();
    active.providerType = provider_type;
    active.protocol = protocol;
    this.options.telemetry.setContext({ turn_id: turnId });
    this.options.telemetry.setContext({ thinking_effort: this.thinkingEffort });
    turn.state = 'running';
    startedSignal.resolve();
    const started: TurnStartedTelemetryEvent = {
      turn_id: turnId,
      mode: active.mode ?? 'agent',
      provider_type,
      protocol,
      enabled_plugins: this.options.plugins.enabledPluginIds()?.join(','),
    };
    this.options.telemetry.track2('turn_started', started);
    if (pending.waiter !== undefined) this.options.prompts.launched(pending.waiter, turn);
    this.options.prompts.materialized(turn);
  }

  private async endBlockedTurn(
    event: Extract<LoopEmitted, { type: 'turn.ended' }>,
    outcome: Extract<LoopEmitted, { type: 'turn.ended' }>['outcome'] & { readonly type: 'blocked' },
  ): Promise<void> {
    const blocked = outcome.cause.reason === 'blocked';
    const error = turnStartingBlockedError(outcome.cause);
    const result: TurnResult = blocked
      ? { type: 'blocked', steps: 0, error }
      : { type: 'failed', steps: 0, error };
    const turnEnded = this.options.commitTurnEnded({
      event,
      result,
      durationMs: event.durationMs ?? 0,
      requestId: event.requestId,
    });
    if (this.turnTriggers.get(event.turnId) === 'notify') this.options.prompts.activatePending(event.turnId);
    else this.options.prompts.gateRejected(event.turnId, blocked ? 'blocked' : 'failed', event.promptIds);
    if (!blocked) this.options.logger.warn('prompt gate failed', { error: outcome.cause });
    await turnEnded;
  }

  commitsTurnEnded(event: Extract<LoopEmitted, { type: 'turn.ended' }>): boolean {
    return this.isActive(event.turnId) || isTurnStartingBlocked(event.outcome);
  }

  private async finishTurn(turn: ActiveTurn, event: Extract<LoopEmitted, { type: 'turn.ended' }>): Promise<void> {
    if (this.active !== turn) return;
    const outcome = event.outcome;
    if (outcome.type === 'aborted' || turn.controller.signal.aborted) {
      const reason = (turn.controller.signal.aborted ? signalReason(turn.controller.signal) : undefined)
        ?? (outcome.type === 'aborted' ? outcome.reason : undefined)
        ?? abortError('Turn aborted');
      await this.endTurn(turn, { type: 'cancelled', steps: turn.steps, reason }, event);
      return;
    }
    if (outcome.type === 'failed') {
      const failure = outcome.error;
      const rawFailure = this.rawFailureError;
      this.rawFailureError = undefined;
      const error = (isError2(failure) ? failure : undefined)
        ?? (isCodedError(failure) ? fromErrorPayload(toKimiErrorPayload(failure)) : undefined)
        ?? rawFailure
        ?? failure
        ?? new Error('Turn failed');
      await this.endTurn(turn, { type: 'failed', steps: turn.steps, error }, event);
      return;
    }
    if (outcome.type === 'blocked') {
      const error = new Error2(ErrorCodes.INTERNAL, outcome.cause.message ?? outcome.cause.reason);
      await this.endTurn(turn, { type: 'failed', steps: turn.steps, error }, event);
      return;
    }
    const result: LoopRunResult = {
      type: 'completed',
      steps: turn.steps,
      truncated: turn.lastStopReason === 'truncated',
      stopReason: event.stopReason,
    };
    await this.endTurn(turn, result, event);
  }

  private async endTurn(turn: ActiveTurn, result: TurnResult, event: Extract<LoopEmitted, { type: 'turn.ended' }>): Promise<void> {
    if (this.active !== turn) return;
    this.lastResultValue = result;
    this.active = undefined;
    this.options.prompts.endActive(turn.prompt);
    this.disarmTurnWatch();
    turn.turn.state = result.type;
    if (!turn.readyResolved) {
      if (result.type === 'failed') turn.ready.reject(result.error);
      else if (result.type === 'cancelled') turn.ready.reject(result.reason instanceof Error ? result.reason : abortError('Turn cancelled'));
      else turn.ready.reject(new Error2(ErrorCodes.INTERNAL, 'Turn ended before first step'));
    }
    const durationMs = event.durationMs ?? 0;
    const error = result.type === 'failed' || result.type === 'blocked'
      ? toKimiErrorPayload(result.error)
      : undefined;
    const requestId = result.type === 'cancelled' ? undefined : event.requestId;
    const interruptReason = result.type === 'completed' ? undefined : turnInterruptReason(result);
    const turnEnded = this.options.commitTurnEnded({
      event,
      result,
      durationMs,
      requestId,
      replyModel: turn.replyModel,
    });
    if (error !== undefined) void this.options.dispatcher.dispatch(new AgentErrorEvent({ ...error, agentId: this.options.scopeContext.agentId }));
    this.options.prompts.complete(turn.id, result);
    if (interruptReason !== undefined) {
      const interrupted: TurnInterruptedEvent = {
        turn_id: turn.id,
        at_step: result.steps,
        mode: turn.mode ?? 'agent',
        interrupt_reason: interruptReason,
        provider_type: turn.providerType,
        protocol: turn.protocol,
        trace_id: requestId,
        request_id: requestId,
      };
      this.options.telemetry.track2('turn_interrupted', interrupted);
    }
    const ended: TurnEndedTelemetryEvent = {
      turn_id: turn.id,
      reason: result.type === 'blocked' ? 'failed' : result.type,
      duration_ms: durationMs,
      mode: turn.mode ?? 'agent',
      error_type: error?.code,
      provider_type: turn.providerType,
      protocol: turn.protocol,
      trace_id: requestId,
      request_id: requestId,
      enabled_plugins: this.options.plugins.enabledPluginIds()?.join(','),
    };
    this.options.telemetry.track2('turn_ended', ended);
    this.options.telemetry.setContext({ turn_id: undefined, trace_id: undefined, request_id: undefined, thinking_effort: undefined });
    this.activeRequestId = undefined;
    this.rawFailureError = undefined;
    await turnEnded;
    await this.options.dispatcher.flush();
    turn.result.resolve(result);
  }

  private armTurnWatch(active: ActiveTurn): void {
    this.disarmTurnWatch();
    const signatureOf = (): string => [
      active.gatedSteps,
      active.steps,
      active.streamPartCount,
      active.current?.pendingToolIds.size ?? 0,
    ].join(':');
    const watch = { timer: undefined as unknown as NodeJS.Timeout, signature: signatureOf(), since: Date.now(), lastWarnAt: 0 };
    watch.timer = setInterval(() => {
      if (this.active !== active) {
        this.disarmTurnWatch();
        return;
      }
      const signature = signatureOf();
      if (signature !== watch.signature) {
        watch.signature = signature;
        watch.since = Date.now();
        return;
      }
      const silentMs = Date.now() - watch.since;
      if (silentMs < 10 * 60_000 || Date.now() - watch.lastWarnAt < 10 * 60_000) return;
      watch.lastWarnAt = Date.now();
      this.options.logger.warn('turn watchdog: no new events from the running turn', {
        agentId: this.options.scopeContext.agentId,
        turnId: active.id,
        silentMinutes: Math.round(silentMs / 60_000),
        steps: active.steps,
      });
    }, 60_000);
    watch.timer.unref();
    this.turnWatch = watch;
  }

  private disarmTurnWatch(): void {
    if (this.turnWatch === undefined) return;
    clearInterval(this.turnWatch.timer);
    this.turnWatch = undefined;
  }

  async drain(): Promise<void> {
    await Promise.all(this.ending);
  }

  close(reason: unknown): void {
    const active = this.active;
    active?.controller.abort(reason);
    active?.steerController.abort(reason);
    this.disarmTurnWatch();
  }
}

function createStepState(number: number, signal: AbortSignal, uuid: string = randomUUID()): CoreStepState {
  return { number, uuid, signal, pendingToolIds: new Set(), tools: [] };
}


function signalReason(signal: AbortSignal): unknown {
  return signal.reason as unknown;
}
