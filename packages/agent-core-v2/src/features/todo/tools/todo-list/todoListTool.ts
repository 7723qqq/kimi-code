import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { okTextToolReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { toInputJsonSchema } from '#/tool/input-schema';
import type { TodoListWrittenEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import {
  TODO_LIST_TOOL_NAME,
  renderTodoList,
  todoProgress,
  type TodoItem,
  type TodoProgress,
} from '#/features/todo/todoItem';
import { todoListWriteStatsBefore } from '#/features/todo/todoListReminder';
import { IAgentTodoService } from '#/features/todo/todoService';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import { type ITodoListTool, TodoListInputSchema, type TodoListInput } from './todo-list';
import DESCRIPTION from './todo-list.md?raw';

export class TodoListTool implements ITodoListTool {
  declare readonly _serviceBrand: undefined;
  readonly name = TODO_LIST_TOOL_NAME;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(TodoListInputSchema);

  constructor(
    @IAgentTodoService private readonly todo: IAgentTodoService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @ITelemetryService private readonly telemetry: ITelemetryService,
  ) {}

  prepare({ args }: ToolPrepareContext<TodoListInput>): ToolPreparation<AgentToolPrepared> {
    const description =
      args.todos === undefined
        ? 'Reading todo list'
        : args.todos.length === 0
          ? 'Clearing todo list'
          : 'Updating todo list';
    return {
      type: 'execute',
      prepared: {
        description,
        display: {
          kind: 'todo_list',
          items: (args.todos ?? this.todo.get()).map((todo) => ({ ...todo })),
        },
        approvalRule: this.name,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<TodoListInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    const { args, call, context } = ctx;
    if (args.todos === undefined) {
      return okTextToolReturn(ctx, renderTodoList(this.todo.get()));
    }
    const next: readonly TodoItem[] = args.todos.map((todo, index) => (Object.assign({id:todo.id??`t${index+1}`,parentId:todo.parentId??null,kind:todo.kind??`task`,title:todo.title,status:todo.status}, todo.progress===undefined?{}:{progress:todo.progress}, todo.description===undefined?{}:{description:todo.description})));
    await this.todo.replace(next);
    const stored = this.todo.get();
    const progress = todoProgress(stored);
    const stats = todoListWriteStatsBefore(this.context.get(), call.id);
    const properties: TodoListWrittenEvent = {
      turn_id: context.turnId,
      item_count: progress.total,
      open_count: progress.open,
      steps_since_write: stats.stepsSinceLastWrite,
      after_reminder: stats.remindedSinceLastWrite,
    };
    this.telemetry.track2('todo_list_written', properties);
    if (stored.length === 0) return okTextToolReturn(ctx, 'Todo list cleared.');
    const updated = `Todo list updated.\n${renderTodoList(stored)}`;
    const hint = nextStepHint(progress);
    return okTextToolReturn(ctx, hint === undefined ? updated : `${updated}\n\n${hint}`);
  }
}

function nextStepHint(progress: TodoProgress): string | undefined {
  if (progress.open === 0) return undefined;
  const [current, ...others] = progress.inProgress;
  if (current === undefined) {
    return 'No item is in_progress. Mark the one you are working on as in_progress.';
  }
  if (others.length > 0) {
    return 'Several items are in_progress. Keep only the one you are working on now in_progress.';
  }
  if (progress.open === 1) {
    return `"${current.title}" is the last open item. Once it is finished, mark it done before you write your final message; if it stays blocked or unfinished, keep it in_progress and say what remains in your reply.`;
  }
  return `When "${current.title}" is finished, mark it done and set the next item in_progress; that update can go in the same response as your next tool call.`;
}
