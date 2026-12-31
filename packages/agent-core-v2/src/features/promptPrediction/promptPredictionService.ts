import { randomUUID } from 'node:crypto';

import type { ServiceIdentifier } from '#/_base/di/instantiation';
import { Disposable, DisposableStore } from '#/_base/di/lifecycle';
import type { IAgentScopeHandle } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { abortable, abortError, createDeadlineAbortSignal, type DeadlineAbortSignal } from '#/_base/utils/abort';
import { ContextClear, ContextUndo } from '#/agent/contextMemory/contextEvents';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService, type LoopSnapshot } from '#/agent/loop/loop';
import { turnKey } from '#/agent/loop/turnOps';
import { IAgentModeMutexService } from '#/agent/modeMutex/modeMutex';
import { errorFromLlmMessage } from '#/features/providerCatalog/catalog/errors';
import { IAgentStateService } from '#/agent/state/agentState';
import { IConfigService } from '#/app/config/config';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import type { PredictionGeneratedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAgentPlanService } from '#/features/plan/plan';
import { IAgentProfileService } from '#/agent/profile/profile';
import { resolveModelFamily } from '#human/llm/modelFamily';
import { createUserMessage, type Message } from '@moonshot-ai/core/llm/message';
import type { LlmOutcome, LlmTiming } from '@moonshot-ai/core/llm/response';
import type { TokenUsage } from '@moonshot-ai/core/llm/usage';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID } from '#/features/associativeMemory/flag';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import {
  createNativeEdgeCoProcessorClient,
  getInProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';
import { IAgentLifecycleService, MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import {
  ISessionActivityView,
  type SessionActivityState,
} from '#/session/sessionActivity/sessionActivity';

import {
  PROMPT_PREDICTION_SECTION,
  type PromptPredictionConfig,
} from './configSection';
import {
  PROMPT_PREDICTION_INSTRUCTION,
  PROMPT_PREDICTION_MAX_CHARS,
  PROMPT_PREDICTION_MAX_OUTPUT_TOKENS,
  PROMPT_PREDICTION_MAX_TURN_AGE_MS,
  PROMPT_PREDICTION_RESPONSE_FORMAT,
  PROMPT_PREDICTION_TIMEOUT_MS,
  type ISessionPromptPredictionService,
  type PromptPredictionCancelReason,
  type PromptPredictionInput,
} from './promptPrediction';

type PredictionOutcome =
  | 'generated'
  | 'empty'
  | 'invalid'
  | 'tool_call'
  | 'timeout'
  | 'cancelled'
  | 'stale'
  | 'error';

interface PredictionSlot {
  readonly turnId: number;
  readonly predictionId: string;
  readonly endedAt: number;
  readonly startedAt: number;
  readonly handle: IAgentScopeHandle;
  readonly controller: AbortController;
  readonly deadline: DeadlineAbortSignal;
  readonly callerIds: Set<string>;
  promise: Promise<string | null>;
  requested: boolean;
  settled: boolean;
  outcome: PredictionOutcome;
  predictionChars?: number;
  usage?: TokenUsage;
  requestId?: string;
  timing?: LlmTiming;
  cancelReason?: PromptPredictionCancelReason;
}

interface PredictionScope {
  readonly handle: IAgentScopeHandle;
  readonly loop: IAgentLoopService;
  readonly states: IAgentStateService;
  readonly plan: IAgentPlanService;
  readonly telemetry: ITelemetryService;
  readonly modeMutex?: IAgentModeMutexService;
  readonly goal?: IAgentGoalService;
}

export class SessionPromptPredictionService extends Disposable implements ISessionPromptPredictionService {
  declare readonly _serviceBrand: undefined;

  private slot: PredictionSlot | undefined;
  private mainBus: DisposableStore | undefined;
  private mainHandle: IAgentScopeHandle | undefined;
  private prefetch: AbortController | undefined;

  constructor(
    @IAgentLifecycleService private readonly agents: IAgentLifecycleService,
    @ISessionActivityView private readonly activity: ISessionActivityView,
    @IFlagService private readonly flags: IFlagService,
    @IConfigService private readonly config: IConfigService,
    @ILogService private readonly log: ILogService,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
  ) {
    super();
    this._register(this.activity.onDidChange((event) => {
      if (event.state.pendingInteraction !== 'none') this.abortActive('activity_interaction');
    }));
    this._register(this.config.onDidChangeConfiguration((event) => {
      if (event.domain === PROMPT_PREDICTION_SECTION && !this.isEnabled()) {
        this.invalidate('unspecified');
      }
    }));
    this._register(this.agents.onWillClose((agent) => {
      if (agent.agentId === MAIN_AGENT_ID) this.invalidate('agent_will_close');
    }));
    this._register(this.agents.onDidCreateScope(({ handle }) => {
      if (handle.id !== MAIN_AGENT_ID || handle === this.mainHandle) return;
      this.invalidate('agent_replaced');
      this.attachMainAgent(handle);
    }));
    this._register(this.agents.onDidClose((agent) => {
      if (agent.agentId !== MAIN_AGENT_ID) return;
      this.invalidate('agent_closed');
      this.detachMainAgent();
    }));
    const existing = this.agents.handleOf(MAIN_AGENT_ID);
    if (existing !== undefined) this.attachMainAgent(existing);
  }

  private async prefetchMemory(scope: PredictionScope, text: string): Promise<void> {
    try {
      if (!this.flags.enabled(ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID)) return;
      if (getInProcessEdgeNativeRuntime() === undefined) return;
      const memory = optionalService(scope.handle, IAssociativeMemoryService);
      if (memory === undefined) return;
      this.prefetch?.abort();
      this.prefetch = new AbortController();
      await memory.prefetchCue(text, this.prefetch.signal);
    } catch {
      this.log.debug('prompt prediction memory prefetch unavailable');
    }
  }

  private isEnabled(): boolean {
    return this.config.get<PromptPredictionConfig>(PROMPT_PREDICTION_SECTION)?.enabled === true;
  }

  predict(input: PromptPredictionInput): Promise<string | null> {
    const current = this.slot;
    if (current === undefined || !this.isEnabled()) return Promise.resolve(null);
    if (input.expectedTurnId !== undefined && input.expectedTurnId !== current.turnId) return Promise.resolve(null);
    if (this.agents.handleOf(MAIN_AGENT_ID) !== current.handle) return Promise.resolve(null);
    if (Date.now() - current.endedAt > PROMPT_PREDICTION_MAX_TURN_AGE_MS) {
      this.invalidate('unspecified');
      return Promise.resolve(null);
    }
    current.callerIds.add(input.predictionId);
    return current.promise;
  }

  cancel(predictionId: string, reason: PromptPredictionCancelReason = 'unspecified'): boolean {
    if (this.slot === undefined || this.slot.settled || this.slot.controller.signal.aborted) return false;
    if (predictionId !== this.slot.predictionId && !this.slot.callerIds.has(predictionId)) return false;
    this.abortActive(reason);
    return true;
  }

  override dispose(): void {
    const active = this.slot;
    this.invalidate('disposed');
    active?.deadline.clear();
    this.detachMainAgent();
    super.dispose();
  }

  private detachMainAgent(): void {
    this.mainBus?.dispose();
    this.mainBus = undefined;
    this.mainHandle = undefined;
  }

  private attachMainAgent(handle: IAgentScopeHandle): void {
    this.detachMainAgent();
    let bus: IEventBus;
    try {
      bus = handle.accessor.get(IEventBus);
    } catch {
      return;
    }
    const subscriptions = new DisposableStore();
    subscriptions.add(bus.subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.agentId !== MAIN_AGENT_ID) return;
      if (envelope.event.type === 'turn.started' || envelope.event.type === 'turn.resumed') {
        this.invalidate('activity_turn_started');
      } else if (envelope.event.type === 'turn.ended') {
        this.onTurnEnded(envelope);
      }
    }));
    subscriptions.add(bus.subscribe(ContextUndo, () => this.invalidate('session')));
    subscriptions.add(bus.subscribe(ContextClear, () => this.invalidate('session')));
    this.mainBus = subscriptions;
    this.mainHandle = handle;
  }

  private onTurnEnded(envelope: CoreLoopEvent): void {
    const committed = envelope.committed;
    if (committed === undefined) return;
    if (!this.isEnabled()) return;
    if (this.bootstrap.args.nonInteractive === true) return;
    if (committed.reason !== 'completed' || committed.promptIds !== undefined) return;
    if (committed.continuation === 'turn') return;
    const scope = this.resolveScope();
    if (scope === undefined || !this.idle(scope.loop.snapshot(), this.activity.state())) return;

    this.invalidate('new_turn');
    const controller = new AbortController();
    const created: PredictionSlot = {
      turnId: committed.turnId,
      predictionId: randomUUID(),
      endedAt: envelope.time,
      startedAt: Date.now(),
      handle: scope.handle,
      controller,
      deadline: createDeadlineAbortSignal(controller.signal, PROMPT_PREDICTION_TIMEOUT_MS),
      callerIds: new Set<string>(),
      promise: Promise.resolve(null),
      requested: false,
      settled: false,
      outcome: 'error',
    };
    this.slot = created;
    created.promise = this.run(created, scope);
  }

  private async run(current: PredictionSlot, scope: PredictionScope): Promise<string | null> {
    const contextSnapshot = scope.loop.rawHistory();
    let result: string | null = null;
    try {
      if ((await this.isSuppressedByMode(scope, current.deadline.signal)) || !this.stillCurrent(current, scope, contextSnapshot)) {
        current.outcome = 'stale';
        return null;
      }
      current.requested = true;
      scope.telemetry.track2('prediction_requested', {
        prediction_id: current.predictionId,
        turn_id: current.turnId,
      });
      const edgePrediction = await this.tryPredictWithEdge(scope, contextSnapshot);
      if (edgePrediction !== undefined) {
        if (await this.isSuppressedByMode(scope, current.deadline.signal)) {
          current.outcome = 'stale';
          return null;
        }
        if (!this.stillCurrent(current, scope, contextSnapshot)) {
          current.outcome = 'stale';
          return null;
        }
        if (edgePrediction.text === null) {
          current.outcome = edgePrediction.empty ? 'empty' : 'invalid';
          return null;
        }
        current.predictionChars = edgePrediction.text.length;
        current.outcome = 'generated';
        void this.prefetchMemory(scope, edgePrediction.text);
        result = edgePrediction.text;
        return result;
      }
      let requestId: string | undefined;
      const modelWireName = optionalService(scope.handle, IAgentProfileService)?.getModelWireName();
      const useResponseFormat =
        modelWireName === undefined || resolveModelFamily(modelWireName)?.id !== 'deepseek';
      const outcome = await abortable(scope.loop.requester.with({
        model: {
          maxOutputTokens: scope.loop.resolveMaxOutputTokens(PROMPT_PREDICTION_MAX_OUTPUT_TOKENS),
          ...(useResponseFormat ? { responseFormat: PROMPT_PREDICTION_RESPONSE_FORMAT } : {}),
        },
        content: {
          messages: [...contextSnapshot, createUserMessage(PROMPT_PREDICTION_INSTRUCTION)],
        },
        attributes: { kind: 'prediction', turnId: current.turnId },
        policy: { retry: { maxAttemptsPerStep: 1 } },
      }).generate(
        {},
        {
          signal: current.deadline.signal,
          onEvent: (event) => {
            if (event.type === 'llm.delta.request_id') requestId = event.requestId;
          },
        },
      ), current.deadline.signal);
      if (outcome.type === 'failed') throw errorFromLlmMessage(outcome.error as Parameters<typeof errorFromLlmMessage>[0]);
      if (outcome.type === 'aborted') {
        const message = outcome.reason instanceof Error ? outcome.reason.message : 'The operation was aborted.';
        throw new DOMException(message, 'AbortError');
      }
      current.usage = outcome.usage;
      current.requestId = outcome.requestId ?? requestId;
      current.timing = outcome.timing;
      const prediction = parsePrediction(outcome);
      if (prediction.text === null) {
        current.outcome = outcome.message.toolCalls.length > 0
          ? 'tool_call'
          : prediction.empty ? 'empty' : 'invalid';
        return null;
      }
      current.predictionChars = prediction.text.length;
      if (await this.isSuppressedByMode(scope, current.deadline.signal)) {
        current.outcome = 'stale';
        return null;
      }
      if (!this.stillCurrent(current, scope, contextSnapshot)) {
        current.outcome = 'stale';
        return null;
      }
      current.outcome = 'generated';
      void this.prefetchMemory(scope, prediction.text);
      result = prediction.text;
      return result;
    } catch {
      current.outcome = current.deadline.timedOut()
        ? 'timeout'
        : current.deadline.signal.aborted
          ? 'cancelled'
          : 'error';
      return null;
    } finally {
      current.settled = true;
      this.reportFinished(current, scope);
      current.deadline.clear();
      if (result === null && this.slot === current) this.slot = undefined;
    }
  }

  private reportFinished(finished: PredictionSlot, scope: PredictionScope): void {
    if (!finished.requested) return;
    if (finished.outcome === 'error' && finished.deadline.signal.aborted) {
      finished.outcome = finished.deadline.timedOut() ? 'timeout' : 'cancelled';
    }
    const inputTokens = finished.usage === undefined
      ? undefined
      : finished.usage.inputOther +
        (finished.usage.inputCacheRead ?? 0) +
        finished.usage.inputCacheCreation;
    const cacheReadPct = inputTokens === undefined || inputTokens === 0
      ? undefined
      : Math.round(((finished.usage?.inputCacheRead ?? 0) / inputTokens) * 10_000) / 100;
    const properties: PredictionGeneratedEvent = {
      prediction_id: finished.predictionId,
      turn_id: finished.turnId,
      status: finished.outcome,
      reason: finished.outcome === 'cancelled'
        ? finished.cancelReason ?? 'unspecified'
        : undefined,
      duration_ms: Date.now() - finished.startedAt,
      prediction_chars: finished.predictionChars,
      input_tokens: inputTokens,
      input_other: finished.usage?.inputOther,
      output_tokens: finished.usage?.output,
      input_cache_read: finished.usage?.inputCacheRead,
      input_cache_creation: finished.usage?.inputCacheCreation,
      cache_read_pct: cacheReadPct,
      ttft_ms: finished.timing?.firstTokenLatencyMs,
      stream_duration_ms: finished.timing?.streamDurationMs,
      request_build_ms: finished.timing?.requestBuildMs,
      server_first_token_ms: finished.timing?.serverFirstTokenMs,
      server_decode_ms: finished.timing?.serverDecodeMs,
      client_consume_ms: finished.timing?.clientConsumeMs,
      client_blocked_ms: finished.timing?.clientBlockedMs,
      request_id: finished.requestId,
    };
    this.log.info('prompt prediction finished', properties);
    scope.telemetry.track2('prediction_generated', properties);
  }

  private abortActive(reason: PromptPredictionCancelReason): void {
    if (reason !== 'activity_turn_started') {
      this.prefetch?.abort();
      this.prefetch = undefined;
    }
    const active = this.slot;
    if (active === undefined || active.controller.signal.aborted) return;
    if (active.outcome !== 'generated') active.outcome = 'cancelled';
    active.cancelReason = reason;
    active.controller.abort(abortError(`Prompt prediction cancelled: ${reason}`));
  }

  private invalidate(reason: PromptPredictionCancelReason): void {
    if (this.slot === undefined) return;
    this.abortActive(reason);
    this.slot = undefined;
  }

  private async tryPredictWithEdge(
    scope: PredictionScope,
    contextSnapshot: readonly Message[],
  ): Promise<{ readonly text: string | null; readonly empty: boolean } | undefined> {
    const boot = optionalService(scope.handle, IBootstrapService) ?? this.bootstrap;
    const edgeOpts = resolveEdgeCoProcessorOptions(boot);
    const runtime = getInProcessEdgeNativeRuntime();
    if (edgeOpts === undefined && runtime === undefined) return undefined;
    const recent = contextSnapshot
      .slice(-6)
      .map((msg) => {
        const text = msg.content
          .filter((part) => part.type === 'text')
          .map((part) => part.text)
          .join(' ')
          .trim()
          .slice(0, 600);
        return text.length === 0 ? '' : `${msg.role}: ${text}`;
      })
      .filter((line) => line.length > 0)
      .join('\n');
    if (recent.length === 0) return undefined;
    try {
      const client =
        edgeOpts !== undefined
          ? createHttpEdgeCoProcessorClient(edgeOpts)
          : runtime === undefined
            ? undefined
            : createNativeEdgeCoProcessorClient(runtime, {
                enabled: true,
                baseUrl: '',
                apiKey: '',
                model: 'spark-x2.6-4b',
                mode: 'native',
                decideTimeoutMs: 5_000,
                editTimeoutMs: 10_000,
                temperatureScale: 1,
                debiasNoul: true,
              });
      if (client === undefined) return undefined;
      const res = await client.editShort<unknown>('memory', {
        system: PROMPT_PREDICTION_INSTRUCTION,
        state: recent,
        prompt: 'Return JSON matching {"show":"yes"|"no","message":"..."} only.',
        schema: PROMPT_PREDICTION_RESPONSE_FORMAT.jsonSchema.schema,
        schemaName: 'next_prompt_prediction',
        maxTokens: 96,
        temperature: 0,
      });
      return parsePredictionJson(JSON.stringify(res.value));
    } catch {
      return undefined;
    }
  }

  private resolveScope(): PredictionScope | undefined {
    const handle = this.agents.handleOf(MAIN_AGENT_ID);
    if (handle === undefined) return undefined;
    try {
      return {
        handle,
        loop: handle.accessor.get(IAgentLoopService),
        states: handle.accessor.get(IAgentStateService),
        plan: handle.accessor.get(IAgentPlanService),
        telemetry: handle.accessor.get(ITelemetryService),
        modeMutex: optionalService(handle, IAgentModeMutexService),
        goal: optionalService(handle, IAgentGoalService),
      };
    } catch {
      return undefined;
    }
  }

  private async isSuppressedByMode(
    scope: PredictionScope,
    signal: AbortSignal,
  ): Promise<boolean> {
    if ((await abortable(scope.plan.status(), signal)) !== null) {
      return true;
    }
    if ((scope.modeMutex?.activeModes().length ?? 0) > 0) {
      return true;
    }
    if (scope.goal?.getGoal().goal?.status === 'active') {
      return true;
    }
    return false;
  }

  private stillCurrent(
    current: PredictionSlot,
    scope: PredictionScope,
    contextSnapshot: readonly Message[],
  ): boolean {
    return (
      this.slot === current &&
      !current.deadline.signal.aborted &&
      this.isEnabled() &&
      this.agents.handleOf(MAIN_AGENT_ID) === current.handle &&
      scope.loop.rawHistory() === contextSnapshot &&
      scope.states.get(turnKey).lastEnded?.turnId === current.turnId &&
      this.idle(scope.loop.snapshot(), this.activity.state())
    );
  }

  private idle(loop: LoopSnapshot, activity: SessionActivityState): boolean {
    return (
      loop.state === 'idle' &&
      loop.activeTurnId === undefined &&
      loop.turn === undefined &&
      loop.queue.length === 0 &&
      loop.notificationCount === 0 &&
      !loop.hasPendingRequests &&
      !loop.paused &&
      !activity.mainTurnActive &&
      activity.pendingInteraction === 'none'
    );
  }
}

function parsePrediction(outcome: Extract<LlmOutcome, { type: 'done' }>): { readonly text: string | null; readonly empty: boolean } {
  if (outcome.finish?.finishReason !== 'completed' || outcome.message.toolCalls.length > 0) {
    return { text: null, empty: false };
  }
  const parts = outcome.message.content;
  if (parts.some((part) => part.type !== 'text' && part.type !== 'think')) return { text: null, empty: false };
  const text = parts.map((part) => part.type === 'text' ? part.text : '').join('').trim();
  return parsePredictionJson(text);
}

function parsePredictionJson(text: string): { readonly text: string | null; readonly empty: boolean } {
  if (text.length === 0) return { text: null, empty: true };
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return { text: null, empty: false };
  }
  if (
    typeof value !== 'object' ||
    value === null ||
    Array.isArray(value) ||
    Object.keys(value).some((key) => key !== 'show' && key !== 'message')
  ) {
    return { text: null, empty: false };
  }
  const { show, message } = value as { show?: unknown; message?: unknown };
  if ((show !== 'yes' && show !== 'no') || typeof message !== 'string') return { text: null, empty: false };
  if (show === 'no') return { text: null, empty: true };
  const prediction = message.trim();
  if (prediction.length === 0) return { text: null, empty: true };
  if (
    prediction.length > PROMPT_PREDICTION_MAX_CHARS ||
    /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]/.test(prediction)
  ) {
    return { text: null, empty: false };
  }
  return { text: prediction, empty: false };
}

function optionalService<T>(
  handle: IAgentScopeHandle,
  id: ServiceIdentifier<T>,
): T | undefined {
  try {
    return handle.accessor.get(id);
  } catch {
    return undefined;
  }
}
