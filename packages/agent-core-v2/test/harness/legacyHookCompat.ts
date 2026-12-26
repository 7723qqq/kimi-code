import type { ContentPart, ToolCall } from '@moonshot-ai/core/llm/message';
import type { ToolResult, ToolStartingDecision } from '@moonshot-ai/core/tool/types';
import type { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { AgentToolAfterContext, AgentToolDecisionContext } from '#/agent/toolExecutor/toolExecutor';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import {
  toolResultDataToReturn,
  toolResultDataToToolResult,
  didExecuteContextOf,
  type AgentToolResultData,
} from '#/agent/toolExecutor/toolResult';
import type {
  BeforeExecuteDecision,
  BeforeToolExecuteEvent,
  ResolvedToolExecutionHookContext,
  ToolDidExecuteContext,
  ToolExecutionOutcome,
  ToolExecutionView,
  WillExecuteToolEvent,
} from './legacyTypes';

interface BeforeListener {
  readonly listener: (event: BeforeToolExecuteEvent) => void | Promise<void>;
}
interface WillListener {
  readonly listener: (event: WillExecuteToolEvent) => void | Promise<void>;
}
interface DidListener {
  readonly id: string;
  readonly handler: (
    context: ToolDidExecuteContext,
    next: () => Promise<void>,
  ) => void | Promise<void>;
}
interface ExecuteListener {
  readonly id: string;
  readonly handler: (
    context: ResolvedToolExecutionHookContext,
    next: () => Promise<void>,
  ) => void | Promise<void>;
}
interface State {
  readonly legacyStarting: BeforeListener[];
  readonly before: BeforeListener[];
  readonly will: WillListener[];
  readonly did: DidListener[];
  readonly execute: ExecuteListener[];
  registered: boolean;
  readonly pendingExecute: Map<
    string,
    {
      releaseNext: () => void;
      done: Promise<void>;
      error: unknown;
      context: ResolvedToolExecutionHookContext;
    }
  >;
}
const states = new WeakMap<object, State>();

function stateOf(executor: IAgentToolExecutorService): State {
  let state = states.get(executor as object);
  if (state === undefined) {
    state = {
      legacyStarting: [],
      before: [],
      will: [],
      did: [],
      execute: [],
      registered: false,
      pendingExecute: new Map(),
    };
    states.set(executor as object, state);
  }
  if (!state.registered) {
    state.registered = true;
    const current = state;
    executor.registerHook({
      starting: async (context) => {
        const decision = await runBeforeHooks(current, context);
        if (decision !== undefined) return decision;
        return runExecuteBefore(current, context);
      },
      beforeExecute: async (context) => {
        await runWillHooks(current, context);
      },
      afterExecute: async (context) => {
        const executeResult = await runExecuteAfter(current, context);
        if (executeResult !== undefined) return executeResult;
        return runDidHooks(current, context);
      },
    });
  }
  return state;
}

export function registerLegacyBeforeExecute(
  executor: IAgentToolExecutorService,
  listener: (event: BeforeToolExecuteEvent) => void | Promise<void>,
): { dispose(): void } {
  const state = stateOf(executor);
  const entry = { listener };
  state.before.push(entry);
  return { dispose: () =>{  remove(state.before, entry); } };
}

export function registerLegacyStarting(
  executor: IAgentToolExecutorService,
  listener: (event: BeforeToolExecuteEvent) => void | Promise<void>,
): { dispose(): void } {
  const state = stateOf(executor);
  const entry = { listener };
  state.legacyStarting.push(entry);
  return { dispose: () =>{  remove(state.legacyStarting, entry); } };
}

export function registerLegacyWillExecute(
  executor: IAgentToolExecutorService,
  listener: (event: WillExecuteToolEvent) => void | Promise<void>,
): { dispose(): void } {
  const state = stateOf(executor);
  const entry = { listener };
  state.will.push(entry);
  return { dispose: () =>{  remove(state.will, entry); } };
}

export function registerLegacyDidExecute(
  executor: IAgentToolExecutorService,
  id: string,
  handler: DidListener['handler'],
): { dispose(): void } {
  const state = stateOf(executor);
  const entry = { id, handler };
  state.did.push(entry);
  return { dispose: () =>{  remove(state.did, entry); } };
}

export function registerLegacyExecuteTool(
  executor: IAgentToolExecutorService,
  id: string,
  handler: ExecuteListener['handler'],
): { dispose(): void } {
  const state = stateOf(executor);
  const entry = { id, handler };
  state.execute.push(entry);
  return { dispose: () =>{  remove(state.execute, entry); } };
}

export async function runLegacyDidExecute(
  executor: IAgentToolExecutorService,
  context: ToolDidExecuteContext,
): Promise<void> {
  const legacy = executor as unknown as {
    readonly hooks?: {
      readonly onDidExecuteTool?: { run?(context: ToolDidExecuteContext): Promise<void> };
    };
  };
  if (legacy.hooks?.onDidExecuteTool?.run !== undefined) {
    await legacy.hooks.onDidExecuteTool.run(context);
    return;
  }
  const state = states.get(executor as object);
  if (state === undefined) return;
  await runDidHooksRaw(state, context);
}

function remove<T>(list: T[], entry: T): void {
  const index = list.indexOf(entry);
  if (index >= 0) list.splice(index, 1);
}

function legacyView(context: AgentToolDecisionContext): ToolExecutionView {
  const metadata = toolExecutionMetadata(context.prepared, context.call.name);
  return {
    ...(metadata ?? { approvalRule: context.call.name }),
    execute: () => Promise.resolve({ output: '' }),
  };
}

function legacyContext(context: AgentToolDecisionContext): ResolvedToolExecutionHookContext {
  return {
    turnId: context.context.turnId,
    signal: context.signal,
    trace: context.context.trace,
    toolCall: { ...context.call, arguments: JSON.stringify(context.args) },
    toolCalls: [context.call],
    tool: (context.context as { tool?: unknown }).tool,
    args: context.args,
    execution: legacyView(context),
    origin: context.context.origin,
  };
}

async function runBeforeHooks(
  state: State,
  context: AgentToolDecisionContext,
): Promise<ToolStartingDecision | void> {
  if (state.legacyStarting.length === 0 && state.before.length === 0) return undefined;
  const base = legacyContext(context);
  const events: LegacyBeforeEvent[] = [];
  let immediateDecision: { veto?: AgentToolResultData; allow?: boolean } | undefined;
  for (const entry of [...state.legacyStarting, ...state.before]) {
    const event = new LegacyBeforeEvent(base);
    events.push(event);
    await entry.listener(event as unknown as BeforeToolExecuteEvent);
    event.close();
    if (event.vetoResult !== undefined) {
      immediateDecision = { veto: event.vetoResult };
      break;
    }
    if (event.allowed) {
      immediateDecision = { allow: true };
      break;
    }
  }
  if (immediateDecision === undefined) {
    for (const event of events) {
      for (const factory of event.pending) {
        const decision = await factory();
        if (decision?.veto !== undefined) {
          immediateDecision = { veto: decision.veto };
          break;
        }
        if (decision?.executionMetadata !== undefined) event.setMetadata(decision.executionMetadata);
      }
      if (immediateDecision !== undefined) break;
    }
  }
  let metadata: unknown;
  for (const event of events) {
    if (event.passMetadata !== undefined) event.setMetadata(event.passMetadata);
    if (event.passMetadata !== undefined) metadata = event.passMetadata;
  }
  if (metadata !== undefined) {
    (context.context as { metadata?: unknown }).metadata = metadata;
  }
  if (immediateDecision?.veto !== undefined) {
    return rejectionFor(context, immediateDecision.veto);
  }
  if (immediateDecision?.allow === true) return { skipPermitting: true };
  return undefined;
}

function rejectionFor(
  context: AgentToolDecisionContext,
  result: AgentToolResultData,
): ToolStartingDecision {
  const text = typeof result.output === 'string'
    ? result.output
    : result.output.map((part) => (part.type === 'text' ? part.text : '')).join('');
  return {
    reject: text,
    result: toolResultDataToReturn(result, context.call.name),
  };
}

class LegacyBeforeEvent {
  vetoResult: AgentToolResultData | undefined;
  allowed = false;
  passMetadata: unknown;
  readonly pending: Array<() => Promise<BeforeExecuteDecision | undefined>> = [];
  private open = true;
  readonly turnId: number;
  readonly signal: AbortSignal;
  readonly trace: unknown;
  readonly toolCall: ToolCall;
  readonly toolCalls: readonly ToolCall[];
  readonly tool: unknown;
  readonly args: unknown;
  readonly execution: ToolExecutionView;

  constructor(context: ResolvedToolExecutionHookContext) {
    this.turnId = context.turnId;
    this.signal = context.signal;
    this.trace = context.trace;
    this.toolCall = context.toolCall;
    this.toolCalls = context.toolCalls;
    this.tool = context.tool;
    this.args = context.args;
    this.execution = context.execution;
  }

  veto(result: AgentToolResultData): void {
    this.assertOpen('veto');
    this.vetoResult ??= result;
  }

  allow(): void {
    this.assertOpen('allow');
    this.allowed = true;
  }

  pass(metadata?: unknown): void {
    this.assertOpen('pass');
    this.passMetadata ??= metadata;
  }

  waitUntil(factory: () => Promise<BeforeExecuteDecision | undefined>): void {
    this.assertOpen('waitUntil');
    this.pending.push(factory);
  }

  setMetadata(metadata: unknown): void {
    this.passMetadata = metadata;
  }

  close(): void {
    this.open = false;
  }

  private assertOpen(statement: string): void {
    if (!this.open) throw new Error(`${statement} can NOT be called asynchronously`);
  }
}

async function runWillHooks(state: State, context: AgentToolDecisionContext): Promise<void> {
  if (state.will.length === 0) return;
  const base = legacyContext(context);
  const pending: Array<Promise<void>> = [];
  for (const entry of [...state.will]) {
    const event = legacyWillEvent(base, pending);
    await entry.listener(event);
  }
  await Promise.all(pending);
}

function legacyWillEvent(
  context: ResolvedToolExecutionHookContext,
  pending: Array<Promise<void>>,
): WillExecuteToolEvent {
  let open = true;
  const event: WillExecuteToolEvent = {
    turnId: context.turnId,
    toolCall: context.toolCall,
    execution: context.execution,
    args: context.args,
    waitUntil(promise: Promise<void>) {
      if (!open) throw new Error('waitUntil can NOT be called asynchronously');
      pending.push(promise);
    },
  };
  queueMicrotask(() => {
    open = false;
  });
  return event;
}

async function runExecuteBefore(
  state: State,
  context: AgentToolDecisionContext,
): Promise<ToolStartingDecision | void> {
  if (state.execute.length === 0) return undefined;
  const legacyCtx = legacyContext(context);
  let releaseNext = (): void => {};
  const nextReturn = new Promise<void>((resolve) => {
    releaseNext = resolve;
  });
  let resolveNextCalled = (): void => {};
  const nextCalled = new Promise<void>((resolve) => {
    resolveNextCalled = resolve;
  });
  let hookError: unknown;
  const run = async (): Promise<void> => {
    const chain = async (index: number): Promise<void> => {
      const entry = state.execute[index];
      if (entry === undefined) return;
      let called = false;
      await entry.handler(legacyCtx, async () => {
        if (called) return;
        called = true;
        resolveNextCalled();
        await nextReturn;
        await chain(index + 1);
      });
    };
    await chain(0);
  };
  const done = run().catch((error: unknown) => {
    hookError = error;
  }).finally(() => {
    resolveNextCalled();
  });
  await Promise.race([nextCalled, done]);
  if (hookError !== undefined) {
    return rejectionFor(context, { output: executeHookError(context.call.name, hookError), isError: true });
  }
  state.pendingExecute.set(context.taskId, { releaseNext, done, error: hookError, context: legacyCtx });
  return undefined;
}

async function runExecuteAfter(
  state: State,
  context: AgentToolAfterContext,
): Promise<ToolResult | undefined> {
  const pending = state.pendingExecute.get(context.taskId);
  if (pending === undefined) return undefined;
  state.pendingExecute.delete(context.taskId);
  pending.releaseNext();
  await pending.done;
  if (pending.error !== undefined) {
    return toolResultDataToToolResult(context, {
      output: executeHookError(context.call.name, pending.error),
      isError: true,
    });
  }
  return undefined;
}

function executeHookError(name: string, error: unknown): string {
  return `onExecuteTool hook failed for "${name}": ${
    error instanceof Error ? error.message : String(error)
  }`;
}

async function runDidHooks(
  state: State,
  context: AgentToolAfterContext,
): Promise<ToolResult | undefined> {
  if (state.did.length === 0) return undefined;
  const old = didExecuteContextOf(context);
  try {
    await runDidChain(state, old);
  } catch (error) {
    return toolResultDataToToolResult(context, {
      output: `onDidExecuteTool hook failed for "${context.call.name}": ${
        error instanceof Error ? error.message : String(error)
      }`,
      isError: true,
    });
  }
  return resultFromLegacyContext(context, old);
}

async function runDidHooksRaw(state: State, context: ToolDidExecuteContext): Promise<void> {
  await runDidChain(state, context);
}

async function runDidChain(state: State, context: ToolDidExecuteContext): Promise<void> {
  let index = 0;
  const run = async (): Promise<void> => {
    while (index < state.did.length) {
      const entry = state.did[index]!;
      index += 1;
      let chained = false;
      await entry.handler(context, async () => {
        chained = true;
        await run();
      });
      if (!chained) return;
    }
  };
  await run();
}

function resultFromLegacyContext(
  context: AgentToolAfterContext,
  legacy: ToolDidExecuteContext,
): ToolResult | undefined {
  const result = legacy.result;
  const data: AgentToolResultData = {
    output: result.output,
    ...(result.isError === true ? { isError: true } : {}),
    ...(legacy.stopTurn === true ? { stopTurn: true } : {}),
    ...(legacy.stopTurnReason === undefined ? {} : { stopTurnReason: legacy.stopTurnReason }),
    ...(result.note === undefined ? {} : { note: result.note }),
    ...(result.brief === undefined ? {} : { brief: result.brief }),
    ...(result.spill === undefined ? {} : { spill: result.spill }),
    ...(result.truncated === undefined ? {} : { truncated: result.truncated }),
  };
  const outputChanged = data.output !== context.result.content
    && !(typeof data.output === 'string'
      && data.output === context.result.content.map((part) => (part.type === 'text' ? part.text : '')).join(''));
  if (!outputChanged && data.isError !== true && data.stopTurn !== true) return undefined;
  return toolResultDataToToolResult(context, data);
}

export function legacyResultText(result: AgentToolResultData): string {
  return typeof result.output === 'string'
    ? result.output
    : result.output.map((part: ContentPart) => (part.type === 'text' ? part.text : '')).join('');
}

export type { ToolExecutionOutcome };
