import type { ContentPart, ToolCall } from '@moonshot-ai/core/llm/message';
import { textToolContent } from '@moonshot-ai/core/tool/tool-executor';
import { ToolExecutor } from '@moonshot-ai/core/tool/tool-executor';
import type {
  ExecutableTool as CoreExecutableTool,
  ToolExecuteContext,
  ToolExecutionHandler,
  ToolPreparation,
  ToolPrepareContext,
  ToolResult,
  ToolReturn,
} from '@moonshot-ai/core/tool/types';
import type {
  AgentCoreTool,
  AgentToolContext,
  AgentToolFields,
} from '#/agent/toolExecutor/toolExecutor';
import type { AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import type {
  ExecutableToolResult as LegacyExecutableToolResult,
  RunnableToolExecution as LegacyRunnableToolExecution,
  ToolUpdate,
} from '#test/harness/legacyTypes';
import {
  toolResultDataToReturn,
  type AgentToolResultData,
} from '#/agent/toolExecutor/toolResult';
import type { ExecutableTool, ToolAccesses, ToolResultSpill } from '#/tool/toolContract';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';
import { PathSecurityError } from '#/tool/path-access';

export type TestNativeToolContext<Input> = Partial<AgentToolContext> & {
  readonly args: Input;
  readonly toolCallId?: string;
  readonly turnId?: number;
  readonly signal?: AbortSignal;
};

export function startNativeTool<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  context: TestNativeToolContext<Input>,
): ToolExecutionHandler<AgentToolFields, TPrepared> {
  const { args, toolCallId = 'test-call', turnId = 0, signal, ...rest } = context;
  const executor = new ToolExecutor<AgentToolContext>([tool]);
  const handler = executor.execute(nativeToolCall(tool.name, toolCallId, args), {
    origin: 'loop',
    ...rest,
    turnId,
  }) as ToolExecutionHandler<AgentToolFields, TPrepared>;
  if (signal === undefined) return handler;
  const onAbort = (): void => {
    void handler.stop(signal.reason);
  };
  if (signal.aborted) onAbort();
  else signal.addEventListener('abort', onAbort, { once: true });
  void handler.wait().finally(() => {
    signal.removeEventListener('abort', onAbort);
  });
  return handler;
}

export async function prepareNativeTool<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  args: Input,
  context: Partial<AgentToolContext> & { readonly toolCallId?: string; readonly signal?: AbortSignal } = {},
): Promise<ToolPreparation<TPrepared> | undefined> {
  const { toolCallId = 'test-call', signal = new AbortController().signal, ...rest } = context;
  return tool.prepare?.({
    call: nativeToolCall(tool.name, toolCallId, args),
    taskId: `task-${tool.name.toLowerCase()}-test`,
    args,
    context: { origin: 'loop', turnId: 0, ...rest },
    signal,
  });
}

export interface NativeToolRunResult {
  readonly result: ToolResult;
  readonly fields: Readonly<Partial<AgentToolFields>>;
  readonly output: string | ContentPart[];
  readonly isError?: boolean;
  readonly note?: string;
  readonly brief?: string;
  readonly spill?: ToolResultSpill;
  readonly truncated?: boolean;
}

export async function runNativeTool<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  context: TestNativeToolContext<Input>,
): Promise<NativeToolRunResult> {
  const handler = startNativeTool(tool, context);
  const result = await handler.wait();
  const fields = handler.fields();
  const output = result.content.every((part) => part.type === 'text')
    ? result.content.map((part) => part.type === 'text' ? part.text : '').join('')
    : result.content;
  const isError = result.outcome.type !== 'success'
    ? true
    : typeof fields['isError'] === 'boolean' ? fields['isError'] : undefined;
  return {
    result,
    fields,
    output,
    ...(isError === undefined ? {} : { isError }),
    ...(typeof fields['note'] === 'string' ? { note: fields['note'] } : {}),
    ...(typeof fields['brief'] === 'string' ? { brief: fields['brief'] } : {}),
    ...(fields['spill'] !== undefined && fields['spill'] !== null ? { spill: fields['spill'] } : {}),
    ...(typeof fields['truncated'] === 'boolean' ? { truncated: fields['truncated'] } : {}),
  };
}

export function runNativeToolUnchecked<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  context: TestNativeToolContext<Input>,
): Promise<NativeToolRunResult> {
  const unchecked = Object.create(tool, {
    parameters: { value: { type: 'object' } },
  }) as CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>;
  return runNativeTool(unchecked, context);
}

export async function executePreparedTool<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  preparation: ToolPreparation<TPrepared>,
  context: TestNativeToolContext<Input>,
): Promise<ToolResult> {
  return startNativeTool(pinToolPreparation(tool, preparation), context).wait();
}

export function runPreparedNativeTool<Input, TPrepared = AgentToolPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  preparation: ToolPreparation<TPrepared>,
  context: TestNativeToolContext<Input>,
): Promise<NativeToolRunResult> {
  return runNativeTool(pinToolPreparation(tool, preparation), context);
}

export function stubNativeTool<Input = unknown>(
  definition: {
    readonly name: string;
    readonly description?: string;
    readonly parameters?: Record<string, unknown>;
    readonly deferred?: true;
    readonly approvalRule?: string;
    readonly prepare?: (
      context: ToolPrepareContext<Input, AgentToolContext>,
    ) => ToolPreparation<AgentToolPrepared> | Promise<ToolPreparation<AgentToolPrepared>>;
    readonly execute: (
      ctx: ToolExecuteContext<Input, AgentToolContext, AgentToolFields, AgentToolPrepared>,
    ) => AgentToolResultData | ToolReturn | Promise<AgentToolResultData | ToolReturn>;
  },
): AgentCoreTool<Input> {
  return {
    name: definition.name,
    description: definition.description ?? definition.name,
    parameters: definition.parameters ?? { type: 'object', properties: {}, additionalProperties: true },
    ...(definition.deferred === true ? { deferred: true } : {}),
    prepare: (context) => {
      if (definition.prepare !== undefined) return definition.prepare(context);
      return { type: 'execute', prepared: { approvalRule: definition.approvalRule ?? definition.name } };
    },
    execute: async (ctx) => {
      const returned = await definition.execute(ctx);
      if ('content' in returned) return returned;
      return toolResultDataToReturn({ ...returned, note: undefined }, definition.name);
    },
  };
}

export function toolResultText(result: { readonly content: readonly ContentPart[] }): string {
  return result.content.map((part) => part.type === 'text' ? part.text : '').join('');
}

export interface TestExecutableToolContext<Input> {
  readonly args: Input;
  readonly signal?: AbortSignal;
  readonly turnId?: number;
  readonly toolCallId?: string;
  readonly trace?: AgentToolContext['trace'];
  readonly metadata?: unknown;
  readonly origin?: AgentToolContext['origin'];
  readonly step?: number;
  readonly steerSignal?: AbortSignal;
  readonly taskId?: string;
  readonly onUpdate?: (update: ToolUpdate) => void;
  readonly onForegroundTaskStart?: (taskId: string) => void;
  readonly set?: (fields: Readonly<Record<string, unknown>>) => void;
  readonly write?: (text: string) => void;
  readonly useOutputFile?: () => unknown;
  readonly detach?: (text: string, brief?: string) => void;
  readonly onDetach?: (acknowledge: (reason: unknown) => { readonly content: readonly ContentPart[]; readonly brief?: string }) => void;
}

function isPromiseLike<T>(value: T | PromiseLike<T>): value is PromiseLike<T> {
  return (
    (typeof value === 'object' || typeof value === 'function') &&
    value !== null &&
    'then' in value
  );
}

export function executeTool<Input>(
  tool: ExecutableTool<Input>,
  context: TestExecutableToolContext<Input>,
): Promise<AgentToolResultData> {
  const args = context.args;
  const toolCallId = context.toolCallId ?? 'test-call';
  const signal = context.signal ?? new AbortController().signal;
  const call = nativeToolCall(tool.name, toolCallId, args);
  const agentContext: AgentToolContext = {
    origin: context.origin ?? 'loop',
    turnId: context.turnId ?? 0,
    ...(context.step === undefined ? {} : { step: context.step }),
    ...(context.trace === undefined ? {} : { trace: context.trace }),
    ...(context.metadata === undefined ? {} : { metadata: context.metadata }),
    ...(context.steerSignal === undefined ? {} : { steerSignal: context.steerSignal }),
  };
  const taskId = context.taskId ?? `task-${tool.name.toLowerCase()}-test`;
  const failure = (error: unknown): AgentToolResultData => ({
    output:
      error instanceof PathSecurityError
        ? error.message
        : `Tool "${tool.name}" failed to resolve execution: ${
            error instanceof Error ? error.message : String(error)
          }`,
    isError: true,
  });
  const finish = (preparation: ToolPreparation<unknown>): Promise<AgentToolResultData> =>
    executePreparedForTest(tool, args, preparation, context, {
      call,
      taskId,
      agentContext,
      signal,
      toolCallId,
    });
  let preparation: ToolPreparation<unknown> | PromiseLike<ToolPreparation<unknown>>;
  try {
    preparation =
      tool.prepare === undefined
        ? { type: 'execute', prepared: { approvalRule: tool.name } }
        : tool.prepare({ call, taskId, args, context: agentContext, signal });
  } catch (error) {
    return Promise.resolve(failure(error));
  }
  if (isPromiseLike(preparation)) {
    return Promise.resolve(preparation).then(finish, (error: unknown) => failure(error));
  }
  return finish(preparation);
}

function executePreparedForTest<Input>(
  tool: ExecutableTool<Input>,
  args: Input,
  preparation: ToolPreparation<unknown>,
  context: TestExecutableToolContext<Input>,
  setup: {
    readonly call: ToolCall;
    readonly taskId: string;
    readonly agentContext: AgentToolContext;
    readonly signal: AbortSignal;
    readonly toolCallId: string;
  },
): Promise<AgentToolResultData> {
  if (preparation.type === 'synthetic') {
    return Promise.resolve(returnToData(preparation.result));
  }
  if (tool.execute === undefined) {
    return Promise.resolve({ output: `Tool "${tool.name}" has no execute function`, isError: true });
  }
  let fields: Record<string, unknown> = {};
  const previousFields: Record<string, unknown> = {};
  const emitFields = (): void => {
    const changed: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(fields)) {
      if (previousFields[key] !== value) changed[key] = value;
    }
    if (Object.keys(changed).length === 0) return;
    Object.assign(previousFields, changed);
    const status = changed['status'];
    const customKind = typeof changed['customKind'] === 'string' ? changed['customKind'] : undefined;
    if (typeof status === 'string' || customKind !== undefined) {
      context.onUpdate?.({
        kind: 'status',
        ...(typeof status === 'string' ? { text: status } : {}),
        replace: changed['statusReplace'] === true,
        ...(customKind === undefined ? {} : { customKind }),
        ...(customKind === undefined ? {} : { customData: changed['customData'] }),
      });
    }
    const progress = changed['progress'];
    if (typeof progress === 'object' && progress !== null) {
      const p = progress as { readonly text?: string; readonly percent?: number; readonly replace?: boolean };
      context.onUpdate?.({ kind: 'progress', text: p.text, percent: p.percent, replace: p.replace });
    }
    const extra = Object.fromEntries(
      Object.entries(changed).filter(([key]) =>
        key !== 'status' && key !== 'statusReplace' && key !== 'progress'
        && key !== 'customKind' && key !== 'customData'
        && key !== 'note' && key !== 'brief' && key !== 'isError' && key !== 'spill'
        && key !== 'truncated' && key !== 'task',
      ),
    );
    if (Object.keys(extra).length > 0) {
      context.onUpdate?.({ kind: 'custom', fields: extra });
    }
  };
  const set = (next: Partial<AgentToolFields>): void => {
    fields = { ...fields, ...next };
    context.set?.(next as Record<string, unknown>);
    emitFields();
  };
  const write = (text: string): number | undefined => {
    context.onUpdate?.({ kind: 'stdout', text });
    context.write?.(text);
    return text.length;
  };
  const executeContext = {
    call: setup.call,
    taskId: setup.taskId,
    args,
    context: setup.agentContext,
    signal: setup.signal,
    prepared: preparation.prepared,
    defer: () => {},
    set,
    write,
    flush: async () => {},
    detach: (reason?: unknown, acknowledgement?: { readonly content: readonly ContentPart[]; readonly brief?: string }) => {
      const content = acknowledgement?.content ?? [];
      const brief = acknowledgement?.brief;
      context.detach?.(
        content.map((part) => (part.type === 'text' ? part.text : '')).join(''),
        brief,
      );
      context.onDetach?.(() => acknowledgement ?? { content: [] });
      return { detached: true as const, taskId: setup.taskId, toolCallId: setup.toolCallId, content, ...(brief === undefined ? {} : { brief }) };
    },
    onDetach: (acknowledge: (reason: unknown) => { readonly content: readonly ContentPart[]; readonly brief?: string }) => {
      context.onDetach?.(acknowledge);
    },
    onAbandon: () => {},
    onForegroundTaskStart: context.onForegroundTaskStart,
    useOutputFile: () => context.useOutputFile?.() ?? (undefined as never),
    snapshot: () => ({
      id: setup.toolCallId,
      taskId: setup.taskId,
      name: tool.name,
      status: 'running',
      phase: 'execute',
      args,
      timing: { total: { startedAt: 0, endedAt: null, elapsedMs: 0 }, execute: null },
      detached: false,
      fields: fields as Partial<AgentToolFields>,
      prepared: preparation.prepared,
    }),
    output: () => ({ totalBytes: 0, preview: '', truncated: false }),
    fields: () => fields as Partial<AgentToolFields>,
  } as unknown as ToolExecuteContext<Input, AgentToolContext, AgentToolFields, never>;
  return Promise.resolve(tool.execute(executeContext)).then((result) => {
    const data = returnToData(result);
    const note = typeof fields['note'] === 'string' ? fields['note'] : data.note;
    const brief = typeof fields['brief'] === 'string' ? fields['brief'] : undefined;
    const truncated = fields['truncated'] === true ? true : undefined;
    const spill = typeof fields['spill'] === 'object' && fields['spill'] !== null
      ? (fields['spill'] as AgentToolResultData['spill'])
      : data.spill;
    const explicitIsError = typeof fields['isError'] === 'boolean' ? fields['isError'] : undefined;
    const isError = data.isError === true ? true : explicitIsError;
    return {
      ...data,
      ...(isError === undefined ? {} : { isError }),
      ...(fields['delivery'] === undefined ? {} : { delivery: fields['delivery'] as AgentToolResultData['delivery'] }),
      ...(note === undefined ? {} : { note }),
      ...(brief === undefined ? {} : { brief }),
      ...(truncated === undefined ? {} : { truncated }),
      ...(spill === undefined ? {} : { spill }),
    };
  });
}

export function resolveExecutionForTest<Input>(
  tool: ExecutableTool<Input>,
  args: Input,
  context: Partial<TestExecutableToolContext<Input>> = {},
): any {
  const toolCallId = context.toolCallId ?? 'test-call';
  const signal = context.signal ?? new AbortController().signal;
  const call = nativeToolCall(tool.name, toolCallId, args);
  const agentContext: AgentToolContext = {
    origin: context.origin ?? 'loop',
    turnId: context.turnId ?? 0,
    ...(context.step === undefined ? {} : { step: context.step }),
    ...(context.trace === undefined ? {} : { trace: context.trace }),
    ...(context.metadata === undefined ? {} : { metadata: context.metadata }),
    ...(context.steerSignal === undefined ? {} : { steerSignal: context.steerSignal }),
  };
  const taskId = context.taskId ?? `task-${tool.name.toLowerCase()}-test`;
  const materialize = (preparation: ToolPreparation<unknown>): any => {
    if (preparation.type === 'synthetic') return returnToData(preparation.result);
    const prepared = (preparation.prepared ?? {}) as Record<string, unknown>;
    return {
      ...(prepared['accesses'] === undefined ? {} : { accesses: prepared['accesses'] as ToolAccesses }),
      ...(prepared['description'] === undefined ? {} : { description: prepared['description'] as string }),
      ...(prepared['display'] === undefined ? {} : { display: prepared['display'] as ToolInputDisplay }),
      approvalRule: (prepared['approvalRule'] as string | undefined) ?? tool.name,
      ...(prepared['matchesRule'] === undefined ? {} : { matchesRule: prepared['matchesRule'] }),
      ...(prepared['concurrencySafe'] === undefined ? {} : { concurrencySafe: prepared['concurrencySafe'] }),
      ...(prepared['stopBatchAfterThis'] === undefined ? {} : { stopBatchAfterThis: prepared['stopBatchAfterThis'] }),
      execute: (legacyContext: Partial<TestExecutableToolContext<Input>> = {}) => {
        const runCall = legacyContext.toolCallId === undefined
          ? call
          : nativeToolCall(tool.name, legacyContext.toolCallId, args);
        const runContext: AgentToolContext = {
          origin: legacyContext.origin ?? agentContext.origin,
          turnId: legacyContext.turnId ?? agentContext.turnId,
          ...(legacyContext.step === undefined ? {} : { step: legacyContext.step }),
          ...(legacyContext.trace === undefined ? {} : { trace: legacyContext.trace }),
          ...(legacyContext.metadata === undefined ? {} : { metadata: legacyContext.metadata }),
          ...(legacyContext.steerSignal === undefined ? {} : { steerSignal: legacyContext.steerSignal }),
        };
        return executePreparedForTest(tool, args, preparation, {
          ...legacyContext,
          args: legacyContext.args ?? args,
        } as TestExecutableToolContext<Input>, {
          call: runCall,
          taskId: legacyContext.taskId ?? taskId,
          agentContext: runContext,
          signal: legacyContext.signal ?? signal,
          toolCallId: legacyContext.toolCallId ?? toolCallId,
        });
      },
      stopping: (stopContext: {
        readonly reason: unknown;
        readonly abandon: (result?: AgentToolResultData) => void;
      }) => {
        if (tool.stopping === undefined) {
          stopContext.abandon(undefined);
          return;
        }
        const ctx = {
          snapshot: () => ({
            id: toolCallId,
            taskId,
            name: tool.name,
            status: 'running',
            phase: 'execute',
            args,
            timing: { total: { startedAt: 0, endedAt: null, elapsedMs: 0 }, execute: null },
            detached: false,
            fields: {},
            prepared: preparation.prepared,
          }),
          output: () => ({ totalBytes: 0, preview: '', truncated: false }),
          fields: () => ({}),
          reason: stopContext.reason,
          abandon: (result?: ToolReturn) => {
            stopContext.abandon(result === undefined ? undefined : returnToData(result));
          },
          defer: () => {},
        };
        tool.stopping(ctx as never);
      },
    };
  };
  const maybePreparation = tool.prepare === undefined
    ? { type: 'execute' as const, prepared: { approvalRule: tool.name } }
    : tool.prepare({ call, taskId, args, context: agentContext, signal });
  if (
    maybePreparation !== null &&
    maybePreparation !== undefined &&
    typeof (maybePreparation as Promise<unknown>).then === 'function'
  ) {
    return (maybePreparation as Promise<ToolPreparation<unknown>>).then(materialize);
  }
  return materialize(maybePreparation as ToolPreparation<unknown>);
}

export interface LegacyToolDefinition<Input> {
  readonly name: string;
  readonly resolveExecution: (
    args: Input,
  ) =>
    | LegacyRunnableToolExecution
    | LegacyExecutableToolResult
    | Promise<LegacyRunnableToolExecution | LegacyExecutableToolResult>;
  readonly [key: string]: unknown;
}

export function legacyTool<Input = any>(definition: LegacyToolDefinition<Input>): any {
  if (definition === null || typeof definition !== 'object') return definition;
  const resolveExecution = definition.resolveExecution;
  if (typeof resolveExecution !== 'function') return definition;
  const result: Record<string, unknown> = {
    ...definition,
    resolveExecution: undefined,
    prepare: (
      context: ToolPrepareContext<any, AgentToolContext>,
    ): ToolPreparation<any> | Promise<ToolPreparation<any>> => {
      const wrap = (execution: any): ToolPreparation<any> => {
        if (execution === null || typeof execution !== 'object') {
          return {
            type: 'synthetic',
            prepared: { approvalRule: definition.name },
            result: { content: textToolContent('Invalid tool execution'), outcome: 'failed', reason: 'Invalid tool execution' },
          };
        }
        if (!('execute' in execution) || typeof execution.execute !== 'function') {
          return {
            type: 'synthetic',
            prepared: { approvalRule: definition.name },
            result: { ...toolResultDataToReturn(execution as AgentToolResultData, definition.name), durationMs: 0 },
          };
        }
        return {
          type: 'execute',
          prepared: {
            ...(execution.accesses === undefined ? {} : { accesses: execution.accesses }),
            ...(execution.display === undefined ? {} : { display: execution.display }),
            ...(execution.description === undefined ? {} : { description: execution.description }),
            approvalRule: execution.approvalRule ?? definition.name,
            ...(execution.matchesRule === undefined ? {} : { matchesRule: execution.matchesRule }),
            ...(execution.concurrencySafe === undefined ? {} : { concurrencySafe: execution.concurrencySafe }),
            ...(execution.stopBatchAfterThis === undefined ? {} : { stopBatchAfterThis: execution.stopBatchAfterThis }),
            legacyExecution: execution,
          },
        };
      };
      const resolved = resolveExecution(context.args);
      if (resolved !== null && typeof (resolved as { then?: unknown }).then === 'function') {
        return Promise.resolve(resolved).then(wrap, (error: unknown) => ({
          type: 'synthetic' as const,
          prepared: { approvalRule: definition.name },
          result: toolResultDataToReturn({
            output: error instanceof Error ? error.message : String(error),
            isError: true,
          }, definition.name),
        }));
      }
      return wrap(resolved);
    },
    execute: async (ctx: any): Promise<ToolReturn> => {
      const startedAt = Date.now();
      const runnable = ctx.prepared.legacyExecution;
      if (runnable === undefined) {
        return { content: textToolContent('Missing legacy execution'), outcome: 'failed', reason: 'Missing legacy execution' };
      }
      const legacyContext = {
        turnId: ctx.context.turnId,
        toolCallId: ctx.call.id,
        trace: ctx.context.trace,
        metadata: ctx.context.metadata,
        signal: ctx.signal,
        steerSignal: ctx.context.steerSignal,
        origin: ctx.context.origin,
        taskId: ctx.taskId,
        onUpdate: (update: any) => {
          if (update.fields !== undefined) ctx.set(update.fields);
          if (update.kind === 'stdout' || update.kind === 'stderr') ctx.write(update.text ?? '');
          else if (update.kind === 'status') ctx.set({ status: update.text, statusReplace: update.replace });
          else if (update.kind === 'progress') ctx.set({ progress: { text: update.text, percent: update.percent, replace: update.replace } });
        },
        onForegroundTaskStart: (taskId: string) => ctx.set({ foregroundTaskId: taskId }),
        set: (fields: Record<string, unknown>) => ctx.set(fields),
        write: (text: string) => ctx.write(text),
        useOutputFile: () => ctx.useOutputFile(),
        detach: (text: string, brief?: string) => {
          ctx.onDetach(() => ({ content: textToolContent(text), ...(brief === undefined ? {} : { brief }) }));
          return ctx.detach(text);
        },
        onDetach: (acknowledge: any) => ctx.onDetach(acknowledge),
      };
      const data: AgentToolResultData | undefined = await runnable.execute(legacyContext);
      if (data === undefined) {
        return toolResultDataToReturn({
          output: `Tool "${definition.name}" returned no result.`,
          isError: true,
        }, definition.name);
      }
      const fields: Record<string, unknown> = {};
      if (data.note !== undefined) fields['note'] = data.note;
      if (data.brief !== undefined) fields['brief'] = data.brief;
      if (data.truncated === true) fields['truncated'] = true;
      if (data.spill !== undefined) fields['spill'] = data.spill;
      if ('isError' in data) fields['isError'] = data.isError;
      if (data.delivery !== undefined) fields['delivery'] = data.delivery;
      if (data.spillExempt === true) fields['spillExempt'] = true;
      if (Object.keys(fields).length > 0) ctx.set(fields);
      return { ...toolResultDataToReturn(data, definition.name), durationMs: Date.now() - startedAt };
    },
    stopping: (ctx: any): void => {
      const runnable = ctx.snapshot().prepared?.legacyExecution;
      if (runnable === undefined || typeof runnable.stopping !== 'function') {
        ctx.abandon(undefined);
        return;
      }
      runnable.stopping({
        reason: ctx.reason,
        abandon: (result: AgentToolResultData | undefined) => {
          ctx.abandon(result === undefined ? undefined : toolResultDataToReturn(result, definition.name));
        },
      });
    },
  };
  for (const key of Reflect.ownKeys(definition)) {
    const descriptor = Object.getOwnPropertyDescriptor(definition, key);
    if (descriptor !== undefined && (descriptor.get !== undefined || descriptor.set !== undefined)) {
      Object.defineProperty(result, key, descriptor);
    }
  }
  return result;
}

function pinToolPreparation<Input, TPrepared>(
  tool: CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>,
  preparation: ToolPreparation<TPrepared>,
): CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared> {
  return Object.create(tool, {
    prepare: { value: () => preparation },
  }) as CoreExecutableTool<Input, AgentToolContext, AgentToolFields, TPrepared>;
}

function nativeToolCall(name: string, id: string, args: unknown): ToolCall {
  return { type: 'function', id, name, arguments: JSON.stringify(args ?? {}) };
}

function returnToData(result: ToolReturn): AgentToolResultData {
  const output = result.content.every((part) => part.type === 'text')
    ? result.content.map((part) => (part.type === 'text' ? part.text : '')).join('')
    : result.content;
  return {
    output,
    ...(result.outcome === 'failed' ? { isError: true } : {}),
    ...(result.stopTurn === true ? { stopTurn: true } : {}),
    ...(result.stopTurnReason === undefined ? {} : { stopTurnReason: result.stopTurnReason }),
  };
}
