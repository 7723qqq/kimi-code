import { describe, expect, it } from 'bun:test';

import { castDraft } from 'immer';

import { ContextUndo } from '#/agent/contextMemory/contextEvents';
import { cutTurnUndo, wireLinesOf } from '#/agent/undo/turnUndo';
import type { WireRecord } from '#/wire/record';
import {
  computeUndoCut,
  contextMemoryKey,
  isFullyUndoable,
} from '#/agent/contextMemory/contextOps';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { expandedStateFolds, type FoldContext } from '#/state/state';

function text(value: string): { type: 'text'; text: string } {
  return { type: 'text', text: value };
}

function user(origin?: ContextMessage['origin']): ContextMessage {
  return {
    role: 'user',
    content: [text('u')],
    toolCalls: [],
    ...(origin === undefined ? {} : { origin }),
  };
}

function assistant(): ContextMessage {
  return { role: 'assistant', content: [text('a')], toolCalls: [] };
}

function injection(): ContextMessage {
  return {
    role: 'user',
    content: [text('i')],
    toolCalls: [],
    origin: { kind: 'injection', variant: 'system_reminder' },
  };
}

function compaction(): ContextMessage {
  return {
    role: 'user',
    content: [text('sum')],
    toolCalls: [],
    origin: { kind: 'compaction_summary' },
  };
}

const USER_ORIGIN: ContextMessage['origin'] = { kind: 'user' };

describe('computeUndoCut', () => {
  it('finds the cut for the last real user prompt', () => {
    const cut = computeUndoCut(
      [user(USER_ORIGIN), user({ kind: 'user', inTurn: true }), assistant()],
      1,
    );
    expect(cut).toEqual({ cutIndex: 0, removedCount: 1, stoppedAtCompaction: false });
    expect(isFullyUndoable(cut, 1)).toBe(true);
  });

  it('skips trailing non-user messages while scanning', () => {
    const cut = computeUndoCut([user(USER_ORIGIN), assistant(), assistant()], 1);
    expect(cut.cutIndex).toBe(0);
    expect(isFullyUndoable(cut, 1)).toBe(true);
  });

  it('treats a user message without origin as a real prompt (legacy)', () => {
    const cut = computeUndoCut([user(), assistant()], 1);
    expect(cut.cutIndex).toBe(0);
    expect(isFullyUndoable(cut, 1)).toBe(true);
  });

  it('finds nothing when the history has no real user prompt', () => {
    const cut = computeUndoCut([], 1);
    expect(cut).toEqual({ cutIndex: -1, removedCount: 0, stoppedAtCompaction: false });
    expect(isFullyUndoable(cut, 1)).toBe(false);
  });

  it('skips injections without counting them', () => {
    const cut = computeUndoCut([injection(), assistant()], 1);
    expect(cut.cutIndex).toBe(-1);
    expect(isFullyUndoable(cut, 1)).toBe(false);
  });

  it('counts fewer prompts than requested as not fully undoable', () => {
    const history = [user(USER_ORIGIN), assistant(), user(USER_ORIGIN), assistant()];
    const cut = computeUndoCut(history, 3);
    expect(cut.removedCount).toBe(2);
    expect(isFullyUndoable(cut, 3)).toBe(false);
  });

  it('stops at a compaction summary', () => {
    const cut = computeUndoCut([user(USER_ORIGIN), compaction(), assistant()], 1);
    expect(cut).toEqual({ cutIndex: -1, removedCount: 0, stoppedAtCompaction: true });
    expect(isFullyUndoable(cut, 1)).toBe(false);
  });

  it('stops at a compaction summary even after counting some prompts', () => {
    const history = [user(USER_ORIGIN), compaction(), user(USER_ORIGIN), assistant()];
    const cut = computeUndoCut(history, 2);
    expect(cut.removedCount).toBe(1);
    expect(cut.stoppedAtCompaction).toBe(true);
    expect(isFullyUndoable(cut, 2)).toBe(false);
  });
});

describe('contextUndo op', () => {
  const foldContext: FoldContext = {
    silent: false,
    checkpoint: () => {},
    clearCheckpoints: () => {},
    undoToCheckpoint: () => {},
    emit: () => {},
  };

  function applyContextUndo(state: ContextMessage[], count: number): ContextMessage[] {
    const fold = expandedStateFolds(contextMemoryKey).get(ContextUndo)!;
    const result = fold(castDraft(state), new ContextUndo({ agentId: 'main', count }), foldContext);
    return result === undefined ? state : result;
  }

  it('slices the history at the cut point, dropping post-cut injections too', () => {
    const state = [user(USER_ORIGIN), assistant(), user(USER_ORIGIN), injection(), assistant()];
    const next = applyContextUndo(state, 1);
    expect(next).toEqual([user(USER_ORIGIN), assistant()]);
  });

  it('returns the same reference when not fully undoable', () => {
    const state = [user(USER_ORIGIN), compaction(), assistant()];
    expect(applyContextUndo(state, 1)).toBe(state);
  });

  it.each([0, 0.5, Number.MAX_SAFE_INTEGER + 1])(
    'returns the same reference for invalid count %s',
    (count) => {
      const state = [user(USER_ORIGIN), assistant()];
      expect(applyContextUndo(state, count)).toBe(state);
    },
  );
});

describe('cutTurnUndo turn clock', () => {
  function prompt(value: string): WireRecord {
    return {
      type: 'turn.prompt',
      input: [text(value)],
      origin: { kind: 'user' },
      promptId: value,
      turnId: 0,
      trigger: 'normal',
    };
  }

  it('keeps undo anchors collision-free across retracted turn reuse and legacy steer expansion', () => {
    const records: WireRecord[] = [
      { type: 'turn.cancel', turnId: 0, target: 'queued' },
      { ...prompt('first'), turnId: 0 },
      { type: 'turn.steer', input: [text('steer one')], origin: { kind: 'user' }, turnId: 0 },
      { type: 'turn.steer', input: [text('steer two')], origin: { kind: 'user' }, turnId: 0 },
      { type: 'turn.ended', turnId: 0, reason: 'completed' },
      { ...prompt('second'), turnId: 1 },
      { type: 'turn.ended', turnId: 1, reason: 'completed' },
      { type: 'turn.cancel', turnId: 4, target: 'queued' },
      { ...prompt('third'), turnId: 4 },
    ];
    const result = cutTurnUndo(wireLinesOf(records), new Set(), 1);
    expect(result.anchors.map((anchor) => anchor.turnId)).toEqual([0, 1, 2, 3, 4]);
    expect(result.cut).toMatchObject({ index: 8, line: 8 });
  });
});

describe('cutTurnUndo modern in-turn steers', () => {
  function prompt(value: string, turnId: number): WireRecord {
    return {
      type: 'turn.prompt',
      input: [text(value)],
      origin: { kind: 'user' },
      promptId: value,
      turnId,
      trigger: 'normal',
    };
  }

  it('does not number modern in-turn steers as extra turns', () => {
    const records: WireRecord[] = [
      prompt('first', 0),
      {
        type: 'turn.steer',
        input: [text('more')],
        origin: { kind: 'user', inTurn: true },
        turnId: 0,
      },
      { type: 'turn.ended', turnId: 0, reason: 'completed' },
      prompt('second', 1),
      { type: 'turn.ended', turnId: 1, reason: 'completed' },
    ];
    const result = cutTurnUndo(wireLinesOf(records), new Set(), 1);
    expect(result.anchors.map((anchor) => anchor.turnId)).toEqual([0, 1]);
    expect(result.cut).toMatchObject({ index: 3, line: 3 });
  });
});
