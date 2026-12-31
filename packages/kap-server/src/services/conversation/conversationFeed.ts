import {
  CompactionCancelled,
  FullCompactionBegin,
  FullCompactionCancel,
  FullCompactionComplete,
  InteractionRequestEvent,
  InteractionResolvedEvent,
  SubagentSpawned,
  type DurableAgentRuntimeParticipant,
  Error2,
  ErrorCodes,
  IAgentBlobService,
  IAgentConversationUndoService,
  IAgentLoopService,
  TaskStarted,
  TaskTerminatedNotice,
  IEventBus,
  IEventDispatcher,
  ILogService,
  PromptCompleted,
  retryErrorFields,
  ToolProgress,
  onCoreLoopEvent,
  type IAgentScopeHandle,
  type IDisposable,
  type ToolUpdate,
  ContextAppendLoopEvent,
  ContextAppendMessage,
  ContextApplyCompaction,
  ContextClear,
  ContextUndo,
  TurnCancel,
  TurnEnded,
  TurnPrompt,
  TurnSteer,
  LlmToolsSnapshot,
} from '@moonshot-ai/agent-core-v2';
import { ToolUpdated } from '@moonshot-ai/agent-core-v2/agent/toolExecutor/toolExecutorEvents';
import { AgentErrorEvent } from '@moonshot-ai/agent-core-v2/features/mcp/agent/mcpEvents';
import { ConfigUpdate, ProfileBind, WarningIssued } from '@moonshot-ai/agent-core-v2/agent/profile/profileOps';
import type { StreamedMessagePart } from '@moonshot-ai/core/llm/message';
import type { LoopEmitted } from '@moonshot-ai/core/loop/index';

import type {
  AssistantMessageItem,
  ConversationItem,
  ConversationTurn,
  ConversationTurnsPage,
  Media,
  Notice,
  ReasoningItem,
  ToolCallItem,
} from '../../protocol/conversation';
import {
  applyConversationRecord,
  clearConversationRetry,
  createConversationState,
  findToolCall,
  settleOrphanTurns,
  supersedeConversationStep,
  withConversationRetry,
  type ConversationFork,
  type ConversationState,
  type FeedbackTurnAttribution,
  type RunningWork,
} from './conversationFold';
import {
  isMediaPart,
  isoTime,
  mediaPartOf,
  mediaTypeOf,
  mediaUrlOf,
  retryStateOf,
} from './conversationItems';

import {
  diffConversationTurns,
  emitItemChange,
  isModelContextEvent,
  sliceConversationPage,
  type ConversationEvent,
  type FeedEvent,
  type ModelContextEvent,
} from './conversationFeedHelpers';
import {
  withModelContext,
  type DebugConversationItem,
  type DebugConversationTurn,
  type DebugConversationTurnsPage,
  type ModelContextEntry,
  type ModelContextSnapshot,
} from './modelContext';

export type { ConversationEvent, FeedEvent, ModelContextEvent };

const UNDOABLE_ORIGINS: ReadonlySet<string> = new Set(['user', 'skill', 'plugin_command']);

export type ConversationListener = (event: ConversationEvent) => void;
export type ModelContextListener = (event: FeedEvent) => void;

export interface ConversationPageOptions {
  readonly debugContext?: boolean;
}

interface FeedSubscriber {
  readonly debugContext: boolean;
  readonly send: ModelContextListener;
}

interface LiveItem {
  readonly turnId: string;
  readonly stepId: string;
  item: AssistantMessageItem | ReasoningItem | ToolCallItem;
}

type LiveToolFields = Pick<ToolCallItem, 'output' | 'progress' | 'fields'>;

interface LiveTool {
  readonly turnId: string;
  readonly fields: LiveToolFields;
  readonly outputOffset?: number;
}

const RECORD_EVENTS = [
  TurnPrompt,
  ContextAppendMessage,
  ContextAppendLoopEvent,
  TurnSteer,
  TurnCancel,
  TurnEnded,
  PromptCompleted,
  InteractionRequestEvent,
  InteractionResolvedEvent,
  SubagentSpawned,
  TaskStarted,
  FullCompactionBegin,
  ContextApplyCompaction,
  FullCompactionComplete,
  FullCompactionCancel,
  ContextClear,
  ContextUndo,
  ProfileBind,
  ConfigUpdate,
  LlmToolsSnapshot,
];

const BLOBREF_PREFIX = 'blobref:';

const COMPACTION_CANCELLED_NOTICE: Notice = {
  level: 'warning',
  title: 'Context compaction did not finish',
  code: 'compaction.cancelled',
};

export class ConversationFeed implements IDisposable {
  private state: ConversationState;
  private sent: readonly ConversationTurn[] = [];
  private sentDebug: readonly DebugConversationTurn[] = [];
  private sentSnapshot: ModelContextSnapshot = {};
  private debugView: { readonly state: ConversationState; readonly turns: readonly DebugConversationTurn[] } | undefined;
  private readonly debugTurnCache = new WeakMap<ConversationTurn, { readonly entries: readonly ModelContextEntry[] | undefined; readonly turn: DebugConversationTurn }>();
  private readonly sentById = new Map<string, ConversationTurn>();
  private readonly sentDebugById = new Map<string, DebugConversationTurn>();
  private started = false;
  private beforeReplay: ConversationState | undefined;
  private flushQueued = false;
  private firstReplay: ((ok: boolean) => void) | undefined;
  private disposed = false;
  private readonly live = new Map<string, LiveItem>();
  private readonly tools = new Map<string, LiveTool>();
  private readonly updatedOutputEcho = new Map<string, string[]>();
  private readonly streamToolIds = new Map<string, Map<number | string | undefined, string>>();
  private readonly listeners = new Set<FeedSubscriber>();
  private readonly disposables: IDisposable[] = [];
  private undoQueue: Promise<unknown> = Promise.resolve();
  readonly ready: Promise<ConversationFeed>;

  constructor(
    private readonly handle: IAgentScopeHandle,
    fork?: ConversationFork,
  ) {
    this.state = createConversationState(handle.id, fork, true);
    this.ready = this.start().then(
      () => this,
      (error: unknown) => {
        this.dispose();
        throw error;
      },
    );
  }

  turns(): readonly ConversationTurn[] {
    return this.state.turns;
  }

  hasTrailingRejectedPrompt(): boolean {
    return this.state.trailingRejectedPrompt;
  }

  latestPromptId(): string | undefined {
    return this.state.latestPromptId;
  }

  feedbackTurn(turnId: string, replyId?: string): FeedbackTurnAttribution | undefined {
    const turn = this.state.turns.find((entry) => entry.turn_id === turnId);
    if (turn?.kind !== 'agent' || turn.status !== 'ended') return undefined;
    const replyIndex = turn.items.findLastIndex((item) =>
      item.type === 'assistant_message' && item.text.trim().length > 0 &&
      (replyId === undefined || item.item_id === replyId),
    );
    if (replyIndex === -1) return undefined;
    const saved = this.state.feedbackAttribution.get(turnId);
    const stepIndex = turn.items[replyIndex]?.step_index;
    const step = saved?.modelSteps?.find((entry) => entry.step === stepIndex && entry.role === 'step');
    if (step !== undefined) return {
      requestId: step.requestId,
      replyModel: step,
      modelSteps: saved?.modelSteps?.filter((entry) => entry.step <= step.step),
    };
    const lastStep = this.state.steps[turnId]?.at(-1);
    const finalRequest = lastStep === undefined
      ? turn.outcome === 'completed' && replyIndex === turn.items.length - 1
      : lastStep.index === stepIndex;
    if (!finalRequest || saved?.modelSteps !== undefined) return {};
    const lastReplyIndex = turn.items.findLastIndex((item) =>
      (item.type === 'assistant_message' && item.text.trim().length > 0) || (item.type === 'user_message' && item.placement === 'steer'),
    );
    if (replyIndex !== lastReplyIndex) return {};
    return saved ?? {};
  }

  undo(turnId: string): Promise<readonly string[]> {
    const run = this.undoQueue.then(() => this.undoNow(turnId));
    this.undoQueue = run.catch(() => {});
    return run;
  }

  private async undoNow(turnId: string): Promise<readonly string[]> {
    const turns = this.state.turns;
    const index = turns.findIndex((turn) => turn.turn_id === turnId);
    if (index === -1) throw new Error2(ErrorCodes.TURN_NOT_FOUND, `turn not found: ${turnId}`);
    const removed = turns.slice(index).map((turn) => turn.turn_id);
    const gone = new Set(removed);
    const anchors = this.state.anchors.filter((anchor) => anchor.undoable && gone.has(anchor.turnId)).length;
    if (!opensWithUserInput(turns[index]!) || anchors === 0) {
      throw new Error2(
        ErrorCodes.SESSION_UNDO_UNAVAILABLE,
        `turn ${turnId} does not open with user input`,
      );
    }
    await this.handle.accessor.get(IAgentConversationUndoService).undo(anchors);
    return removed;
  }

  subscribe(listener: ConversationListener): IDisposable {
    return this.addSubscriber({
      debugContext: false,
      send: (event) => {
        if (!isModelContextEvent(event)) listener(event);
      },
    });
  }

  subscribeWithModelContext(listener: ModelContextListener): IDisposable {
    return this.addSubscriber({ debugContext: true, send: listener });
  }

  private addSubscriber(subscriber: FeedSubscriber): IDisposable {
    this.listeners.add(subscriber);
    return {
      dispose: () => {
        this.listeners.delete(subscriber);
      },
    };
  }

  modelContextSnapshot(): ModelContextSnapshot {
    this.flushPending();
    return (this.beforeReplay ?? this.state).modelContextSnapshot;
  }

  page(before: number | undefined, limit: number): Promise<ConversationTurnsPage>;
  page(before: number | undefined, limit: number, options: ConversationPageOptions): Promise<DebugConversationTurnsPage>;
  page(before: number | undefined, limit: number, options: ConversationPageOptions = {}): Promise<DebugConversationTurnsPage> {
    this.flushPending();
    const state = this.beforeReplay ?? this.state;
    const turns: readonly DebugConversationTurn[] = options.debugContext === true ? this.debugTurnsOf(state) : state.turns;
    return sliceConversationPage(
      turns.map((turn) => this.withLive(turn)),
      before,
      limit,
      (turn) => this.withLoadedMedia(turn),
    );
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const disposable of this.disposables.splice(0)) disposable.dispose();
    this.listeners.clear();
    this.live.clear();
    this.tools.clear();
    this.updatedOutputEcho.clear();
  }

  private async start(): Promise<void> {
    const bus = this.handle.accessor.get(IEventBus);
    this.disposables.push(
      onCoreLoopEvent(bus, 'llm.delta.part', (event) => {
        this.onStreamPart(event.turnId, event.step, event.block, event.part);
      }),
      bus.subscribe(ToolProgress, (event) => {
        this.onToolProgress(event.toolCallId, event.update);
      }),
      bus.subscribe(ToolUpdated, (event) => {
        this.onToolUpdated(event);
      }),
      bus.subscribe(TaskTerminatedNotice, (event) => {
        this.onTask(event.info);
      }),
      onCoreLoopEvent(bus, 'llm.retry', (event) => {
        this.onLlmRetry(event);
      }),
      onCoreLoopEvent(bus, 'llm.requested', (event) => {
        if (this.beforeReplay !== undefined || !this.started) return;
        const cleared = clearConversationRetry(this.state, event.turnId);
        if (cleared !== this.state) this.commit(cleared);
      }),
      bus.subscribe(WarningIssued, (event) => {
        this.notify({ level: 'warning', title: event.message, code: event.code });
      }),
      bus.subscribe(AgentErrorEvent, (event) => {
        this.notify(errorNotice(event));
      }),
      bus.subscribe(CompactionCancelled, () => {
        this.notify(COMPACTION_CANCELLED_NOTICE);
      }),
    );
    const dispatcher = this.handle.accessor.get(IEventDispatcher);
    const participant: DurableAgentRuntimeParticipant<ConversationState> = {
      id: 'kap.conversation',
      events: RECORD_EVENTS,
      undoable: true,
      transition: (draft, event) => {
        applyConversationRecord(draft, event.serialize());
      },
      onWillReplay: () => {
        this.willReplay();
      },
      onDidReplay: (state, { ok }) => {
        this.didReplay(state, ok);
      },
      getState: () => this.state,
      commit: (next) => {
        this.commit(next);
      },
    };
    await new Promise<void>((resolve, reject) => {
      this.firstReplay = (ok) => {
        if (ok) resolve();
        else reject(new Error(`agent ${this.handle.id} failed to restore its conversation`));
      };
      try {
        this.disposables.push(dispatcher.attach(participant), {
          dispose: () => {
            reject(
              new Error(`agent ${this.handle.id} closed before its conversation was restored`),
            );
          },
        });
      } catch (error) {
        this.firstReplay = undefined;
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
    this.sent = this.state.turns;
    this.sentDebug = this.debugTurnsOf(this.state);
    this.sentSnapshot = this.state.modelContextSnapshot;
    this.sentById.clear();
    for (const turn of this.sent) this.sentById.set(turn.turn_id, turn);
    this.sentDebugById.clear();
    for (const turn of this.sentDebug) this.sentDebugById.set(turn.turn_id, turn);
    this.started = true;
  }

  private willReplay(): void {
    this.beforeReplay ??= this.state;
    this.dropLive(() => true);
    this.tools.clear();
  }

  private didReplay(replayed: ConversationState, ok: boolean): void {
    const kept = ok ? undefined : this.beforeReplay;
    this.beforeReplay = undefined;
    this.state = settleOrphanTurns(kept ?? replayed, this.runningWork());
    if (this.started) this.flush();
    this.firstReplay?.(ok);
    this.firstReplay = undefined;
  }

  private runningWork(): RunningWork {
    const loop = this.handle.accessor.get(IAgentLoopService).snapshot();
    return { turnNumber: loop.state === 'running' ? loop.activeTurnId : undefined };
  }

  private commit(next: ConversationState): void {
    this.state = next;
    if (!this.started || this.beforeReplay !== undefined || this.flushQueued) return;
    this.flushQueued = true;
    queueMicrotask(() => {
      this.flushPending();
    });
  }

  private flushPending(): void {
    if (this.flushQueued) this.flush();
  }

  private flush(): void {
    this.flushQueued = false;
    if (this.disposed || this.beforeReplay !== undefined) return;
    const live = new Map(this.live);
    const next = this.state.turns;
    if (this.sent !== next) {
      this.sent = next;
      diffConversationTurns(
        this.sentById,
        next,
        (event) => {
          this.emitTo(false, event);
        },
        {
          onRemoved: (gone) => {
            this.dropLive((entry) => gone.has(entry.turnId), false);
            for (const [toolCallId, tool] of this.tools) {
              if (gone.has(tool.turnId)) this.tools.delete(toolCallId);
            }
          },
          resolveEarlierItem: (old, itemId) => {
            const liveItem = this.live.get(itemId);
            this.live.delete(itemId);
            return liveItem?.item ?? (old === undefined ? undefined : this.withLiveFields(old));
          },
          resolveCurrentItem: (item) => this.withLiveFields(item),
          onTurnSettled: (turn) => {
            for (const item of turn.items) {
              if (item.type === 'tool_call' && item.status === 'ended') this.tools.delete(item.item_id);
            }
            this.dropLive(
              (entry) => entry.turnId === turn.turn_id && !this.liveStepOpen(turn, entry.stepId),
            );
          },
        },
      );
    }
    const nextDebug = this.debugTurnsOf(this.state);
    if (this.sentDebug !== nextDebug) {
      this.sentDebug = nextDebug;
      diffConversationTurns(
        this.sentDebugById,
        nextDebug,
        (event) => {
          this.emitTo(true, event);
        },
        {
          resolveEarlierItem: (old, itemId) => {
            const liveItem = live.get(itemId);
            return liveItem?.item ?? (old === undefined ? undefined : this.withLiveFields(old));
          },
          resolveCurrentItem: (item) => this.withLiveFields(item),
        },
      );
    }
    if (this.sentSnapshot !== this.state.modelContextSnapshot) {
      this.sentSnapshot = this.state.modelContextSnapshot;
      this.emitTo(true, { type: 'model_context.snapshot', ...this.sentSnapshot });
    }
  }

  private debugTurnsOf(state: ConversationState): readonly DebugConversationTurn[] {
    if (
      this.debugView?.state.turns === state.turns &&
      this.debugView.state.modelContext === state.modelContext
    ) {
      return this.debugView.turns;
    }
    const turns = state.turns.map((turn) => {
      const entries = state.modelContext[turn.turn_id];
      const cached = this.debugTurnCache.get(turn);
      if (cached !== undefined && cached.entries === entries) return cached.turn;
      const merged = withModelContext(turn, entries);
      this.debugTurnCache.set(turn, { entries, turn: merged });
      return merged;
    });
    this.debugView = { state, turns };
    return turns;
  }

  private onStreamPart(
    turnNumber: number,
    step: number,
    block: number | undefined,
    part: StreamedMessagePart,
  ): void {
    if (this.beforeReplay !== undefined) return;
    switch (part.type) {
      case 'text':
        this.onTextDelta('assistant_message', turnNumber, block, part.text);
        return;
      case 'think':
        if (part.hidden === true) return;
        this.onTextDelta('reasoning', turnNumber, block, part.think);
        return;
      case 'function': {
        const key = stepKey(turnNumber, step);
        const ids = this.streamToolIds.get(key) ?? new Map<number | string | undefined, string>();
        ids.set(part._streamIndex, part.id);
        this.streamToolIds.set(key, ids);
        this.onToolCallDelta(turnNumber, part.id, part.name, part.arguments ?? undefined);
        return;
      }
      case 'tool_call_part': {
        const toolCallId =
          part.toolCallId ??
          this.streamToolIds.get(stepKey(turnNumber, step))?.get(part.index);
        if (toolCallId === undefined) return;
        this.onToolCallDelta(turnNumber, toolCallId, undefined, part.argumentsPart ?? undefined);
        return;
      }
      case 'image_url':
      case 'audio_url':
      case 'video_url':
        return;
    }
  }

  private onLlmRetry(event: Extract<LoopEmitted, { type: 'llm.retry' }>): void {
    const { turnId, step } = event;
    this.streamToolIds.delete(stepKey(turnId, step));
    if (this.beforeReplay !== undefined || !this.started) return;
    this.flushPending();
    const target = this.liveTarget(turnId);
    if (target?.stepIndex === step) {
      const stepId = target.stepId;
      const hadLive = [...this.live.values()].some((entry) => entry.stepId === stepId);
      this.dropLive((entry) => entry.stepId === stepId);
      if (!hadLive) {
        const attempt = event.reason === 'recovery' ? 1 : event.failedAttempt;
        const superseded = supersedeConversationStep(this.state, turnId, step, attempt);
        if (superseded !== this.state) this.commit(superseded);
      }
    }
    if (event.reason === 'recovery') return;
    const fields = retryErrorFields(event.error);
    const withRetry = withConversationRetry(this.state, turnId, retryStateOf({
      attempt: event.failedAttempt,
      nextAttempt: event.nextAttempt,
      maxAttempts: event.maxAttempts,
      delayMs: event.delayMs,
      errorName: fields.errorName,
      errorMessage: fields.errorMessage,
      statusCode: fields.statusCode,
    }));
    if (withRetry === this.state) return;
    this.commit(withRetry);
  }

  private onTextDelta(
    type: 'assistant_message' | 'reasoning',
    turnNumber: number,
    block: number | undefined,
    delta: string,
  ): void {
    if (block === undefined || delta.length === 0 || this.beforeReplay !== undefined) return;
    this.flushPending();
    const target = this.liveTarget(turnNumber);
    if (target === undefined) return;
    const itemId = `${target.stepId}:${block}`;
    const entry = this.live.get(itemId);
    if (entry !== undefined) {
      if (entry.item.type === 'tool_call' || entry.item.type !== type) return;
      entry.item = { ...entry.item, text: entry.item.text + delta };
      this.emit({
        type: 'item.delta',
        turn_id: target.turn.turn_id,
        item_id: itemId,
        field: 'text',
        delta,
      });
      return;
    }
    if (target.turn.items.some((item) => item.item_id === itemId)) return;
    const now = Date.now();
    const base = {
      item_id: itemId,
      step_index: target.stepIndex,
      status: 'running',
      created_at: isoTime(now),
      text: delta,
    } as const;
    const item: AssistantMessageItem | ReasoningItem =
      type === 'reasoning' ? { type, ...base, started_at: isoTime(now) } : { type, ...base };
    this.live.set(itemId, { turnId: target.turn.turn_id, stepId: target.stepId, item });
    this.emit({ type: 'item.started', turn_id: target.turn.turn_id, item });
  }

  private onToolCallDelta(
    turnNumber: number,
    toolCallId: string,
    name: string | undefined,
    argumentsPart: string | undefined,
  ): void {
    if (this.beforeReplay !== undefined) return;
    this.flushPending();
    const entry = this.live.get(toolCallId);
    if (entry?.item.type === 'tool_call') {
      if (argumentsPart === undefined || argumentsPart.length === 0) return;
      entry.item = { ...entry.item, input_text: (entry.item.input_text ?? '') + argumentsPart };
      this.emit({
        type: 'item.delta',
        turn_id: entry.turnId,
        item_id: toolCallId,
        field: 'input_text',
        delta: argumentsPart,
      });
      return;
    }
    if (name === undefined || entry !== undefined) return;
    const target = this.liveTarget(turnNumber);
    if (target === undefined || target.turn.items.some((item) => item.item_id === toolCallId))
      return;
    const now = Date.now();
    const item: ToolCallItem = {
      type: 'tool_call',
      item_id: toolCallId,
      step_index: target.stepIndex,
      status: 'running',
      created_at: isoTime(now),
      name,
      stage: 'input',
      input_text: argumentsPart ?? '',
      started_at: isoTime(now),
    };
    this.live.set(toolCallId, { turnId: target.turn.turn_id, stepId: target.stepId, item });
    this.emit({ type: 'item.started', turn_id: target.turn.turn_id, item });
  }

  private onToolUpdated(event: ToolUpdated): void {
    if (this.beforeReplay !== undefined) return;
    this.flushPending();
    const target = this.runningTool(event.toolCallId);
    if (target === undefined) return;
    const current = this.tools.get(event.toolCallId);
    const outputOffset = current?.outputOffset ?? 0;
    const before = this.withLiveFields(target.item);
    const fields: LiveToolFields = { output: current?.fields.output, fields: event.fields };
    this.tools.set(event.toolCallId, { turnId: target.turn.turn_id, fields, outputOffset });
    emitItemChange(
      (feedEvent) => {
        this.emit(feedEvent);
      },
      target.turn.turn_id,
      before,
      this.withLiveFields(target.item),
    );
    if (
      event.output === undefined ||
      event.output.offset !== outputOffset ||
      event.output.text.length === 0
    ) {
      return;
    }
    const text = event.output.text;
    this.tools.set(event.toolCallId, {
      turnId: target.turn.turn_id,
      fields: { ...fields, output: (fields.output ?? '') + text },
      outputOffset: outputOffset + Buffer.byteLength(text),
    });
    const echo = this.updatedOutputEcho.get(event.toolCallId) ?? [];
    echo.push(text);
    this.updatedOutputEcho.set(event.toolCallId, echo);
    this.emit({
      type: 'item.delta',
      turn_id: target.turn.turn_id,
      item_id: event.toolCallId,
      field: 'output',
      delta: text,
    });
  }

  private onToolProgress(toolCallId: string, update: ToolUpdate): void {
    if (this.beforeReplay !== undefined) return;
    this.flushPending();
    const target = this.runningTool(toolCallId);
    if (target === undefined) return;
    const fields = this.tools.get(toolCallId)?.fields ?? {};
    if ((update.kind === 'stdout' || update.kind === 'stderr') && update.replace !== true) {
      const text = update.text ?? '';
      if (text.length === 0) return;
      const echo = this.updatedOutputEcho.get(toolCallId);
      if (echo?.[0] === text) {
        echo.shift();
        if (echo.length === 0) this.updatedOutputEcho.delete(toolCallId);
        return;
      }
      this.tools.set(toolCallId, {
        turnId: target.turn.turn_id,
        fields: { ...fields, output: (fields.output ?? '') + text },
        outputOffset: this.tools.get(toolCallId)?.outputOffset ?? 0,
      });
      this.emit({
        type: 'item.delta',
        turn_id: target.turn.turn_id,
        item_id: toolCallId,
        field: 'output',
        delta: text,
      });
      return;
    }
    const updateFields =
      update.kind === 'status'
        ? { status: update.text, statusReplace: update.replace }
        : update.kind === 'progress'
          ? {
              progress: {
                text: update.text,
                percent: update.percent,
                replace: update.replace,
              },
            }
          : {};
    const next: LiveToolFields =
      update.kind === 'stdout' || update.kind === 'stderr'
        ? { ...fields, output: update.text ?? '' }
        : {
            ...fields,
            progress: nextProgress(fields.progress, update),
            fields: { ...fields.fields, ...update.fields, ...updateFields },
          };
    const before = this.withLiveFields(target.item);
    this.tools.set(toolCallId, {
      turnId: target.turn.turn_id,
      fields: next,
      outputOffset: this.tools.get(toolCallId)?.outputOffset ?? 0,
    });
    emitItemChange(
      (event) => {
        this.emit(event);
      },
      target.turn.turn_id,
      before,
      this.withLiveFields(target.item),
    );
  }

  private onTask(info: unknown): void {
    if (this.disposed) return;
    const link = taskLinkOf(info);
    if (link === undefined) return;
    this.flushPending();
    const live = this.live.get(link.toolCallId);
    if (live?.item.type === 'tool_call') {
      const before = live.item;
      live.item = { ...before, task_id: link.taskId };
      emitItemChange(
        (event) => {
          this.emit(event);
        },
        live.turnId,
        before,
        live.item,
      );
      return;
    }
    const found = findToolCall(this.state, link.toolCallId);
    if (found === undefined || found.item.task_id === link.taskId) return;
    const turns = [...this.state.turns];
    const items = [...found.turn.items];
    items[this.state.tools[link.toolCallId]!.itemIndex!] = { ...found.item, task_id: link.taskId };
    turns[found.turn.ordinal] = { ...found.turn, items };
    this.commit({ ...this.state, turns });
  }

  private notify(notice: Notice): void {
    this.flushPending();
    this.emit({ type: 'notice', ...notice });
  }

  private liveTarget(
    turnNumber: number,
  ): { turn: ConversationTurn; stepId: string; stepIndex: number } | undefined {
    const turn = this.state.turns.findLast(
      (candidate) => candidate.turn_number === turnNumber && candidate.status === 'running',
    );
    const step = turn === undefined ? undefined : this.state.steps[turn.turn_id]?.at(-1);
    if (turn === undefined || step === undefined || step.ended) return undefined;
    return { turn, stepId: step.id, stepIndex: step.index };
  }

  private liveStepOpen(turn: DebugConversationTurn, stepId: string): boolean {
    if (turn.status !== 'running') return false;
    const step = this.state.steps[turn.turn_id]?.findLast((candidate) => candidate.id === stepId);
    return step !== undefined && !step.ended;
  }

  private runningTool(
    toolCallId: string,
  ): { turn: ConversationTurn; item: ToolCallItem } | undefined {
    const found = findToolCall(this.state, toolCallId);
    return found?.item.status === 'running' ? found : undefined;
  }

  private withLiveFields(item: ConversationItem): ConversationItem {
    if (item.type !== 'tool_call' || item.status !== 'running') return item;
    const tool = this.tools.get(item.item_id);
    return tool === undefined ? item : { ...item, ...tool.fields };
  }

  private withLive(turn: DebugConversationTurn): DebugConversationTurn {
    const live = [...this.live.values()]
      .filter((entry) => entry.turnId === turn.turn_id)
      .map((entry) => entry.item);
    const items = turn.items.map((item) =>
      item.type === 'model_context' ? item : this.withLiveFields(item),
    );
    return { ...turn, items: [...items, ...live] };
  }

  private dropLive(match: (entry: LiveItem) => boolean, announce = true): void {
    for (const [itemId, entry] of this.live) {
      if (!match(entry)) continue;
      this.live.delete(itemId);
      if (announce) this.emit({ type: 'item.removed', turn_id: entry.turnId, item_id: itemId });
    }
  }

  private async withLoadedMedia(turn: DebugConversationTurn): Promise<DebugConversationTurn> {
    const refs = new Map<string, Media['kind']>();
    for (const media of turn.items.flatMap(mediaOf)) {
      if (media.kind !== 'file' && media.url?.startsWith(BLOBREF_PREFIX) === true)
        refs.set(media.url, media.kind);
    }
    if (refs.size === 0) return turn;
    const loaded = new Map<string, string>();
    await Promise.all(
      [...refs].map(async ([ref, kind]) => {
        const url = await this.loadBlob(ref, kind);
        if (url !== undefined) loaded.set(ref, url);
      }),
    );
    return loaded.size === 0
      ? turn
      : { ...turn, items: turn.items.map((item) => withLoadedUrls(item, loaded)) };
  }

  private async loadBlob(url: string, kind: Media['kind']): Promise<string | undefined> {
    try {
      const [loaded] = await this.handle.accessor
        .get(IAgentBlobService)
        .loadParts([mediaPartOf({ kind, url })]);
      return loaded === undefined || !isMediaPart(loaded) ? undefined : mediaUrlOf(loaded);
    } catch (error) {
      this.handle.accessor
        .get(ILogService)
        .warn('conversation media failed to load; serving its reference', {
          agentId: this.handle.id,
          error,
        });
      return undefined;
    }
  }

  private emit(event: FeedEvent): void {
    for (const subscriber of this.listeners) {
      try {
        subscriber.send(event);
      } catch (error) {
        this.handle.accessor.get(ILogService).warn('conversation listener failed', {
          agentId: this.handle.id,
          error,
        });
      }
    }
  }

  private emitTo(debugContext: boolean, event: FeedEvent): void {
    for (const subscriber of this.listeners) {
      if (subscriber.debugContext !== debugContext) continue;
      try {
        subscriber.send(event);
      } catch (error) {
        this.handle.accessor.get(ILogService).warn('conversation listener failed', {
          agentId: this.handle.id,
          error,
        });
      }
    }
  }
}


function stepKey(turnId: number, step: number): string {
  return `${turnId}:${step}`;
}

function opensWithUserInput(turn: ConversationTurn): boolean {
  const opener = turn.items.find(
    (item) => item.type === 'user_message' && item.placement === 'opener',
  );
  return (
    turn.kind === 'agent' &&
    opener?.type === 'user_message' &&
    UNDOABLE_ORIGINS.has(opener.origin.kind)
  );
}

function errorNotice(error: {
  readonly code: string;
  readonly message: string;
  readonly name?: string;
  readonly retryable?: boolean;
  readonly details?: unknown;
  readonly cause?: unknown;
}): Notice {
  const { name, retryable, details, cause } = error;
  const rest = Object.fromEntries(
    Object.entries({ name, retryable, details, cause }).filter(([, value]) => value !== undefined),
  );
  return {
    level: 'error',
    title: error.message,
    code: error.code,
    detail: Object.keys(rest).length === 0 ? undefined : JSON.stringify(rest, null, 2),
  };
}

function mediaOf(
  item: DebugConversationItem,
): readonly { readonly kind: Media['kind'] | 'file'; readonly url?: string }[] {
  if (item.type === 'user_message') return item.attachments;
  return item.type === 'tool_call' ? (item.media ?? []) : [];
}

function withLoadedUrls(
  item: DebugConversationItem,
  loaded: ReadonlyMap<string, string>,
): DebugConversationItem {
  const swap = <M extends { readonly url?: string; readonly media_type?: string }>(media: M): M => {
    const url = media.url === undefined ? undefined : loaded.get(media.url);
    return url === undefined ? media : { ...media, url, media_type: mediaTypeOf(url) };
  };
  if (item.type === 'user_message') return { ...item, attachments: item.attachments.map(swap) };
  return item.type === 'tool_call' && item.media !== undefined
    ? { ...item, media: item.media.map(swap) }
    : item;
}

function nextProgress(
  progress: ToolCallItem['progress'],
  update: ToolUpdate,
): NonNullable<ToolCallItem['progress']> {
  switch (update.kind) {
    case 'progress':
      return {
        ...progress,
        percent: update.percent ?? progress?.percent,
        status: update.text ?? progress?.status,
      };
    case 'status':
      return { ...progress, status: update.text ?? progress?.status };
    default:
      return { ...progress, custom_kind: update.customKind, custom_data: update.customData };
  }
}

function taskLinkOf(info: unknown): { taskId: string; toolCallId: string } | undefined {
  if (info === null || typeof info !== 'object') return undefined;
  const value = info as Record<string, unknown>;
  const taskId = value['taskId'];
  const parent = value['parentToolCallId'];
  const toolCallId = typeof parent === 'string' && parent.length > 0 ? parent : value['toolCallId'];
  if (
    typeof taskId !== 'string' ||
    taskId.length === 0 ||
    typeof toolCallId !== 'string' ||
    toolCallId.length === 0
  )
    return undefined;
  return { taskId, toolCallId };
}
