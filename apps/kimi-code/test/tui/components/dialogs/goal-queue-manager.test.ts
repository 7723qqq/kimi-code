import { describe, expect, it, mock, spyOn } from 'bun:test';

import { visibleWidth } from '@moonshot-ai/pi-tui';

import {
  GoalQueueEditDialogComponent,
  GoalQueueManagerComponent,
  type GoalQueueManagerAction,
} from '#/tui/components/dialogs/goal-queue-manager';
import type { GoalQueueSnapshot, UpcomingGoal } from '#/tui/goal-queue-store';
import { mouse, pastSettlingWindow } from '#test/helpers/mouse';
import { waitForAssertion } from '#test/helpers/waitFor';

const ANSI = /\u001B\[[0-9;]*m/g;
const strip = (s: string): string => s.replaceAll(ANSI, '');
const ESC = String.fromCodePoint(27);
const CTRL_J = '\u001B[106;5u';
const BRACKET_PASTE_START = '\u001B[200~';
const BRACKET_PASTE_END = '\u001B[201~';
const UP = `${ESC}[A`;
const DOWN = `${ESC}[B`;

function goal(id: string, objective: string, completionCriterion?: string): UpcomingGoal {
  return {
    id,
    objective,
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
    createdAt: '2026-06-03T00:00:00.000Z',
    updatedAt: '2026-06-03T00:00:00.000Z',
  };
}

const TAB = '\t';
const BACKSPACE = '\u007f';

function snapshot(goals: readonly UpcomingGoal[]): GoalQueueSnapshot {
  return { goals };
}

function text(component: GoalQueueManagerComponent | GoalQueueEditDialogComponent, width = 100) {
  return component.render(width).map(strip).join('\n');
}

describe('GoalQueueManagerComponent', () => {
  it('renders the upcoming goals and the management hint', () => {
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'Ship queued goal')],
      onAction: mock(),
      onCancel: mock(),
    });

    const out = text(manager);
    expect(out).toContain('Upcoming goals');
    expect(out).toContain('↑↓ navigate · Space select · E edit · D delete · Esc cancel');
    expect(out).toContain('❯ 1. Ship queued goal');
  });

  it('uses Space to enter move mode and reorders with Up/Down', async () => {
    const first = goal('g1', 'First queued goal');
    const second = goal('g2', 'Second queued goal');
    const onAction = mock(async (action: GoalQueueManagerAction) => {
      expect(action).toEqual({ kind: 'move', goalId: 'g2', direction: 'up' });
      return snapshot([second, first]);
    });
    const manager = new GoalQueueManagerComponent({
      goals: [first, second],
      onAction,
      onCancel: mock(),
    });

    manager.handleInput(DOWN);
    manager.handleInput(' ');
    expect(text(manager)).toContain('↑↓ reorder · Space done · E edit · D delete · Esc cancel');
    manager.handleInput(UP);

    await waitForAssertion(() => {
      expect(onAction).toHaveBeenCalledTimes(1);
    });
    const out = text(manager);
    expect(out.indexOf('Second queued goal')).toBeLessThan(out.indexOf('First queued goal'));
  });

  it('deletes the selected goal and keeps the list open', async () => {
    const first = goal('g1', 'First queued goal');
    const second = goal('g2', 'Second queued goal');
    const onAction = mock(async (action: GoalQueueManagerAction) => {
      expect(action).toEqual({ kind: 'delete', goalId: 'g1' });
      return snapshot([second]);
    });
    const manager = new GoalQueueManagerComponent({
      goals: [first, second],
      onAction,
      onCancel: mock(),
    });

    manager.handleInput('d');

    await waitForAssertion(() => {
      expect(onAction).toHaveBeenCalledTimes(1);
    });
    const out = text(manager);
    expect(out).not.toContain('First queued goal');
    expect(out).toContain('1. Second queued goal');
  });

  it('invalidates after an async queue action updates the list', async () => {
    const first = goal('g1', 'First queued goal');
    const second = goal('g2', 'Second queued goal');
    let resolveAction: (value: GoalQueueSnapshot) => void;
    const onAction = mock(
      () =>
        new Promise<GoalQueueSnapshot>((resolve) => {
          resolveAction = resolve;
        }),
    );
    const manager = new GoalQueueManagerComponent({
      goals: [first, second],
      onAction,
      onCancel: mock(),
    });
    const invalidate = spyOn(manager, 'invalidate');

    manager.handleInput('d');
    resolveAction!(snapshot([second]));

    await waitForAssertion(() => {
      expect(invalidate).toHaveBeenCalled();
    });
  });

  it('emits an edit action for the selected goal', () => {
    const onAction = mock();
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'First queued goal')],
      onAction,
      onCancel: mock(),
    });

    manager.handleInput('e');

    expect(onAction).toHaveBeenCalledWith({ kind: 'edit', goalId: 'g1' });
  });

  it('cancels with Esc', () => {
    const onCancel = mock();
    const manager = new GoalQueueManagerComponent({
      goals: [],
      onAction: mock(),
      onCancel,
    });

    manager.handleInput(ESC);

    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('never renders a line wider than the terminal', () => {
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'A very long queued goal objective that should be truncated cleanly')],
      onAction: mock(),
      onCancel: mock(),
    });

    for (const width of [24, 40, 80]) {
      for (const line of manager.render(width)) {
        expect(visibleWidth(line)).toBeLessThanOrEqual(width);
      }
    }
  });

  it('renders the completion criterion as a suffix on the goal row', () => {
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'Ship queued goal', 'tests pass')],
      onAction: mock(),
      onCancel: mock(),
    });

    expect(text(manager)).toContain('1. Ship queued goal — tests pass');
  });

  it('renders multiline objectives as a single selectable row', () => {
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'First line\nSecond line')],
      onAction: mock(),
      onCancel: mock(),
    });

    const lines = manager.render(100).map(strip);

    expect(lines.some((line) => line.includes('❯ 1. First line Second line'))).toBe(true);
    expect(lines.some((line) => line.trim() === 'Second line')).toBe(false);
  });
});

describe('GoalQueueEditDialogComponent', () => {
  it('submits the edited objective', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal'),
      onDone,
    });

    dialog.handleInput(' safely');
    dialog.handleInput('\r');

    expect(onDone).toHaveBeenCalledWith({
      kind: 'save',
      goalId: 'g1',
      objective: 'Ship queued goal safely',
    });
  });

  it('edits the completion criterion after Tab and saves it on Enter', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal'),
      onDone,
    });

    dialog.handleInput(TAB);
    dialog.handleInput('the test suite passes');
    dialog.handleInput('\r');

    expect(onDone).toHaveBeenCalledWith({
      kind: 'save',
      goalId: 'g1',
      objective: 'Ship queued goal',
      completionCriterion: 'the test suite passes',
    });
  });

  it('saves an empty criterion when the existing one is cleared', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal', 'tests pass'),
      onDone,
    });

    dialog.handleInput(TAB);
    for (const _ of 'tests pass') dialog.handleInput(BACKSPACE);
    dialog.handleInput('\r');

    expect(onDone).toHaveBeenCalledWith({
      kind: 'save',
      goalId: 'g1',
      objective: 'Ship queued goal',
      completionCriterion: '',
    });
  });

  it('supports multiline objective edits', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal'),
      onDone,
    });

    dialog.handleInput(CTRL_J);
    dialog.handleInput('with a second line');
    dialog.handleInput('\r');

    expect(onDone).toHaveBeenCalledWith({
      kind: 'save',
      goalId: 'g1',
      objective: 'Ship queued goal\nwith a second line',
    });
  });

  it('sanitizes bracketed paste while preserving newlines', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal'),
      onDone,
    });

    dialog.handleInput(
      `${BRACKET_PASTE_START} \u001B[31mred\u001B[0m\nnext\u0007 line${BRACKET_PASTE_END}`,
    );
    dialog.handleInput('\r');

    expect(onDone).toHaveBeenCalledWith({
      kind: 'save',
      goalId: 'g1',
      objective: 'Ship queued goal red\nnext line',
    });
  });

  it('renders multiline edits inside the dialog width', () => {
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'First line\nSecond line'),
      onDone: mock(),
    });

    const out = text(dialog, 36);

    expect(out).toContain('> First line');
    expect(out).toContain('  Second line');
    for (const line of dialog.render(36)) {
      expect(visibleWidth(line)).toBeLessThanOrEqual(36);
    }
  });

  it('keeps the edit dialog within narrow widths', () => {
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'A very long queued objective for width testing'),
      onDone: mock(),
    });

    for (const width of [24, 20, 10]) {
      for (const line of dialog.render(width)) {
        expect(visibleWidth(line)).toBeLessThanOrEqual(width);
      }
    }
  });

  it('keeps accepting input after save returns control to the mounted dialog', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', 'Ship queued goal'),
      onDone,
    });

    dialog.handleInput('\r');
    dialog.handleInput(ESC);

    expect(onDone).toHaveBeenLastCalledWith({ kind: 'cancel', goalId: 'g1' });
  });

  it('shows an empty objective hint instead of submitting', () => {
    const onDone = mock();
    const dialog = new GoalQueueEditDialogComponent({
      goal: goal('g1', ''),
      onDone,
    });

    dialog.handleInput('\r');

    expect(onDone).not.toHaveBeenCalled();
    expect(text(dialog)).toContain('Goal objective cannot be empty.');
  });
});

describe('GoalQueueManagerComponent — mouse', () => {
  it('marks the goal under the pointer for reordering', () => {
    const manager = new GoalQueueManagerComponent({
      goals: [goal('g1', 'First queued goal'), goal('g2', 'Second queued goal')],
      onAction: mock(),
      onCancel: mock(),
    });
    pastSettlingWindow();
    manager.focused = true;
    const rows = manager.render(100).map(strip);
    const row = rows.findIndex((line) => line.includes('Second queued goal'));
    expect(row).toBeGreaterThan(0);

    for (const type of ['press', 'release', 'click'] as const) {
      manager.handleMouse(mouse(type, row));
    }
    expect(text(manager)).toContain('↑↓ reorder · Space done · E edit · D delete · Esc cancel');
  });
});
