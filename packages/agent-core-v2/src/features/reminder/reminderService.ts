import type { Message as CoreMessage } from '@moonshot-ai/core/llm/message';
import { fromCallback, setup } from 'xstate';

import { createDecorator, IInstantiationService } from '#/_base/di/instantiation';
import { toDisposable, type IDisposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import {
  AgentActorService,
  type AgentActorContext,
  type AgentActorRestoreEvent,
} from '#/agent/actorService/agentActorService';
import { isCompactionSummaryMessage } from '#/agent/contextMemory/compactionHandoff';
import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { isUndoAnchor } from '#/agent/contextMemory/conversationTime';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService, type BeforeStepContext } from '#/agent/loop/loop';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IEventBus } from '#/app/event/eventBus';
import { estimateMessagesTokens as estimateTokensForMessages } from '@moonshot-ai/core/llm/context-usage';
import { toCoreMessage } from '#/human/message';
import { IEventDispatcher } from '#/state/eventDispatcher';

import { wrapSystemReminder } from './systemReminder';
import type {
  ContextInjectionContent,
  ContextInjectionContext,
  ContextInjectionMessage,
  ContextInjectionProvider,
  ContextInjectionResult,
  ReminderNotification,
  ReminderRegistration,
} from './types';

interface ReminderEntry {
  readonly provider: ContextInjectionProvider<unknown>;
  readonly variant: string;
}

const REMINDER_VARIANT_PRIORITY = new Map<string, number>([
  ['date_change', -20],
  ['workdir_moved', -19],
  ['missing_workdir', -18],
  ['plugin_session_start', -15],
  ['subagent_models', -12],
  ['loadable-tools', -11],
  ['retrieved-tools', -11],
  ['dynamic_tool_schema', -10],
  ['restored_changes', -8],
  ['skills_change', -7],
  ['knowledge', -5],
  ['associative_memory_signal', -4],
  ['git_memory_signal', -3],
  ['agents_md', -2],
  ['permission_mode', 5],
  ['plan_mode', 6],
  ['spec_mode', 6],
  ['spec_run', 6],
  ['tower_mode', 6],
  ['swarm_mode', 6],
  ['hello_world_mode', 6],
  ['advisor_mode', 6],
  ['superagent_mode', 6],
  ['superagent_state', 7],
  ['background_task_status', 8],
  ['subagent_background_task', 8],
  ['goal', 10],
  ['persistent', 11],
  ['todo_list_reminder', 12],
  ['notify_user_nudge', 13],
  ['goal_tail', 20],
]);

interface ReminderActorContext {
  readonly entries: Set<ReminderEntry>;
  readonly runtime: AgentActorContext<null>;
}

interface ReminderRegisterEvent {
  readonly type: 'reminder.register';
  readonly entry: ReminderEntry;
}

interface ReminderUnregisterEvent {
  readonly type: 'reminder.unregister';
  readonly entry: ReminderEntry;
}

type ReminderActorEvent = AgentActorRestoreEvent | ReminderRegisterEvent | ReminderUnregisterEvent;

function actorContext(runtime: AgentActorContext<null>): ReminderActorContext {
  return runtime.getLogicState<ReminderActorContext>();
}

function appendReminder(
  runtime: AgentActorContext<null>,
  content: string,
  notification: ReminderNotification,
): void {
  const message = {
    role: 'user',
    content: [{ type: 'text', text: wrapSystemReminder(content) }],
    origin: {
      kind: 'injection',
      variant: notification.variant,
      disclosure: notification.disclosure,
      ownerPromptId: notification.ownerPromptId,
    },
  } as unknown as ContextMessage;
  const loop = runtime.get(IAgentLoopService);
  if (loop.snapshot().state === 'running') {
    const core = toCoreMessage(message as never);
    loop.remind({
      ...core,
      attributes: {
        ...core.attributes,
        origin: message.origin as unknown as NonNullable<CoreMessage['attributes']>['origin'],
      },
    });
    return;
  }
  runtime.get(IAgentContextMemoryService).append(message);
}

function providerContext(
  runtime: AgentActorContext<null>,
  entry: ReminderEntry,
  isNewTurn: boolean,
  estimatedTokens: number,
  signal?: AbortSignal,
): ContextInjectionContext<unknown> {
  const history = runtime.get(IAgentContextMemoryService).get();
  const injectedPositions = findInjections(history, entry.variant);
  const lastInjectedAt = injectedPositions.at(-1) ?? null;
  const lastInjection = lastInjectedAt === null ? undefined : history[lastInjectedAt];
  return {
    injectedPositions,
    lastInjectedAt,
    lastInjection,
    lastDisclosure:
      lastInjection?.origin?.kind === 'injection' ? lastInjection.origin.disclosure : undefined,
    isNewTurn,
    estimatedTokens,
    signal,
  };
}

async function injectEntry(
  runtime: AgentActorContext<null>,
  entry: ReminderEntry,
  isNewTurn: boolean,
  estimatedTokens: number,
  signal?: AbortSignal,
): Promise<void> {
  let content: Awaited<ReturnType<ContextInjectionProvider>>;
  try {
    content = await entry.provider(
      providerContext(runtime, entry, isNewTurn, estimatedTokens, signal),
    );
  } catch (error) {
    signal?.throwIfAborted();
    runtime.get(ILogService).error('context provider failed; skipping it', {
      name: entry.variant,
      error,
    });
    return;
  }
  if (!actorContext(runtime).entries.has(entry)) return;
  appendResult(runtime, entry, content);
}

function appendResult(
  runtime: AgentActorContext<null>,
  entry: ReminderEntry,
  content: ContextInjectionContent | ContextInjectionResult<unknown> | undefined,
): void {
  if (content === undefined) return;
  const result: ContextInjectionResult<unknown> = isInjectionResult(content)
    ? content
    : { content };
  const context = runtime.get(IAgentContextMemoryService);
  const loop = runtime.get(IAgentLoopService);
  const running = loop.snapshot().state === 'running';
  const ownerPromptId =
    result.ownerPromptId ?? (running ? context.get().findLast(isUndoAnchor)?.id : undefined);
  const origin = {
    kind: 'injection' as const,
    variant: entry.variant,
    disclosure: result.disclosure,
    ...(ownerPromptId !== undefined ? { ownerPromptId } : {}),
    ...(result.rearmOnCompaction === true ? { rearmOnCompaction: true as const } : {}),
  };
  const resolved = result.content;
  const deliver = (message: ContextMessage): void => {
    if (loop.snapshot().state !== 'running') {
      context.append(message);
      return;
    }
    const core = toCoreMessage(message as never);
    loop.remind({
      ...core,
      attributes: {
        ...core.attributes,
        origin: origin as unknown as NonNullable<CoreMessage['attributes']>['origin'],
      },
    });
  };
  if (typeof resolved === 'string') {
    if (resolved.trim().length === 0) return;
    deliver({
      role: 'user',
      content: [{ type: 'text', text: wrapSystemReminder(resolved) }],
      origin,
    } as unknown as ContextMessage);
    return;
  }
  if (isRawInjectionMessage(resolved)) {
    const message = resolved.message;
    if (
      message.content.length === 0 &&
      (message.tools === undefined || message.tools.length === 0)
    ) {
      return;
    }
    if (message.role === 'system') {
      deliver({
        role: 'system',
        content: [...message.content],
        tools: message.tools === undefined ? undefined : [...message.tools],
        origin,
      } as unknown as ContextMessage);
    } else {
      deliver({
        role: 'user',
        content: [...message.content],
        origin,
      } as unknown as ContextMessage);
    }
    return;
  }
  if (resolved.length === 0) return;
  deliver({
    role: 'user',
    content: [...resolved],
    origin,
  } as unknown as ContextMessage);
}

async function inject(
  runtime: AgentActorContext<null>,
  isNewTurn: boolean,
  signal: AbortSignal,
  afterCompaction = false,
): Promise<void> {
  const history = afterCompaction ? runtime.get(IAgentLoopService).history() : [];
  const entries = [...actorContext(runtime).entries].toSorted((left, right) => {
    const priorityDiff =
      (REMINDER_VARIANT_PRIORITY.get(left.variant) ?? 0) -
      (REMINDER_VARIANT_PRIORITY.get(right.variant) ?? 0);
    if (priorityDiff !== 0) return priorityDiff;
    return left.variant < right.variant ? -1 : left.variant > right.variant ? 1 : 0;
  });
  if (entries.length === 0) return;
  const estimatedTokens = estimateTokensForMessages(
    runtime.get(IAgentContextMemoryService).get() as never,
  );
  for (const entry of entries) {
    const rearm = isNewTurn && !(afterCompaction && survivedLatestCompaction(history, entry.variant));
    await injectEntry(runtime, entry, rearm, estimatedTokens, signal);
  }
}

const reminderEffects = fromCallback(
  ({ input }: { input: { readonly runtime: AgentActorContext<null> } }) => {
    let compactionRearmPending = false;
    const loop = input.runtime.get(IAgentLoopService);
    const takeCompactionRearm = (): boolean => {
      const pending = compactionRearmPending;
      compactionRearmPending = false;
      return pending;
    };
    const reconcileAroundStep = async (
      context: BeforeStepContext,
      next: (context?: BeforeStepContext) => Promise<void>,
    ): Promise<void> => {
      const rearmed = takeCompactionRearm();
      await inject(
        input.runtime,
        context.firstStepOfTurn || rearmed,
        context.signal,
        rearmed && !context.firstStepOfTurn,
      );
      await next();
      if (takeCompactionRearm()) await inject(input.runtime, true, context.signal, true);
    };
    let hook: IDisposable;
    try {
      hook = loop.hooks.onWillBeginStep.register('context-injector', reconcileAroundStep, {
        before: 'full-compaction',
      });
    } catch {
      hook = loop.hooks.onWillBeginStep.register('context-injector', reconcileAroundStep);
    }
    const splice = input.runtime.get(IEventBus).subscribe(ContextSpliced, (event) => {
      if (isCompactionSplice(event)) compactionRearmPending = true;
    });
    return () => {
      splice.dispose();
      hook.dispose();
      actorContext(input.runtime).entries.clear();
    };
  },
);

const reminderActorLogic = setup({
  types: {} as {
    context: ReminderActorContext;
    input: AgentActorContext<null>;
    events: ReminderActorEvent;
  },
  actors: { reminderEffects },
}).createMachine({
  context: ({ input }) => ({ entries: new Set(), runtime: input }),
  initial: 'beforeRestore',
  states: {
    beforeRestore: {
      on: { 'runtime.restore': 'active' },
    },
    active: {
      invoke: {
        src: 'reminderEffects',
        input: ({ context }) => ({ runtime: context.runtime }),
      },
    },
  },
  on: {
    'reminder.register': {
      actions: ({ context, event }) => {
        context.entries.add(event.entry);
      },
    },
    'reminder.unregister': {
      actions: ({ context, event }) => {
        context.entries.delete(event.entry);
      },
    },
  },
});

export interface IAgentReminderService {
  readonly _serviceBrand: undefined;
  register<D = unknown>(
    variant: string,
    provider: ContextInjectionProvider<D>,
  ): ReminderRegistration;
  notify(content: string, notification: ReminderNotification): void;
}

export const IAgentReminderService = createDecorator<IAgentReminderService>('agentReminderService');

export class AgentReminderService extends AgentActorService<null> implements IAgentReminderService {
  declare readonly _serviceBrand: undefined;

  private readonly actor: AgentActorContext<null>;
  private disposed = false;

  constructor(
    @IEventDispatcher dispatcher: IEventDispatcher,
    @IAgentScopeContext scopeContext: IAgentScopeContext,
    @IInstantiationService instantiation: IInstantiationService,
  ) {
    super(dispatcher, scopeContext, instantiation);
    this.actor = this.attachActor(reminderActorLogic, { id: 'reminder' });
    this._register(
      toDisposable(() => {
        this.disposed = true;
      }),
    );
  }

  register<D = unknown>(
    variant: string,
    provider: ContextInjectionProvider<D>,
  ): ReminderRegistration {
    const entry: ReminderEntry = {
      provider: provider as ContextInjectionProvider<unknown>,
      variant,
    };
    this.actor.send({ type: 'reminder.register', entry });
    return toDisposable(() => {
      if (this.disposed) return;
      try {
        this.actor.send({ type: 'reminder.unregister', entry });
      } catch {}
    });
  }

  notify(content: string, notification: ReminderNotification): void {
    appendReminder(this.actor, content, notification);
  }
}

function isCompactionSplice(splice: {
  readonly deleteCount: number;
  readonly messages: readonly ContextMessage[];
}): boolean {
  return splice.deleteCount > 0 && splice.messages.some(isCompactionSummaryMessage);
}

function isRawInjectionMessage(
  content: Exclude<ContextInjectionContent, string>,
): content is { readonly message: ContextInjectionMessage } {
  return !Array.isArray(content);
}

function isInjectionResult(
  content: ContextInjectionContent | ContextInjectionResult<unknown>,
): content is ContextInjectionResult<unknown> {
  return (
    typeof content === 'object' &&
    content !== null &&
    !Array.isArray(content) &&
    'content' in content
  );
}

function findInjections(history: readonly ContextMessage[], variant: string): number[] {
  const positions: number[] = [];
  history.forEach((message, index) => {
    if (message.origin?.kind === 'injection' && message.origin.variant === variant)
      positions.push(index);
  });
  return positions;
}

function survivedLatestCompaction(history: readonly ContextMessage[], variant: string): boolean {
  const summaryIndex = history.findLastIndex(isCompactionSummaryMessage);
  if (summaryIndex < 0) return false;
  return findInjections(history, variant).some((index) => index > summaryIndex);
}
