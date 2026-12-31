import type { ServiceRegistration } from '#/_base/di/test';
import {
  buildContextCompactionShape,
  defaultCompactionRetention,
  type CompactionRetentionStrategy,
  type ContextCompactionShape,
  type ContextCompactionShapeInput,
} from '#/agent/contextMemory/compactionHandoff';
import { ContextApplyCompaction, ContextSpliced } from '#/agent/contextMemory/contextEvents';
import {
  IAgentContextMemoryService,
  type ContextCompactionInput,
  type ContextCompactionResult,
} from '#/agent/contextMemory/contextMemory';
import { computeUndoCut, type UndoCut } from '#/agent/contextMemory/contextOps';
import {
  contextFromHistoryEntry,
  historyFromContextPreservingToolNotes,
} from '#/agent/loop/history';
import type { IAgentLoopService } from '#/agent/loop/loop';
import type { LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IEventBus, type ISessionEventBus } from '#/app/event/eventBus';
import { EventBusService } from '#/app/event/eventBusService';
import { IWireService } from '#/wire/wire';
import type { IEventDispatcher } from '#/state/eventDispatcher';

import { stubAgentWire } from '../../wire/stubs';
import { stubAgentContext } from '../agentContext/stubs';

export function appendContext(loop: IAgentLoopService, ...messages: readonly ContextMessage[]): void {
  loop.remind(...historyFromContextPreservingToolNotes(messages));
  loop.flushReminders();
}

export function compactContext(
  loop: IAgentLoopService,
  input: ContextCompactionShapeInput,
  effects?: { readonly dispatcher: IEventDispatcher },
): Omit<ContextCompactionShape, 'messages'> {
  const shape = buildContextCompactionShape(historyFromContextPreservingToolNotes(loop.history()), input);
  const { messages: _messages, inFlightTurn, ...result } = shape;
  void _messages;
  const contextInFlightTurn = inFlightTurn?.map((message) => contextFromHistoryEntry(message));
  loop.replaceHistory(shape.messages, 'compaction', () => {
    if (effects === undefined) return;
    void effects.dispatcher.dispatch(
      new ContextApplyCompaction({
        agentId: 'main',
        ...result,
        ...(contextInFlightTurn === undefined ? {} : { inFlightTurn: contextInFlightTurn }),
      }),
    );
  });
  return result;
}

export interface StubContextMemory extends IAgentContextMemoryService {
  readonly messages: readonly ContextMessage[];
  undo(count: number): UndoCut;
}

function publishSplice(
  eventBus: IEventBus | undefined,
  input: {
    start: number;
    deleteCount: number;
    messages: readonly ContextMessage[];
    tokens?: number;
  },
): void {
  if (eventBus === undefined) return;
  const sessionBus = eventBus as Partial<ISessionEventBus>;
  if (typeof sessionBus.activateAgent === 'function') {
    const context = stubAgentContext('main', 1);
    sessionBus.activateAgent(context);
    sessionBus.publish?.(new ContextSpliced({ agentId: 'main', ...input }), context);
    return;
  }
  eventBus.publish(new ContextSpliced({ agentId: 'main', ...input }));
}

export function stubContextMemory(eventBus?: IEventBus): StubContextMemory {
  const messages: ContextMessage[] = [];
  let revision = 0;
  return {
    _serviceBrand: undefined,
    get messages() {
      return messages;
    },
    history: () => [...messages],
    get: () => [...messages],
    prefixRevision: () => revision,
    append: (...inserted) => {
      const start = messages.length;
      messages.push(...inserted);
      publishSplice(eventBus, { start, deleteCount: 0, messages: [...inserted] });
    },
    appendLoopEvent: () => {},
    publishTrailingRemoval: () => false,
    clear: () => {
      const deleteCount = messages.length;
      if (deleteCount === 0) return;
      messages.splice(0, deleteCount);
      revision += 1;
      publishSplice(eventBus, { start: 0, deleteCount, messages: [] });
    },
    undo: (count) => {
      const cut = computeUndoCut(messages, count);
      if (cut.cutIndex >= 0 && cut.removedCount >= count) {
        const deleteCount = messages.length - cut.cutIndex;
        messages.splice(cut.cutIndex, deleteCount);
        revision += 1;
        publishSplice(eventBus, { start: cut.cutIndex, deleteCount, messages: [] });
      }
      return cut;
    },
    applyCompaction: (
      input: ContextCompactionInput,
      retentionStrategy?: CompactionRetentionStrategy,
    ): ContextCompactionResult => {
      const strategy = retentionStrategy ?? defaultCompactionRetention;
      const shape = buildContextCompactionShape(
        historyFromContextPreservingToolNotes(messages),
        {
          retentionStrategy: strategy.id,
          ...input,
          inFlightTurn: input.inFlightTurn === undefined
            ? undefined
            : historyFromContextPreservingToolNotes(input.inFlightTurn),
        },
        undefined,
        strategy,
      );
      const compactedMessages = shape.messages.map((message) => contextFromHistoryEntry(message));
      const inFlightTurn = shape.inFlightTurn?.map((message) => contextFromHistoryEntry(message));
      const previousLength = messages.length;
      messages.splice(0, previousLength, ...compactedMessages);
      if (previousLength > 0) revision += 1;
      publishSplice(eventBus, {
        start: 0,
        deleteCount: previousLength,
        messages: compactedMessages,
        tokens: shape.tokensAfter,
      });
      const { messages: _messages, inFlightTurn: _inFlightTurn, ...result } = shape;
      void _messages;
      return {
        ...result,
        ...(inFlightTurn === undefined ? {} : { inFlightTurn }),
      };
    },
  };
}

class StubContextMemoryService implements IAgentContextMemoryService {
  declare readonly _serviceBrand: undefined;
  private readonly impl: StubContextMemory;
  constructor(@IEventBus eventBus: IEventBus) {
    this.impl = stubContextMemory(eventBus);
  }
  get messages(): readonly ContextMessage[] {
    return this.impl.messages;
  }
  history(): readonly ContextMessage[] { return this.messages; }
  get(): readonly ContextMessage[] {
    return this.impl.get();
  }
  append(...messages: readonly ContextMessage[]): void {
    this.impl.append(...messages);
  }
  clear(): void {
    this.impl.clear();
  }
  appendLoopEvent(event: LoopRecordedEvent): void {
    this.impl.appendLoopEvent(event);
  }
  publishTrailingRemoval(previous: readonly ContextMessage[]): boolean {
    return this.impl.publishTrailingRemoval(previous);
  }
  applyCompaction(
    input: ContextCompactionInput,
    retentionStrategy?: CompactionRetentionStrategy,
  ): ContextCompactionResult {
    return this.impl.applyCompaction(input, retentionStrategy);
  }
  prefixRevision(): number {
    return this.impl.prefixRevision();
  }
}

export function registerContextMemoryServices(reg: ServiceRegistration): void {
  reg.defineInstance(IWireService, stubAgentWire());
  reg.define(IEventBus, EventBusService);
  reg.define(IAgentContextMemoryService, StubContextMemoryService);
}
