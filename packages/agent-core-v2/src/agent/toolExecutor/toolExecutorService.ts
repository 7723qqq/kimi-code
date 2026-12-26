import { Service } from '#/_base/di/service';
import { toDisposable, type IDisposable } from '#/_base/di/lifecycle';
import { LifecycleScope } from '#/app/scopes';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { defineState } from '#/state/state';
import { toErrorMessage } from '#/_base/errors/errorMessage';
import type { DeprecatedToolCalledEvent, ToolCallEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolRegistryService, type ToolRegistryChange } from '#/agent/toolRegistry/toolRegistry';
import { buildBashSleepExecutedEvent } from '#/agent/tools/os/bash/bashSleep';
import { IAgentTaskOutputService } from '#/features/task/agent/taskOutput';
import {
  isConcurrencySafe,
  type AnyNativeExecutableTool,
  type ToolResultSpill,
  type ToolSource,
} from '#/tool/toolContract';
import type { ToolCall } from '@moonshot-ai/core/llm/message';
import type {
  ToolExecutionEvent,
  ToolExecutorHook,
  ToolResult as CoreToolResult,
} from '@moonshot-ai/core/tool/types';
import { createToolExecutorHookRegistry, type ToolExecutorHookMap, type ToolExecutorHookRegistry } from '@moonshot-ai/core/hook/tool-executor/registry';
import type { HookImplementerRegistration } from '@moonshot-ai/core/hook/registry';
import { memoryOutputStore } from '@moonshot-ai/core/tool/output-store';
import { ToolExecutor } from '@moonshot-ai/core/tool/tool-executor';
import {
  isSyntheticToolResult,
  progressToolFields,
  settledToolNote,
  telemetryToolDurationMs,
  toolExecutionMetadata,
  type AgentToolPreparation,
} from './toolPrepared';

import {
  IAgentToolExecutorService,
  type AgentToolContext,
  type AgentToolDecisionContext,
  type AgentToolExecutionHandler,
  type AgentToolExecutor,
  type AgentToolFields,
  type AgentToolHook,
  type AgentToolArgsRewriteHook,
  type AgentToolPermitHook,
  type AgentToolResultSettleHook,
  type MissingToolDescriber,
  type ToolCallDupType,
  type ToolCallGuard,
  type ToolExecutionResult,
  type ToolExecutorExecuteOptions,
  type UnavailableToolDescriber,
} from './toolExecutor';
import { ToolCallStarted, ToolProgress, ToolUpdated, ToolResultEvent } from './toolExecutorEvents';
import { splitSettledToolContent, type ToolOutputContent } from './toolResult';
import { createControlledPromise, ToolScheduler, type ControlledPromise } from './toolScheduler';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

export { abortedToolOutput } from '#/_base/utils/abort';

export const toolExecutorToolCallDupTypesKey = defineState<Map<string, ToolCallDupType>>(
  'toolExecutor.toolCallDupTypes',
  () => new Map(),
);
export const toolExecutorDupTypeTurnIdKey = defineState<number | undefined>(
  'toolExecutor.dupTypeTurnId',
  () => undefined as number | undefined,
);

interface LeaseTicket {
  readonly taskId: string;
  readonly batch: SchedulerBatch;
  readonly leased: ControlledPromise<() => void>;
  concurrencySafe: boolean;
  signal?: AbortSignal;
  abortListener?: () => void;
  ready: boolean;
  done: boolean;
}

interface SchedulerBatch {
  readonly scheduler: ToolScheduler<void>;
  readonly tickets: LeaseTicket[];
  handlers: number;
}

export class AgentToolExecutorService extends Service implements IAgentToolExecutorService {
  declare readonly _serviceBrand: undefined;
  readonly executor: AgentToolExecutor;

  private readonly hookRegistry: ToolExecutorHookRegistry<AgentToolContext, AgentToolPreparation>;
  private hookSeq = 0;
  private readonly tools = new Map<string, AnyNativeExecutableTool>();
  private readonly retiredTools = new Set<string>();
  private cachedSourcesRevision = -1;
  private cachedSources = new Map<string, ToolSource>();
  private readonly toolCallGuards = new Set<ToolCallGuard>();
  private unavailableToolDescriber: UnavailableToolDescriber | undefined;
  private missingToolDescriber: MissingToolDescriber | undefined;
  private readonly batches = new Map<string, SchedulerBatch>();
  private readonly batchByTask = new Map<string, string>();
  private readonly tickets = new Map<string, LeaseTicket>();
  private readonly liveHandlers = new Map<string, AgentToolExecutionHandler>();
  private readonly taskIdsByCall = new Map<string, string[]>();
  private readonly announced = new WeakSet<object>();
  private readonly completed = new WeakSet<object>();
  private readonly progressByHandler = new WeakMap<object, string>();
  private readonly statusByHandler = new WeakMap<object, string>();

  constructor(
    @IAgentToolRegistryService private readonly registry: IAgentToolRegistryService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @IAgentTaskOutputService private readonly taskOutputs: IAgentTaskOutputService | undefined,
    @IAgentStateService private readonly states: IAgentStateService,
  ) {
    super();
    this.states.contributeState(toolExecutorToolCallDupTypesKey);
    this.states.contributeState(toolExecutorDupTypeTurnIdKey);
    this.hookRegistry = createToolExecutorHookRegistry<AgentToolContext, AgentToolPreparation>();
    const resetHook: AgentToolHook = {
      starting: (context) => {
        if (context.context.turnId !== this.dupTypeTurnId) {
          this.dupTypeTurnId = context.context.turnId;
          this.toolCallDupTypes.clear();
        }
      },
    };
    const forkHook: AgentToolHook = {
      starting: (context) => {
        this.attachHookTool(context);
        const source: ToolSource = this.toolSource(context.call.name);
        for (const guard of this.toolCallGuards) {
          const reason = guard({ name: context.call.name, source });
          if (reason !== undefined) return { reject: reason };
        }
        return;
      },
      beforeExecute: (context) => {
        this.attachHookTool(context);
      },
    };
    const internalHook: AgentToolHook = {
      beforeExecute: async (context) => {
        if (this.retiredTools.has(context.call.name)) {
          const properties: DeprecatedToolCalledEvent = {
            turn_id: context.context.turnId,
            tool_call_id: context.call.id,
            tool_name: context.call.name,
            request_id: context.context.trace?.requestId,
          };
          this.telemetry.track2('deprecated_tool_called', properties);
        }
        const execution = toolExecutionMetadata(context.prepared, context.call.name);
        if (execution === undefined) return;
        const ticket = this.tickets.get(context.taskId);
        if (ticket === undefined) return;
        ticket.concurrencySafe = isConcurrencySafe(execution);
        ticket.signal = context.signal;
        ticket.ready = true;
        if (context.signal.aborted) {
          this.settleTicket(context.taskId, context.signal.reason);
        } else {
          ticket.abortListener = () => {
            this.settleTicket(context.taskId, context.signal.reason);
          };
          context.signal.addEventListener('abort', ticket.abortListener, { once: true });
          this.drainBatch(ticket.batch);
        }
        const release = await ticket.leased;
        this.tickets.delete(context.taskId);
        context.defer(release);
      },
      observe: (event) => {
        this.observe(event);
      },
    };
    this.mountHook('toolExecutor:reset', resetHook);
    this.mountHook('toolExecutor:fork', forkHook);
    const participants = this.hookRegistry.hook;
    const persistentHook: ToolExecutorHook<AgentToolContext, AgentToolPreparation> = {
      validating: (context) => participants.validating?.(context),
      starting: (context) => participants.starting?.(context),
      permitting: (context) => participants.permitting?.(context),
      beforeExecute: async (context) => {
        await participants.beforeExecute?.(context);
        await internalHook.beforeExecute?.(context);
      },
      afterExecute: (context) => participants.afterExecute?.(context),
      observe: (event) => {
        participants.observe?.(event);
        internalHook.observe?.(event);
      },
    };
    this.executor = new ToolExecutor([], {
      outputStore: this.taskOutputs ?? memoryOutputStore(),
      preflight: (call) => this.preflightMessage(call),
      hook: persistentHook,
    });
    for (const reference of registry.listReferences()) {
      const tool = registry.resolve(reference.name);
      if (tool !== undefined) this.registerTool(tool);
    }
    this._register(registry.onDidChange((change) => {
      this.registryChanged(change);
    }));
  }

  private attachHookTool(context: AgentToolDecisionContext): void {
    const tool = this.registry.resolve(context.call.name);
    if (tool !== undefined) {
      (context.context as { tool?: AnyNativeExecutableTool }).tool = tool;
    }
  }

  private mountHook(id: string, hook: AgentToolHook): IDisposable {
    const registry = this.hookRegistry;
    if (hook.validating !== undefined) {
      registry.addToolHook({ id, point: 'validating', hook: hook.validating.bind(hook) as never });
    }
    if (hook.starting !== undefined) {
      registry.addToolHook({ id, point: 'starting', hook: hook.starting.bind(hook) as never });
    }
    if (hook.permitting !== undefined) {
      registry.addToolHook({ id, point: 'permitting', hook: hook.permitting.bind(hook) as never });
    }
    if (hook.beforeExecute !== undefined) {
      registry.addToolHook({ id, point: 'beforeExecute', hook: hook.beforeExecute.bind(hook) as never });
    }
    if (hook.afterExecute !== undefined) {
      registry.addToolHook({ id, point: 'afterExecute', hook: hook.afterExecute.bind(hook) as never });
    }
    if (hook.observe !== undefined) {
      registry.addToolHook({ id, point: 'observe', hook: hook.observe.bind(hook) as never });
    }
    return toDisposable(() => {
      registry.remove(id);
    });
  }

  private mountImplementer(
    registration: HookImplementerRegistration<ToolExecutorHookMap<AgentToolContext, AgentToolPreparation>>,
  ): IDisposable {
    const id = `toolExecutor:implementer:${++this.hookSeq}`;
    this.hookRegistry.addToolImplementer({ ...registration, id });
    return toDisposable(() => {
      this.hookRegistry.remove(id);
    });
  }

  private get toolCallDupTypes(): Map<string, ToolCallDupType> {
    return this.states.get(toolExecutorToolCallDupTypesKey);
  }

  private toolSource(name: string): ToolSource {
    if (this.cachedSourcesRevision !== this.registry.revision) {
      const next = new Map<string, ToolSource>();
      for (const reference of this.registry.listReferences()) {
        next.set(reference.name, reference.source);
      }
      this.cachedSources = next;
      this.cachedSourcesRevision = this.registry.revision;
    }
    return this.cachedSources.get(name) ?? 'builtin';
  }

  private preflightMessage(call: ToolCall): string | undefined {
    const toolName = call.name;
    const tool = this.registry.resolve(toolName);
    if (tool === undefined) {
      if (this.executor.list().some((entry) => entry.name === toolName)) return undefined;
      return this.missingToolDescriber?.(toolName) ?? `Tool "${toolName}" not found`;
    }
    const source = this.toolSource(toolName);
    for (const guard of this.toolCallGuards) {
      const denied = guard({ name: toolName, source });
      if (denied !== undefined) return denied;
    }
    const unavailable = this.unavailableToolDescriber?.(toolName);
    if (unavailable !== undefined) return unavailable;
    return undefined;
  }

  private get dupTypeTurnId(): number | undefined {
    return this.states.get(toolExecutorDupTypeTurnIdKey);
  }

  private set dupTypeTurnId(value: number | undefined) {
    this.states.set(toolExecutorDupTypeTurnIdKey, value);
  }

  registerResultSettler(hook: AgentToolResultSettleHook): IDisposable {
    return this.mountImplementer({ point: 'afterExecute', hook });
  }

  registerArgumentRewriter(hook: AgentToolArgsRewriteHook): IDisposable {
    return this.mountImplementer({ point: 'validating', hook: hook as never });
  }

  registerPermitting(hook: AgentToolPermitHook): IDisposable {
    return this.mountImplementer({ point: 'permitting', hook: hook as never });
  }

  registerRetiredTool(tool: AnyNativeExecutableTool): IDisposable {
    this.retiredTools.add(tool.name);
    this.registerTool(tool);
    return toDisposable(() => {
      if (this.tools.get(tool.name) !== tool) return;
      this.executor.removeExecute(tool);
      this.tools.delete(tool.name);
      this.retiredTools.delete(tool.name);
    });
  }

  registerHook(hook: AgentToolHook): IDisposable {
    return this.mountHook(`toolExecutor:hook:${++this.hookSeq}`, hook);
  }

  registerToolCallGuard(guard: ToolCallGuard) {
    this.toolCallGuards.add(guard);
    return toDisposable(() => {
      this.toolCallGuards.delete(guard);
    });
  }

  registerUnavailableToolDescriber(describer: UnavailableToolDescriber) {
    this.unavailableToolDescriber = describer;
    return toDisposable(() => {
      if (this.unavailableToolDescriber === describer) this.unavailableToolDescriber = undefined;
    });
  }

  registerMissingToolDescriber(describer: MissingToolDescriber) {
    this.missingToolDescriber = describer;
    return toDisposable(() => {
      if (this.missingToolDescriber === describer) this.missingToolDescriber = undefined;
    });
  }

  async *execute(
    calls: ToolCall[],
    options: ToolExecutorExecuteOptions,
  ): AsyncIterable<ToolExecutionResult> {
    const started: StartedToolCall[] = [];
    let stopped = false;
    for (const call of calls) {
      if (stopped) {
        yield skippedToolResult(call);
        continue;
      }
      const startedAt = Date.now();
      const handler = this.executor.execute(call, {
        origin: options.origin ?? 'loop',
        turnId: options.turnId,
        trace: options.trace,
        steerSignal: options.steerSignal,
      });
      const entry: StartedToolCall = { call, handler, startedAt };
      started.push(entry);
      this.watchAbort(entry, options.signal);
      const prepared = await this.awaitPrepared(handler);
      const metadata = toolExecutionMetadata(prepared, call.name);
      if (metadata?.stopBatchAfterThis === true) {
        stopped = true;
      }
    }
    const pending = new Map<StartedToolCall, Promise<SettledToolCall>>();
    for (const entry of started) {
      pending.set(
        entry,
        Promise.resolve(
          entry.handler.then(
            (response): SettledToolCall => ({
              entry,
              response: response as unknown as CoreToolResult,
            }),
            (error: unknown): SettledToolCall => ({ entry, error }),
          ),
        ),
      );
    }
    while (pending.size > 0) {
      const settled = await Promise.race(pending.values());
      pending.delete(settled.entry);
      if ('error' in settled) {
        yield failedToolResult(settled.entry, settled.error);
        continue;
      }
      yield this.executionResult(settled.entry, settled.response);
    }
  }

  private async awaitPrepared(
    handler: StartedToolCall['handler'],
  ): Promise<ReturnType<typeof handler.snapshot>['prepared']> {
    await new Promise<void>((resolve) => {
      let done = false;
      let dispose: () => void = () => {};
      const finish = (): void => {
        if (done) return;
        done = true;
        dispose();
        resolve();
      };
      const check = (): void => {
        const snapshot = handler.snapshot();
        if (snapshot.prepared !== undefined || snapshot.status !== 'running') finish();
      };
      dispose = handler.observe((event) => {
        if (event.type === 'change') check();
      });
      void handler.then(finish, finish);
      check();
    });
    return handler.snapshot().prepared;
  }

  private watchAbort(entry: StartedToolCall, signal: AbortSignal): void {
    const stop = (): void => {
      void entry.handler.stop(signal.reason);
    };
    if (signal.aborted) {
      stop();
      return;
    }
    const listener = (): void =>{  stop(); };
    signal.addEventListener('abort', listener, { once: true });
    void entry.handler.then(
      () =>{  signal.removeEventListener('abort', listener); },
      () =>{  signal.removeEventListener('abort', listener); },
    );
  }

  private executionResult(entry: StartedToolCall, response: CoreToolResult): ToolExecutionResult {
    const snapshot = entry.handler.snapshot();
    const metadata = toolExecutionMetadata(snapshot.prepared, entry.call.name);
    const fields = snapshot.fields;
    const note = typeof fields['note'] === 'string' ? fields['note'] : undefined;
    const split = splitSettledToolContent(response, note);
    let output: ToolOutputContent = split.output;
    if (Array.isArray(output)) {
      const hasText = output.some((part) => part.type === 'text' && part.text.length > 0);
      if (!hasText) output = [{ type: 'text', text: 'Tool returned non-text content.' }, ...output];
    } else if (output.length === 0) {
      output = 'Tool output is empty.';
    }
    const brief = typeof fields['brief'] === 'string' ? fields['brief'] : undefined;
    const spill = typeof fields['spill'] === 'object' && fields['spill'] !== null
      ? (fields['spill'] as ToolResultSpill)
      : undefined;
    const truncated = fields['truncated'] === true ? true : undefined;
    const explicitIsError = typeof fields['isError'] === 'boolean' ? fields['isError'] : undefined;
    const isError = response.outcome.type === 'success' ? explicitIsError : true;
    const delivery = fields['delivery'];
    const result: ToolExecutionResult['result'] = {
      ...response,
      output,
      isError,
      stopTurn: response.stopTurn === true,
      ...(response.stopTurnReason === undefined ? {} : { stopTurnReason: response.stopTurnReason }),
      ...(note === undefined ? {} : { note }),
      ...(brief === undefined ? {} : { brief }),
      ...(truncated === undefined ? {} : { truncated }),
      ...(spill === undefined ? {} : { spill }),
      ...(delivery === undefined ? {} : { delivery: delivery as never }),
      ...(metadata?.description === undefined ? {} : { description: metadata.description }),
      ...(metadata?.display === undefined ? {} : { display: metadata.display }),
      ...(metadata?.approvalRule === undefined ? {} : { approvalRule: metadata.approvalRule }),
      ...(metadata?.stopBatchAfterThis === undefined
        ? {}
        : { stopBatchAfterThis: metadata.stopBatchAfterThis }),
    };
    return {
      toolCallId: entry.call.id,
      toolName: entry.call.name,
      result,
      durationMs: telemetryToolDurationMs(snapshot),
    };
  }

  handlers(): readonly AgentToolExecutionHandler[] {
    return [...this.liveHandlers.values()];
  }

  handler(taskId: string): AgentToolExecutionHandler | undefined {
    return this.liveHandlers.get(taskId);
  }

  handlerForCall(toolCallId: string): AgentToolExecutionHandler | undefined {
    const ids = this.taskIdsByCall.get(toolCallId);
    const taskId = ids?.at(-1);
    return taskId === undefined ? undefined : this.liveHandlers.get(taskId);
  }

  release(taskId: string): void {
    const handler = this.liveHandlers.get(taskId);
    if (handler === undefined) return;
    this.liveHandlers.delete(taskId);
    const callId = handler.snapshot().id;
    const ids = this.taskIdsByCall.get(callId);
    if (ids !== undefined) {
      const remaining = ids.filter((id) => id !== taskId);
      if (remaining.length === 0) this.taskIdsByCall.delete(callId);
      else this.taskIdsByCall.set(callId, remaining);
    }
    handler.release();
    this.settleTicket(taskId);
    const key = this.batchByTask.get(taskId);
    this.batchByTask.delete(taskId);
    if (key === undefined) return;
    const batch = this.batches.get(key);
    if (batch === undefined) return;
    batch.handlers -= 1;
    if (batch.handlers === 0) this.batches.delete(key);
  }

  private batch(turnId: number, step: number | undefined, taskId: string): { readonly key: string; readonly batch: SchedulerBatch } {
    const key = `${turnId}:${step ?? taskId}`;
    let batch = this.batches.get(key);
    if (batch === undefined) {
      batch = { scheduler: new ToolScheduler<void>(), tickets: [], handlers: 0 };
      this.batches.set(key, batch);
    }
    return { key, batch };
  }

  private drainBatch(batch: SchedulerBatch): void {
    while (batch.tickets.length > 0) {
      const ticket = batch.tickets[0];
      if (ticket === undefined || (!ticket.done && !ticket.ready)) return;
      batch.tickets.shift();
      if (ticket.done) continue;
      if (ticket.signal !== undefined && ticket.abortListener !== undefined) {
        ticket.signal.removeEventListener('abort', ticket.abortListener);
        ticket.abortListener = undefined;
      }
      void batch.scheduler.lease(ticket.concurrencySafe, ticket.signal).then(
        (release) =>{  ticket.leased.resolve(release); },
        (error: unknown) =>{ 
          ticket.leased.reject(error instanceof Error ? error : new Error(toErrorMessage(error))); },
      );
    }
  }

  private settleTicket(taskId: string, reason?: unknown): void {
    const ticket = this.tickets.get(taskId);
    if (ticket === undefined) return;
    this.tickets.delete(taskId);
    if (ticket.signal !== undefined && ticket.abortListener !== undefined) {
      ticket.signal.removeEventListener('abort', ticket.abortListener);
      ticket.abortListener = undefined;
    }
    if (ticket.done) return;
    ticket.done = true;
    const error =
      reason instanceof Error
        ? reason
        : new Error(reason === undefined ? `Tool "${taskId}" ended before execution` : toErrorMessage(reason));
    ticket.leased.reject(error);
    this.drainBatch(ticket.batch);
  }

  recordDupType(toolCallId: string, dupType: ToolCallDupType): void {
    this.toolCallDupTypes.set(toolCallId, dupType);
  }

  private registerTool(tool: AnyNativeExecutableTool): void {
    this.tools.set(tool.name, tool);
    this.executor.addExecute(tool);
  }

  private registryChanged(change: ToolRegistryChange): void {
    const current = this.tools.get(change.tool.name);
    if (change.type === 'unregistered') {
      if (current !== change.tool) return;
      this.executor.removeExecute(current);
      this.tools.delete(change.tool.name);
      return;
    }
    this.registerTool(change.tool);
  }

  private observe(
    event: ToolExecutionEvent<AgentToolFields, AgentToolPreparation, AgentToolContext>,
  ): void {
    const { handler } = event;
    if (event.type === 'created') {
      this.liveHandlers.set(handler.taskId, handler);
      const ids = this.taskIdsByCall.get(event.call.id) ?? [];
      ids.push(handler.taskId);
      this.taskIdsByCall.set(event.call.id, ids);
      const { key, batch } = this.batch(event.context.turnId, event.context.step, handler.taskId);
      batch.handlers += 1;
      this.batchByTask.set(handler.taskId, key);
      const leased = createControlledPromise<() => void>();
      void leased.catch((error: unknown) => {
        void error;
      });
      const ticket: LeaseTicket = {
        taskId: handler.taskId,
        batch,
        leased,
        concurrencySafe: false,
        ready: false,
        done: false,
      };
      batch.tickets.push(ticket);
      this.tickets.set(handler.taskId, ticket);
      void handler.wait().catch(() => {
        this.release(handler.taskId);
      });
      return;
    }
    this.announce(event);
    if (!this.announced.has(handler)) return;
    const snapshot = handler.snapshot();
    const updatedFields = progressToolFields(snapshot.fields);
    void this.dispatcher.dispatch(new ToolUpdated({
      agentId: this.scopeContext.agentId,
      origin: event.context.origin,
      turnId: event.context.turnId,
      toolCallId: event.call.id,
      taskId: handler.taskId,
      status: snapshot.status,
      detached: snapshot.detached,
      fields: updatedFields,
      output: event.type === 'output' ? { offset: event.offset, text: event.text } : undefined,
    })).catch(onUnexpectedError);
    if (event.type === 'change') {
      const progress = snapshot.fields['progress'] as
        | { readonly text?: string; readonly percent?: number; readonly replace?: boolean }
        | undefined;
      if (progress !== undefined) {
        const signature = JSON.stringify(progress);
        if (this.progressByHandler.get(handler) !== signature) {
          this.progressByHandler.set(handler, signature);
          void this.dispatcher.dispatch(new ToolProgress({
            agentId: this.scopeContext.agentId,
            turnId: event.context.turnId,
            toolCallId: event.call.id,
            update: {
              kind: 'progress',
              text: progress.text,
              percent: progress.percent,
              replace: progress.replace,
            },
          })).catch(onUnexpectedError);
        }
      }
      const rawStatus = snapshot.fields['status'] as
        | string
        | { readonly text?: string; readonly statusReplace?: boolean }
        | undefined;
      const statusText = typeof rawStatus === 'string' ? rawStatus : rawStatus?.text;
      const statusReplace =
        typeof rawStatus === 'string'
          ? (snapshot.fields['statusReplace'])
          : rawStatus?.statusReplace;
      const customKind = snapshot.fields['customKind'] as string | undefined;
      const customData = snapshot.fields['customData'];
      if (statusText !== undefined || customKind !== undefined) {
        const signature = `${statusText ?? ''}\u0000${String(statusReplace)}\u0000${customKind ?? ''}\u0000${JSON.stringify(customData)}`;
        if (this.statusByHandler.get(handler) !== signature) {
          this.statusByHandler.set(handler, signature);
          void this.dispatcher.dispatch(new ToolProgress({
            agentId: this.scopeContext.agentId,
            turnId: event.context.turnId,
            toolCallId: event.call.id,
            update: {
              kind: 'status',
              ...(statusText === undefined ? {} : { text: statusText }),
              replace: statusReplace,
              ...(customKind === undefined ? {} : { customKind }),
              ...(customKind === undefined ? {} : { customData }),
            },
          })).catch(onUnexpectedError);
        }
      }
    }
    if (event.type === 'output') {
      void this.dispatcher.dispatch(new ToolProgress({
        agentId: this.scopeContext.agentId,
        turnId: event.context.turnId,
        toolCallId: event.call.id,
        update: { kind: 'stdout', text: event.text },
      })).catch(onUnexpectedError);
      return;
    }
    const status = snapshot.status;
    if (status !== 'success' && status !== 'failed' && status !== 'aborted') return;
    if (this.completed.has(handler)) return;
    this.completed.add(handler);
    this.settleTicket(handler.taskId);
    const settled = snapshot.result;
    const output: ToolOutputContent =
      settled === undefined
        ? snapshot.error?.reason ?? ''
        : splitSettledToolContent(settled, settledToolNote(snapshot)).output;
    const outcome = snapshot.error?.outcome ?? 'success';
    void this.dispatcher.dispatch(new ToolResultEvent({
      agentId: this.scopeContext.agentId,
      origin: event.context.origin,
      turnId: event.context.turnId,
      toolCallId: event.call.id,
      output,
      isError: outcome === 'success' ? undefined : true,
      synthetic: settled !== undefined && isSyntheticToolResult(snapshot, settled) ? true : undefined,
    })).catch(onUnexpectedError);
    this.track(event, outcome);
    this.trackBashSleep(event, output);
  }

  private trackBashSleep(
    event: ToolExecutionEvent<AgentToolFields, AgentToolPreparation, AgentToolContext>,
    output: ToolOutputContent,
  ): void {
    if (event.call.name !== 'Bash') return;
    const snapshot = event.handler.snapshot();
    const properties = buildBashSleepExecutedEvent({
      args: snapshot.args,
      turn_id: event.context.turnId,
      tool_call_id: event.call.id,
      request_id: event.context.trace?.requestId,
      output,
    });
    if (properties === undefined) return;
    this.telemetry.track2('bash_command_executed', properties);
  }

  private announce(
    event: ToolExecutionEvent<AgentToolFields, AgentToolPreparation, AgentToolContext>,
  ): void {
    if (this.announced.has(event.handler)) return;
    const snapshot = event.handler.snapshot();
    const ready = snapshot.phase === 'execute' ||
      snapshot.status === 'failed' ||
      snapshot.status === 'aborted' ||
      snapshot.status === 'success';
    if (!ready) return;
    this.announced.add(event.handler);
    const preparation = snapshot.prepared;
    const execution = preparation === undefined
      ? undefined
      : toolExecutionMetadata(preparation, event.call.name);
    void this.dispatcher.dispatch(new ToolCallStarted({
      agentId: this.scopeContext.agentId,
      origin: event.context.origin,
      turnId: event.context.turnId,
      toolCallId: event.call.id,
      name: event.call.name,
      args: snapshot.args,
      description: execution?.description,
      display: execution?.display,
    })).catch(onUnexpectedError);
  }

  private track(
    event: ToolExecutionEvent<AgentToolFields, AgentToolPreparation, AgentToolContext>,
    outcome: 'success' | 'failed' | 'aborted',
  ): void {
    const snapshot = event.handler.snapshot();
    const properties: ToolCallEvent = {
      turn_id: event.context.turnId,
      tool_call_id: event.call.id,
      tool_name: event.call.name,
      outcome: outcome === 'success' ? 'success' : 'error',
      duration_ms: telemetryToolDurationMs(snapshot),
      dup_type: this.toolCallDupTypes.get(event.call.id) ?? 'normal',
      trace_id: event.context.trace?.requestId,
      request_id: event.context.trace?.requestId,
    };
    this.toolCallDupTypes.delete(event.call.id);
    if (outcome !== 'success') properties['error_type'] = 'error';
    this.telemetry.track2('tool_call', properties);
  }
}

interface StartedToolCall {
  readonly call: ToolCall;
  readonly handler: ReturnType<AgentToolExecutor['execute']>;
  readonly startedAt: number;
}

type SettledToolCall =
  | { readonly entry: StartedToolCall; readonly response: CoreToolResult }
  | { readonly entry: StartedToolCall; readonly error: unknown };

function skippedToolResult(call: ToolCall): ToolExecutionResult {
  const reason = 'Tool skipped because a previous tool call stopped the turn.';
  return {
    toolCallId: call.id,
    toolName: call.name,
    result: {
      toolCallId: call.id,
      content: [{ type: 'text', text: reason }],
      output: reason,
      isError: true,
      outcome: {
        type: 'failed',
        error: {
          outcome: 'failed',
          type: 'rejected',
          phase: 'starting',
          reason,
        },
      },
    },
    durationMs: 0,
  };
}

function failedToolResult(entry: StartedToolCall, error: unknown): ToolExecutionResult {
  const reason = toErrorMessage(error);
  return {
    toolCallId: entry.call.id,
    toolName: entry.call.name,
    result: {
      toolCallId: entry.call.id,
      content: [{ type: 'text', text: reason }],
      output: reason,
      isError: true,
      outcome: {
        type: 'failed',
        error: {
          outcome: 'failed',
          type: 'error',
          phase: 'execute',
          reason,
        },
      },
    },
    durationMs: Date.now() - entry.startedAt,
  };
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentToolExecutorService,
  AgentToolExecutorService,
  ScopeActivation.OnScopeCreated,
  'toolExecutor',
);
