import { toDisposable } from '#/_base/di/lifecycle';
import { AsyncEmitter, type IWaitUntilData } from '#/_base/event';
import { OrderedHookSlot } from '#/hooks';
import type {
  AgentToolHook,
  IAgentToolExecutorService,
} from '#/agent/toolExecutor/toolExecutor';
import type { IAgentTaskOutputService } from '#/features/task/agent/taskOutput';
import { memoryOutputStore } from '@moonshot-ai/core/tool/output-store';
import { textToolContent } from '@moonshot-ai/core/tool/tool-executor';
import { ToolExecutor } from '@moonshot-ai/core/tool/tool-executor';
import type {
  ToolExecutionEvent,
  ToolPrepareContext,
  ToolReturn,
  ToolResult,
} from '@moonshot-ai/core/tool/types';
import type {
  AgentToolContext,
  AgentToolDecisionContext,
  AgentToolAfterContext,
  AgentToolPrepared,
} from '#/agent/toolExecutor/toolExecutor';
import type {
  BeforeExecuteDecision,
  BeforeToolExecuteEvent,
  ResolvedToolExecutionHookContext,
  ToolDidExecuteContext,
  WillExecuteToolEvent,
} from '#test/harness/legacyTypes';

export function stubTaskOutputService(): IAgentTaskOutputService {
  const store = memoryOutputStore();
  return {
    _serviceBrand: undefined,
    open: (taskId: string) => store.open(taskId),
    appendTaskOutput: async () => {},
    writeTaskOutput: (taskId: string) => Promise.resolve(`/tmp/${taskId}/output.log`),
    readTaskOutputSnapshot: async () => undefined,
    readTaskOutputTail: async () => undefined,
    createCompletion: async () => ({ role: 'user', content: [], toolCalls: [] }) as never,
  } as unknown as IAgentTaskOutputService;
}

export interface ToolExecutorEventStubs {
  readonly executor: IAgentToolExecutorService & {
    readonly hooks: {
      readonly onExecuteTool: OrderedHookSlot<ResolvedToolExecutionHookContext>;
      readonly onDidExecuteTool: OrderedHookSlot<ToolDidExecuteContext>;
    };
    readonly onBeforeExecuteTool: (listener: (event: BeforeToolExecuteEvent) => void) => { dispose(): void };
    readonly onWillExecuteTool: (listener: (event: WillExecuteToolEvent) => void) => { dispose(): void };
    registerLegacyStarting(listener: (event: BeforeToolExecuteEvent) => void | Promise<void>): { dispose(): void };
  };
  readonly didExecuteSlot: OrderedHookSlot<ToolDidExecuteContext>;
  fireBeforeExecute(
    context: ResolvedToolExecutionHookContext,
  ): Promise<BeforeExecuteDecision | undefined>;
  fireWillExecute(
    data: IWaitUntilData<WillExecuteToolEvent>,
    signal: AbortSignal,
  ): Promise<void>;
}

export function stubToolExecutorEvents(): ToolExecutorEventStubs {
  const didExecuteSlot = new OrderedHookSlot<ToolDidExecuteContext>();
  const willEmitter = new AsyncEmitter<any>();
  const beforeListeners = new Set<(event: BeforeToolExecuteEvent) => void | Promise<void>>();
  const legacyListeners = new Set<(event: BeforeToolExecuteEvent) => void | Promise<void>>();
  const hooks: AgentToolHook[] = [];
  const willHandlers = new Set<(event: WillExecuteToolEvent) => void | Promise<void>>();
  const observerHandlers: Array<(event: ToolExecutionEvent<any, any, any>) => void> = [];

  const triggerBefore = async (
    context: ResolvedToolExecutionHookContext,
  ): Promise<BeforeExecuteDecision | undefined> => {
    const legacyEvent = legacyBeforeEvent(context);
    for (const listener of [...beforeListeners, ...legacyListeners]) {
      await listener(legacyEvent);
      if (legacyEvent.vetoed !== undefined) return { veto: legacyEvent.vetoed };
      if (legacyEvent.allowed) return { allow: true };
    }
    return undefined;
  };

  const executor: ToolExecutorEventStubs['executor'] = {
    _serviceBrand: undefined,
    execute: async function* () {},
    executor: new ToolExecutor([]),
    hooks: {
      onExecuteTool: new OrderedHookSlot<ResolvedToolExecutionHookContext>(),
      onDidExecuteTool: didExecuteSlot,
    },
    onBeforeExecuteTool: (listener) => {
      beforeListeners.add(listener);
      return toDisposable(() => beforeListeners.delete(listener));
    },
    onWillExecuteTool: (listener) => {
      willHandlers.add(listener as unknown as (event: WillExecuteToolEvent) => void | Promise<void>);
      return willEmitter.event(listener as never);
    },
    registerLegacyStarting: (listener) => {
      legacyListeners.add(listener);
      return toDisposable(() => legacyListeners.delete(listener));
    },
    registerToolCallGuard: () => ({ dispose() {} }),
    registerUnavailableToolDescriber: () => ({ dispose() {} }),
    registerMissingToolDescriber: () => ({ dispose() {} }),
    registerResultSettler: (hook) => {
      hooks.push({ afterExecute: hook });
      return toDisposable(() => {
        const index = hooks.findIndex((entry) => entry.afterExecute === hook);
        if (index >= 0) hooks.splice(index, 1);
      });
    },
    registerArgumentRewriter: (hook) => {
      hooks.push({ validating: hook as never });
      return toDisposable(() => {});
    },
    registerPermitting: (hook) => {
      hooks.push({ permitting: hook as never });
      return toDisposable(() => {});
    },
    registerRetiredTool: () => ({ dispose() {} }),
    registerHook(hook) {
      hooks.push(hook);
      if (hook.observe !== undefined) observerHandlers.push(hook.observe.bind(hook) as any);
      return toDisposable(() => {
        const index = hooks.indexOf(hook);
        if (index >= 0) hooks.splice(index, 1);
        if (hook.observe !== undefined) {
          const observerIndex = observerHandlers.indexOf(hook.observe.bind(hook));
          if (observerIndex >= 0) observerHandlers.splice(observerIndex, 1);
        }
      });
    },
    handlers: () => [],
    handler: () => undefined,
    handlerForCall: () => undefined,
    release: () => {},
    recordDupType: () => {},
  };

  const fireAfter = async (context: ToolDidExecuteContext): Promise<void> => {
    await didExecuteSlot.run(context);
    const nativeAfter = afterContextOf(context);
    let currentResult = nativeAfter.result;
    for (const hook of [...hooks]) {
      if (hook.afterExecute === undefined) continue;
      const replaced = await hook.afterExecute({ ...nativeAfter, result: currentResult } as never);
      if (replaced !== undefined) {
        currentResult = replaced;
        syncLegacyResult(context, replaced);
      }
    }
    const event = observeEventOf(context);
    for (const observer of observerHandlers) {
      observer(event);
    }
    for (const hook of [...hooks]) {
      hook.observe?.(event as never);
    }
  };

  const wrappedDidExecute = new Proxy(didExecuteSlot, {
    get(target, prop, receiver) {
      if (prop === 'run') {
        return async (context: ToolDidExecuteContext) => {
          await fireAfter(context);
        };
      }
      const value = Reflect.get(target, prop, receiver);
      return typeof value === 'function' ? value.bind(target) : value;
    },
  });

  const executorWithHooks = Object.assign(Object.create(executor), {
    hooks: {
      onExecuteTool: executor.hooks.onExecuteTool,
      onDidExecuteTool: wrappedDidExecute,
    },
  }) as ToolExecutorEventStubs['executor'];

  return {
    executor: executorWithHooks,
    didExecuteSlot: wrappedDidExecute,
    fireBeforeExecute: async (context) => {
      const first = await triggerBefore(context);
      if (first !== undefined) return first;
      const decisionContext = decisionContextOf(context);
      for (const hook of [...hooks]) {
        const validating = await hook.validating?.({
          call: decisionContext.call,
          taskId: decisionContext.taskId,
          args: decisionContext.args,
          context: decisionContext.context,
          signal: decisionContext.signal,
        } as ToolPrepareContext<unknown, AgentToolContext>);
        if (validating !== undefined && 'reject' in validating) {
          return { veto: oldResult(validating.result ?? { content: textToolContent(validating.reject), outcome: 'failed', reason: validating.reject }) };
        }
        const decision = await hook.starting?.(decisionContext);
        if (decision !== undefined && 'reject' in decision) {
          return { veto: oldResult(decision.result ?? { content: textToolContent(decision.reject), outcome: 'failed', reason: decision.reject }) };
        }
        if (decision !== undefined && 'skipPermitting' in decision) {
          return { allow: true };
        }
        const permitting = await hook.permitting?.(decisionContext);
        if (permitting !== undefined && 'reject' in permitting) {
          return { veto: oldResult(permitting.result ?? { content: textToolContent(permitting.reject), outcome: 'failed', reason: permitting.reject }) };
        }
      }
      for (const hook of willHandlers) await hook(legacyWillEvent(context));
      const metadata = (decisionContext.context as { metadata?: unknown }).metadata;
      return metadata === undefined ? undefined : { executionMetadata: metadata };
    },
    fireWillExecute: async (data, signal) => {
      await willEmitter.fireAsync(data, signal);
      const context = legacyWillEvent({
        ...data,
        toolCalls: [data.toolCall],
        signal,
      });
      for (const hook of willHandlers) await hook(context);
      const decisionContext = decisionContextOf({
        ...data,
        toolCalls: [data.toolCall],
        turnId: data.turnId,
        signal,
      });
      for (const hook of [...hooks]) {
        await hook.beforeExecute?.(decisionContext);
      }
    },
  };
}

class LegacyBeforeEventImpl {
  vetoed: BeforeExecuteDialogResult | undefined;
  allowed = false;
  private metadata: unknown;
  private readonly pending: Array<() => Promise<BeforeExecuteDecision | undefined>> = [];

  constructor(readonly context: ResolvedToolExecutionHookContext) {}

  veto(result: BeforeExecuteDialogResult): void {
    this.vetoed = result;
  }

  allow(): void {
    this.allowed = true;
  }

  pass(metadata?: unknown): void {
    this.metadata ??= metadata;
  }

  waitUntil(factory: () => Promise<BeforeExecuteDecision | undefined>): void {
    this.pending.push(factory);
  }

  async settle(): Promise<{ readonly metadata?: unknown; readonly veto?: BeforeExecuteDialogResult }> {
    for (const pending of this.pending) {
      const decision = await pending();
      if (decision?.veto !== undefined) return { veto: decision.veto };
      if (decision?.executionMetadata !== undefined) this.metadata ??= decision.executionMetadata;
    }
    return this.metadata === undefined ? {} : { metadata: this.metadata };
  }
}

type BeforeExecuteDialogResult = ToolDidExecuteContext['result'];

function legacyBeforeEvent(context: ResolvedToolExecutionHookContext): BeforeToolExecuteEvent & {
  readonly vetoed?: BeforeExecuteDialogResult;
  readonly allowed: boolean;
} {
  const event = new LegacyBeforeEventImpl(context);
  return event as unknown as BeforeToolExecuteEvent & {
    readonly vetoed?: BeforeExecuteDialogResult;
    readonly allowed: boolean;
  };
}

function legacyWillEvent(context: ResolvedToolExecutionHookContext): WillExecuteToolEvent {
  return {
    turnId: context.turnId,
    toolCall: context.toolCall,
    execution: context.execution,
    args: context.args,
    waitUntil: () => {},
  } as WillExecuteToolEvent;
}

function decisionContextOf(context: ResolvedToolExecutionHookContext): AgentToolDecisionContext {
  const call = context.toolCall;
  return {
    call,
    taskId: 'stub-task',
    args: context.args,
    signal: context.signal,
    context: {
      origin: 'loop',
      turnId: context.turnId,
      trace: context.trace,
      ...(context.tool === undefined ? {} : { tool: context.tool }),
    },
    prepared: {
      approvalRule: context.execution.approvalRule ?? call.name,
      ...(context.execution.accesses === undefined ? {} : { accesses: context.execution.accesses }),
      ...(context.execution.display === undefined ? {} : { display: context.execution.display }),
      ...(context.execution.description === undefined ? {} : { description: context.execution.description }),
      ...(context.execution.matchesRule === undefined ? {} : { matchesRule: context.execution.matchesRule }),
    },
    defer: () => {},
  };
}

function afterContextOf(context: ToolDidExecuteContext): AgentToolAfterContext {
  const result = oldResultToNative(context.result);
  const call = context.toolCall;
  return {
    call,
    taskId: 'stub-task',
    args: context.args,
    signal: context.signal,
    context: { origin: 'loop', turnId: context.turnId, trace: context.trace },
    prepared: { approvalRule: context.toolCall.name },
    fields: {},
    result,
    set: () => {},
    defer: () => {},
  };
}

function observeEventOf(context: ToolDidExecuteContext): ToolExecutionEvent {
  const result = oldResultToNative(context.result);
  const fields: Record<string, unknown> = {
    ...(context.result.isError === undefined ? {} : { isError: context.result.isError }),
  };
  const snapshot = {
    id: context.toolCall.id,
    taskId: `task-${context.toolCall.id}`,
    name: context.toolCall.name,
    status: result.outcome.type === 'success' ? 'success' as const : 'failed' as const,
    phase: 'after-execute' as const,
    args: context.args,
    timing: { total: { startedAt: 0, endedAt: 0, elapsedMs: 0 }, execute: { startedAt: 0, endedAt: 0, elapsedMs: 0 } },
    detached: false,
    fields,
    prepared: {
      approvalRule: context.toolCall.name,
      ...(context.accesses === undefined ? {} : { accesses: context.accesses }),
    } as AgentToolPrepared,
    result,
  };
  const handler = {
    taskId: snapshot.taskId,
    snapshot: () => snapshot,
    fields: () => fields,
    output: () => ({ totalBytes: 0, preview: '', truncated: false }),
  };
  return {
    type: 'change',
    call: context.toolCall,
    context: { origin: 'loop', turnId: context.turnId, trace: context.trace },
    handler: handler as never,
    previous: snapshot as never,
    snapshot: snapshot as never,
  } as never;
}

function syncLegacyResult(context: ToolDidExecuteContext, result: ToolResult): void {
  const content = result.content;
  const target = context.result as {
    output: ToolDidExecuteContext['result']['output'];
    isError?: boolean;
    stopTurn?: boolean;
    stopTurnReason?: string;
  };
  target.output = content.every((part) => part.type === 'text')
    ? content.map((part) => (part.type === 'text' ? part.text : '')).join('')
    : content;
  target.isError = result.outcome.type === 'success' ? undefined : true;
  if (result.stopTurn === true) target.stopTurn = true;
  if (result.stopTurnReason !== undefined) target.stopTurnReason = result.stopTurnReason;
}

function oldResult(result: ToolReturn): ToolDidExecuteContext['result'] {
  return {
    output: result.content.every((part) => part.type === 'text')
      ? result.content.map((part) => (part.type === 'text' ? part.text : '')).join('\n')
      : result.content,
    isError: result.outcome === 'failed' ? true : undefined,
    ...(result.stopTurn === true ? { stopTurn: true } : {}),
    ...(result.stopTurnReason === undefined ? {} : { stopTurnReason: result.stopTurnReason }),
  };
}

function oldResultToNative(result: ToolDidExecuteContext['result']): ToolResult {
  const output = result.output;
  const content = typeof output === 'string' ? textToolContent(output) : output;
  return {
    toolCallId: 'stub-call',
    content,
    outcome: result.isError === true
      ? {
          type: 'failed',
          error: {
            outcome: 'failed',
            type: 'error',
            phase: 'execute',
            reason: typeof output === 'string' ? output : output.map((part) => part.type === 'text' ? part.text : '').join('\n'),
          },
        }
      : { type: 'success' },
    ...(result.stopTurn === true ? { stopTurn: true } : {}),
    ...(result.stopTurnReason === undefined ? {} : { stopTurnReason: result.stopTurnReason }),
  };
}
