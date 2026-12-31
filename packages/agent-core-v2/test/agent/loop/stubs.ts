import type { UserMessage } from '#human/llm/message';
import { toDisposable } from '#/_base/di/lifecycle';
import { Event } from '#/_base/event';
import type {
  IAgentLoopService,
  LoopErrorHandler,
  LoopErrorHandlerRegistrationOptions,
  LoopCancelTarget,
  LoopNotify,
  LoopNotifyHandle,
  LoopNotifyMessage,
  LoopSubmitOptions,
  LoopSubmitResult,
  LoopSuspensionBarrier,
  PromptHandle,
  PromptSnapshot,
  TerminalPromptState,
  Turn,
  TurnResult,
} from '#/agent/loop/loop';
import { Error2, ErrorCodes } from '#/errors';
import { abortError } from '#/_base/utils/abort';
import type { UserEntry } from '#human/agent/turn';
import { loopUserAttributes, loopUserEntry, type LoopUserEntry } from '#/agent/loop/userEntry';

export type TestPromptWaitMode = 'launched' | 'launched-or-completed' | 'completed' | 'settled';

export interface TestPromptWaitOptions {
  readonly signal?: AbortSignal;
}

export interface TestTurnHandle {
  readonly id?: number;
  readonly state?: 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';
  readonly signal: AbortSignal;
  readonly ready: Promise<void>;
  readonly result: Promise<TurnResult>;
  cancel(reason?: unknown): boolean;
}

export interface TestPromptCompletion {
  readonly promptId: string;
  readonly state: TerminalPromptState;
  readonly result: TurnResult | undefined;
}

export interface TestPromptLaunchOutcome {
  readonly snapshot: PromptSnapshot;
  readonly turn?: TestTurnHandle;
}

export function waitForPrompt(
  loop: IAgentLoopService,
  id: string,
  mode: 'launched',
  options?: TestPromptWaitOptions,
): Promise<TestTurnHandle | undefined>;
export function waitForPrompt(
  loop: IAgentLoopService,
  id: string,
  mode: 'completed' | 'settled',
  options?: TestPromptWaitOptions,
): Promise<TestPromptCompletion>;
export function waitForPrompt(
  loop: IAgentLoopService,
  id: string,
  mode: 'launched-or-completed',
  options?: TestPromptWaitOptions,
): Promise<TestPromptLaunchOutcome>;
export async function waitForPrompt(
  loop: IAgentLoopService,
  id: string,
  mode: TestPromptWaitMode,
  options: TestPromptWaitOptions = {},
): Promise<unknown> {
  if (loop.promptSnapshot(id) === undefined) {
    throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${id} not found`);
  }
  const signal = options.signal;
  const value = await new Promise<unknown>((resolve, reject) => {
    let active = true;
    let unsubscribe: (() => void) | undefined;
    const dispose = (): void => {
      if (!active) return;
      active = false;
      unsubscribe?.();
      signal?.removeEventListener('abort', onAbort);
    };
    const onAbort = (): void => {
      if (!active) return;
      dispose();
      reject(abortError());
    };
    const check = (): void => {
      if (!active) return;
      const snapshot = loop.promptSnapshot(id);
      if (snapshot === undefined) return;
      const state = snapshot.state;
      const terminal = state === 'completed' || state === 'failed' || state === 'cancelled' || state === 'blocked';
      const turnId = snapshot.turnId;
      if (mode === 'launched') {
        if (turnId !== undefined) {
          dispose();
          resolve(buildTurnHandle(loop, id, turnId));
          return;
        }
        if (terminal) {
          dispose();
          resolve(undefined);
        }
        return;
      }
      if (mode === 'launched-or-completed') {
        if (turnId !== undefined) {
          dispose();
          resolve({ snapshot, turn: buildTurnHandle(loop, id, turnId) });
          return;
        }
        if (terminal) {
          dispose();
          resolve({ snapshot });
        }
        return;
      }
      if (!terminal) return;
      dispose();
      resolve({ promptId: id, state: state as TerminalPromptState, result: snapshot.result });
    };
    if (typeof loop.loop?.subscribe === 'function') {
      unsubscribe = loop.loop.subscribe(() => check());
    }
    if (signal?.aborted) {
      onAbort();
      return;
    }
    signal?.addEventListener('abort', onAbort, { once: true });
    check();
  });
  if (mode === 'settled' && loop.promptSnapshot(id) !== undefined && typeof loop.settled === 'function') {
    await Promise.resolve();
  }
  return value;
}

function buildTurnHandle(loop: IAgentLoopService, promptId: string, turnId: number): TestTurnHandle {
  const controller = new AbortController();
  const completed = waitForPrompt(loop, promptId, 'completed');
  void completed.then((c) => {
    if (c.state === 'cancelled') controller.abort();
  }).catch(() => undefined);
  return {
    id: turnId,
    get state() {
      const state = loop.promptSnapshot(promptId)?.state;
      if (state === 'completed' || state === 'failed' || state === 'cancelled') return state;
      if (state === 'pending' || state === 'steered') return 'queued';
      return 'running';
    },
    signal: controller.signal,
    ready: Promise.resolve(),
    result: completed.then(
      (completion) => completion.result ?? { type: 'cancelled', steps: 0, reason: undefined } as TurnResult,
    ),
    cancel: (reason) => loop.cancel({ turnId }, reason),
  };
}

export function submitPromptTurn(
  loop: IAgentLoopService,
  input: UserEntry | UserMessage,
  options?: LoopSubmitOptions,
): { readonly turn: Turn } {
  const entry = 'message' in input ? loopUserEntry(input as unknown as LoopUserEntry) : input;
  const { id } = loop.submit(entry, options);
  const handle = loop.promptHandle(id);
  if (handle === undefined) throw new Error(`missing prompt handle for ${id}`);
  let backing: Turn | undefined;
  let settledCancelled = false;
  void handle.launched.then((turn) => {
    backing = turn;
  });
  void handle.completion.then((completion) => {
    settledCancelled = completion.state === 'cancelled';
  });
  const controller = new AbortController();
  const result: Promise<TurnResult> = handle.launched.then(
    (turn) =>
      turn?.result ??
      handle.completion.then((completion) => {
        if (completion.result !== undefined) return completion.result;
        if (completion.state === 'cancelled') {
          return { type: 'cancelled', steps: 0, reason: undefined } as TurnResult;
        }
        return new Promise<TurnResult>(() => {});
      }),
  );
  return {
    turn: {
      get id() {
        return backing?.id;
      },
      get state() {
        return backing?.state ?? (settledCancelled ? 'cancelled' : 'queued');
      },
      signal: controller.signal,
      ready: handle.launched.then(async (turn) => {
        await turn?.ready;
      }),
      started: handle.launched.then(async (turn) => {
        await turn?.started;
      }),
      result,
      cancel: (reason) => loop.cancel({ promptId: id }, reason),
    },
  };
}
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import type { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type {
  BeforeToolExecuteEvent,
  ResolvedToolExecutionHookContext,
  ToolDidExecuteContext,
  WillExecuteToolEvent,
} from '#test/harness/legacyTypes';
import { OrderedHookSlot } from '#/hooks';
import { createHooks } from '#/hooks';
import type { IWireService } from '#/wire/wire';

import { stubAgentWire } from '../../wire/stubs';

export interface StubLoopOptions {
  readonly hasActiveTurn?: boolean;
  readonly currentId?: string | number;
  readonly pendingTurnResult?: boolean;
  readonly manualTurnResult?: boolean;
}
export type StubTurn = Turn & { readonly id: number };
type ToolBatchStartingHook = Parameters<IAgentLoopService['registerToolBatchStarting']>[0];
type ToolBatchStartingEvent = Parameters<ToolBatchStartingHook>[0];
type ToolBatchStartingDecision = Awaited<ReturnType<ToolBatchStartingHook>>;
export type StubLoop = IAgentLoopService & {
  readonly launches: readonly number[];
  readonly cancels: readonly { readonly turnId?: number; readonly reason?: unknown }[];
  readonly queue: { hasPendingRequests(): boolean };
  startTurn(): StubTurn;
  settleActive(result?: TurnResult): void;
  fireToolBatchStarting(event: ToolBatchStartingEvent): Promise<ToolBatchStartingDecision>;
  drainNextBatch(context: {
    append(...messages: ContextMessage[]): void;
  }): { readonly driver: { readonly kind: string } } | undefined;
};
const turnControllers = new WeakMap<Turn, AbortController>();
export function makeTurn(id: number): StubTurn {
  const controller = new AbortController();
  const turn: StubTurn = {
    id,
    signal: controller.signal,
    ready: Promise.resolve(),
    started: Promise.resolve(),
    result: Promise.resolve({ type: 'completed', steps: 0, truncated: false }),
    cancel: (reason) => {
      controller.abort(reason);
      return true;
    },
  };
  turnControllers.set(turn, controller);
  return turn;
}
interface PendingEntry {
  readonly kind: string;
  readonly message?: ContextMessage;
  readonly onConsume?: () => void;
}
function registry(): {
  handlers: LoopErrorHandler[];
  register: IAgentLoopService['registerLoopErrorHandler'];
} {
  const handlers: LoopErrorHandler[] = [];
  const remove = (id: string) => {
    const i = handlers.findIndex((h) => h.id === id);
    if (i >= 0) handlers.splice(i, 1);
  };
  const register = (
    handler: LoopErrorHandler,
    options: LoopErrorHandlerRegistrationOptions = {},
  ) => {
    remove(handler.id);
    const target = options.before ?? options.after;
    if (target === undefined) handlers.push(handler);
    else {
      const i = handlers.findIndex((h) => h.id === target);
      if (i < 0) throw new Error(`Loop error handler target "${target}" is not registered`);
      handlers.splice(options.before !== undefined ? i : i + 1, 0, handler);
    }
    return toDisposable(() => remove(handler.id));
  };
  return { handlers, register };
}
export function stubLoopWithHooks(options: StubLoopOptions = {}): StubLoop {
  const hooks = createHooks([
    'onWillBeginStep',
    'onDidFinishStep',
    'onBeforeSubmitPrompt',
  ]) as IAgentLoopService['hooks'];
  const errorHandlers = registry();
  const toolBatchStartingHooks: ToolBatchStartingHook[] = [];
  const launches: number[] = [];
  const cancels: { turnId?: number; reason?: unknown }[] = [];
  const pending: PendingEntry[] = [];
  const handles = new Map<string, PromptHandle>();
  let active: Turn | undefined;
  let nextId = typeof options.currentId === 'number' ? options.currentId : 0;
  let releaseActiveResult: ((result: TurnResult) => void) | undefined;
  const startTurn = () => {
    const turn = makeTurn(nextId++);
    const result =
      options.manualTurnResult === true
        ? new Promise<TurnResult>((resolve) => {
            releaseActiveResult = resolve;
          })
        : options.pendingTurnResult === true
          ? new Promise<never>(() => {})
          : turn.result;
    const configured = { ...turn, result };
    launches.push(configured.id);
    active = configured;
    return configured;
  };
  const barriers = new Set<LoopSuspensionBarrier>();
  const hasPending = () => pending.length > 0 || [...barriers].some((barrier) => barrier.hasPendingWork());
  const notifyImpl = (note: LoopNotify | UserMessage = {}): LoopSubmitResult | LoopNotifyHandle => {
    if ('role' in note) {
      const turn = startTurn();
      const attributes = loopUserAttributes(note);
      const id = attributes.promptId ?? 'p';
      const message: ContextMessage = {
        ...note,
        toolCalls: [],
        id: attributes.promptId,
        origin: attributes.origin as PromptOrigin | undefined,
      } as unknown as ContextMessage;
      pending.push({ kind: 'message', message });
      handles.set(id, {
        id,
        userMessageId: id,
        createdAt: '',
        state: 'running',
        message,
        launched: Promise.resolve(turn),
        completion: new Promise(() => {}),
      });
      return { id, acceptedAs: 'queue' };
    }
    const entry: PendingEntry = {
      kind:
        note.bypassMaxSteps === true
          ? 'handoff'
          : note.message !== undefined
            ? 'message'
            : 'continuation',
      message: note.message,
      onConsume: note.onConsume,
    };
    pending.push(entry);
    let dropped = false;
    return {
      get dropped() {
        return dropped;
      },
      drop: () => {
        if (dropped) return;
        dropped = true;
        const index = pending.indexOf(entry);
        if (index >= 0) pending.splice(index, 1);
        note.onDrop?.();
      },
    };
  };
  const stub = {
    async fireToolBatchStarting(event: ToolBatchStartingEvent) {
      const signal = new AbortController().signal;
      for (const hook of [...toolBatchStartingHooks]) {
        const decision = await hook(event, signal);
        if (decision !== undefined) return decision;
      }
      return undefined;
    },
    _serviceBrand: undefined,
    requester: {} as never,
    ready: async () => {},
    beforeStart: () => toDisposable(() => {}),
    hasPersistedState: false,
    baselineTools: () => [],
    update() {},
    history: () => [],
    historyRevision: () => 0,
    replaceHistory: () => false,
    async initializeHistory() {},
    async close() {},
    async retry() {
      return undefined;
    },
    abortTool() {},
    detachTool() {},
    suppressTaskNotifications() {},
    addActiveTool() {},
    removeActiveTool() {},
    remind() {},
    flushReminders() {},
    registerToolBatchStarting(hook: ToolBatchStartingHook) {
      toolBatchStartingHooks.push(hook);
      return toDisposable(() => {
        const index = toolBatchStartingHooks.indexOf(hook);
        if (index >= 0) toolBatchStartingHooks.splice(index, 1);
      });
    },
    async notifyClient(input: LoopNotifyMessage) {
      const steerable = active !== undefined;
      const created = notifyImpl(input as unknown as UserMessage);
      const id = 'id' in created ? created.id : 'p';
      return { prompt_id: id, created_at: new Date().toISOString(), state: 'running' as const, steered: steerable };
    },
    hooks,
    launches,
    cancels,
    startTurn,
    queue: { hasPendingRequests: hasPending },
    settleActive(result: TurnResult = { type: 'completed', steps: 0, truncated: false }) {
      releaseActiveResult?.(result);
    },
    submit: ((input: UserMessage, options?: LoopSubmitOptions) => {
      const turn = startTurn();
      const attributes = loopUserAttributes(input);
      const id = attributes.promptId ?? 'p';
      const message: ContextMessage = {
        ...input,
        toolCalls: [],
        id: attributes.promptId,
        origin: attributes.origin as PromptOrigin | undefined,
      } as unknown as ContextMessage;
      pending.push({ kind: 'prompt', message, onConsume: options?.onMaterialize });
      handles.set(id, {
        id,
        userMessageId: id,
        createdAt: '',
        state: 'running',
        message,
        launched: Promise.resolve(turn),
        completion: new Promise(() => {}),
      });
      return { id, acceptedAs: 'turn' };
    }) as IAgentLoopService['submit'],
    steer: async () => {},
    notify: notifyImpl as IAgentLoopService['notify'],
    sendNow: ((input: LoopNotify | UserMessage | readonly string[]) => {
      if (Array.isArray(input)) return Promise.resolve();
      return notifyImpl(input as LoopNotify | UserMessage);
    }) as IAgentLoopService['sendNow'],
    sendNowQueued: () => {},
    snapshot() {
      return {
        state: active !== undefined ? 'running' : 'idle',
        activeTurnId: active?.id,
        activePromptId: undefined,
        queue: [],
        notificationCount: 0,
        paused: false,
        hasPendingRequests: hasPending(),
        turn: undefined,
        activeRequestId: undefined,
      };
    },
    promptSnapshot: (id: string) => {
      const handle = handles.get(id);
      if (handle === undefined) return undefined;
      return {
        id: handle.id,
        userMessageId: handle.userMessageId,
        createdAt: handle.createdAt,
        state: handle.state,
        message: handle.message,
      };
    },
    promptHandle: (id: string) => handles.get(id),
    cancel(target: LoopCancelTarget | undefined, reason: unknown) {
      cancels.push({ turnId: target?.turnId, reason });
      if (target?.promptId !== undefined) {
        for (const barrier of barriers) {
          if (barrier.ownsPrompt(target.promptId)) return barrier.cancel(target.promptId, reason);
        }
        return true;
      }
      if (target?.turnId !== undefined && active?.id !== target.turnId) return false;
      if (active === undefined) return [...barriers].some((barrier) => barrier.cancel(undefined, reason));
      active.cancel(reason);
      return true;
    },
    loop: {
      get state() {
        return {
          status: active === undefined ? 'idle' : 'running',
          turn: active,
          inbox: {
            normal: pending.filter((entry) => entry.kind === 'prompt'),
            notify: pending.filter((entry) => entry.kind !== 'prompt'),
            remind: [],
          },
        };
      },
      tryAcquireHold: () => toDisposable(() => {}),
      subscribe: () => () => {},
    } as unknown as StubLoop['loop'],
    tryAcquireHold: () => ({ kind: 'quiescence', dispose: () => {} }),
    quiesceAndClose: () => Promise.resolve(),
    rawHistory: () => [],
    resetLoop: async () => {},
    registerLoopErrorHandler: errorHandlers.register,
    registerSuspensionBarrier(barrier: LoopSuspensionBarrier) {
      barriers.add(barrier);
      return toDisposable(() => { barriers.delete(barrier); });
    },
    async settled() {
      await Promise.all([...barriers].map((barrier) => barrier.settled()));
      return undefined;
    },
    drainNextBatch(context: { append(...messages: ContextMessage[]): void }) {
      const batch = pending.splice(0);
      if (batch.length === 0) return undefined;
      for (const entry of batch) {
        entry.onConsume?.();
        if (entry.message !== undefined && entry.message.content.length > 0)
          context.append(entry.message);
      }
      return { driver: { kind: batch[0]!.kind } };
    },
  } as unknown as StubLoop;
  return stub;
}
export async function runWillBeginStepHooks(
  loop: IAgentLoopService,
  firstStepOfTurn = false,
): Promise<void> {
  await loop.hooks.onWillBeginStep.run({
    turnId: 0,
    step: 0,
    firstStepOfTurn,
    signal: new AbortController().signal,
  });
}
export function stubWire(): IWireService {
  return stubAgentWire();
}
export function stubToolExecutor(): IAgentToolExecutorService {
  return ({
    _serviceBrand: undefined,
    execute: async function* () {},
    onBeforeExecuteTool: Event.None as Event<BeforeToolExecuteEvent>,
    onWillExecuteTool: Event.None as Event<WillExecuteToolEvent>,
    executor: { execute: async () => ({ content: [], isError: false } as never) } as never,
    registerHook: () => ({ dispose() {} }),
    registerLegacyStarting: () => ({ dispose() {} }),
    handlers: () => [],
    handler: () => undefined,
    handlerForCall: () => undefined,
    release: () => {},
    hooks: {
      onExecuteTool: new OrderedHookSlot<ResolvedToolExecutionHookContext>(),
      onDidExecuteTool: new OrderedHookSlot<ToolDidExecuteContext>(),
    },
    recordDupType: () => {},
    registerToolCallGuard: () => ({ dispose() {} }),
    registerUnavailableToolDescriber: () => ({ dispose() {} }),
    registerMissingToolDescriber: () => ({ dispose() {} }),
    registerResultSettler: () => ({ dispose() {} }),
    registerArgumentRewriter: () => ({ dispose() {} }),
    registerPermitting: () => ({ dispose() {} }),
  }) as unknown as IAgentToolExecutorService;
}
