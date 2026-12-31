import { type LiveRef, ref } from '#/_base/di/instantiation';
import { toDisposable, type IDisposable } from '#/_base/di/lifecycle';
import { ICompletionGuardService } from '#/features/completionGuard/completionGuard';
import { prependPinnedLedgerToSummary } from '#/features/returnShaping/factCard';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { Service } from '#/_base/di/service';
import { Emitter, type Event } from '#/_base/event';
import { ILogService } from '#/_base/log/log';
import { isAbortError } from '#/_base/utils/abort';
import type { KimiErrorPayload } from '#/_base/errors/serialize';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import {
  compactionProtectedTailStart,
  currentWindowStart,
  isRealUserInput,
} from '#/agent/contextMemory/compactionHandoff';
import { closeTrailingOpenToolExchange } from '#/agent/contextMemory/openToolExchange';
import { newMessageId } from '#/agent/contextMemory/messageId';
import type { ContextMessage } from '#/agent/contextMemory/types';
import {
  IAgentLoopService,
  type LoopErrorContext,
  type LoopSuspensionBarrier,
} from '#/agent/loop/loop';
import { contextFromHistoryEntry, historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import { onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import { AgentErrorEvent } from '#/features/mcp/agent/mcpEvents';
import { IAgentProfileService, type ProfileModelContext } from '#/agent/profile/profile';
import { agentContextOfScope, IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolSelectService } from '#/features/toolSelect/toolSelect';
import { IEventBus } from '#/app/event/eventBus';
import type { Event2 } from '#/app/event/event2';
import { LifecycleScope } from '#/app/scopes';
import type { CompactionFailedEvent, CompactionFinishedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import {
  ErrorCodes,
  Error2,
  isCodedError,
  isError2,
  toKimiErrorPayload,
} from '#/errors';
import { IAgentTodoService } from '#/features/todo/todoService';
import { IAgentTaskService } from '#/features/task/agent/task';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { OrderedHookSlot } from '#/hooks';
import {
  APIContextOverflowError,
  errorFromLlmMessage,
  isLlmErrorMessage,
} from '#/llm-adapter/contract/errors';
import { onAbort } from '@moonshot-ai/core/utils/abort';
import { isSessionTurnLimitError } from '@moonshot-ai/core/llm/policy/retry';
import { boundedTurnTail, countModelTurns, modelTurnThreshold } from './turnBudget';
import { toLlmMessage, type Message } from '#/llm-adapter/contract/message';
import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';
import { ISessionRunGate } from '#/session/sessionActivity/sessionRunGate';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import { AgentStatusUpdated } from '#/features/usage/agent/usageEvents';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { defineState } from '#/state/state';
import { IWireService } from '#/wire/wire';
import type { ToolDescription as Tool } from '#human/llm/message';
import { inputTotal, type TokenUsage } from '@moonshot-ai/core/llm/usage';

import { renderCompactionInstruction } from './compactionInstruction';
import { generateCompactionSummary } from './compactionGeneration';
import { applyCompactionRound, nonHistoryStateFingerprint } from './compactionApply';
import {
  CompactionBlocked,
  CompactionCancelled,
  CompactionCompleted,
  CompactionScheduleChanged,
  fullCompactionKey,
  fullCompactionWireRangesKey,
  FullCompactionBegin,
  FullCompactionCancel,
  FullCompactionComplete,
} from './compactionOps';
import {
  assistantUsageTotal,
  buildHistoryTokenProfile,
  findAPIStatusError,
  historySafeToCompact,
  planCompactionCut,
  resolveCompactionSummaryBudget,
  shrinkCompactionHistoryAfterOverflow,
} from './compactionUtils';
export {
  COMPACTION_TOOL_RESULT_STUB,
  planCompactionCut,
  shrinkCompactionHistoryAfterOverflow,
  type CompactionCut,
} from './compactionUtils';
import {
  IAgentFullCompactionService,
  type FullCompactionInput,
  type FullCompactionTask,
  type PendingManualCompaction,
  type SubmitManualCompactionAck,
  type SubmitManualCompactionInput,
} from './fullCompaction';
import { RuntimeCompactionStrategy, type CompactionStrategy } from './strategy';
import { type CompactionBeginData, type CompactionResult } from './types';

export const MAX_COMPACTION_RETRY_ATTEMPTS = 5;
const DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS = 128 * 1024;
const OVERFLOW_CONTEXT_SAFETY_RATIO = 0.85;
const OVERFLOW_STATUS_RECOVERY_RATIO = 0.5;

type CompactionTelemetryProperties = Pick<
  CompactionFinishedEvent,
  'input_tokens' | 'output_tokens' | 'input_cache_read' | 'input_cache_creation'
>;

interface ActiveCompaction extends FullCompactionTask {
  readonly originTurnId?: number;
  readonly quiescence?: IDisposable;
  readonly promptId?: string;
  readonly holdsGate?: boolean;
  trace?: LLMRequestTrace;
  blockedByTurn: boolean;
  historyChanged: boolean;
  stateChanged: boolean;
}

interface ScheduledManualCompaction {
  readonly promptId: string;
  instruction?: string;
  readonly requestedAt: number;
  readonly gate: IDisposable;
  cancelled: boolean;
}

export const fullCompactionCompactionCountInTurnKey = defineState<number>(
  'fullCompaction.compactionCountInTurn',
  () => 0,
);
export const fullCompactionObservedMaxContextTokensByModelKey = defineState<Map<string, number>>(
  'fullCompaction.observedMaxContextTokensByModel',
  () => new Map(),
);
export const fullCompactionLastCompactedTokenCountKey = defineState<number | null>(
  'fullCompaction.lastCompactedTokenCount',
  () => null,
);
export const fullCompactionConsecutiveOverflowCompactionsKey = defineState<number>(
  'fullCompaction.consecutiveOverflowCompactions',
  () => 0,
);
export const fullCompactionActiveTurnIdKey = defineState<number | undefined>(
  'fullCompaction.activeTurnId',
  () => undefined as number | undefined,
);

export class AgentFullCompactionService extends Service implements IAgentFullCompactionService {
  declare readonly _serviceBrand: undefined;
  readonly hooks: IAgentFullCompactionService['hooks'] = {
    onWillCompact: new OrderedHookSlot<FullCompactionTask>(),
  };
  private readonly _onDidFinishCompaction = this._register(new Emitter<FullCompactionTask>());
  readonly onDidFinishCompaction: Event<FullCompactionTask> = this._onDidFinishCompaction.event;
  private readonly _onDidChangePendingManual = this._register(
    new Emitter<PendingManualCompaction | null>(),
  );
  readonly onDidChangePendingManual: Event<PendingManualCompaction | null> =
    this._onDidChangePendingManual.event;
  private readonly willCompactListeners = new Set<
    (task: FullCompactionTask) => void | Promise<void>
  >();

  private readonly strategy: CompactionStrategy;
  private _compacting: ActiveCompaction | null = null;
  private _pendingManual: ScheduledManualCompaction | null = null;
  private heldCompactionGates = 0;
  private lastAutoCompactionCompletedAt = 0;
  private readonly settledWaiters = new Set<() => void>();
  private readonly applyBoundaryWaiters = new Set<() => void>();
  private applyBoundaryDepth = 0;
  private inFlightTurnStart: number | undefined;

  constructor(
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @ISessionTokenCountingService private readonly tokenCounting: ISessionTokenCountingService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @IAgentToolSelectService private readonly toolSelect: IAgentToolSelectService,
    @IAgentScopeContext private readonly agent: IAgentScopeContext,
    @IAgentTodoService private readonly todo: IAgentTodoService,
    @IAgentTaskService private readonly task: IAgentTaskService,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IEventBus private readonly eventBus: IEventBus,
    @IAgentLoopService private readonly loopService: IAgentLoopService,
    @IAgentStateService private readonly states: IAgentStateService,
    @IWireService private readonly wire: IWireService,
    @ISessionRunGate private readonly runGate: ISessionRunGate,
    @IAssociativeMemoryService private readonly associativeMemory: IAssociativeMemoryService,
    @ILogService private readonly log: ILogService,
    @ref(ICompletionGuardService) private readonly completionGuard?: LiveRef<ICompletionGuardService>,
  ) {
    super();
    this.states.contributeState(fullCompactionKey);
    this.states.contributeState(fullCompactionWireRangesKey);
    this.states.contributeState(fullCompactionCompactionCountInTurnKey);
    this.states.contributeState(fullCompactionObservedMaxContextTokensByModelKey);
    this.states.contributeState(fullCompactionLastCompactedTokenCountKey);
    this.states.contributeState(fullCompactionConsecutiveOverflowCompactionsKey);
    this.states.contributeState(fullCompactionActiveTurnIdKey);
    this.strategy = new RuntimeCompactionStrategy(
      () => this.resolveModelContextWithEffectiveMax(),
      (message) => this.tokenCounting.estimateMessage(message),
    );
    this._register(
      this.dispatcher.afterRestore('full-compaction', () => {
        this.normalizeAfterReplay();
      }),
    );
    this._register(
      onCoreTurnLifecycle(this.eventBus, {
        onStarted: (_turnId, _envelope, started) =>{  this.resetForTurn(started.promptId); },
        onEnded: () => {
          this.activeTurnId = undefined;
          this.inFlightTurnStart = undefined;
          this.consecutiveOverflowCompactions = 0;
        },
      }),
    );
    this._register(
      this.loopService.hooks.onWillBeginStep.register('full-compaction', async (ctx, next) => {
        await this.beforeStep(ctx.signal, ctx.turnId);
        await next();
      }),
    );
    this._register(
      this.loopService.hooks.onDidFinishStep.register('full-compaction', async (ctx, next) => {
        if (!ctx.signal.aborted) await this.afterStep();
        await next();
      }),
    );
    this._register(
      this.loopService.registerLoopErrorHandler({
        id: 'full-compaction',
        match: (context) => isSessionTurnLimitError(context.error) ||
          this.shouldRecoverFromContextOverflow(context.error),
        handle: (context) => isSessionTurnLimitError(context.error)
          ? this.recoverFromTurnLimit(context)
          : this.recoverFromContextOverflow(context),
      }),
    );
    const barrier: LoopSuspensionBarrier = {
      hasPendingWork: () => this.busy,
      hasUserContinuation: () => this._pendingManual !== null,
      ownsPrompt: (promptId) =>
        this._pendingManual?.promptId === promptId || this._compacting?.promptId === promptId,
      cancel: (promptId) => this.cancel(promptId),
      settled: () => this.settled(),
    };
    this._register(this.loopService.registerSuspensionBarrier(barrier));
  }

  onWillCompact(listener: (task: FullCompactionTask) => void | Promise<void>): IDisposable {
    this.willCompactListeners.add(listener);
    return toDisposable(() => {
      this.willCompactListeners.delete(listener);
    });
  }

  private get compactionCountInTurn(): number {
    return this.states.get(fullCompactionCompactionCountInTurnKey);
  }

  private set compactionCountInTurn(value: number) {
    this.states.set(fullCompactionCompactionCountInTurnKey, value);
  }

  private get observedMaxContextTokensByModel(): Map<string, number> {
    return this.states.get(fullCompactionObservedMaxContextTokensByModelKey);
  }

  private get lastCompactedTokenCount(): number | null {
    return this.states.get(fullCompactionLastCompactedTokenCountKey);
  }

  private set lastCompactedTokenCount(value: number | null) {
    this.states.set(fullCompactionLastCompactedTokenCountKey, value);
  }

  private get consecutiveOverflowCompactions(): number {
    return this.states.get(fullCompactionConsecutiveOverflowCompactionsKey);
  }

  private set consecutiveOverflowCompactions(value: number) {
    this.states.set(fullCompactionConsecutiveOverflowCompactionsKey, value);
  }

  private get activeTurnId(): number | undefined {
    return this.states.get(fullCompactionActiveTurnIdKey);
  }

  private set activeTurnId(value: number | undefined) {
    this.states.set(fullCompactionActiveTurnIdKey, value);
  }

  get compacting(): FullCompactionTask | null {
    return this._compacting;
  }

  get pendingManual(): PendingManualCompaction | null {
    const pending = this._pendingManual;
    if (pending === null) return null;
    return {
      promptId: pending.promptId,
      ...(pending.instruction === undefined ? {} : { instruction: pending.instruction }),
    };
  }

  get busy(): boolean {
    return this._compacting !== null || this._pendingManual !== null || this.heldCompactionGates > 0;
  }

  cancel(promptId?: string): boolean {
    const scheduled = this._pendingManual;
    if (scheduled !== null && (promptId === undefined || scheduled.promptId === promptId)) {
      this.clearScheduled(scheduled);
      return true;
    }
    const active = this._compacting;
    if (active === null) return false;
    if (promptId !== undefined && active.promptId !== promptId) return false;
    if (active.trigger === 'manual') {
      this.telemetry.track2('cancel', {
        from: 'compacting',
        trace_id: active.trace?.requestId,
      });
    }
    active.abortController.abort();
    return true;
  }

  settled(): Promise<void> {
    if (!this.busy) return Promise.resolve();
    return new Promise<void>((resolve) => {
      this.settledWaiters.add(resolve);
    });
  }

  submitManual(input: SubmitManualCompactionInput = {}): SubmitManualCompactionAck {
    if (this._compacting !== null) {
      throw new Error2(
        ErrorCodes.COMPACTION_UNABLE,
        'A compaction is already running. Wait for it to finish, then retry.',
      );
    }
    const pending = this._pendingManual;
    if (pending !== null) {
      if (input.instruction !== undefined && input.instruction !== pending.instruction) {
        pending.instruction = input.instruction;
        this.emitScheduleChanged();
      }
      return { promptId: pending.promptId, acceptedAs: 'queue' };
    }
    const loop = this.loopService.loop;
    if (loop.state.status !== 'running' && this.loopService.rawHistory().length === 0) {
      throw new Error2(ErrorCodes.COMPACTION_UNABLE, 'No messages to compact in current history.');
    }
    const promptId = input.promptId ?? newMessageId();
    const queuedIds = new Set([
      ...loop.state.inbox.normal.map((entry) => entry.attributes?.promptId),
      ...loop.state.inbox.notify.map((entry) => entry.attributes?.promptId),
    ]);
    if (queuedIds.has(promptId)) {
      throw new Error2(ErrorCodes.REQUEST_INVALID, `prompt ${promptId} is already queued`);
    }
    if (this.loopService.canDispatchImmediately()) {
      this.start({ source: 'manual', instruction: input.instruction }, undefined, promptId);
      return { promptId, acceptedAs: 'compact' };
    }
    const gate = this.loopService.acquireGate();
    if (gate === undefined) {
      throw new Error2(ErrorCodes.SESSION_BUSY, 'Agent loop is closing');
    }
    const scheduled: ScheduledManualCompaction = {
      promptId,
      instruction: input.instruction,
      requestedAt: Date.now(),
      gate,
      cancelled: false,
    };
    this._pendingManual = scheduled;
    this.emitScheduleChanged();
    void this.runScheduled(scheduled);
    return { promptId, acceptedAs: 'queue' };
  }

  private async runScheduled(scheduled: ScheduledManualCompaction): Promise<void> {
    try {
      const loop = this.loopService.loop;
      while (!scheduled.cancelled) {
        await loop.waitForIdle();
        if (scheduled.cancelled || this._pendingManual !== scheduled) return;
        const state = loop.state;
        if (state.quiescing) {
          this.clearScheduled(scheduled);
          return;
        }
        if (
          state.status === 'idle' &&
          !state.resetting &&
          state.hold === undefined &&
          !state.completionPending
        ) {
          break;
        }
        await this.waitForScheduleWake();
      }
      if (scheduled.cancelled || this._pendingManual !== scheduled) return;
      const activeAuto = this._compacting;
      if (activeAuto !== null && activeAuto.trigger === 'auto') {
        await activeAuto.promise.catch(() => null);
      }
      if (scheduled.cancelled || this._pendingManual !== scheduled) return;
      if (
        scheduled.instruction === undefined &&
        this.lastAutoCompactionCompletedAt >= scheduled.requestedAt
      ) {
        this.clearScheduled(scheduled);
        return;
      }
      if (this.loopService.rawHistory().length === 0) {
        this.clearScheduled(scheduled);
        return;
      }
      const task = this.start(
        { source: 'manual', instruction: scheduled.instruction },
        scheduled.gate,
        scheduled.promptId,
      );
      this._pendingManual = null;
      this.emitScheduleChanged();
      if (task === undefined) return;
      await task.promise.catch(() => null);
    } catch (error) {
      if (this._pendingManual === scheduled) this.clearScheduled(scheduled);
      const payload = toKimiErrorPayload(error);
      this.dispatch(new AgentErrorEvent({ ...payload, agentId: this.agent.agentId }));
    } finally {
      if (this._pendingManual === scheduled) this.clearScheduled(scheduled);
      scheduled.gate.dispose();
      this.notifySettled();
    }
  }

  private waitForScheduleWake(): Promise<void> {
    const loop = this.loopService.loop;
    return new Promise<void>((resolve) => {
      const disposeQueue = loop.onDidChangeQueue(() => {
        disposeQueue();
        disposeEvents();
        resolve();
      });
      const disposeEvents = loop.subscribe(() => {
        disposeQueue();
        disposeEvents();
        resolve();
      });
    });
  }

  private clearScheduled(scheduled: ScheduledManualCompaction): void {
    if (this._pendingManual !== scheduled) return;
    scheduled.cancelled = true;
    this._pendingManual = null;
    scheduled.gate.dispose();
    this.emitScheduleChanged();
    this.notifySettled();
  }

  private emitScheduleChanged(): void {
    const pending = this.pendingManual;
    this._onDidChangePendingManual.fire(pending);
    this.dispatch(
      new CompactionScheduleChanged({
        agentId: this.agent.agentId,
        ...(pending === null
          ? {}
          : { promptId: pending.promptId, instruction: pending.instruction }),
      }),
    );
  }

  private notifySettled(): void {
    if (this.busy) return;
    for (const resolve of this.settledWaiters) resolve();
    this.settledWaiters.clear();
  }

  private getEffectiveMaxContextTokens(): number {
    const capability = this.profile.data().modelCapabilities;
    const configured = capability.max_input_tokens ?? capability.max_context_tokens;
    const modelAlias = this.profile.data().modelAlias;
    const observed =
      modelAlias === undefined ? undefined : this.observedMaxContextTokensByModel.get(modelAlias);
    if (observed === undefined) return configured;
    if (configured <= 0) return observed;
    return Math.min(configured, observed);
  }

  private resolveModelContextWithEffectiveMax(): ProfileModelContext {
    const resolved = this.profile.resolveModelContext();
    const effectiveMax = this.getEffectiveMaxContextTokens();
    return {
      ...resolved,
      model: {
        ...resolved.model,
        maxContextSize: effectiveMax,
        maxInputSize: effectiveMax,
      },
    };
  }

  private currentRequestTokens(): number {
    return this.historyRequestTokens(this.context.get());
  }

  private historyRequestTokens(messages: readonly Message[]): number {
    const estimated = this.requestTokens(messages);
    const usageAnchored = this.usageAnchoredRequestTokens(messages);
    return usageAnchored === undefined ? estimated : Math.max(estimated, usageAnchored);
  }

  private usageAnchoredRequestTokens(messages: readonly Message[]): number | undefined {
    for (let i = messages.length - 1; i >= 0; i--) {
      const usageTokens = assistantUsageTotal(messages[i]!);
      if (usageTokens !== undefined) {
        return usageTokens + this.tokenCounting.estimateMessages(messages.slice(i + 1) as never);
      }
    }
    return undefined;
  }

  private requestTokens(messages: readonly Message[]): number {
    return this.tokenCounting.requestSize({
      systemPrompt: this.profile.getSystemPrompt(),
      tools: this.defaultTools().filter((tool) => tool.deferred !== true),
      messages: messages.map(toLlmMessage),
    });
  }

  private postCompactionOverheadTokens(): number {
    const preview = this.loopService.previewRequestContent();
    const previewOverhead = this.tokenCounting.requestSize({
      systemPrompt: preview.systemPrompt,
      tools: preview.tools.filter((tool) => tool.deferred !== true),
      messages: [],
    });
    return Math.max(this.requestTokens([]), previewOverhead);
  }

  private defaultTools(): readonly Tool[] {
    const baseline = this.loopService.baselineTools();
    if (baseline.length > 0) return baseline;
    return this.toolSelect.defaultTools();
  }

  private shouldRecoverFromContextOverflow(
    error: unknown,
    estimatedRequestTokens = this.currentRequestTokens(),
  ): boolean {
    if (isCodedError(error) && error.code === ErrorCodes.CONTEXT_OVERFLOW) return true;
    if (isContextOverflowPayload(error)) return true;
    const normalized = isLlmErrorMessage(error as never)
      ? errorFromLlmMessage(error as Parameters<typeof errorFromLlmMessage>[0])
      : error;
    const statusError = findAPIStatusError(normalized);
    if (statusError instanceof APIContextOverflowError) return true;
    if (statusError === undefined || statusError.statusCode !== 413) return false;
    const effectiveMax = this.getEffectiveMaxContextTokens();
    return (
      effectiveMax > 0 && estimatedRequestTokens >= effectiveMax * OVERFLOW_STATUS_RECOVERY_RATIO
    );
  }

  private observeContextOverflow(estimatedRequestTokens: number): void {
    if (!Number.isFinite(estimatedRequestTokens) || estimatedRequestTokens <= 0) return;
    const modelAlias = this.profile.data().modelAlias;
    if (modelAlias === undefined) return;
    const observed = Math.max(
      1,
      Math.floor(estimatedRequestTokens * OVERFLOW_CONTEXT_SAFETY_RATIO),
    );
    const current = this.getEffectiveMaxContextTokens();
    if (current > 0 && observed >= current) return;
    this.observedMaxContextTokensByModel.set(modelAlias, observed);
  }

  begin(input: FullCompactionInput): boolean {
    return this.start(input) !== undefined;
  }

  private start(
    input: FullCompactionInput,
    gate?: IDisposable,
    promptId?: string,
  ): FullCompactionTask | undefined {
    if (this._compacting) return undefined;
    const data: CompactionBeginData = { source: input.source, instruction: input.instruction };
    if (data.source === 'manual') {
      this.runGate.begin();
    }
    if (!this.reserveCompactionSlot(data.source)) return undefined;
    const tokenCount = this.validateCompactionStart(data.source);
    const quiescence =
      gate ??
      (data.source === 'manual' ? this.loopService.tryAcquireHold('quiescence') : undefined);
    if (data.source === 'manual' && quiescence === undefined) {
      throw new Error2(
        ErrorCodes.COMPACTION_UNABLE,
        'Cannot compact while a turn is active or another context change is running. Wait for it to finish, then retry.',
      );
    }
    try {
      this.dispatch(new FullCompactionBegin({ ...data, agentId: this.agent.agentId }));

      const active = this.createActiveCompaction(
        data.source,
        tokenCount,
        data.source === 'auto' ? this.activeTurnId : undefined,
        quiescence,
        promptId,
        gate !== undefined,
      );
      if (gate !== undefined) this.heldCompactionGates += 1;
      this._compacting = active.task;
      active.task.abortController.signal.addEventListener(
        'abort',
        () => this.cancelActive(active.task),
        { once: true },
      );
      void this.compactionWorker(active.task, data).then(active.resolve, active.reject);
      void active.task.promise.catch(() => {});
      return active.task;
    } catch (error) {
      if (gate !== undefined) this.heldCompactionGates = Math.max(0, this.heldCompactionGates - 1);
      quiescence?.dispose();
      throw error;
    }
  }

  private reserveCompactionSlot(source: CompactionBeginData['source']): boolean {
    if (source === 'manual') {
      this.compactionCountInTurn = 0;
    } else {
      this.compactionCountInTurn += 1;
    }
    return this.compactionCountInTurn <= this.strategy.maxCompactionPerTurn;
  }

  private validateCompactionStart(source: CompactionBeginData['source']): number {
    const history = this.context.get();
    if (history.length === 0) {
      throw new Error2(ErrorCodes.COMPACTION_UNABLE, 'No messages to compact in current history.');
    }
    if (source === 'manual' && this.loopService.snapshot().state !== 'idle') {
      throw new Error2(
        ErrorCodes.COMPACTION_UNABLE,
        'Cannot compact while a turn is active. Wait for it to finish, then retry.',
      );
    }
    return this.historyRequestTokens(history);
  }

  private createActiveCompaction(
    trigger: CompactionBeginData['source'],
    tokenCount: number,
    originTurnId: number | undefined,
    quiescence: IDisposable | undefined,
    promptId?: string,
    holdsGate?: boolean,
  ): {
    readonly task: ActiveCompaction;
    readonly resolve: (result: CompactionResult) => void;
    readonly reject: (reason: unknown) => void;
  } {
    const abortController = new AbortController();
    let resolve!: (result: CompactionResult) => void;
    let reject!: (reason: unknown) => void;
    const promise = new Promise<CompactionResult>((onResolve, onReject) => {
      resolve = onResolve;
      reject = onReject;
    });
    return {
      task: {
        abortController,
        promise,
        trigger,
        tokenCount,
        startedAt: Date.now(),
        originTurnId,
        quiescence,
        promptId,
        holdsGate,
        get requestId() {
          return this.trace?.requestId;
        },
        blockedByTurn: false,
        historyChanged: false,
        stateChanged: false,
      },
      resolve,
      reject,
    };
  }

  override dispose(): void {
    if (this._pendingManual !== null) this.clearScheduled(this._pendingManual);
    if (this._compacting !== null && !this._compacting.abortController.signal.aborted) {
      this._compacting.abortController.abort();
    }
    this.heldCompactionGates = 0;
    this.notifySettled();
    super.dispose();
  }

  private cancelActive(active: ActiveCompaction, error?: KimiErrorPayload): boolean {
    if (this._compacting !== active) return false;
    this.dispatch(new FullCompactionCancel({ agentId: this.agent.agentId, error }));
    this._compacting = null;
    if (!active.abortController.signal.aborted) {
      active.abortController.abort();
    }
    this.dispatch(new CompactionCancelled({ agentId: this.agent.agentId }));
    this.notifySettled();
    return true;
  }

  private discardForChangedHistory(active: ActiveCompaction): Error {
    active.historyChanged = true;
    this.cancelActive(active);
    return compactionCancelledReason(active);
  }

  private async markCompleted(active: ActiveCompaction): Promise<boolean> {
    if (this._compacting !== active) return false;
    await this.dispatcher.dispatch(new FullCompactionComplete({ agentId: this.agent.agentId }));
    await this.wire.flush();
    if (active.trigger === 'auto') this.lastAutoCompactionCompletedAt = Date.now();
    this._compacting = null;
    this.notifySettled();
    return true;
  }

  private normalizeAfterReplay(): void {
    if (this.states.get(fullCompactionKey).phase !== 'running') return;
    this.dispatch(new FullCompactionCancel({ agentId: this.agent.agentId }));
  }

  private dispatch(event: Event2<any>): void {
    void this.dispatcher
      .dispatch(event)
      .catch((error: unknown) =>{  this.log.warn('fullCompaction.dispatchFailed', {
        event: event.type,
        error,
      }); });
  }

  private resetForTurn(promptId?: string): void {
    this.compactionCountInTurn = 0;
    this.retriedTurnLimit = false;
    this.lastCompactedTokenCount = null;
    this.consecutiveOverflowCompactions = 0;
    this.inFlightTurnStart = this.turnStartIndex(promptId);
  }

  private turnStartIndex(promptId?: string): number | undefined {
    if (promptId === undefined) return undefined;
    const history = this.context.get();
    for (let index = history.length - 1; index >= 0; index--) {
      const message = history[index];
      if (message?.role === 'user' && message.id === promptId) return index + 1;
    }
    return undefined;
  }

  private recoveringTurnLimit = false;
  private retriedTurnLimit = false;
  private readonly observedTurnLimits = new Map<string, number>();

  private observeTurnLimit(model: ProfileModelContext, turns: number): void {
    if (turns < 2) return;
    const previous = this.observedTurnLimits.get(model.modelAlias) ?? Infinity;
    this.observedTurnLimits.set(model.modelAlias, Math.min(previous, turns));
    this.log.warn('compaction.sessionTurnLimit', { turns });
  }

  private turnLimit(model: ProfileModelContext): number | undefined {
    const observed = this.observedTurnLimits.get(model.modelAlias);
    if (observed === undefined) return model.maxModelTurns;
    return Math.min(observed, model.maxModelTurns ?? Infinity);
  }

  private async recoverFromTurnLimit(context: LoopErrorContext): Promise<boolean> {
    const before = countModelTurns(this.context.get());
    if (context.signal.aborted || this.retriedTurnLimit || before === 0) return false;
    this.observeTurnLimit(this.profile.resolveModelContext(), before);
    this.retriedTurnLimit = true;
    this.recoveringTurnLimit = true;
    try {
      await this.atApplyBoundary(async () => {
        this.beginAutoCompaction();
        await this.block(context.signal, context.turnId);
      });
      return countModelTurns(this.context.get()) < before && this.retryFailedDriver(context);
    } finally {
      this.recoveringTurnLimit = false;
    }
  }

  private async recoverFromContextOverflow(context: LoopErrorContext): Promise<boolean> {
    this.recordOverflowRecovery(context.error);
    const blocked = await this.atApplyBoundary(async () => {
      const didStartCompaction = this.beginAutoCompaction();
      if (!didStartCompaction && !this._compacting) return false;
      await this.block(context.signal, context.turnId);
      return true;
    });
    if (!blocked || context.signal.aborted) return false;
    return this.retryFailedDriver(context);
  }

  private recordOverflowRecovery(error: unknown): void {
    this.observeContextOverflow(this.currentRequestTokens());
    this.consecutiveOverflowCompactions += 1;
    const maxAttempts = this.strategy.maxOverflowCompactionAttempts;
    if (this.consecutiveOverflowCompactions <= maxAttempts) return;
    throw new Error2(
      ErrorCodes.CONTEXT_OVERFLOW,
      `Compaction failed to bring the context under the model window after ${String(maxAttempts)} attempts.`,
      { cause: error instanceof Error ? error : undefined },
    );
  }

  private retryFailedDriver(context: LoopErrorContext): boolean {
    if (context.signal.aborted) return false;
    context.retry();
    return true;
  }

  private async beforeStep(signal: AbortSignal, turnId?: number): Promise<void> {
    this.activeTurnId = turnId;
    if (!this.profile.hasModel()) return;
    await this.atApplyBoundary(async () => {
      this.checkAutoCompaction();
      await this.block(signal, turnId);
    });
  }

  private async atApplyBoundary<T>(run: () => Promise<T>): Promise<T> {
    this.applyBoundaryDepth += 1;
    for (const wake of Array.from(this.applyBoundaryWaiters)) wake();
    try {
      return await run();
    } finally {
      this.applyBoundaryDepth -= 1;
    }
  }

  private async acquireApplyBoundary(
    active: ActiveCompaction,
    source: CompactionBeginData['source'],
    signal: AbortSignal,
  ): Promise<IDisposable | undefined> {
    const loop = this.loopService.loop;
    while (true) {
      signal.throwIfAborted();
      if (this._compacting !== active) throw compactionCancelledReason(active);
      if (this.applyBoundaryDepth > 0 || source === 'manual') return undefined;
      const status = loop.state.status;
      if (status === 'idle') return this.loopService.acquireGate();
      if (status !== 'running') return undefined;
      await new Promise<void>((resolve) => {
        const abortListener = onAbort(signal, () => { wake(); });
        const wake = (): void => {
          this.applyBoundaryWaiters.delete(wake);
          abortListener[Symbol.dispose]();
          resolve();
        };
        this.applyBoundaryWaiters.add(wake);
        void loop.waitForIdle().then(wake, wake);
      });
    }
  }

  private async afterStep(): Promise<void> {
    this.retriedTurnLimit = false;
    if (!this.profile.hasModel()) {
      this.consecutiveOverflowCompactions = 0;
      return;
    }
    const model = this.profile.resolveModelContext();
    if (model.compactionTriggerMode === 'turns') {
      this.consecutiveOverflowCompactions = 0;
      this.checkAutoCompaction(false, model);
      return;
    }
    const usedTokens = latestAssistantUsageTotal(this.loopService.rawHistory() as unknown as Message[]) ?? 0;
    const estimatedTokens = this.tokenCounting.statusSize(agentContextOfScope(this.agent));
    const currentTokens = Math.max(usedTokens, estimatedTokens);
    if (!this.strategy.shouldCompact(currentTokens)) {
      this.consecutiveOverflowCompactions = 0;
    }
    if (this.strategy.checkAfterStep) {
      this.checkAutoCompaction(false, model);
    }
  }

  private turnThreshold(model: ProfileModelContext): number {
    if (model.compactionTriggerMode === 'tokens') return Infinity;
    if (model.compactionTriggerMode === 'turns') return model.compactionTriggerTurns ?? 80;
    return modelTurnThreshold(this.turnLimit(model), model.compactTurnRatio);
  }

  private checkAutoCompaction(throwOnLimit = true, model = this.profile.resolveModelContext()): boolean {
    if (this._compacting) return true;
    const threshold = this.turnThreshold(model);
    if (Number.isFinite(threshold)) {
      const history = this.context.get();
      const start = model.compactionTriggerMode === 'turns' ? currentWindowStart(history) : 0;
      const turns = countModelTurns(history, start);
      if (turns >= threshold) {
        this.log.info('compaction.turnBudgetReached', { turns, threshold });
        return this.beginAutoCompaction(throwOnLimit);
      }
      if (model.compactionTriggerMode === 'turns') return false;
    }
    const usedTokens = latestAssistantUsageTotal(this.loopService.rawHistory() as unknown as Message[]);
    if (usedTokens === undefined || usedTokens <= 0) return false;
    if (this.lastCompactedTokenCount !== null && usedTokens <= this.lastCompactedTokenCount) {
      return false;
    }
    if (!this.strategy.shouldCompact(usedTokens)) return false;
    return this.beginAutoCompaction(throwOnLimit);
  }

  private beginAutoCompaction(throwOnLimit = true): boolean {
    if (this._compacting) return true;
    const maxCompactions = this.strategy.maxCompactionPerTurn;
    if (this.compactionCountInTurn >= maxCompactions) {
      if (throwOnLimit) {
        throw new Error2(
          ErrorCodes.CONTEXT_OVERFLOW,
          `Compaction limit exceeded (${String(maxCompactions)})`,
          {
            details: { maxCompactions },
          },
        );
      }
      return false;
    }
    return this.begin({ source: 'auto' });
  }

  private async block(signal?: AbortSignal, turnId?: number): Promise<void> {
    const discarded = await this.waitForActiveCompaction(signal, turnId);
    if (discarded && this.beginAutoCompaction()) {
      await this.waitForActiveCompaction(signal, turnId);
    }
  }

  private async waitForActiveCompaction(
    signal: AbortSignal | undefined,
    turnId: number | undefined,
  ): Promise<boolean> {
    const active = this._compacting;
    if (active === null) return false;
    active.blockedByTurn = true;
    this.propagateBlockingAbort(active, signal);
    this.dispatch(new CompactionBlocked({ agentId: this.agent.agentId, turnId }));
    try {
      await active.promise;
      return false;
    } catch (error) {
      if (this.wasBlockingWaitAborted(active, signal, error)) return false;
      if (active.historyChanged || (active.trigger === 'auto' && active.stateChanged)) return true;
      throw error;
    }
  }

  private propagateBlockingAbort(active: ActiveCompaction, signal: AbortSignal | undefined): void {
    signal?.addEventListener(
      'abort',
      () => {
        if (this._compacting === active) active.abortController.abort();
      },
      { once: true },
    );
  }

  private wasBlockingWaitAborted(
    active: ActiveCompaction,
    signal: AbortSignal | undefined,
    error: unknown,
  ): boolean {
    return (
      signal?.aborted === true && (active.abortController.signal.aborted || isAbortError(error))
    );
  }

  private async compactionWorker(
    active: ActiveCompaction,
    data: Readonly<CompactionBeginData>,
  ): Promise<CompactionResult> {
    try {
      const result = await this.compactionRound(active, data);
      if (this._compacting !== active) throw compactionCancelledReason(active);
      this.lastCompactedTokenCount = result.tokensAfter;
      if (!(await this.markCompleted(active))) {
        throw compactionCancelledReason(active);
      }
      const { contextSummary: _contextSummary, ...eventResult } = result;
      void _contextSummary;
      this.dispatch(new CompactionCompleted({ agentId: this.agent.agentId, result: eventResult }));
      return result;
    } catch (error) {
      if (active.abortController.signal.aborted || isAbortError(error)) {
        this.cancelActive(active);
        throw error;
      }
      const blockedByTurn = this._compacting === active && active.blockedByTurn;
      if (blockedByTurn) {
        this.cancelActive(active);
        throw error;
      }
      const payload = toKimiErrorPayload(error);
      this.cancelActive(active, payload);
      this.dispatch(new AgentErrorEvent({ ...payload, agentId: this.agent.agentId }));
      throw error;
    } finally {
      try {
        this._onDidFinishCompaction.fire(active);
      } finally {
        active.quiescence?.dispose();
        if (active.holdsGate === true) {
          this.heldCompactionGates = Math.max(0, this.heldCompactionGates - 1);
        }
        this.notifySettled();
      }
    }
  }

  private async compactionRound(
    active: ActiveCompaction,
    data: Readonly<CompactionBeginData>,
  ): Promise<CompactionResult> {
    const startedAt = Date.now();
    this.loopService.flushReminders();
    const capturedHistory = [...this.context.get()];
    const rawHistory = withoutTrailingEmptyLoadableSnapshot(capturedHistory);
    const originalHistory = hasOrphanedToolResult(rawHistory)
      ? withoutTrailingEmptyLoadableSnapshot(
          this.loopService.previewRequestContent().messages.map((entry) => contextFromHistoryEntry(entry)),
        )
      : rawHistory;
    const cut = planCompactionCut(originalHistory);
    const anchor = cut.anchorIndex >= 0 ? originalHistory[cut.anchorIndex]! : undefined;
    const historyToSummarize = cut.summaryPrefix;
    const applyDeps = {
      context: this.context,
      todo: this.todo,
      task: this.task,
      associativeMemory: this.associativeMemory,
      log: this.log,
      wire: this.wire,
      states: this.states,
      estimateText: (text: string) => this.tokenCounting.estimateText(text),
    };
    const nonHistoryStateBefore = nonHistoryStateFingerprint(applyDeps);
    const tokensBefore =
      (anchor === undefined ? undefined : assistantUsageTotal(anchor)) ??
      this.historyRequestTokens(historyToSummarize);
    const generationState = { retryCount: 0 };
    let thinkingEffort = this.profile.data().thinkingLevel;

    try {
      const signal = active.abortController.signal;
      signal.throwIfAborted();

      await this.hooks.onWillCompact.run(active);
      for (const listener of Array.from(this.willCompactListeners)) {
        await listener(active);
      }

      const resolvedModel = this.profile.resolveModelContext();
      thinkingEffort = resolvedModel.thinkingLevel;
      const maxContextTokens = resolvedModel.model.maxContextSize ?? 0;
      const defaultCompactionCap =
        maxContextTokens > 0
          ? Math.min(maxContextTokens, DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS)
          : undefined;
      const compactionMaxOutputSize = resolvedModel.maxOutputSize ?? defaultCompactionCap;
      const baselineTools = [...this.loopService.baselineTools()];

      const instruction = renderCompactionInstruction({
        customInstruction: data.instruction,
        source: data.source,
      });
      const tokenProfile = buildHistoryTokenProfile(
        originalHistory,
        this.requestTokens([]),
        (message) => this.tokenCounting.estimateMessage(message as never),
      );

      const maxAttempts = resolvedModel.compactionMaxAttempts ?? MAX_COMPACTION_RETRY_ATTEMPTS;
      const turns = countModelTurns(originalHistory);
      const turnLimit = this.turnLimit(resolvedModel);
      const threshold = this.turnThreshold(resolvedModel);
      const exhausted = this.recoveringTurnLimit || turns >= (turnLimit ?? Infinity);
      const native = resolvedModel.compactionMode === 'responses';
      let droppedCount = 0;
      const generation = await generateCompactionSummary({
        state: generationState,
        history: originalHistory,
        instruction,
        signal,
        maxAttempts,
        compactionMaxOutputSize,
        originTurnId: active.originTurnId,
        tokenProfile,
        tools: baselineTools.length === 0 ? undefined : baselineTools,
        getEffectiveMaxContextTokens: () => this.getEffectiveMaxContextTokens(),
        getThinkingLevel: () => {
          thinkingEffort = this.loopService.resolveModelContext().thinkingLevel;
          return thinkingEffort;
        },
        llmRequester: this.loopService.requester,
        resolveMaxOutputTokens: (maxOutputSize) => this.loopService.resolveMaxOutputTokens(maxOutputSize),
        shouldRecoverFromContextOverflow: (error, estimatedTokens) =>
          this.shouldRecoverFromContextOverflow(error, estimatedTokens),
        observeContextOverflow: (estimatedTokens) =>{  this.observeContextOverflow(estimatedTokens); },
        setTrace: (trace) => {
          active.trace = trace;
        },
      }, {
        local: resolvedModel.compactionMode === 'local' || (exhausted && !native),
        native,
        exhausted,
        turnBudgetReached: exhausted || turns >= threshold,
        source: data.source,
        hint: data.instruction,
        onTurnLimit: () => { this.observeTurnLimit(resolvedModel, turns); },
        onEdgeFailure: (reason) => { this.log.warn('compaction.localModelFailed', { reason }); },
      });
      const attempt = generation.attempt;
      droppedCount = generation.droppedCount;

      const applyGate = await this.acquireApplyBoundary(active, data.source, signal);
      try {
        const includeUnmeasured = generation.localHandoff === true || exhausted || turns >= threshold;
        const summaryCut = includeUnmeasured ? planCompactionCut(originalHistory, true) : cut;
        const historyCut = capturedHistory === originalHistory
          ? summaryCut
          : planCompactionCut(capturedHistory, includeUnmeasured);
        const compactedCount = compactionProtectedTailStart(capturedHistory, historyCut.compactedCount);
        const protectedTailStart = compactionProtectedTailStart(
          capturedHistory,
          historyCut.compactedCount + (originalHistory.length - summaryCut.compactedCount),
        );
        const budget = this.strategy.postCompactionMessageBudget(this.postCompactionOverheadTokens());
        const postCompactionBudget = Number.isFinite(budget) ? budget : undefined;
        const attemptSummary = this.attachPinnedLedger(attempt.summary);
        const apply = await applyCompactionRound(
          applyDeps,
          {
            attemptSummary,
            attemptSummaryOutputTokens: native ? undefined : attempt.summaryOutputTokens,
            attemptUsage: attempt.usage,
            originalHistory,
            compactedCount,
            safeHistory: capturedHistory,
            nonHistoryStateBefore,
            tokensBefore,
            droppedCount,
            requestOverheadTokens: this.requestTokens([]),
            localHandoff: generation.localHandoff,
            inFlightTurn: boundedTurnTail(
              this.inFlightTurnOf(this.context.get()),
              generation.localHandoff || exhausted ? 0 : Math.floor(threshold / 2),
            ),
            maxSummaryTokens: resolveCompactionSummaryBudget(this.getEffectiveMaxContextTokens()),
            postCompactionBudget,
            protectedTailStart,
            retentionStrategy: this.strategy.retentionStrategy,
          },
          signal,
          () => {
            if (!historySafeToCompact(this.context.get(), capturedHistory)) {
              throw this.discardForChangedHistory(active);
            }
            active.stateChanged = true;
            this.cancelActive(active);
            throw compactionCancelledReason(active);
          },
        );
        await this.dispatcher.flush();
        const replaced = this.loopService.replaceHistory(
          historyFromContextPreservingToolNotes(apply.messages),
          'compaction',
        );
        if (!replaced) {
          this.log.warn('compaction.loop.replaceHistoryRejected', { agentId: this.agent.agentId });
          throw new Error2(
            ErrorCodes.COMPACTION_UNABLE,
            'Compaction could not update the active loop history.',
          );
        }
        this.inFlightTurnStart = this.context.get().length;
        const tokensAfter = this.tokenCounting.statusSize(agentContextOfScope(this.agent));
        void this.dispatcher.dispatch(
          new AgentStatusUpdated({
            agentId: this.agent.agentId,
            contextTokens: tokensAfter,
          }),
        );
        const result = {
          summary: apply.summary,
          tokensBefore: apply.tokensBefore,
          tokensAfter,
          compactedCount: summaryCut.compactedCount,
          droppedCount: apply.droppedCount,
        };

        const properties: CompactionFinishedEvent = {
          turn_id: active.originTurnId,
          source: data.source,
          tokens_before: result.tokensBefore,
          tokens_after: result.tokensAfter,
          duration_ms: Date.now() - startedAt,
          compacted_count: result.compactedCount,
          dropped_count: result.droppedCount,
          retry_count: generationState.retryCount,
          round: 1,
          thinking_effort: thinkingEffort,
          trace_id: attempt.traceId,
          ...usageTelemetry(attempt.usage),
        };
        this.telemetry.track2('compaction_finished', properties);
        return result;
      } finally {
        applyGate?.dispose();
      }
    } catch (error) {
      if (isAbortError(error)) throw error;
      const properties: CompactionFailedEvent = {
        turn_id: active.originTurnId,
        source: data.source,
        tokens_before: tokensBefore,
        duration_ms: Date.now() - startedAt,
        round: 1,
        retry_count: generationState.retryCount,
        thinking_effort: thinkingEffort,
        error_type: error instanceof Error ? error.name : 'Unknown',
        trace_id: findAPIStatusError(error)?.traceId ?? active.trace?.requestId,
      };
      this.telemetry.track2('compaction_failed', properties);
      if (
        isError2(error) &&
        (error.code === ErrorCodes.AUTH_LOGIN_REQUIRED ||
          error.code === ErrorCodes.PROVIDER_AUTH_ERROR)
      ) {
        throw error;
      }
      throw new Error2(ErrorCodes.COMPACTION_FAILED, String(error), { cause: error });
    }
  }

  private inFlightTurnOf(history: readonly ContextMessage[]): ContextMessage[] {
    if (this.loopService.snapshot().state !== 'running') return [];
    const start = this.inFlightTurnStart;
    if (start === undefined || start >= history.length) return [];
    return closeTrailingOpenToolExchange(historyFromContextPreservingToolNotes(history.slice(start))).map(
      (message) => contextFromHistoryEntry(message),
    );
  }

  private attachPinnedLedger(summary: string): string {
    try {
      const guard = this.completionGuard?.current;
      if (guard === undefined) return summary;
      const diag = guard.getDiagnostics();
      if (!diag.active) return summary;
      const snap = diag.ledger;
      const quarantinedIds = snap.items
        .filter((item) => item.status === 'quarantined')
        .map((item) => item.id);
      const activeItem = snap.activeItemId !== undefined
        ? snap.items.find((item) => item.id === snap.activeItemId)?.label
        : undefined;
      const caps = this.profile.data().modelCapabilities;
      const contextWindowTokens = caps.max_input_tokens ?? caps.max_context_tokens;
      return prependPinnedLedgerToSummary(summary, {
        remainingCount: snap.remainingCount,
        unverifiedFiles: snap.unverifiedFiles,
        quarantinedIds,
        activeItemLabel: activeItem,
        recentFactCards: diag.recentFactCards,
        contextWindowTokens,
      });
    } catch {
      return summary;
    }
  }

}

function latestAssistantUsageTotal(messages: readonly Message[]): number | undefined {
  for (let i = messages.length - 1; i >= 0; i--) {
    const total = assistantUsageTotal(messages[i]!);
    if (total !== undefined) return total;
  }
  return undefined;
}

function hasOrphanedToolResult(history: readonly ContextMessage[]): boolean {
  const pending = new Set<string>();
  for (const message of history) {
    if (message.role === 'assistant') {
      for (const call of message.toolCalls) pending.add(call.id);
      continue;
    }
    if (message.role !== 'tool') continue;
    if (!pending.delete(message.toolCallId ?? '')) return true;
  }
  return false;
}

function withoutTrailingEmptyLoadableSnapshot(
  history: readonly ContextMessage[],
): readonly ContextMessage[] {
  let lastRealUserIndex = -1;
  for (let i = history.length - 1; i >= 0; i--) {
    const candidate = history[i];
    if (candidate !== undefined && isRealUserInput(candidate)) {
      lastRealUserIndex = i;
      break;
    }
  }
  if (lastRealUserIndex < 0) return history;
  let filtered: ContextMessage[] | undefined;
  for (let i = 0; i < history.length; i++) {
    const message = history[i];
    if (message === undefined) continue;
    if (i > lastRealUserIndex && isEmptyLoadableSnapshot(message)) {
      filtered ??= history.slice(0, i);
      continue;
    }
    filtered?.push(message);
  }
  return filtered ?? history;
}

function isEmptyLoadableSnapshot(message: ContextMessage): boolean {
  const origin = message.origin;
  if (origin?.kind !== 'injection' || origin.variant !== 'loadable-tools') return false;
  const disclosure = origin.disclosure as
    | { readonly kind?: unknown; readonly tools?: readonly unknown[] }
    | undefined;
  return disclosure?.kind === 'snapshot' && (disclosure.tools?.length ?? 0) === 0;
}

function isContextOverflowPayload(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    (error as { kind?: unknown }).kind === 'context_overflow'
  );
}

function usageTelemetry(usage: TokenUsage | null): CompactionTelemetryProperties {
  if (usage === null) return {};
  return {
    input_tokens: inputTotal(usage),
    output_tokens: usage.output,
    input_cache_read: usage.inputCacheRead,
    input_cache_creation: usage.inputCacheCreation,
  };
}

function compactionCancelledReason(active: ActiveCompaction | null): Error {
  const reason = active?.abortController.signal.reason;
  if (reason instanceof Error) return reason;
  const error = new Error('Compaction cancelled.');
  error.name = 'AbortError';
  return error;
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentFullCompactionService,
  AgentFullCompactionService,
  ScopeActivation.OnScopeCreated,
  'fullCompaction',
);
