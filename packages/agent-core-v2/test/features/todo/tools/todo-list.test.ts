import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { TODO_LIST_TOOL_NAME, type TodoItem } from '#/features/todo/todoItem';
import { IAgentTodoService } from '#/features/todo/todoService';
import { ITodoListTool, TodoListInputSchema } from '#/features/todo/tools/todo-list/todo-list';

import { recordingTelemetry, type TelemetryRecord } from '../../../app/telemetry/stubs';
import { createTestAgent, type TestAgentContext } from '../../../harness';
import { executeTool } from '../../../tools/fixtures/execute-tool';

const signal = new AbortController().signal;

function paragraphs(output: unknown): string[] {
  return typeof output === 'string' ? output.split('\n\n') : [];
}

describe('TodoListTool', () => {
  let ctx: TestAgentContext;
  let telemetry: TelemetryRecord[];

  beforeEach(async () => {
    telemetry = [];
    ctx = createTestAgent({ telemetry: recordingTelemetry(telemetry) });
    await ctx.open();
    await ctx.restorePersisted();
  });

  afterEach(async () => {
    await ctx.dispose();
  });

  async function seed(todos: readonly TodoItem[]): Promise<void> {
    await ctx.get(IAgentTodoService).replace(todos);
  }

  function todos(): readonly TodoItem[] {
    return ctx.get(IAgentTodoService).get();
  }

  it('has name, description, and parameters from the current schema', () => {
    const tool = ctx.get(ITodoListTool);

    expect(TODO_LIST_TOOL_NAME).toBe('TodoList');
    expect(tool.name).toBe(TODO_LIST_TOOL_NAME);
    expect(tool.description.length).toBeGreaterThan(0);
    expect(TodoListInputSchema.safeParse({}).success).toBe(true);
    expect(
      TodoListInputSchema.safeParse({
        todos: [{ id: 'x', parentId: null, kind: 'task', title: 'x', status: 'wip' }],
      }).success,
    ).toBe(false);
    expect(tool.parameters).toMatchObject({
      type: 'object',
      additionalProperties: false,
      properties: {
        todos: { type: 'array' },
      },
    });
  });

  it('query mode renders the current list without mutating it', async () => {
    await seed([
      { id: 'x', parentId: null, kind: 'task', title: 'existing', status: 'in_progress' },
    ]);
    const tool = ctx.get(ITodoListTool);

    const result = await executeTool(tool, {
      turnId: 1,
      toolCallId: 'call_1',
      args: {},
      signal,
    });

    expect(result).toMatchObject({ isError: false });
    expect(result.output).toContain('Current todo list');
    expect(result.output).toContain('[in_progress] x: existing');
    expect(todos()).toEqual([
      { id: 'x', parentId: null, kind: 'task', title: 'existing', status: 'in_progress' },
    ]);
  });

  it('write mode replaces the list and defensively copies todos', async () => {
    const tool = ctx.get(ITodoListTool);
    const input: TodoItem[] = [
      { id: 'x', parentId: null, kind: 'task', title: 'first', status: 'pending' },
      { id: 'x', parentId: null, kind: 'task', title: 'second', status: 'in_progress' },
    ];

    const result = await executeTool(tool, {
      turnId: 1,
      toolCallId: 'call_1',
      args: { todos: input },
      signal,
    });
    input[0] = { id: 'x', parentId: null, kind: 'task', title: 'leaked', status: 'done' };

    expect(result).toMatchObject({ isError: false });
    expect(result.output).toContain('Todo list updated');
    expect(result.output).toContain('[pending] x: first');
    expect(result.output).toContain('[in_progress] x: second');
    expect(todos()).toEqual([
      { id: 'x', parentId: null, kind: 'task', title: 'first', status: 'pending' },
      { id: 'x', parentId: null, kind: 'task', title: 'second', status: 'in_progress' },
    ]);
  });

  it('follows the written list with a next step that names the item in progress', async () => {
    const tool = ctx.get(ITodoListTool);
    const write = (callId: string, list: TodoItem[]) =>
      executeTool(tool, { turnId: 1, toolCallId: callId, args: { todos: list }, signal });

    const midway = await write('call_1', [
      { id: 'x', parentId: null, kind: 'task', title: 'parse config', status: 'in_progress' },
      { id: 'x', parentId: null, kind: 'task', title: 'update callers', status: 'pending' },
    ]);
    const lastItem = await write('call_2', [
      { id: 'x', parentId: null, kind: 'task', title: 'parse config', status: 'done' },
      { id: 'x', parentId: null, kind: 'task', title: 'update callers', status: 'in_progress' },
    ]);
    const nothingStarted = await write('call_3', [
      { id: 'x', parentId: null, kind: 'task', title: 'parse config', status: 'done' },
      { id: 'x', parentId: null, kind: 'task', title: 'update callers', status: 'pending' },
    ]);
    const finished = await write('call_4', [
      { id: 'x', parentId: null, kind: 'task', title: 'parse config', status: 'done' },
      { id: 'x', parentId: null, kind: 'task', title: 'update callers', status: 'done' },
    ]);

    expect(paragraphs(midway.output)).toHaveLength(2);
    expect(paragraphs(midway.output)[1]).toContain('"parse config"');
    expect(paragraphs(lastItem.output)).toHaveLength(2);
    expect(paragraphs(lastItem.output)[1]).toContain('"update callers"');
    expect(paragraphs(lastItem.output)[1]).not.toBe(paragraphs(midway.output)[1]);
    expect(paragraphs(nothingStarted.output)).toHaveLength(2);
    expect(paragraphs(finished.output)).toHaveLength(1);
  });

  it('tracks each write with the resulting open item count', async () => {
    const tool = ctx.get(ITodoListTool);

    await executeTool(tool, {
      turnId: 3,
      toolCallId: 'call_1',
      args: {
        todos: [
          { id: 'x', parentId: null, kind: 'task', title: 'parse config', status: 'done' },
          { id: 'x', parentId: null, kind: 'task', title: 'update callers', status: 'in_progress' },
        ],
      },
      signal,
    });

    expect(telemetry.filter((record) => record.event === 'todo_list_written')).toEqual([
      {
        event: 'todo_list_written',
        properties: expect.objectContaining({
          turn_id: 3,
          item_count: 2,
          open_count: 1,
          after_reminder: false,
        }),
      },
    ]);
  });

  it('renders a done todo with a marker matching the status enum value', async () => {
    await seed([{ id: 'x', parentId: null, kind: 'task', title: 'shipped', status: 'done' }]);
    const tool = ctx.get(ITodoListTool);

    const result = await executeTool(tool, {
      turnId: 1,
      toolCallId: 'call_1',
      args: {},
      signal,
    });

    expect(result).toMatchObject({ isError: false });
    expect(result.output).toContain('[done] x: shipped');
    expect(result.output).not.toContain('[completed]');
  });

  it('clear mode empties the list without adding the progress-tracking reminder', async () => {
    await seed([{ id: 'x', parentId: null, kind: 'task', title: 'x', status: 'pending' }]);
    const tool = ctx.get(ITodoListTool);

    const result = await executeTool(tool, {
      turnId: 1,
      toolCallId: 'call_1',
      args: { todos: [] },
      signal,
    });

    expect(result).toMatchObject({ isError: false, output: 'Todo list cleared.' });
    expect(todos()).toEqual([]);
  });

  it('resolveExecution description reflects the mode', async () => {
    const tool = ctx.get(ITodoListTool);
    const readExecution = await resolveExecutionForTest(tool, {});
    const clearExecution = await resolveExecutionForTest(tool, { todos: [] });
    const updateExecution = await resolveExecutionForTest(tool, {
      todos: [{ id: 'x', parentId: null, kind: 'task', title: 'x', status: 'pending' }],
    });

    if (
      readExecution.isError === true ||
      clearExecution.isError === true ||
      updateExecution.isError === true
    ) {
      throw new TypeError('expected runnable executions');
    }
    expect(readExecution.description).toBe('Reading todo list');
    expect(clearExecution.description).toBe('Clearing todo list');
    expect(updateExecution.description).toBe('Updating todo list');
  });
});
