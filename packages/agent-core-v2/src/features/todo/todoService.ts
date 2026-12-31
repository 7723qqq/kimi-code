import { assign, fromCallback, setup, type Snapshot } from 'xstate';

import type { TurnOutcome } from '@moonshot-ai/core/loop/index';
import { createDecorator, IInstantiationService } from '#/_base/di/instantiation';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import type { Event } from '#/_base/event';
import {
  AgentActorService,
  type AgentActorContext,
  type AgentActorRestoreEvent,
} from '#/agent/actorService/agentActorService';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { registerEvent2Class } from '#/app/event/event2';
import { IEventBus } from '#/app/event/eventBus';
import type { TodoReminderShownEvent, TodoTurnEndedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { IEventDispatcher } from '#/state/eventDispatcher';

import { TODO_LIST_TOOL_NAME, readTodoItems, todoProgress, type TodoItem } from './todoItem';
import { TODO_LIST_REMINDER_VARIANT, todoListStaleReminder } from './todoListReminder';
import { TodoUpdated, ToolsUpdateStore, type TodoState } from './todoOps';

import '#/agent/contextMemory/conversationTime';

registerEvent2Class(ToolsUpdateStore);

interface TodoActorContext {
  readonly todos: TodoState;
  readonly runtime: AgentActorContext<TodoState>;
}

interface TodoCommitEvent {
  readonly type: 'todo.commit';
  readonly todos: TodoState;
}

type TodoActorSnapshot = Snapshot<unknown> & { readonly context: TodoActorContext };

const todoReminder = fromCallback(
  ({
    input,
  }: {
    input: {
      readonly runtime: AgentActorContext<TodoState>;
    };
  }) => {
    const runtime = input.runtime;
    if (runtime.agent.agentId !== MAIN_AGENT_ID) return;
    const memory = runtime.get(IAgentContextMemoryService);
    const toolPolicy = runtime.get(IAgentToolPolicyService);
    const telemetry = runtime.get(ITelemetryService);
    const bus = runtime.get(IEventBus);
    let updatedInTurn = false;
    const registration = runtime
      .get(IAgentReminderService)
      .register(TODO_LIST_REMINDER_VARIANT, () => {
        const todos = runtime.getState();
        const reminder = todoListStaleReminder({
          active: toolPolicy.isToolActive(TODO_LIST_TOOL_NAME, 'builtin'),
          history: memory.get(),
          todos,
        });
        if (reminder === undefined) return;
        const progress = todoProgress(todos);
        const properties: TodoReminderShownEvent = {
          turn_id: runtime.get(IAgentLoopService).snapshot().activeTurnId,
          steps_since_write: reminder.stepsSinceLastWrite,
          item_count: progress.total,
          open_count: progress.open,
        };
        telemetry.track2('todo_reminder_shown', properties);
        return reminder.text;
      });
    const change = runtime.onDidChange(() => {
      updatedInTurn = true;
    });
    const turnLifecycle = onCoreTurnLifecycle(bus, {
      onStarted: () => {
        updatedInTurn = false;
      },
      onEnded: (event) => {
        const progress = todoProgress(runtime.getState());
        if (!(progress.total === 0 && !updatedInTurn)) {
          telemetry.track2('todo_turn_ended', {
            turn_id: event.turnId,
            reason: todoTurnReason(event.outcome),
            item_count: progress.total,
            open_count: progress.open,
            updated_in_turn: updatedInTurn,
          });
        }
        updatedInTurn = false;
      },
    });
    return () => {
      turnLifecycle.dispose();
      change.dispose();
      registration.dispose();
    };
  },
);

function todoTurnReason(outcome: TurnOutcome): TodoTurnEndedEvent['reason'] {
  switch (outcome.type) {
    case 'done':
      return 'completed';
    case 'aborted':
      return 'cancelled';
    case 'failed':
      return 'failed';
    case 'blocked':
      return 'blocked';
  }
}

const todoActorLogic = setup({
  types: {} as {
    context: TodoActorContext;
    input: AgentActorContext<TodoState>;
    events: TodoCommitEvent | AgentActorRestoreEvent;
  },
  actors: { todoReminder },
}).createMachine({
  context: ({ input }) => ({ todos: [], runtime: input }),
  initial: 'beforeRestore',
  states: {
    beforeRestore: {
      on: { 'runtime.restore': 'active' },
    },
    active: {
      invoke: {
        src: 'todoReminder',
        input: ({ context }) => ({ runtime: context.runtime }),
      },
    },
  },
  on: {
    'todo.commit': {
      actions: assign({ todos: ({ event }) => event.todos }),
    },
  },
});

export interface IAgentTodoService {
  readonly _serviceBrand: undefined;
  readonly onDidChange: Event<TodoState>;
  get(): readonly TodoItem[];
  replace(todos: readonly TodoItem[]): Promise<void>;
  replaceIfEmpty(todos: readonly TodoItem[]): Promise<boolean>;
  clear(): Promise<void>;
}

export const IAgentTodoService = createDecorator<IAgentTodoService>('agentTodoService');

export class AgentTodoService extends AgentActorService<TodoState> implements IAgentTodoService {
  declare readonly _serviceBrand: undefined;
  readonly onDidChange: IAgentTodoService['onDidChange'];

  private readonly actor: AgentActorContext<TodoState>;
  private rev = 0;
  private hasPublished = false;
  private commitChain: Promise<void> = Promise.resolve();

  constructor(
    @IEventDispatcher dispatcher: IEventDispatcher,
    @IAgentScopeContext scopeContext: IAgentScopeContext,
    @IInstantiationService instantiation: IInstantiationService,
  ) {
    super(dispatcher, scopeContext, instantiation);
    this.actor = this.attachActor(todoActorLogic, {
      id: 'todo',
      durable: {
        events: [ToolsUpdateStore],
        undoable: true,
        transition: (_state, event) => {
          if (!(event instanceof ToolsUpdateStore) || event.key !== 'todo') return;
          return readTodoItems(event.value);
        },
        read: (snapshot) => (snapshot as TodoActorSnapshot).context.todos,
        commit: (actor, todos, silent) => {
          actor.send({ type: 'todo.commit', todos });
          if (!silent) this.publish(todos);
        },
        onDidReplay: (todos, outcome) => {
          if (outcome.ok) this.publish(todos);
        },
      },
    });
    this.onDidChange = this.actor.onDidChange;
  }

  private publish(todos: TodoState): void {
    if (!this.hasPublished && todos.length === 0) return;
    this.hasPublished = true;
    const payload = [...todos];
    this.rev += 1;
    void this.actor
      .dispatch(
        new TodoUpdated({ agentId: this.actor.agent.agentId, todos: payload, rev: this.rev }),
      )
      .catch(onUnexpectedError);
  }

  get(): readonly TodoItem[] {
    return this.actor.getState();
  }

  replace(todos: readonly TodoItem[]): Promise<void> {
    return this.commit(todos);
  }

  replaceIfEmpty(todos: readonly TodoItem[]): Promise<boolean> {
    const run = this.commitChain.then(async (): Promise<boolean> => {
      if (this.get().length > 0) return false;
      await this.dispatchTodos(todos);
      return true;
    });
    this.commitChain = run.then(() => undefined, onUnexpectedError);
    return run;
  }

  clear(): Promise<void> {
    return this.commit([]);
  }

  private commit(todos: readonly TodoItem[]): Promise<void> {
    const run = this.commitChain.then(() => this.dispatchTodos(todos));
    this.commitChain = run.catch(onUnexpectedError);
    return run;
  }

  private dispatchTodos(todos: readonly TodoItem[]): Promise<void> {
    return this.actor.dispatch(
      new ToolsUpdateStore({ agentId: this.actor.agent.agentId, key: 'todo', value: todos }),
    );
  }
}
