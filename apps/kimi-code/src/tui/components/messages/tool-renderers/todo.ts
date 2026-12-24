/**
 * The TodoList card body: a snapshot of the list the call reported, whether it
 * wrote the list or only read it. A collapsed card keeps a short list whole
 * and otherwise shows the two most telling items plus a summary of the rest;
 * ctrl+o (or a click) shows every item.
 */

import { TODO_LIST_HEADER } from '@moonshot-ai/kimi-code-sdk/lite';
import { truncateToWidth } from '@moonshot-ai/pi-tui';
import { Box, Span, TextBlock, themeColor } from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { OUTCOME_ROW_INDENT, TRUNCATION_ELLIPSIS } from '#/tui/constant/rendering';
import { currentTheme } from '#/tui/theme';

import { buildExpandHintRow } from './truncated';
import { CloneableDomBox } from './types';

export type TodoStatus = 'pending' | 'in_progress' | 'done';

export interface TodoItem {
  readonly title: string;
  readonly status: TodoStatus;
}

const COLLAPSED_ROWS = 2;

export interface VisibleTodos {
  readonly rows: readonly TodoItem[];
  readonly hidden: number;
  readonly hiddenCounts: Record<TodoStatus, number>;
}

// A TodoList result prints the list as a header line followed by one
// `  [status] title` row per item, for reads and writes alike; a resumed
// session keeps only this text, not the structured display, so the card
// parses it for both. Rows end at the first blank line (a write appends a
// hint after one).

const RESULT_ROW = /^\s+\[(pending|in_progress|done)\] (?:(\S+): )?(.+)$/;

/**
 * The list a successful TodoList result reports. Empty when it reports none
 * (a cleared list) or when a row does not parse (e.g. a title spanning lines),
 * so the card falls back to its headline instead of showing a wrong list.
 *
 * The header the tool prints carries a progress suffix
 * (`Current todo list: (overall 3/10 · 30%)`), so it is matched as a prefix
 * rather than by whole-line equality. Rows are indented by depth and carry the
 * item id before the title (`  [pending] s1: Read the file`); both the extra
 * indentation and the id are optional so a hand-written or older list still
 * parses.
 */
export function todoListFromResult(output: string): TodoItem[] {
  const lines = output.split('\n');
  const start = lines.findIndex((line) => line.startsWith(TODO_LIST_HEADER));
  if (start === -1) return [];
  const end = lines.indexOf('', start + 1);
  const todos: TodoItem[] = [];
  for (const line of lines.slice(start + 1, end === -1 ? undefined : end)) {
    const match = RESULT_ROW.exec(line);
    if (match === null) return [];
    todos.push({ status: match[1] as TodoStatus, title: match[3]! });
  }
  return todos;
}

/** A TodoList call without `todos` only reads the list. */
export function isTodoListRead(args: Record<string, unknown>): boolean {
  return args['todos'] === undefined;
}

/** Whether the collapsed card leaves items out, i.e. ctrl+o would reveal more. */
export function todoCardHidesItems(todos: readonly TodoItem[]): boolean {
  return todos.length > COLLAPSED_ROWS + 1;
}

/**
 * Pick which todos a collapsed card shows. A list that is at most one item
 * longer than the cap is kept whole: the summary row would replace the single
 * hidden item and save nothing.
 *
 * The selector is order-agnostic — the TodoList tool keeps whatever order the
 * model produced and does not group items by status. Every `in_progress` item
 * goes first (capped); the remaining slots go to "what's next" — the earliest
 * `pending` items — while reserving one slot for "what just finished" — the
 * latest `done` item — when both kinds exist. If one side has too few
 * candidates, the other expands. Items are returned in their original order.
 */
export function selectVisibleTodos(todos: readonly TodoItem[]): VisibleTodos {
  if (!todoCardHidesItems(todos)) {
    return {
      rows: [...todos],
      hidden: 0,
      hiddenCounts: { done: 0, in_progress: 0, pending: 0 },
    };
  }

  const inProgress: number[] = [];
  const pending: number[] = [];
  const done: number[] = [];
  for (const [i, todo] of todos.entries()) {
    if (todo.status === 'in_progress') inProgress.push(i);
    else if (todo.status === 'pending') pending.push(i);
    else done.push(i);
  }

  const picked = new Set<number>();
  for (const i of inProgress.slice(0, COLLAPSED_ROWS)) picked.add(i);

  if (picked.size < COLLAPSED_ROWS) {
    const doneCandidates = done.toReversed();
    const remaining = COLLAPSED_ROWS - picked.size;
    let doneCount: number;
    let pendingCount: number;
    if (doneCandidates.length === 0) {
      doneCount = 0;
      pendingCount = Math.min(remaining, pending.length);
    } else if (pending.length === 0) {
      pendingCount = 0;
      doneCount = Math.min(remaining, doneCandidates.length);
    } else {
      doneCount = 1;
      pendingCount = Math.min(remaining - 1, pending.length);
      if (pendingCount < remaining - 1) {
        doneCount = Math.min(doneCandidates.length, remaining - pendingCount);
      }
    }

    for (let i = 0; i < doneCount; i++) picked.add(doneCandidates[i] as number);
    for (let i = 0; i < pendingCount; i++) picked.add(pending[i] as number);
  }

  const hiddenCounts: Record<TodoStatus, number> = { done: 0, in_progress: 0, pending: 0 };
  for (const [i, todo] of todos.entries()) {
    if (!picked.has(i)) hiddenCounts[todo.status] += 1;
  }

  return {
    rows: [...picked].toSorted((a, b) => a - b).map((i) => todos[i] as TodoItem),
    hidden: todos.length - picked.size,
    hiddenCounts,
  };
}

const STATUS_LABELS: readonly { status: TodoStatus; key: TodoStatus }[] = [
  { status: 'done', key: 'done' },
  { status: 'in_progress', key: 'in_progress' },
  { status: 'pending', key: 'pending' },
];

export function formatHiddenCounts(counts: Record<TodoStatus, number>): string {
  return STATUS_LABELS.filter(({ status }) => counts[status] > 0)
    .map(({ status, key }) => t(`tui.messages.todoCard.status.${key}`, { count: counts[status] }))
    .join(' · ');
}

export class TodoCardBody extends CloneableDomBox {
  constructor(
    private readonly todos: readonly TodoItem[],
    private readonly expanded: boolean,
  ) {
    super();
  }

  protected override populateDomBox(box: Box): void {
    const children: Box[] = [];
    if (this.expanded) {
      for (const todo of this.todos) children.push(buildTodoRowElement(todo));
    } else {
      const { rows, hidden, hiddenCounts } = selectVisibleTodos(this.todos);
      for (const todo of rows) children.push(buildTodoRowElement(todo));
      if (hidden > 0) {
        const distribution = formatHiddenCounts(hiddenCounts);
        const suffix = distribution.length > 0 ? ` (${distribution})` : '';
        children.push(
          buildExpandHintRow(
            OUTCOME_ROW_INDENT.length,
            `${TRUNCATION_ELLIPSIS}${t('tui.messages.todoCard.hiddenMore', {
              count: hidden,
              distribution: suffix,
            })}`,
            true,
          ),
        );
      }
    }
    box.replaceChildren(...children);
  }

  render(width: number): string[] {
    const lines: string[] = [];
    if (this.expanded) {
      for (const todo of this.todos) lines.push(renderRow(todo));
    } else {
      const { rows, hidden, hiddenCounts } = selectVisibleTodos(this.todos);
      for (const todo of rows) lines.push(renderRow(todo));
      if (hidden > 0) {
        const distribution = formatHiddenCounts(hiddenCounts);
        const suffix = distribution.length > 0 ? ` (${distribution})` : '';
        lines.push(
          currentTheme.dim(
            `${OUTCOME_ROW_INDENT}${TRUNCATION_ELLIPSIS}${t('tui.messages.todoCard.hiddenMore', { count: hidden, distribution: suffix })}`,
          ),
        );
      }
    }
    return lines.map((line) => truncateToWidth(line, width, TRUNCATION_ELLIPSIS));
  }
}

function buildTodoRowElement(todo: TodoItem): Box {
  const row = new Box();
  Object.assign(row.style, { paddingLeft: OUTCOME_ROW_INDENT.length });
  const block = new TextBlock();
  Object.assign(block.style, { textWrap: 'nowrap', textOverflow: 'ellipsis' });
  const marker = new Span();
  marker.style.userSelect = 'none';
  const title = new Span(todo.title);
  switch (todo.status) {
    case 'in_progress':
      marker.textContent = '● ';
      Object.assign(marker.style, { bold: true, color: themeColor('primary') });
      Object.assign(title.style, { bold: true, color: themeColor('text') });
      break;
    case 'done':
      marker.textContent = '✓ ';
      marker.style.color = themeColor('success');
      Object.assign(title.style, { strikethrough: true, color: themeColor('textDim') });
      break;
    case 'pending':
      marker.textContent = '○ ';
      marker.style.color = themeColor('textDim');
      title.style.color = themeColor('text');
      break;
  }
  block.append(marker, title);
  row.append(block);
  return row;
}

function renderRow(todo: TodoItem): string {
  return `${OUTCOME_ROW_INDENT}${statusMarker(todo.status)} ${styleTitle(todo)}`;
}

function statusMarker(status: TodoStatus): string {
  switch (status) {
    case 'in_progress':
      return currentTheme.boldFg('primary', '●');
    case 'done':
      return currentTheme.fg('success', '✓');
    case 'pending':
      return currentTheme.fg('textDim', '○');
  }
}

function styleTitle(todo: TodoItem): string {
  switch (todo.status) {
    case 'in_progress':
      return currentTheme.boldFg('text', todo.title);
    case 'done':
      return currentTheme.strikethrough(currentTheme.fg('textDim', todo.title));
    case 'pending':
      return currentTheme.fg('text', todo.title);
  }
}
