import { createActor, type Actor, type ActorControl } from '#/actor/index';
import type {
  Message,
  PromptOrigin,
  ToolCall,
  ToolDescription,
  UserMessage,
} from '#/llm/message';
import { createPolicyRegistry, type PolicyRegistry } from '#/llm/policy/registry';
import { parseToolCallArguments } from '#/tool/args';
import { isToolDetachAck } from '#/tool/tool-executor';
import type { ToolExecutionResponse, ToolExecutionSnapshot, ToolHandlerEvent, ToolResult } from '#/tool/types';
import { isUserCancellation, onAbort } from '#/utils/abort';
import { log } from '#/utils/log';
import type { WaitOpts } from '#/utils/wait';
import type { CreateLoopOptions, Loop, LoopToolContext, LoopToolExecutor } from './create-loop';
import type { LoopCommand, LoopInput, UnfinishedTurn } from './contract/command';
import type {
  ContextCheckpoint,
  LoopAck,
  LoopEmitted,
  ToolStartPrepared,
  TurnContinuation,
} from './contract/emitted';
import type { LoopGate, LoopHold, LoopHoldKind, QuiesceAndCloseOptions } from './contract/hold';
import type { HookPoint, LoopHooks } from './contract/hook';
import type { Inbox, QueuedItem, RemindMessage } from './contract/inbox';
import {
  CLOSED,
  CRASHED,
  STEERED,
  type AsyncToolOutcome,
  type RawToolOutcome,
  type StepOutcome,
  type ToolCallOutcome,
  type TurnOutcome,
} from './contract/outcome';
import type { LoopProfile } from './contract/profile';
import { isMessage, isObject } from './guards';
import {
  hookFailedEvent,
  hookFailureReports,
  runtimeFailure,
  type HookFailureReport,
} from '#/hook/loop/failure';
import { runTurnStarting, type TurnStartingRun } from '#/hook/loop/run';
import {
  isFullLoopRequester,
  pairedRequestMessages,
  type FullLoopLlmRequester,
  type LoopLlmRequester,
  type LoopLlmRunObserver,
  type LoopRequester,
  type LoopRequestRuntime,
} from './request';
import { createLoopRequester } from './requester';
import { loopProjection, type LoopRecord, type LoopRecordState } from './record';
import {
  canContinue,
  isResumable,
  normalizeUserMessage,
  trailingCalls,
  type LoopState,
  type LoopTurn,
} from './state';
import type { LiveTool } from './live';
import {
  abortedToolOutcome,
  blockedToolOutcome,
  completionMessage,
  rawToolOutcome,
  resolveCompletionMessage,
  settledToolIsError,
  toolOutcomeMessage,
  type ToolCompletionFactory,
  type ToolResultFields,
} from './tool/outcome';
import { createWaitForTasks, type WaitForTasks } from './tool/tasks';
import {
  createTurn,
  createTurnHookRegistry,
  type Turn,
  type TurnEnding,
  type TurnHookContext,
  type TurnInput,
  type TurnMessage,
  type TurnRuntime,
  type TurnState,
  type TurnStep,
  type TurnStepResolution,
  type TurnToolBatch,
  type TurnToolBatchResult,
  type TurnToolCallResult,
} from './turn';

interface Deferred<T> {
  readonly promise: Promise<T>;
  resolve(value: T): void;
  reject(error: unknown): void;
}

function deferred<T>(): Deferred<T> {
  let resolve: (value: T) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

function toolReady(snapshot: ToolExecutionSnapshot<ToolResultFields>): boolean {
  return snapshot.phase === 'execute' ||
    snapshot.status === 'success' ||
    snapshot.status === 'failed' ||
    snapshot.status === 'aborted';
}

function fallbackToolArgs(toolCall: ToolCall): unknown {
  if (toolCall.argumentsError !== undefined) return undefined;
  const parsed = parseToolCallArguments(toolCall.arguments);
  return parsed.parseFailed ? undefined : parsed.data;
}

function toolOutcomeOf(slot: LiveTool): ToolCallOutcome {
  const result = slot.result!;
  const outcome = result.outcome;
  const message = toolOutcomeMessage(slot.toolCall, result, {
    isError: settledToolIsError(slot.handler.snapshot()),
  });
  switch (outcome.type) {
    case 'success':
      return { type: 'succeeded', message };
    case 'aborted':
      return { type: 'aborted', message, reason: outcome.error.data ?? outcome.error.reason };
    default:
      return { type: 'failed', message, error: outcome.error };
  }
}

function asyncOutcomeOf(slot: LiveTool): AsyncToolOutcome {
  const outcome = slot.result!.outcome;
  if (outcome.type === 'success') return { type: 'succeeded' };
  if (outcome.type === 'aborted') {
    return { type: 'aborted', reason: outcome.error.data ?? outcome.error.reason };
  }
  return { type: 'failed', error: outcome.error.data ?? outcome.error.reason };
}

function promptIdOfMessage(message: Message | undefined): string | undefined {
  if (message?.role !== 'user') return undefined;
  const promptId = message.attributes?.promptId;
  return typeof promptId === 'string' ? promptId : undefined;
}

function promptIdOfItem(item: TurnMessage): string | undefined {
  return item.kind === 'remind' ? undefined : promptIdOfMessage(item.message);
}

interface MailboxTurn {
  readonly kind: 'normal' | 'notify';
  readonly pending: QueuedItem[];
  readonly promptOnly: boolean;
}

class LoopMailbox {
  private normal: UserMessage[];
  private notifyEntries: UserMessage[];
  private reminders: RemindMessage[];
  private steeredEntries: UserMessage[] = [];

  constructor(
    input: LoopInput['inbox'],
    private readonly emit: (event: LoopEmitted) => void,
    private readonly onQueueChange: () => void,
  ) {
    this.normal = [...(input?.normal ?? [])];
    this.notifyEntries = [...(input?.notify ?? [])];
    this.reminders = [...(input?.remind ?? [])];
  }

  get snapshot(): Inbox {
    return {
      normal: [...this.normal],
      notify: [...this.notifyEntries],
      remind: [...this.reminders],
    };
  }

  get hasTrigger(): boolean {
    return this.normal.length > 0 || this.notifyEntries.length > 0;
  }

  get hasNormal(): boolean {
    return this.normal.length > 0;
  }

  get hasNotify(): boolean {
    return this.notifyEntries.length > 0;
  }

  get hasReminders(): boolean {
    return this.reminders.length > 0;
  }

  submit(message: UserMessage): LoopAck<'prompt.submitted'> {
    this.normal.push(message);
    const ack: LoopAck<'prompt.submitted'> = { type: 'prompt.submitted', message };
    this.emit(ack);
    this.onQueueChange();
    return ack;
  }

  move(promptId: string, beforePromptId?: string): boolean {
    const from = this.normal.findIndex((message) => message.attributes?.promptId === promptId);
    if (from < 0) return false;
    if (beforePromptId === promptId) return true;
    if (beforePromptId !== undefined) {
      if (!this.normal.some((message) => message.attributes?.promptId === beforePromptId)) return false;
    }
    const targetBefore = beforePromptId === undefined
      ? this.normal.length
      : this.normal.findIndex((message) => message.attributes?.promptId === beforePromptId);
    const effectiveTo = targetBefore > from ? targetBefore - 1 : targetBefore;
    if (effectiveTo === from) return true;
    const [entry] = this.normal.splice(from, 1);
    this.normal.splice(effectiveTo, 0, entry!);
    this.onQueueChange();
    return true;
  }

  notify(message: UserMessage): LoopAck<'prompt.notified'> {
    this.notifyEntries.push(message);
    const ack: LoopAck<'prompt.notified'> = { type: 'prompt.notified', message };
    this.emit(ack);
    return ack;
  }

  remind(messages: readonly RemindMessage[]): LoopAck<'prompt.reminded'> | undefined {
    this.reminders.push(...messages);
    let ack: LoopAck<'prompt.reminded'> | undefined;
    for (const message of messages) {
      ack = { type: 'prompt.reminded', message };
      this.emit(ack);
    }
    return ack;
  }

  steer(promptIds: readonly string[], merged?: UserMessage): LoopAck<'prompt.steered'> {
    const messages = this.normal.filter(
      (message) => message.attributes?.promptId !== undefined && promptIds.includes(message.attributes.promptId),
    );
    const ids = messages.map((message) => message.attributes?.promptId as string);
    if (messages.length === 0) {
      const ack: LoopAck<'prompt.steered'> = { type: 'prompt.steered', promptIds: ids };
      this.emit(ack);
      return ack;
    }
    this.normal = this.normal.filter((item) => !messages.includes(item));
    this.steeredEntries = merged === undefined ? [...messages] : [merged];
    const ack: LoopAck<'prompt.steered'> = { type: 'prompt.steered', promptIds: ids, messages };
    this.emit(ack);
    this.onQueueChange();
    return ack;
  }

  takeSteered(): UserMessage[] {
    const entries = this.steeredEntries;
    this.steeredEntries = [];
    return entries;
  }

  takeNotify(): UserMessage[] {
    const entries = this.notifyEntries;
    this.notifyEntries = [];
    return entries;
  }

  cancel(promptId: string, startingTurnId?: number): LoopAck<'prompt.canceled'> {
    const normal = this.normal.filter((message) => message.attributes?.promptId !== promptId);
    const notify = this.notifyEntries.filter((message) => message.attributes?.promptId !== promptId);
    const removedNormal = normal.length !== this.normal.length;
    const canceled = removedNormal || notify.length !== this.notifyEntries.length;
    this.normal = normal;
    this.notifyEntries = notify;
    const ack: LoopAck<'prompt.canceled'> = {
      type: 'prompt.canceled',
      promptId,
      canceled,
      ...(startingTurnId === undefined ? {} : { startingTurnId }),
    };
    this.emit(ack);
    if (removedNormal) this.onQueueChange();
    return ack;
  }

  queue(messages: readonly UserMessage[]): void {
    this.notifyEntries.push(...messages);
  }

  cancelAll(): void {
    const promptIds = new Set<string>();
    for (const message of [...this.normal, ...this.notifyEntries]) {
      const promptId = message.attributes?.promptId;
      if (typeof promptId === 'string') promptIds.add(promptId);
    }
    this.clearTriggers();
    for (const promptId of promptIds) {
      this.emit({ type: 'prompt.canceled', promptId, canceled: true });
    }
  }

  clearTriggers(): void {
    const hadNormal = this.normal.length > 0;
    this.normal = [];
    this.notifyEntries = [];
    if (hadNormal) this.onQueueChange();
  }

  restore(pending: readonly QueuedItem[]): void {
    const restored: Inbox = { normal: [], notify: [], remind: [] };
    for (const item of pending) {
      if (item.kind === 'remind') restored.remind.push(item.message);
      else restored[item.kind].push(item.message);
    }
    this.normal = [...restored.normal, ...this.normal];
    this.notifyEntries = [...restored.notify, ...this.notifyEntries];
    this.reminders = [...restored.remind, ...this.reminders];
    if (restored.normal.length > 0) this.onQueueChange();
  }

  take(isolateNormal = false): MailboxTurn | undefined {
    const normalHead = this.normal[0];
    const head = normalHead ?? this.notifyEntries[0];
    if (head === undefined) return undefined;
    const kind = normalHead === undefined ? 'notify' as const : 'normal' as const;
    const remainingNotify = normalHead === undefined ? this.notifyEntries.slice(1) : this.notifyEntries;
    const promptOnly =
      head.attributes?.promptOnly === true ||
      (!isolateNormal && remainingNotify.some((entry) => entry.attributes?.promptOnly !== true));
    this.normal = normalHead === undefined ? this.normal : this.normal.slice(1);
    this.notifyEntries = remainingNotify;
    const reminders = promptOnly ? [] : this.drainReminders();
    if (normalHead !== undefined) this.onQueueChange();
    return {
      kind,
      pending: [
        { kind, message: head },
        ...reminders.map((message) => ({ kind: 'remind' as const, message })),
      ],
      promptOnly,
    };
  }

  drainReminders(): RemindMessage[] {
    const messages = this.reminders;
    this.reminders = [];
    return messages;
  }

  clearReminders(): void {
    this.reminders = [];
  }
}

type PendingTurnItem = TurnMessage & { readonly injected?: true };

type LoopActorState =
  | { readonly status: 'idle'; readonly pendingContinue?: { readonly force: boolean } }
  | {
      readonly status: 'running';
      readonly machine: Turn;
      pending: PendingTurnItem[];
      announced: boolean;
      starting: boolean;
      startBlocked: boolean;
      cancelledBeforeStart: boolean;
      origin?: PromptOrigin;
      promptId?: string;
      promptIds: readonly string[];
      readonly completion?: Deferred<TurnOutcome>;
      abortListener?: Disposable;
      continueAfterAbort?: boolean;
      bypassMaxSteps: boolean;
      bypassStep?: number;
    }
  | { readonly status: 'resetting' };

type RunningTurn = Extract<LoopActorState, { status: 'running' }>;
type LoopControl = ActorControl<LoopActorState, LoopEmitted>;

interface ActiveToolBatch extends TurnToolBatch {
  readonly results: (TurnToolCallResult | undefined)[];
  nextCallIndex: number;
  stopTurn: boolean;
  skipBatch: boolean;
  failure?: unknown;
  resolve(result: TurnToolBatchResult): void;
}

const DEFAULT_QUIESCE_CLOSE_TIMEOUT_MS = 3_000;

function turnOf(state: LoopActorState): RunningTurn | undefined {
  return state.status === 'running' ? state : undefined;
}

class LoopActor implements Loop {
  readonly executor: LoopToolExecutor;
  readonly policy: PolicyRegistry;
  readonly waitForTasks: WaitForTasks;
  readonly requester: FullLoopLlmRequester;

  private readonly hook: Partial<LoopHooks>;
  private readonly turnHooks = createTurnHookRegistry();
  private readonly turnRuntime: TurnRuntime;
  private readonly projection = loopProjection();
  private readonly actor: Actor<LoopActorState, LoopEmitted>;
  private mailbox: LoopMailbox;
  private readonly toolContext?: CreateLoopOptions['toolContext'];
  private readonly decorateTurnRequester?: CreateLoopOptions['decorateTurnRequester'];
  private readonly llmObserver?: LoopLlmRunObserver;
  private readonly completionFactory?: CreateLoopOptions['completionMessage'];
  private readonly shouldQueueTaskNotification?: CreateLoopOptions['shouldQueueTaskNotification'];
  private readonly hasRunningBackgroundTasks?: CreateLoopOptions['hasRunningBackgroundTasks'];
  private readonly abortGraceMs: number;
  private readonly onListenerError?: CreateLoopOptions['onListenerError'];
  private held = true;
  private durable: LoopRecordState;
  private readonly tools = new Map<string, LiveTool>();
  private toolBatch: ActiveToolBatch | undefined;
  private completedToolBatch: { readonly turnId: number; readonly step: number; readonly result: TurnToolBatchResult } | undefined;
  private requesterTemplate: LoopRequester | undefined;
  private revision = 0;
  private seq = 0;
  private readonly completionWaiters = new Set<() => void>();
  private readonly detachedCloseWaiters = new Set<() => void>();
  private closeFailure: { readonly error: unknown } | undefined;
  private completionHandoff = false;
  private activeHold: LoopHold | undefined;
  private readonly gates = new Set<LoopGate>();
  private quiescingForClose = false;
  private quiesceAndClosePromise: Promise<void> | undefined;
  private parkedNormal = false;
  private readonly queueListeners = new Set<() => void>();

  constructor(options: CreateLoopOptions) {
    const input = options.input ?? {};
    const invalid = inputError(input);
    if (invalid !== undefined) throw new TypeError(invalid);
    this.revision = input.historyRevision ?? 0;
    const unfinished = input.unfinished;
    const profile = input.profile ?? {};
    this.durable = {
      ...this.projection.initial(),
      profile: cloneProfile(profile),
      messages: [...(input.messages ?? [])],
      nextTurnId: Math.max(input.nextTurnId ?? 0, unfinished === undefined ? 0 : unfinished.turnId + 1),
      ...(unfinished === undefined ? {} : { unfinished: { ...unfinished } }),
    };
    this.mailbox = new LoopMailbox(
      input.inbox,
      (event) => this.record(event),
      () => this.notifyQueueChanged(),
    );
    this.restoreUnconsumedTrigger();
    this.requesterTemplate = options.requester;
    this.executor = options.executor;
    this.toolContext = options.toolContext;
    this.decorateTurnRequester = options.decorateTurnRequester;
    this.llmObserver = options.llmObserver;
    this.completionFactory = options.completionMessage;
    this.shouldQueueTaskNotification = options.shouldQueueTaskNotification;
    this.hasRunningBackgroundTasks = options.hasRunningBackgroundTasks;
    this.abortGraceMs = options.abortGraceMs ?? 6_000;
    this.onListenerError = options.onListenerError;
    this.hook = options.hook ?? {};
    this.policy = createPolicyRegistry();
    this.requester = createLoopRequester(
      () => {
        const base = this.requesterTemplate;
        if (!isFullLoopRequester(base)) throw new Error('loop has no full core requester');
        return base;
      },
      () => pairedRequestMessages(this.durable.messages),
      () => this.durable.profile,
      () => this.policy.asPolicy(),
    );
    this.waitForTasks = createWaitForTasks(() =>
      Array.from(this.tools.values()).filter((slot) => slot.detached && !slot.done),
    );
    this.actor = createActor<LoopActorState, LoopEmitted>({
      initial: { status: 'idle' },
      onListenerError: (error, event) => this.reportError(error, event),
      onEmit: (event) => {
        this.durable = this.projection.reduce(this.durable, {
          seq: this.seq,
          time: 0,
          event: event as LoopRecord,
        });
        this.seq += 1;
        if (event.type === 'context.settled' && event.reason !== 'append') this.revision += 1;
      },
      onSchedule: (ctrl) => {
        if (ctrl.state.status !== 'idle' || this.hasPendingCompletions || !this.schedulingAllowed()) return;
        if (ctrl.state.pendingContinue !== undefined) {
          const { force } = ctrl.state.pendingContinue;
          ctrl.setState({ status: 'idle' });
          this.continueTurn(ctrl, force);
          return;
        }
        this.schedule(ctrl);
      },
      onClose: (ctrl) => this.closeRuntime(ctrl),
      isIdle: (state) => state.status === 'idle' && !this.hasPendingCompletions && !this.canSchedule(state),
    });
    this.turnHooks.registerTurnHooks({
      starting: (event, ctx) => this.actor.act(() => this.ownerStarting(event, ctx)),
      requesting: (event, ctx) => this.actor.act(() => this.ownerRequesting(event, ctx)),
      continuing: (event) => this.actor.act(() => this.ownerContinuing(event)),
      ending: (event, ctx) => this.actor.act(() => this.ownerEnding(event, ctx)),
    });
    const rootSignal = this.actor.act((ctrl) => ctrl.rootSignal);
    this.turnRuntime = {
      requester: () => {
        const template = this.requesterTemplate;
        const requester = (template as LoopLlmRequester | undefined)?.snapshot?.() ?? template;
        return isFullLoopRequester(requester)
          ? (this.decorateTurnRequester?.(requester) ?? requester)
          : requester;
      },
      llmObserver: this.llmObserver,
      policy: this.policy,
      executeBatch: (batch) => this.actor.act(() => this.executeToolBatch(batch)),
      abortBatch: (batch, reason, options) => this.actor.act(() => this.abortToolBatch(batch, reason, options)),
      hooks: this.turnHooks.hook,
      extensions: this.hook,
      read: () => ({ messages: this.durable.messages, profile: this.durable.profile }),
      requestMessages: () => pairedRequestMessages(this.durable.messages),
      readRevision: () => this.revision,
      onStepRewritten: (messages, reason, rewrittenFrom, snapshotMessages, snapshotRevision) => {
        const isFresh =
          rewrittenFrom !== undefined
            ? this.durable.messages === rewrittenFrom
            : this.revision === snapshotRevision && this.durable.messages === snapshotMessages;
        if (isFresh) {
          this.record({ type: 'context.settled', messages: [...messages], reason });
        }
      },
      shouldContinueSteer: (turnId) => this.turn?.machine.id === turnId,
      resolveStepEnding: (turn, step, draft) => this.resolveStepEnding(turn, step, draft),
      retractIfUnannounced: (turnId, outcome) => this.retractTurn(turnId, outcome),
      emit: (event) => {
        const live = this.turn;
        if (live !== undefined && 'turnId' in event && live.machine.id === event.turnId) {
          if (event.type === 'turn.ended') {
            const stateOutcome = live.machine.state.outcome;
            const outcome: TurnOutcome = event.outcome.type !== 'aborted' && stateOutcome?.type === 'aborted'
              ? stateOutcome
              : event.outcome;
            if (!live.announced && live.machine.state.kind !== 'resume') {
              this.announceTurn(live, false);
            }
            const held = outcome.type === 'aborted' && live.continueAfterAbort === true ? false : this.held;
            const continuation = this.resolveContinuation(held);
            const stopReason = live.machine.state.promptOnly ? 'prompt_only' : event.stopReason;
            const durationMs = live.machine.state.promptOnly ? 0 : event.durationMs;
            const requestId = live.machine.state.promptOnly || outcome.type === 'aborted' ? undefined : event.requestId;
            this.finishTurn(live, outcome, {
              ...event,
              outcome,
              ...(live.promptId === undefined ? {} : { promptId: live.promptId }),
              promptIds: live.promptIds,
              ...(live.origin === undefined ? {} : { origin: live.origin }),
              ...(durationMs === undefined ? {} : { durationMs }),
              ...(stopReason === undefined ? {} : { stopReason }),
              requestId,
              ...(continuation === undefined ? {} : { continuation }),
            });
            return;
          }
        }
        this.record(event);
      },
      transition: (run) => this.transition(run),
      report: (point, event, reports, notify) => {
        if (this.turn?.machine.id === event.turnId) {
          this.report(point, this.turn, event.step, reports, notify);
        }
      },
      peekInput: (turnId) => {
        const turn = this.turn;
        if (turn?.machine.id !== turnId) return undefined;
        return turn.pending[0];
      },
      queueInput: (turnId, items, at) => {
        const turn = this.turn;
        if (turn?.machine.id !== turnId || items.length === 0) return;
        turn.pending = at === 'head' ? [...items, ...turn.pending] : [...turn.pending, ...items];
      },
      committed: (turnId, item) => {
        const turn = this.turn;
        if (turn?.machine.id !== turnId) return;
        turn.pending = turn.pending.filter((pending) => pending !== item);
      },
      signal: rootSignal,
      abortGraceMs: this.abortGraceMs,
    };
  }

  private get turn(): RunningTurn | undefined {
    return turnOf(this.actor.state);
  }

  private get phase(): 'idle' | 'running' | 'closed' {
    if (this.actor.closing || this.actor.closed) return 'closed';
    return this.actor.state.status === 'running' ? 'running' : 'idle';
  }

  private get resetting(): boolean {
    return this.actor.state.status === 'resetting';
  }

  get state(): LoopState {
    const { profile, messages, nextTurnId, unfinished, danglingToolCallIds } = this.durable;
    const live = this.turn;
    const current: LoopTurn | undefined = live !== undefined
      ? {
          id: live.machine.state.id,
          trigger: live.machine.state.trigger,
          step: live.machine.state.step,
          bypassMaxSteps: live.bypassMaxSteps,
          ...(live.bypassStep === undefined ? {} : { bypassStep: live.bypassStep }),
        }
      : unfinished === undefined
        ? undefined
        : {
            id: unfinished.turnId,
            trigger: unfinished.trigger,
            step: unfinished.step,
            bypassMaxSteps: false,
          };
    return {
      status: this.phase === 'running' ? 'running' : unfinished !== undefined ? 'interrupted' : 'idle',
      held: this.held,
      resetting: this.resetting,
      hold: this.activeHold?.kind,
      gated: this.gates.size > 0,
      quiescing: this.quiescingForClose,
      hasPendingWork: this.hasPendingWork(this.actor.state),
      inbox: this.mailbox.snapshot,
      profile,
      messages,
      nextTurnId,
      danglingToolCallIds,
      completionPending: this.hasPendingCompletions,
      ...(current === undefined ? {} : { turn: current }),
      calls: Array.from(this.tools.values(), (slot) => ({
        toolCall: slot.toolCall,
        turnId: slot.turnId,
        detached: slot.detached,
      })),
    };
  }

  get historyRevision(): number {
    return this.revision;
  }

  get baseRequester(): LoopRequester | undefined {
    return this.requesterTemplate;
  }

  operation<T>(create: (runtime: LoopRequestRuntime) => T): T {
    return create({
      historyRevision: () => this.revision,
    });
  }

  private open(): boolean {
    return this.phase !== 'closed';
  }

  private check(command: LoopCommand): void {
    const reason = commandError(command);
    if (reason !== undefined) throw new TypeError(reason);
  }

  private record<E extends LoopEmitted>(event: E): E {
    if (this.actor.closed) return event;
    return this.actor.act((ctrl) => ctrl.emit(event));
  }

  private transition<T>(run: () => T): T {
    return this.actor.act(() => run());
  }

  private reportError(error: unknown, event: LoopEmitted | undefined): void {
    if (this.onListenerError !== undefined) {
      try {
        this.onListenerError(error, event);
        return;
      } catch (handlerError) {
        log.warn({ err: error, handlerError, eventType: event?.type }, 'loop listener error handler failed');
        return;
      }
    }
    log.warn({ err: error, eventType: event?.type }, 'loop listener failed');
  }

  private notifyQueueChanged(): void {
    for (const listener of Array.from(this.queueListeners)) {
      try {
        listener();
      } catch (error) {
        this.reportError(error, undefined);
      }
    }
  }

  private get hasPendingCompletions(): boolean {
    for (const slot of this.tools.values()) {
      if (slot.completionPending === true) return true;
    }
    return false;
  }

  private get hasActiveBackgroundTasks(): boolean {
    if (this.hasRunningBackgroundTasks?.() === true) return true;
    for (const slot of this.tools.values()) {
      if (slot.detached && !slot.done) return true;
    }
    return false;
  }

  private get hasDetachedTools(): boolean {
    for (const slot of this.tools.values()) {
      if (slot.detached) return true;
    }
    return false;
  }

  private schedulingAllowed(): boolean {
    return this.activeHold?.kind !== 'quiescence' && this.gates.size === 0 && !this.quiescingForClose;
  }

  private hasPendingWork(state: LoopActorState): boolean {
    if (!this.open()) return false;
    if (state.status !== 'idle' || state.pendingContinue !== undefined) return true;
    if (this.durable.unfinished !== undefined || this.hasPendingCompletions || this.completionHandoff) {
      return true;
    }
    if (this.mailbox.hasTrigger) return true;
    return !this.held && this.mailbox.hasReminders;
  }

  private resolveContinuation(held: boolean): TurnContinuation | undefined {
    if (!this.open()) return undefined;
    if (this.hasFollowUpTurn(held)) return 'turn';
    return this.hasActiveBackgroundTasks ? 'background' : 'none';
  }

  private hasFollowUpTurn(held: boolean): boolean {
    if (!held && this.mailbox.hasTrigger) return true;
    for (const slot of this.tools.values()) {
      if (
        slot.completionPending === true &&
        (this.shouldQueueTaskNotification?.(slot.handler.taskId) ?? true)
      ) {
        return true;
      }
    }
    return false;
  }

  private canSchedule(state: LoopActorState): boolean {
    return (
      this.open() &&
      state.status === 'idle' &&
      state.pendingContinue === undefined &&
      this.schedulingAllowed() &&
      !this.held &&
      !this.hasPendingCompletions &&
      (this.mailbox.hasTrigger || this.mailbox.hasReminders)
    );
  }

  private schedule(ctrl: LoopControl): boolean {
    if (!this.canSchedule(ctrl.state)) return false;
    const isolateNormal = this.parkedNormal && this.mailbox.hasNormal;
    this.parkedNormal = false;
    const next = this.mailbox.hasTrigger ? this.mailbox.take(isolateNormal) : undefined;
    this.closeUnfinished(next !== undefined);
    if (next === undefined) {
      this.drainRemindersToHistory();
      return true;
    }
    const bypass = next.pending.some((item) => item.kind !== 'remind' && item.message.attributes?.bypassMaxSteps === true);
    this.activate(ctrl, {
      id: this.durable.nextTurnId,
      kind: 'prompt',
      trigger: next.kind,
      initialPending: next.pending,
      promptOnly: next.promptOnly,
      bypassMaxSteps: bypass,
      ...(bypass ? { bypassStep: 2 } : {}),
      step: 0,
    });
    return true;
  }

  private activate(
    ctrl: LoopControl,
    input: TurnInput,
    completion?: Deferred<TurnOutcome>,
  ): RunningTurn | undefined {
    if (ctrl.state.status !== 'idle' || this.turn !== undefined) return undefined;
    const isResume = input.kind === 'resume';
    const machine = createTurn(input, this.turnRuntime);
    const turn: RunningTurn = {
      status: 'running',
      machine,
      pending: [...input.initialPending],
      announced: false,
      starting: !isResume,
      startBlocked: false,
      cancelledBeforeStart: false,
      promptIds: [],
      completion,
      bypassMaxSteps: input.bypassMaxSteps,
      ...(input.bypassStep === undefined ? {} : { bypassStep: input.bypassStep }),
    };
    this.held = false;
    ctrl.setState(turn);
    if (isResume) {
      this.announceTurn(turn, false);
    }
    ctrl.defer(() => {
      if (this.isCurrent(turn)) turn.machine.start();
    });
    return turn;
  }

  private releaseIntake(): void {
    if (!this.resetting) this.held = false;
  }

  private abortRequest(): void {
    this.turn?.machine.interrupt(STEERED);
  }

  submit(message: UserMessage): LoopAck<'prompt.submitted'> | undefined {
    const normalized = normalizeUserMessage(message);
    this.check({ type: 'input.submit', message: normalized });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const ack = this.mailbox.submit(normalized);
      if (!this.schedulingAllowed()) this.parkedNormal = true;
      this.releaseIntake();
      return ack;
    });
  }

  notify(message: UserMessage): LoopAck<'prompt.notified'> | undefined {
    const normalized = normalizeUserMessage(message);
    this.check({ type: 'input.notify', message: normalized });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const ack = this.mailbox.notify(normalized);
      this.releaseIntake();
      return ack;
    });
  }

  notifyScoped(message: UserMessage): LoopAck<'prompt.notified'> | undefined {
    const normalized = normalizeUserMessage(message);
    this.check({ type: 'input.notify', message: normalized });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const ack = this.mailbox.notify(normalized);
      const turn = this.turn;
      if (turn !== undefined && turn.machine.state.outcome === undefined && turn.machine.state.phase === 'ending') {
        this.adoptNotify(turn);
      } else {
        this.releaseIntake();
      }
      return ack;
    });
  }

  recordNotification(message: UserMessage): LoopAck<'prompt.notified'> | undefined {
    const normalized = normalizeUserMessage({
      ...message,
      attributes: { ...message.attributes, promptOnly: true },
    });
    this.check({ type: 'input.notify', message: normalized });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const ack = this.mailbox.notify(normalized);
      this.held = true;
      return ack;
    });
  }

  remind(...messages: readonly RemindMessage[]): LoopAck<'prompt.reminded'> | undefined {
    for (const message of messages) this.check({ type: 'input.remind', message });
    if (!this.open() || messages.length === 0) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      return this.mailbox.remind(messages);
    });
  }

  steer(promptIds: readonly string[], merged?: UserMessage): LoopAck<'prompt.steered'> | undefined {
    this.check({ type: 'input.steer', promptIds });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const ack = this.mailbox.steer(promptIds, merged);
      if ((ack.messages?.length ?? 0) > 0) {
        const steerable = this.canSteerInTurn();
        if (steerable) this.adoptSteered();
        else this.mailbox.queue(this.mailbox.takeSteered());
        this.releaseIntake();
        if (steerable) this.abortRequest();
      }
      return ack;
    });
  }

  sendNow(message: UserMessage): LoopAck<'prompt.notified'> | undefined;
  sendNow(promptIds: readonly string[]): void;
  sendNow(input: UserMessage | readonly string[]): LoopAck<'prompt.notified'> | undefined | void {
    const message = Array.isArray(input) ? undefined : input as UserMessage;
    if (message !== undefined) {
      const normalized = normalizeUserMessage(message);
      this.check({ type: 'input.notify', message: normalized });
      if (!this.open()) return undefined;
      return this.actor.act(() => {
        if (!this.open()) return undefined;
        const ack = this.mailbox.notify(normalized);
        const turn = this.turn;
        const steerable = this.canSteerInTurn();
        if (steerable && turn !== undefined) this.adoptNotify(turn);
        this.releaseIntake();
        if (steerable) this.abortRequest();
        return ack;
      });
    }
    this.sendNowQueued(input as readonly string[]);
  }

  sendNowQueued(promptIds: readonly string[]): void {
    this.check({ type: 'input.steer', promptIds });
    if (!this.open()) return;
    this.actor.act(() => {
      if (!this.open()) return;
      const ids = new Set(promptIds);
      if (ids.size !== promptIds.length) return;
      const inbox = this.mailbox.snapshot;
      const normal = new Set(inbox.normal.map((item) => item.attributes?.promptId));
      const notify = new Set(inbox.notify.map((item) => item.attributes?.promptId));
      if (![...ids].every((id) => normal.has(id) || notify.has(id))) return;
      const pending = promptIds.filter((id) => normal.has(id));
      if (pending.length > 0) this.mailbox.steer(pending);
      const steerable = this.canSteerInTurn();
      if (steerable) this.adoptSteered();
      else this.mailbox.queue(this.mailbox.takeSteered());
      this.releaseIntake();
      if (steerable) this.abortRequest();
    });
  }

  private canSteerInTurn(): boolean {
    const turn = this.turn;
    return turn !== undefined && turn.machine.state.outcome === undefined;
  }

  private adoptSteered(): void {
    const steered = this.mailbox.takeSteered();
    if (steered.length === 0) return;
    const turn = this.turn;
    if (turn === undefined) {
      this.mailbox.queue(steered);
      return;
    }
    turn.pending.push(...steered.map((message) => ({ kind: 'notify' as const, message, injected: true as const })));
  }

  private adoptNotify(turn: RunningTurn): void {
    const pending = this.mailbox.takeNotify();
    if (pending.length === 0) return;
    turn.pending.push(...pending.map((message) => ({ kind: 'notify' as const, message, injected: true as const })));
  }

  moveQueued(promptId: string, beforePromptId?: string): boolean {
    this.check({ type: 'input.move_queued', promptId, beforePromptId });
    if (!this.open()) return false;
    return this.actor.act(() => {
      if (!this.open()) return false;
      return this.mailbox.move(promptId, beforePromptId);
    });
  }

  onDidChangeQueue(listener: () => void): () => void {
    this.queueListeners.add(listener);
    return () => {
      this.queueListeners.delete(listener);
    };
  }

  cancel(promptId: string): LoopAck<'prompt.canceled'> | undefined {
    this.check({ type: 'input.cancel', promptId });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const turn = this.turn;
      if (
        turn !== undefined &&
        turn.pending.some(
          (item) => item.injected === true && item.kind !== 'remind' && promptIdOfMessage(item.message) === promptId,
        )
      ) {
        turn.pending = turn.pending.filter(
          (item) => item.injected !== true || item.kind === 'remind' || promptIdOfMessage(item.message) !== promptId,
        );
        const ack: LoopAck<'prompt.canceled'> = { type: 'prompt.canceled', promptId, canceled: true };
        this.record(ack);
        return ack;
      }
      return this.mailbox.cancel(promptId);
    });
  }

  cancelStarting(promptId: string, reason?: unknown): LoopAck<'prompt.canceled'> | undefined {
    this.check({ type: 'input.cancel', promptId });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const missed: LoopAck<'prompt.canceled'> = { type: 'prompt.canceled', promptId, canceled: false };
      const turn = this.turn;
      if (turn === undefined || turn.announced || turn.machine.state.kind === 'resume') return missed;
      if (!turn.pending.some((item) => item.kind !== 'remind' && promptIdOfMessage(item.message) === promptId)) {
        return missed;
      }
      turn.cancelledBeforeStart = true;
      turn.pending = turn.pending.filter(
        (item) => item.kind === 'remind' || promptIdOfMessage(item.message) !== promptId,
      );
      const ack: LoopAck<'prompt.canceled'> = {
        type: 'prompt.canceled',
        promptId,
        canceled: true,
        startingTurnId: turn.machine.id,
      };
      this.record(ack);
      this.requestAbort(turn, reason, !this.held, true);
      return ack;
    });
  }

  private withdrawUncommittedInputs(turn: RunningTurn, userOnly: boolean): boolean {
    if (turn.machine.state.kind === 'resume') return false;
    const startingTurnId = turn.announced ? undefined : turn.machine.id;
    const rest: PendingTurnItem[] = [];
    let withdrew = false;
    for (const item of turn.pending) {
      const promptId = item.kind === 'remind' ? undefined : promptIdOfMessage(item.message);
      const originKind = item.message.attributes?.origin?.kind;
      const nonUser = (turn.announced || item.kind === 'notify') && originKind !== undefined && originKind !== 'user';
      if (promptId === undefined || (userOnly && (nonUser || item.injected === true))) {
        rest.push(item);
        continue;
      }
      withdrew = true;
      if (startingTurnId !== undefined) turn.cancelledBeforeStart = true;
      this.record({
        type: 'prompt.canceled',
        promptId,
        canceled: true,
        ...(startingTurnId === undefined ? {} : { startingTurnId }),
      });
    }
    if (!withdrew) return false;
    turn.pending = rest;
    return true;
  }

  start(): void {
    if (!this.open()) return;
    this.actor.act(() => {
      if (!this.open()) return;
      this.releaseIntake();
    });
  }

  resume(): void {
    if (this.durable.unfinished === undefined || !isResumable(this.durable)) return;
    this.continue();
  }

  continue(options?: { readonly force?: boolean }): void {
    if (!this.open()) return;
    const force = options?.force === true;
    this.actor.act((ctrl) => {
      ctrl.defer((nextCtrl) => {
        if (!this.open() || nextCtrl.state.status !== 'idle' || !this.schedulingAllowed()) return;
        this.drainDetachedCompletions();
        if (this.hasPendingCompletions) {
          nextCtrl.setState({ status: 'idle', pendingContinue: { force } });
          return;
        }
        this.continueTurn(nextCtrl, force);
      });
    });
  }

  abort(reason?: unknown, options?: { readonly continue?: boolean }): void {
    if (!this.open()) return;
    const continueAfterAbort = options?.continue === true;
    this.actor.act((ctrl) => {
      ctrl.defer(() => {
        if (!this.open()) return;
        this.requestAbort(this.turn, reason, continueAfterAbort);
      });
    });
  }

  abortTool(toolCallId: string, reason?: unknown): void {
    this.check({ type: 'input.abort_tool', toolCallId });
    if (!this.open()) return;
    this.actor.act((ctrl) => {
      ctrl.defer(() => this.abortToolCall(toolCallId, reason));
    });
  }

  detachTool(toolCallId: string, text?: string, completion?: ToolCompletionFactory): void {
    this.check({ type: 'input.detach_tool', toolCallId });
    if (!this.open()) return;
    this.actor.act((ctrl) => {
      if (!this.open()) return;
      for (const slot of Array.from(this.tools.values())) {
        if (slot.toolCall.id === toolCallId && !slot.detached) {
          slot.completion = completion;
          const acknowledgement = text ?? `moved to background by the user: ${slot.toolCall.name} (tool_call_id=${toolCallId})`;
          const response = slot.handler.detach(acknowledgement, {
            content: [{ type: 'text', text: acknowledgement }],
          });
          if (response !== undefined) ctrl.defer(() => this.respondToTool(slot, response));
        }
      }
    });
  }

  async reset(prepare: () => Promise<LoopInput>): Promise<void> {
    if (!this.open() || this.actor.state.status !== 'idle') {
      throw new Error('Loop reset requires an idle open loop');
    }
    const previousHeld = this.held;
    const liveToolCallIds = new Set(
      Array.from(this.tools.values()).filter((slot) => slot.detached).map((slot) => slot.toolCall.id),
    );
    this.actor.act((ctrl) => {
      this.held = true;
      ctrl.setState({ status: 'resetting' });
    });
    if (!this.open()) return;
    try {
      const input = await prepare();
      if (!this.open()) return;
      this.actor.act((ctrl) => {
        if (!this.open() || ctrl.state.status !== 'resetting') return;
        const invalid = inputError(input);
        if (invalid !== undefined) throw new TypeError(invalid);
        const live = this.mailbox.snapshot;
        const restored = input.inbox ?? {};
        const normal = mergeResetEntries(live.normal, restored.normal ?? [], liveToolCallIds);
        const notify = mergeResetEntries(live.notify, restored.notify ?? [], liveToolCallIds);
        const remind = mergeResetEntries(live.remind, restored.remind ?? [], liveToolCallIds);
        const unfinished = input.unfinished;
        const profile = input.profile ?? this.durable.profile;
        const nextTurnId = Math.max(
          this.durable.nextTurnId,
          input.nextTurnId ?? 0,
          unfinished === undefined ? 0 : unfinished.turnId + 1,
        );
        const revision = Math.max(this.revision, input.historyRevision ?? 0);
        this.durable = {
          ...this.projection.initial(),
          profile: cloneProfile(profile),
          messages: [...(input.messages ?? [])],
          nextTurnId,
          ...(unfinished === undefined ? {} : { unfinished: { ...unfinished } }),
        };
        this.revision = revision;
        const previousNormal = this.mailbox.snapshot.normal;
        this.mailbox = new LoopMailbox(
          { normal, notify, remind },
          (event) => this.record(event),
          () => this.notifyQueueChanged(),
        );
        this.restoreUnconsumedTrigger();
        this.toolBatch = undefined;
        this.completedToolBatch = undefined;
        this.completionHandoff = false;
        this.held = true;
        ctrl.setState({ status: 'idle' });
        const normalChanged =
          previousNormal.length !== normal.length ||
          previousNormal.some((item, index) => item !== normal[index]);
        if (normalChanged) this.notifyQueueChanged();
      });
    } catch (error) {
      if (this.open()) {
        this.actor.act((ctrl) => {
          if (!this.open() || ctrl.state.status !== 'resetting') return;
          this.held = previousHeld;
          ctrl.setState({ status: 'idle' });
        });
      }
      throw error;
    }
  }

  setRequester(requester: LoopRequester | undefined): void {
    if (!this.open()) return;
    this.actor.act(() => {
      if (!this.open()) return;
      this.requesterTemplate = requester;
    });
  }

  setContext(
    messages: Message[],
    reason?: string,
    checkpoint?: ContextCheckpoint,
  ): LoopAck<'context.settled' | 'context.rejected'> | undefined {
    this.check({ type: 'input.set_context', messages, checkpoint });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const fields = {
        messages,
        reason,
        ...(checkpoint?.keepFrom === undefined ? {} : { keepFrom: checkpoint.keepFrom }),
        ...(checkpoint?.fields === undefined ? {} : { fields: checkpoint.fields }),
      };
      if (!this.editable() && reason !== 'compaction' && reason !== 'clear' && reason !== 'context.clear') {
        return this.record({ type: 'context.rejected', ...fields });
      }
      if (reason === 'compaction') this.mailbox.clearReminders();
      return this.record({ type: 'context.settled', ...fields });
    });
  }

  private editable(): boolean {
    if (this.phase === 'running') {
      const phase = this.turn?.machine.state.phase;
      return phase === 'ending' || phase === 'stepStarting';
    }
    return this.phase === 'idle' && this.durable.unfinished === undefined;
  }

  setSystemPrompt(systemPrompt: string): LoopAck<'system_prompt.settled'> | undefined {
    this.check({ type: 'input.set_system_prompt', systemPrompt });
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      return this.record({ type: 'system_prompt.settled', systemPrompt });
    });
  }

  seedProfile(profile: LoopProfile): void {
    const invalid = inputError({ profile });
    if (invalid !== undefined) throw new TypeError(invalid);
    if (!this.open()) return;
    this.actor.act((ctrl) => {
      if (!this.open()) return;
      if (ctrl.state.status !== 'idle') {
        throw new Error('Loop seedProfile requires an idle open loop');
      }
      this.durable = {
        ...this.durable,
        profile: cloneProfile(profile),
      };
    });
  }

  subscribe(listener: (event: LoopEmitted) => void): () => void {
    return this.actor.subscribe(listener);
  }

  wait<T extends LoopEmitted['type']>(type: T, opts?: WaitOpts<LoopAck<T>>): Promise<LoopAck<T>> {
    return this.actor.wait(type, opts);
  }

  runTurn(message: UserMessage, opts?: { readonly signal?: AbortSignal }): Promise<TurnOutcome> {
    const signal = opts?.signal;
    if (signal?.aborted) return Promise.resolve({ type: 'aborted', reason: signal.reason });
    try {
      this.check({ type: 'input.run_turn', message });
      if (!this.open() || this.actor.state.status !== 'idle' || !this.schedulingAllowed()) {
        return Promise.reject(new Error('runTurn is only accepted while idle'));
      }
      return this.actor.act((ctrl) => {
        if (!this.open() || ctrl.state.status !== 'idle' || !this.schedulingAllowed()) {
          throw new Error('runTurn is only accepted while idle');
        }
        const completion = deferred<TurnOutcome>();
        this.closeUnfinished(true);
        this.record({ type: 'prompt.submitted', message });
        const bypass = message.attributes?.bypassMaxSteps === true;
        const turn = this.activate(
          ctrl,
          {
            id: this.durable.nextTurnId,
            kind: 'prompt',
            trigger: 'normal',
            initialPending: [
              { kind: 'normal', message },
              ...this.mailbox.drainReminders().map((reminder) => ({ kind: 'remind' as const, message: reminder })),
            ],
            promptOnly: false,
            bypassMaxSteps: bypass,
            ...(bypass ? { bypassStep: 2 } : {}),
            step: 0,
          },
          completion,
        )!;
        if (signal !== undefined) {
          turn.abortListener = onAbort(signal, this.actor.bind(() => {
            if (this.turn !== turn || !this.open()) return;
            this.requestAbort(turn, signal.reason, false);
          }));
        }
        return completion.promise;
      });
    } catch (error) {
      return Promise.reject(error);
    }
  }

  waitForIdle(): Promise<void> {
    return this.actor.waitForIdle();
  }

  close(): Promise<void> {
    return this.actor.close();
  }

  tryAcquireHold(kind: LoopHoldKind): LoopHold | undefined {
    if (!this.open() || this.quiescingForClose) return undefined;
    return this.actor.act(() => {
      if (!this.open() || this.quiescingForClose || this.activeHold !== undefined) return undefined;
      if (kind === 'quiescence' && !this.quiescent()) return undefined;
      const hold: LoopHold = {
        kind,
        dispose: () => this.releaseHold(hold),
      };
      this.activeHold = hold;
      this.notifyQueueChanged();
      return hold;
    });
  }

  private quiescent(): boolean {
    const state = this.actor.state;
    if (state.status !== 'idle' || state.pendingContinue !== undefined) return false;
    if (this.durable.unfinished !== undefined || this.hasPendingCompletions || this.completionHandoff) {
      return false;
    }
    if (this.mailbox.hasNormal || (!this.held && this.mailbox.hasNotify)) return false;
    if (!this.held && this.mailbox.hasReminders) this.drainRemindersToHistory();
    return !this.canSchedule(state);
  }

  private releaseHold(hold: LoopHold): void {
    if (this.activeHold !== hold) return;
    if (this.actor.closed) {
      this.activeHold = undefined;
      return;
    }
    this.actor.act(() => {
      if (this.activeHold !== hold) return;
      this.activeHold = undefined;
      this.notifyQueueChanged();
    });
  }

  acquireGate(): LoopGate | undefined {
    if (!this.open()) return undefined;
    return this.actor.act(() => {
      if (!this.open()) return undefined;
      const gate: LoopGate = {
        dispose: () => {
          if (!this.gates.delete(gate) || this.actor.closed) return;
          this.actor.act(() => undefined);
        },
      };
      this.gates.add(gate);
      return gate;
    });
  }

  quiesceAndClose(options: QuiesceAndCloseOptions = {}): Promise<void> {
    this.quiesceAndClosePromise ??= this.runQuiesceAndClose(options);
    return this.quiesceAndClosePromise;
  }

  private async runQuiesceAndClose(options: QuiesceAndCloseOptions): Promise<void> {
    if (!this.open()) {
      await this.close();
      return;
    }
    const reason = options.reason ?? CLOSED;
    this.actor.act(() => {
      if (!this.open()) return;
      this.quiescingForClose = true;
      const turn = this.turn;
      if (turn !== undefined) this.requestAbort(turn, reason, false);
      this.mailbox.cancelAll();
    });
    const timeoutMs = Math.max(0, options.timeoutMs ?? DEFAULT_QUIESCE_CLOSE_TIMEOUT_MS);
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([
        this.actor.waitForIdle(),
        new Promise<void>((resolve) => {
          timer = setTimeout(resolve, timeoutMs);
        }),
      ]);
    } finally {
      if (timer !== undefined) clearTimeout(timer);
    }
    if (this.open()) {
      this.actor.act(() => {
        if (this.open()) this.mailbox.cancelAll();
      });
    }
    this.flushReminders();
    await this.close();
  }

  private isCurrent(turn: RunningTurn): boolean {
    return this.turn === turn && this.phase === 'running';
  }

  private announceTurn(turn: RunningTurn, blocked: boolean): void {
    if (turn.announced || turn.cancelledBeforeStart) return;
    turn.announced = true;
    const state = turn.machine.state;
    if (state.kind === 'resume') {
      const message = this.fallbackUserMessage();
      const origin = message?.attributes?.origin;
      const promptId = promptIdOfMessage(message);
      const promptIds = promptId === undefined ? [] : [promptId];
      turn.origin = origin;
      turn.promptId = promptId;
      turn.promptIds = promptIds;
      this.record({
        type: 'turn.resumed',
        turnId: state.id,
        step: state.step,
        trigger: state.trigger,
        ...(message === undefined ? {} : { message }),
        ...(origin === undefined ? {} : { origin }),
        ...(promptId === undefined ? {} : { promptId }),
        promptIds,
      });
      return;
    }
    const nonRemind = turn.pending.filter(
      (item): item is Extract<PendingTurnItem, { kind: 'normal' | 'notify' }> => item.kind !== 'remind',
    );
    const itemMessage = nonRemind[0]?.message;
    const fallback = state.trigger === 'continue' ? this.fallbackUserMessage() : undefined;
    const message = itemMessage ?? fallback;
    const origin = message?.attributes?.origin;
    const promptId = promptIdOfMessage(message);
    const itemPromptIds = nonRemind.flatMap((item) => {
      const id = promptIdOfMessage(item.message);
      return id === undefined ? [] : [id];
    });
    const promptIds = itemMessage !== undefined
      ? itemPromptIds
      : promptId === undefined ? [] : [promptId];
    turn.origin = origin;
    turn.promptId = promptId;
    turn.promptIds = promptIds;
    this.record({
      type: 'turn.started',
      turnId: state.id,
      trigger: state.trigger,
      ...(state.promptOnly ? { promptOnly: true as const } : {}),
      ...(message === undefined || blocked ? {} : { message }),
      ...(origin === undefined ? {} : { origin }),
      ...(promptId === undefined ? {} : { promptId }),
      promptIds,
    });
  }

  private fallbackUserMessage(): UserMessage | undefined {
    return this.durable.messages.findLast((item): item is UserMessage => item.role === 'user');
  }

  private restoreUnconsumedTrigger(): void {
    const unfinished = this.durable.unfinished;
    if (unfinished?.message === undefined) return;
    const kind = unfinished.trigger === 'notify' ? 'notify' : 'normal';
    this.mailbox.restore([{ kind, message: unfinished.message }]);
  }

  private report(
    point: HookPoint,
    turn: RunningTurn,
    step: number,
    reports: readonly HookFailureReport[],
    notify: boolean,
  ): void {
    const messages: UserMessage[] = [];
    for (const { failure, message } of reports) {
      this.record(hookFailedEvent(point, turn.machine.id, step, failure));
      this.record({ type: 'prompt.notified', message });
      messages.push(message);
      failure.suspend?.();
    }
    if (notify) {
      this.mailbox.queue(messages);
      this.held = false;
    }
  }

  private settleBlockedTurn(turn: RunningTurn): void {
    this.announceTurn(turn, true);
    const pending = turn.pending;
    turn.pending = pending.filter((item) => item.kind === 'normal');
    this.mailbox.restore(pending.filter((item) => item.kind !== 'normal'));
    this.held = !pending.some((item) => item.kind === 'normal');
  }

  private retractTurn(turnId: number, outcome: TurnOutcome): boolean {
    const turn = this.turn;
    if (turn?.machine.id !== turnId) return false;
    const retract = !turn.announced
      && (outcome.type === 'aborted' || turn.cancelledBeforeStart)
      && turn.machine.state.kind !== 'resume';
    if (!retract) return false;
    this.finishTurn(turn, outcome);
    return true;
  }

  private requestAbort(
    turn: RunningTurn | undefined,
    reason: unknown,
    continueAfterAbort: boolean,
    withdrewTarget = false,
  ): void {
    if (turn === undefined) {
      if (this.phase === 'idle') {
        this.closeUnfinished(this.hasFollowUpTurn(this.held));
      }
      return;
    }
    if (!this.isCurrent(turn)) return;
    if (turn.machine.state.outcome?.type === 'aborted') {
      turn.machine.abort(reason, { force: true });
      return;
    }
    const wasHeld = this.held;
    const shouldWithdraw = !withdrewTarget && (this.quiescingForClose
      ? !turn.announced
      : reason === undefined || isUserCancellation(reason));
    const withdrew = withdrewTarget || (shouldWithdraw && this.withdrawUncommittedInputs(turn, !this.quiescingForClose));
    turn.continueAfterAbort = continueAfterAbort || turn.continueAfterAbort === true || (withdrew && !wasHeld);
    this.held = true;
    turn.machine.abort(reason);
  }

  private async ownerStarting(
    state: TurnState,
    ctx: TurnHookContext,
  ): Promise<Extract<TurnOutcome, { type: 'done' | 'blocked' }> | void> {
    const turn = this.turn;
    if (turn === undefined || turn.machine.id !== state.id) throw new Error('turn is no longer active');
    if (state.kind === 'resume') {
      if (this.mailbox.hasNotify) return { type: 'done', cause: { by: 'loop', reason: 'notify' } };
      return;
    }
    const run = await (async (): Promise<TurnStartingRun> => {
      try {
        return await runTurnStarting(
          this.hook,
          { turnId: state.id, trigger: state.trigger, pending: turn.pending },
          ctx.signal,
        );
      } catch (error) {
        return { failures: [runtimeFailure(error)] };
      }
    })();
    if (this.turn !== turn || ctx.signal.aborted) return;
    this.transition(() => {
      turn.starting = false;
      turn.startBlocked = run.blocked !== undefined;
      const reports = hookFailureReports('turn.starting', run.failures);
      turn.pending.push(...reports.map(({ message }) => ({ kind: 'notify' as const, message })));
      this.report('turn.starting', turn, state.step, reports, false);
      if (run.blocked !== undefined) this.settleBlockedTurn(turn);
      else this.announceTurn(turn, false);
    });
    if (run.blocked !== undefined) return { type: 'blocked', at: 'turn.starting', cause: run.blocked };
  }

  private async ownerRequesting(
    state: TurnState,
    ctx: TurnHookContext,
  ): Promise<Extract<TurnOutcome, { type: 'done' }> | void> {
    const turn = this.turn;
    if (turn === undefined || turn.machine.id !== state.id) return;
    await this.settleCompletions();
    if (this.turn !== turn || ctx.signal.aborted) return;
    if (this.completionHandoff) {
      this.completionHandoff = false;
      return { type: 'done', cause: { by: 'loop', reason: 'notify' } };
    }
    const reminders = this.mailbox.drainReminders().map((message) => ({ kind: 'remind' as const, message }));
    if (reminders.length === 0) return;
    ctx.append(...reminders);
  }

  private async ownerContinuing(
    state: TurnState,
  ): Promise<Extract<TurnOutcome, { type: 'done' }> | void> {
    if (this.turn?.machine.id !== state.id) return;
    await this.settleCompletions();
  }

  private resolveStepEnding(turnState: TurnState, step: TurnStep, draft: StepOutcome): TurnStepResolution {
    const turn = this.turn;
    if (turn?.machine.id !== turnState.id) return { outcome: draft };
    const stopsTurn = draft.type === 'done' && draft.cause?.reason === 'stop_turn';
    let outcome: StepOutcome = draft.type === 'continue' && this.mailbox.hasNotify && turn.pending.length === 0
      ? { type: 'done', cause: { by: 'loop', reason: 'notify' } }
      : draft;
    if (stopsTurn) {
      for (const message of this.mailbox.takeNotify()) {
        if (message.attributes?.bypassMaxSteps === true) {
          turn.pending.push({ kind: 'notify', message });
        }
      }
      turn.pending = turn.pending.filter(
        (item) => item.kind !== 'notify' || item.message.attributes?.bypassMaxSteps === true,
      );
    }
    const continuation =
      turn.pending.some(
        (item) => item.kind !== 'remind' && item.message.attributes?.bypassMaxSteps === true,
      ) ||
      (!stopsTurn &&
        turn.pending.some(
          (item) => item.kind === 'notify' && item.message.content.length === 0,
        ));
    let bypassMaxSteps: boolean | undefined;
    let bypassStep: number | undefined;
    if (continuation) {
      turn.bypassMaxSteps = true;
      turn.bypassStep = step.number + 1;
      bypassMaxSteps = true;
      bypassStep = turn.bypassStep;
    }
    if (outcome.type === 'done' && continuation) {
      outcome = { type: 'continue', cause: { by: 'loop', reason: 'handoff' } };
    }
    return {
      outcome,
      ...(bypassMaxSteps === undefined ? {} : { bypassMaxSteps }),
      ...(bypassStep === undefined ? {} : { bypassStep }),
    };
  }

  private async settleCompletions(): Promise<void> {
    while (true) {
      this.drainDetachedCompletions();
      if (!this.hasPendingCompletions) return;
      await new Promise<void>((resolve) => {
        this.completionWaiters.add(resolve);
      });
    }
  }

  private async ownerEnding(event: TurnEnding, ctx: Pick<TurnHookContext, 'append'>): Promise<void> {
    const turn = this.turn;
    if (turn === undefined || turn.machine.id !== event.turn.id) return;
    if (!turn.announced && event.turn.outcome.type === 'aborted') return;
    if (event.turn.outcome.type !== 'aborted') return;
    for (const message of this.mailbox.drainReminders()) ctx.append({ kind: 'remind', message });
  }

  flushReminders(): void {
    if (!this.open()) return;
    this.actor.act(() => {
      if (!this.open()) return;
      this.drainRemindersToHistory();
    });
  }

  private drainRemindersToHistory(): void {
    if (this.turn !== undefined) return;
    const messages = this.mailbox.drainReminders();
    for (const message of messages) {
      const promptId = promptIdOfMessage(message);
      this.record({
        type: 'message.appended',
        turnId: this.durable.nextTurnId,
        source: 'remind',
        ...(promptId === undefined ? {} : { promptId }),
        message,
      });
    }
  }

  private settleUnfinished(outcome: StepOutcome): void {
    const unfinished = this.durable.unfinished;
    if (unfinished === undefined) return;
    const { turnId, step } = unfinished;
    for (const toolCall of trailingCalls(this.durable.messages).unresolved) {
      const result = abortedToolOutcome(toolCall, CRASHED);
      this.record({ type: 'tool.ended', turnId, step, toolCallId: toolCall.id, outcome: rawToolOutcome(result), detached: false });
      this.record({ type: 'message.appended', turnId, step, source: 'tool', message: result.message });
    }
    if (unfinished.stepUnfinished) this.record({ type: 'step.ended', turnId, step, outcome });
  }

  private closeUnfinished(followedByWork: boolean): void {
    const unfinished = this.durable.unfinished;
    if (unfinished === undefined) return;
    const promptOnlyDone = Boolean(unfinished.promptOnly && unfinished.appended);
    const outcome: TurnOutcome = promptOnlyDone
      ? { type: 'done', cause: { by: 'loop', reason: 'prompt_only' } }
      : { type: 'aborted', reason: CRASHED };
    const message = unfinished.message ?? this.fallbackUserMessage();
    this.settleUnfinished(
      outcome.type === 'done'
        ? { type: 'done', cause: outcome.cause }
        : { type: 'aborted', reason: CRASHED },
    );
    const continuation: TurnContinuation = followedByWork || this.hasFollowUpTurn(this.held)
      ? 'turn'
      : this.hasActiveBackgroundTasks
        ? 'background'
        : 'none';
    const origin = message?.attributes?.origin;
    const promptId = promptIdOfMessage(message);
    this.record({
      type: 'turn.ended',
      turnId: unfinished.turnId,
      outcome,
      continuation,
      ...(origin === undefined ? {} : { origin }),
      ...(promptId === undefined ? {} : { promptId }),
      promptIds: promptId === undefined ? [] : [promptId],
      ...(promptOnlyDone ? { durationMs: 0, stopReason: 'prompt_only' } : {}),
    });
  }

  private continueTurn(ctrl: LoopControl, force: boolean): void {
    if (ctrl.state.status !== 'idle') return;
    const unfinished = this.durable.unfinished;
    if (unfinished !== undefined && isResumable(this.durable)) {
      this.settleUnfinished({ type: 'continue', cause: CRASHED });
      this.activate(ctrl, {
        id: unfinished.turnId,
        kind: 'resume',
        trigger: unfinished.trigger,
        initialPending: [],
        promptOnly: false,
        bypassMaxSteps: false,
        step: unfinished.step,
      });
      return;
    }
    const continues = force || canContinue(this.durable.messages);
    this.closeUnfinished(this.mailbox.hasTrigger || continues);
    if (!this.mailbox.hasTrigger && continues) {
      this.activate(ctrl, {
        id: this.durable.nextTurnId,
        kind: 'continue',
        trigger: 'continue',
        initialPending: [],
        promptOnly: false,
        bypassMaxSteps: false,
        step: 0,
      });
      return;
    }
    this.held = false;
  }

  private finishTurn(
    turn: RunningTurn,
    outcome: TurnOutcome,
    endedEvent?: Extract<LoopEmitted, { type: 'turn.ended' }>,
  ): void {
    if (this.turn !== turn) return;
    this.actor.act((ctrl) => {
      if (this.turn !== turn) return;
      if (turn.pending.length > 0) {
        const pending = turn.pending;
        turn.pending = [];
        if (this.open()) {
          this.held = true;
          this.mailbox.restore(pending);
        }
      }
      turn.abortListener?.[Symbol.dispose]();
      turn.abortListener = undefined;
      for (const [key, slot] of this.tools) {
        if (slot.turnId !== turn.machine.id || slot.detached) continue;
        slot.done = true;
        this.tools.delete(key);
        this.notifyTool(slot);
      }
      const batch = this.toolBatch;
      if (batch?.turnId === turn.machine.id) {
        this.toolBatch = undefined;
        batch.resolve({
          results: batch.calls.map((call, index) => {
            void call;
            return batch.results[index] ?? { outcome: null, raw: null };
          }),
          failure: batch.failure,
        });
      }
      if (this.completedToolBatch?.turnId === turn.machine.id) this.completedToolBatch = undefined;
      this.completionHandoff = false;
      if (
        outcome.type === 'aborted' &&
        turn.continueAfterAbort === true &&
        !this.actor.closing &&
        !this.quiescingForClose
      ) {
        this.held = false;
      }
      ctrl.setState({ status: 'idle' });
      if (endedEvent !== undefined) ctrl.emit(endedEvent);
      ctrl.afterDeliver(() => {
        if (turn.completion === undefined) return;
        turn.completion.resolve(turn.machine.state.outcome ?? outcome);
      });
    });
  }

  private closeRuntime(ctrl: LoopControl): Promise<void> | void {
    this.mailbox.clearTriggers();
    this.closeDetached();
    const turn = turnOf(ctrl.state);
    if (turn !== undefined) this.closeTurn(turn);
    if (turn === undefined && !this.hasDetachedTools) return;
    return (async () => {
      await Promise.all([
        turn?.machine.done ?? Promise.resolve({ type: 'aborted' as const }),
        new Promise<void>((resolve) => {
          if (!this.hasDetachedTools) {
            resolve();
            return;
          }
          this.detachedCloseWaiters.add(resolve);
        }),
      ]);
      if (this.closeFailure !== undefined) throw this.closeFailure.error;
    })();
  }

  private closeTurn(turn: RunningTurn): void {
    const outcome = turn.machine.state.outcome;
    const reason = outcome?.type === 'aborted' ? outcome.reason : CLOSED;
    turn.machine.abort(reason, { force: true });
  }

  private executeToolBatch(batch: TurnToolBatch): TurnToolBatchResult | Promise<TurnToolBatchResult> {
    if (batch.blocked !== undefined) {
      const blocked = batch.blocked;
      return this.recordUnstartedToolBatch(batch, (toolCall) => blockedToolOutcome(toolCall, blocked.cause, blocked.result));
    }
    if (batch.aborted !== undefined) return this.abortedBatchResult(batch, batch.aborted.reason);
    const completion = deferred<TurnToolBatchResult>();
    const active: ActiveToolBatch = {
      ...batch,
      results: Array.from({ length: batch.calls.length }),
      nextCallIndex: 0,
      stopTurn: false,
      skipBatch: false,
      resolve: (result) => {
        completion.resolve(result);
      },
    };
    this.toolBatch = active;
    this.advanceToolBatch(active);
    return completion.promise;
  }

  private advanceToolBatch(batch: ActiveToolBatch): void {
    if (this.toolBatch !== batch) return;
    if (batch.stopTurn || batch.skipBatch) {
      this.skipPendingBatchCalls(batch);
      this.checkToolBatch(batch);
      return;
    }
    while (batch.nextCallIndex < batch.calls.length) {
      const index = batch.nextCallIndex;
      batch.nextCallIndex += 1;
      if (batch.results[index] !== undefined) continue;
      const call = batch.calls[index]!;
      const slot = this.startToolCall(batch, call);
      this.executeTool(slot);
      return;
    }
    this.checkToolBatch(batch);
  }

  private startToolCall(batch: ActiveToolBatch, call: TurnToolBatch['calls'][number]): LiveTool {
    const context: LoopToolContext = {
      origin: 'loop',
      turnId: batch.turnId,
      step: batch.step,
      ...this.toolContext?.(batch.turnId),
    };
    const handler = this.executor.execute(call.toolCall, context);
    const slot: LiveTool = {
      key: call.key,
      toolCall: call.toolCall,
      turnId: batch.turnId,
      step: batch.step,
      handler,
      detached: false,
      announced: false,
      responded: false,
      done: false,
      waiters: new Set(),
    };
    this.tools.set(call.key, slot);
    return slot;
  }

  private skipPendingBatchCalls(batch: ActiveToolBatch): void {
    while (batch.nextCallIndex < batch.calls.length) {
      const index = batch.nextCallIndex;
      batch.nextCallIndex += 1;
      if (batch.results[index] !== undefined) continue;
      const call = batch.calls[index]!;
      this.record({ type: 'tool.started', turnId: batch.turnId, step: batch.step, toolCall: call.toolCall, args: fallbackToolArgs(call.toolCall) });
      const error = {
        outcome: 'failed' as const,
        type: 'rejected' as const,
        phase: 'starting' as const,
        reason: 'Skipped after a tool result asked to stop the turn.',
      };
      const result: ToolResult = {
        toolCallId: call.toolCall.id,
        content: [{ type: 'text', text: 'Tool skipped because a previous tool call stopped the turn.' }],
        outcome: { type: 'failed', error },
      };
      const outcome: ToolCallOutcome = {
        type: 'failed',
        message: toolOutcomeMessage(call.toolCall, result),
        error,
      };
      const raw = rawToolOutcome(outcome);
      this.record({
        type: 'tool.ended',
        turnId: batch.turnId,
        step: batch.step,
        toolCallId: call.toolCall.id,
        outcome: raw,
        detached: false,
      });
      batch.results[index] = { outcome, raw };
    }
  }

  private abortToolBatch(
    batch: TurnToolBatch,
    reason: unknown,
    options?: { readonly force?: boolean },
  ): TurnToolBatchResult | undefined {
    const active = this.toolBatch;
    if (active === undefined || active.turnId !== batch.turnId || active.step !== batch.step) {
      const completed = this.completedToolBatch;
      if (completed?.turnId === batch.turnId && completed.step === batch.step) return completed.result;
      return this.abortedBatchResult(batch, reason);
    }
    this.transition(() => {
      this.settleUnstartedBatchCalls(active, reason);
      for (const slot of this.tools.values()) {
        if (slot.turnId === batch.turnId && slot.step === batch.step && !slot.detached && !slot.done) {
          void slot.handler.stop(reason);
        }
      }
      if (options?.force === true) {
        for (const [index, call] of active.calls.entries()) {
          if (active.results[index] !== undefined) continue;
          const slot = this.tools.get(call.key);
          if (slot === undefined || slot.done) continue;
          this.announceTool(slot);
          slot.responded = true;
          slot.done = true;
          const outcome = abortedToolOutcome(call.toolCall, reason);
          const raw = rawToolOutcome(outcome, slot.handler.snapshot());
          this.record({
            type: 'tool.ended',
            taskId: slot.handler.taskId,
            turnId: slot.turnId,
            step: slot.step,
            toolCallId: call.toolCall.id,
            outcome: raw,
            detached: false,
          });
          this.tools.delete(slot.key);
          this.notifyTool(slot);
          active.results[index] = { outcome, raw };
        }
      }
      this.checkToolBatch(active);
    });
    if (options?.force !== true) return undefined;
    const completed = this.completedToolBatch;
    if (completed?.turnId === batch.turnId && completed.step === batch.step) return completed.result;
    return undefined;
  }

  private abortedBatchResult(batch: TurnToolBatch, reason: unknown): TurnToolBatchResult {
    return this.recordUnstartedToolBatch(batch, (toolCall) => abortedToolOutcome(toolCall, reason));
  }

  private recordUnstartedToolBatch(
    batch: TurnToolBatch,
    makeOutcome: (toolCall: ToolCall) => ToolCallOutcome,
  ): TurnToolBatchResult {
    return this.transition(() => {
      const results = batch.calls.map(({ toolCall }) => {
        const outcome = makeOutcome(toolCall);
        const raw = rawToolOutcome(outcome);
        this.record({ type: 'tool.started', turnId: batch.turnId, step: batch.step, toolCall, args: fallbackToolArgs(toolCall) });
        this.record({
          type: 'tool.ended',
          turnId: batch.turnId,
          step: batch.step,
          toolCallId: toolCall.id,
          outcome: raw,
          detached: false,
        });
        return { outcome, raw };
      });
      const result: TurnToolBatchResult = { results };
      this.completedToolBatch = { turnId: batch.turnId, step: batch.step, result };
      return result;
    });
  }

  private settleUnstartedBatchCalls(batch: ActiveToolBatch, reason: unknown): void {
    for (const [index, call] of batch.calls.entries()) {
      if (batch.results[index] !== undefined || this.tools.has(call.key)) continue;
      this.record({ type: 'tool.started', turnId: batch.turnId, step: batch.step, toolCall: call.toolCall, args: fallbackToolArgs(call.toolCall) });
      const outcome = abortedToolOutcome(call.toolCall, reason);
      const raw = rawToolOutcome(outcome);
      this.record({
        type: 'tool.ended',
        turnId: batch.turnId,
        step: batch.step,
        toolCallId: call.toolCall.id,
        outcome: raw,
        detached: false,
      });
      batch.results[index] = { outcome, raw };
    }
  }

  private settleToolBatch(
    slot: LiveTool,
    outcome: ToolCallOutcome | null,
    raw: RawToolOutcome | null,
    failure?: unknown,
  ): void {
    const batch = this.toolBatch;
    if (batch === undefined || batch.turnId !== slot.turnId || batch.step !== slot.step) return;
    const index = batch.calls.findIndex((call) => call.key === slot.key);
    if (index < 0 || batch.results[index] !== undefined) return;
    batch.results[index] = { outcome, raw };
    if (failure !== undefined) batch.failure = failure;
    this.advanceToolBatch(batch);
  }

  private checkToolBatch(batch: ActiveToolBatch): void {
    if (batch.results.some((entry) => entry === undefined)) return;
    if (this.toolBatch === batch) this.toolBatch = undefined;
    const result: TurnToolBatchResult = {
      results: [...batch.results] as TurnToolCallResult[],
      failure: batch.failure,
    };
    this.completedToolBatch = { turnId: batch.turnId, step: batch.step, result };
    batch.resolve(result);
  }

  private executeTool(slot: LiveTool): void {
    const responded = this.actor.bind((ctrl, response: ToolExecutionResponse) => {
      void ctrl;
      this.respondToTool(slot, response);
    });
    const failed = this.actor.bind((ctrl, error: unknown) => {
      void ctrl;
      this.failTool(slot, error);
    });
    const completed = this.actor.bind((ctrl, result: ToolResult) => {
      void ctrl;
      this.completeTool(slot, result);
    });
    const observed = this.actor.bind((ctrl, event: ToolHandlerEvent<ToolResultFields>) => {
      void ctrl;
      if (event.type === 'output') {
        this.emitToolDelta(slot, { offset: event.offset, text: event.text });
        return;
      }
      if (toolReady(event.snapshot)) this.announceTool(slot);
      this.emitToolDelta(slot);
    });
    const unsubscribe = slot.handler.observe((event) => {
      observed(event);
    });
    void Promise.resolve(slot.handler).then((response) => {
      responded(response);
    }, (error: unknown) => {
      unsubscribe();
      failed(error);
    });
    void slot.handler.wait().then((result) => {
      unsubscribe();
      completed(result);
    }, (error: unknown) => {
      unsubscribe();
      failed(error);
    });
  }

  private emitToolDelta(slot: LiveTool, output?: { readonly offset: number; readonly text: string }): void {
    if (slot.done || this.actor.closed) return;
    const snapshot = slot.handler.snapshot();
    if (!slot.announced && !toolReady(snapshot)) return;
    this.announceTool(slot);
    this.record({
      type: 'tool.delta',
      taskId: slot.handler.taskId,
      turnId: slot.turnId,
      step: slot.step,
      toolCallId: slot.toolCall.id,
      status: snapshot.status,
      detached: slot.detached,
      fields: snapshot.fields,
      output,
    });
  }

  private announceTool(slot: LiveTool): void {
    if (slot.announced || slot.done) return;
    slot.announced = true;
    const snapshot = slot.handler.snapshot();
    const prepared = snapshot.prepared as ToolStartPrepared | undefined;
    this.record({
      type: 'tool.started',
      taskId: slot.handler.taskId,
      turnId: slot.turnId,
      step: slot.step,
      toolCall: slot.toolCall,
      args: snapshot.args ?? fallbackToolArgs(slot.toolCall),
      display: prepared?.display,
      description: prepared?.description,
    });
  }

  private failTool(slot: LiveTool, error: unknown): void {
    if (slot.done) return;
    slot.responded = true;
    slot.done = true;
    this.tools.delete(slot.key);
    this.notifyTool(slot);
    this.settleToolBatch(slot, null, null, error);
  }

  private respondToTool(slot: LiveTool, response: ToolExecutionResponse): void {
    if (slot.responded) return;
    slot.responded = true;
    let outcome: ToolCallOutcome;
    if (isToolDetachAck(response)) {
      slot.detached = true;
      outcome = {
        type: 'succeeded',
        message: toolOutcomeMessage(slot.toolCall, response, { detached: true }),
      };
    } else {
      slot.result = response;
      outcome = toolOutcomeOf(slot);
      if (
        response.stopTurn === true &&
        this.toolBatch?.turnId === slot.turnId &&
        this.toolBatch.step === slot.step
      ) {
        this.toolBatch.stopTurn = true;
      }
      this.tools.delete(slot.key);
      this.notifyTool(slot);
    }
    const raw = rawToolOutcome(outcome, slot.handler.snapshot(), { detachAck: slot.detached });
    this.record({
      type: 'tool.ended',
      taskId: slot.handler.taskId,
      turnId: slot.turnId,
      step: slot.step,
      toolCallId: slot.toolCall.id,
      outcome: raw,
      detached: slot.detached,
    });
    this.settleToolBatch(
      slot,
      !isToolDetachAck(response) && response.stopTurn === true
        ? ({ ...outcome, stopTurn: true, stopTurnReason: response.stopTurnReason } as ToolCallOutcome)
        : outcome,
      raw,
    );
  }

  private completeTool(slot: LiveTool, result: ToolResult): void {
    if (slot.done) return;
    slot.result = result;
    slot.done = true;
    if (slot.detached) {
      slot.completionPending = true;
      const outcome = asyncOutcomeOf(slot);
      const completion = slot.completion ?? this.completionFactory;
      const settled = this.actor.bind((ctrl, settledOutcome: AsyncToolOutcome, message: UserMessage) => {
        void ctrl;
        this.completeDetached(slot, settledOutcome, message);
      });
      if (completion === undefined) {
        const message = completionMessage(slot.toolCall, outcome, result);
        slot.completionMessage = Promise.resolve(message);
        settled(outcome, message);
      } else {
        slot.completionMessage = resolveCompletionMessage({
          toolCall: slot.toolCall,
          outcome,
          result,
        }, completion);
        void slot.completionMessage.then((message) => {
          settled(outcome, message);
        }, (error: unknown) => {
          if (this.phase === 'closed') {
            this.closeDetached();
            return;
          }
          const failed: AsyncToolOutcome = { type: 'failed', error };
          const input = { toolCall: slot.toolCall, outcome: failed, result };
          const fallback = async (): Promise<UserMessage> => {
            try {
              if (completion.onRejected !== undefined) {
                return await completion.onRejected(error, input);
              }
            } catch (rejectedError) {
              void rejectedError;
            }
            return completionMessage(slot.toolCall, failed, result);
          };
          void fallback().then((message) => {
            if (this.phase === 'closed') return;
            settled(failed, message);
          });
        });
      }
      return;
    }
    this.tools.delete(slot.key);
    this.notifyTool(slot);
  }

  private completeDetached(slot: LiveTool, outcome: AsyncToolOutcome, message: UserMessage): void {
    if (this.tools.get(slot.key) !== slot) return;
    if (this.phase === 'closed') {
      this.completeDetachedClose([{ slot, outcome, message }]);
      return;
    }
    slot.completionOutcome = outcome;
    slot.completionMessageValue = message;
    this.drainDetachedCompletions();
  }

  private drainDetachedCompletions(): void {
    let drained = false;
    for (const slot of Array.from(this.tools.values())) {
      const message = slot.completionMessageValue;
      const outcome = slot.completionOutcome;
      if (message === undefined || outcome === undefined) continue;
      this.tools.delete(slot.key);
      slot.completionPending = false;
      this.notifyTool(slot);
      const shouldQueue = this.shouldQueueTaskNotification?.(slot.handler.taskId) ?? true;
      this.record({
        type: 'tool.async_ended',
        taskId: slot.handler.taskId,
        turnId: slot.turnId,
        step: slot.step,
        toolCallId: slot.toolCall.id,
        outcome,
        message,
      });
      if (shouldQueue) {
        this.record({ type: 'prompt.notified', message });
        if (this.turn !== undefined) this.completionHandoff = true;
        this.mailbox.queue([message]);
      }
      drained = true;
    }
    if (drained && !this.resetting && !this.quiescingForClose) this.held = false;
    this.notifyCompletionWaiters();
  }

  private notifyCompletionWaiters(): void {
    if (this.hasPendingCompletions || this.completionWaiters.size === 0) return;
    const waiters = Array.from(this.completionWaiters);
    this.completionWaiters.clear();
    for (const resolve of waiters) resolve();
  }

  private notifyDetachedCloseWaiters(): void {
    if ((this.hasDetachedTools && this.closeFailure === undefined) || this.detachedCloseWaiters.size === 0) return;
    const waiters = Array.from(this.detachedCloseWaiters);
    this.detachedCloseWaiters.clear();
    for (const resolve of waiters) resolve();
  }

  private notifyTool(slot: LiveTool): void {
    for (const notify of Array.from(slot.waiters)) notify();
  }

  private abortToolCall(toolCallId: string, reason: unknown): void {
    for (const slot of this.tools.values()) {
      if (slot.toolCall.id === toolCallId && !slot.detached && !slot.done) {
        void slot.handler.stop(reason);
      }
    }
  }

  private closeDetached(): void {
    const closing: { slot: LiveTool; outcome: AsyncToolOutcome; message: Promise<UserMessage> }[] = [];
    for (const slot of this.tools.values()) {
      if (!slot.detached) continue;
      void slot.handler.stop(CLOSED);
      if (!slot.done) continue;
      const outcome = asyncOutcomeOf(slot);
      slot.completionMessage ??= resolveCompletionMessage({
        toolCall: slot.toolCall,
        outcome,
        result: slot.result,
      }, slot.completion ?? this.completionFactory);
      closing.push({ slot, outcome, message: slot.completionMessage });
    }
    if (closing.length === 0) return;
    const completed = this.actor.bind((
      ctrl,
      completions: readonly {
        readonly slot: LiveTool;
        readonly outcome: AsyncToolOutcome;
        readonly message: UserMessage;
        readonly failure?: { readonly error: unknown };
      }[],
    ) => {
      void ctrl;
      this.completeDetachedClose(completions);
      const failure = completions.find((item) => item.failure !== undefined)?.failure;
      if (failure !== undefined) this.failClose(failure.error);
    });
    const failed = this.actor.bind((ctrl, error: unknown) => {
      void ctrl;
      this.failClose(error);
    });
    void Promise.all(closing.map(async ({ slot, outcome, message }) => {
      try {
        return { slot, outcome, message: await message, failure: undefined };
      } catch (error) {
        const failedOutcome: AsyncToolOutcome = { type: 'failed', error };
        const input = { toolCall: slot.toolCall, outcome: failedOutcome, result: slot.result };
        let terminalMessage: UserMessage;
        const completion = slot.completion ?? this.completionFactory;
        try {
          terminalMessage = completion?.onRejected === undefined
            ? completionMessage(slot.toolCall, failedOutcome, slot.result)
            : await completion.onRejected(error, input);
        } catch (rejectedError) {
          void rejectedError;
          terminalMessage = completionMessage(slot.toolCall, failedOutcome, slot.result);
        }
        return { slot, outcome: failedOutcome, message: terminalMessage, failure: { error } };
      }
    })).then(completed, failed);
  }

  private completeDetachedClose(
    completions: readonly { readonly slot: LiveTool; readonly outcome: AsyncToolOutcome; readonly message: UserMessage }[],
  ): void {
    for (const { slot, outcome, message } of completions) {
      if (this.tools.get(slot.key) !== slot) continue;
      this.tools.delete(slot.key);
      slot.completionPending = false;
      this.record({
        type: 'tool.async_ended',
        taskId: slot.handler.taskId,
        turnId: slot.turnId,
        step: slot.step,
        toolCallId: slot.toolCall.id,
        outcome,
        message,
      });
      this.notifyTool(slot);
    }
    this.notifyCompletionWaiters();
    this.notifyDetachedCloseWaiters();
  }

  private failClose(error: unknown): void {
    if (this.closeFailure === undefined) this.closeFailure = { error };
    this.notifyDetachedCloseWaiters();
  }
}

export function createActorLoop(options: CreateLoopOptions): Loop {
  return new LoopActor(options);
}

function anonymousMessageKey(message: Message): string {
  const { attributes: _, ...body } = message;
  return JSON.stringify(body);
}

function mergeResetEntries<T extends Message>(
  live: readonly T[],
  restored: readonly T[],
  liveToolCallIds: ReadonlySet<string>,
): T[] {
  const identities = new Set<Message>(live);
  const promptIds = new Set<string>();
  const toolCallIds = new Set<string>(liveToolCallIds);
  const anonymous = new Set<string>();
  for (const message of live) {
    const attributes = message.attributes as { promptId?: unknown; toolCallId?: unknown; source?: unknown } | undefined;
    if (typeof attributes?.promptId === 'string') promptIds.add(attributes.promptId);
    if (attributes?.source === 'async-tool' && typeof attributes.toolCallId === 'string') toolCallIds.add(attributes.toolCallId);
    if (attributes?.promptId === undefined && attributes?.toolCallId === undefined) anonymous.add(anonymousMessageKey(message));
  }
  const merged = [...live];
  for (const message of restored) {
    const attributes = message.attributes as { promptId?: unknown; toolCallId?: unknown; source?: unknown } | undefined;
    if (identities.has(message)) continue;
    if (typeof attributes?.promptId === 'string' && promptIds.has(attributes.promptId)) continue;
    if (attributes?.source === 'async-tool' && typeof attributes.toolCallId === 'string' && toolCallIds.has(attributes.toolCallId)) continue;
    if (attributes?.promptId === undefined && attributes?.toolCallId === undefined && anonymous.has(anonymousMessageKey(message))) continue;
    merged.push(message);
  }
  return merged;
}

function isUserMessage(value: unknown): value is UserMessage {
  return isMessage(value) && value.role === 'user';
}

function isRemindMessage(value: unknown): value is RemindMessage {
  return isMessage(value);
}

function arrayOf(value: unknown, guard: (item: unknown) => boolean): boolean {
  return Array.isArray(value) && value.every(guard);
}

function isCount(value: unknown): boolean {
  return Number.isInteger(value) && (value as number) >= 0;
}

function isUnfinishedTurn(value: unknown): value is UnfinishedTurn {
  if (!isObject(value)) return false;
  return (
    isCount(value['turnId']) &&
    (value['trigger'] === 'normal' || value['trigger'] === 'notify' || value['trigger'] === 'continue') &&
    isCount(value['step']) &&
    typeof value['stepUnfinished'] === 'boolean' &&
    typeof value['appended'] === 'boolean'
  );
}

function isToolDescription(value: unknown): value is ToolDescription {
  return (
    isObject(value) &&
    typeof value['name'] === 'string' &&
    typeof value['description'] === 'string' &&
    isObject(value['parameters'])
  );
}

const SYSTEM_PROMPT_ERROR = 'systemPrompt must be a string';
const TOOLS_ERROR = 'tools must be an array of tool descriptions';

function cloneProfile(profile: LoopProfile): LoopProfile {
  return {
    ...(profile.systemPrompt === undefined ? {} : { systemPrompt: profile.systemPrompt }),
    ...(profile.tools === undefined ? {} : { tools: [...profile.tools] }),
  };
}

function inputError(input: LoopInput): string | undefined {
  if (input.messages !== undefined && !arrayOf(input.messages, isMessage)) {
    return 'messages must be an array of messages';
  }
  const inbox = input.inbox ?? {};
  if (inbox.normal !== undefined && !arrayOf(inbox.normal, isUserMessage)) {
    return 'inbox.normal must be an array of user messages';
  }
  if (inbox.notify !== undefined && !arrayOf(inbox.notify, isUserMessage)) {
    return 'inbox.notify must be an array of user messages';
  }
  if (inbox.remind !== undefined && !arrayOf(inbox.remind, isRemindMessage)) {
    return 'inbox.remind must be an array of messages';
  }
  if (input.nextTurnId !== undefined && !isCount(input.nextTurnId)) {
    return 'nextTurnId must be a non-negative integer';
  }
  if (input.historyRevision !== undefined && !isCount(input.historyRevision)) {
    return 'historyRevision must be a non-negative integer';
  }
  if (input.unfinished !== undefined && !isUnfinishedTurn(input.unfinished)) {
    return 'unfinished must describe an unfinished turn';
  }
  const profile = input.profile ?? {};
  if (profile.systemPrompt !== undefined && typeof profile.systemPrompt !== 'string') return SYSTEM_PROMPT_ERROR;
  if (profile.tools !== undefined && !arrayOf(profile.tools, isToolDescription)) return TOOLS_ERROR;
  return undefined;
}

function commandError(command: LoopCommand): string | undefined {
  switch (command.type) {
    case 'input.run_turn':
    case 'input.submit':
    case 'input.notify':
      return isUserMessage(command.message) ? undefined : 'message must be a user message';
    case 'input.remind':
      return isRemindMessage(command.message) ? undefined : 'message must be a message';
    case 'input.steer':
      return arrayOf(command.promptIds, (id) => typeof id === 'string')
        ? undefined
        : 'promptIds must be an array of strings';
    case 'input.cancel':
      return typeof command.promptId === 'string' ? undefined : 'promptId must be a string';
    case 'input.move_queued':
      if (typeof command.promptId !== 'string') return 'promptId must be a string';
      return command.beforePromptId === undefined || typeof command.beforePromptId === 'string'
        ? undefined
        : 'beforePromptId must be a string';
    case 'input.abort_tool':
    case 'input.detach_tool':
      return typeof command.toolCallId === 'string' ? undefined : 'toolCallId must be a string';
    case 'input.set_context': {
      if (!arrayOf(command.messages, isMessage)) return 'messages must be an array of messages';
      const keepFrom = command.checkpoint?.keepFrom;
      if (keepFrom !== undefined && (!Number.isInteger(keepFrom) || keepFrom < 0)) {
        return 'checkpoint.keepFrom must be a non-negative integer';
      }
      const fields = command.checkpoint?.fields;
      if (fields !== undefined && !isObject(fields)) return 'checkpoint.fields must be an object';
      return undefined;
    }
    case 'input.set_system_prompt':
      return typeof command.systemPrompt === 'string' ? undefined : SYSTEM_PROMPT_ERROR;
    default:
      return undefined;
  }
}
