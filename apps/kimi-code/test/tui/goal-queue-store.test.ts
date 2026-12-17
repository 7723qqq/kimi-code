import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { ErrorCodes, KimiError } from '@moonshot-ai/kimi-code-sdk/lite';

import {
  appendGoalQueueItem,
  moveGoalQueueItem,
  readGoalQueue,
  removeGoalQueueItem,
  restoreGoalQueueItem,
  updateGoalQueueItem,
} from '#/tui/goal-queue-store';

const QUEUE_FILE = 'upcoming-goals.json';

let dir: string;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), 'kimi-goal-queue-'));
});

afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

function session(sessionDir = dir) {
  return {
    id: 'session_test',
    summary: {
      sessionDir,
    },
  };
}

async function readQueueFile() {
  return JSON.parse(await readFile(join(dir, QUEUE_FILE), 'utf-8')) as unknown;
}

describe('goal queue store', () => {
  it('reads an empty queue when the file is missing', async () => {
    await expect(readGoalQueue(session())).resolves.toEqual({ goals: [] });
  });

  it('appends a trimmed upcoming goal and writes the session file', async () => {
    const snapshot = await appendGoalQueueItem(session(), { objective: '  Ship release notes  ' });

    expect(snapshot.goals).toHaveLength(1);
    expect(snapshot.goals[0]).toMatchObject({ objective: 'Ship release notes' });
    expect(snapshot.goals[0]?.id).toEqual(expect.any(String));
    expect(snapshot.goals[0]?.createdAt).toEqual(expect.any(String));
    expect(await readQueueFile()).toMatchObject({
      version: 1,
      goals: [{ objective: 'Ship release notes' }],
    });
  });

  it('persists a completion criterion with the queued goal', async () => {
    const snapshot = await appendGoalQueueItem(session(), {
      objective: 'Ship release notes',
      completionCriterion: '  the changelog is published  ',
    });

    expect(snapshot.goals[0]).toMatchObject({
      objective: 'Ship release notes',
      completionCriterion: 'the changelog is published',
    });
    expect(await readQueueFile()).toMatchObject({
      version: 1,
      goals: [{ objective: 'Ship release notes', completionCriterion: 'the changelog is published' }],
    });
    expect((await readGoalQueue(session())).goals[0]).toMatchObject({
      completionCriterion: 'the changelog is published',
    });
  });

  it('preserves concurrent appends to the same session queue', async () => {
    await Promise.all(
      Array.from({ length: 10 }, (_, index) =>
        appendGoalQueueItem(session(), { objective: `Queued goal ${index + 1}` }),
      ),
    );

    const snapshot = await readGoalQueue(session());

    expect(snapshot.goals.map((goal) => goal.objective).toSorted()).toEqual(
      Array.from({ length: 10 }, (_, index) => `Queued goal ${index + 1}`).toSorted(),
    );
  });

  it('updates an upcoming goal objective', async () => {
    const first = await appendGoalQueueItem(session(), { objective: 'Draft docs' });
    const goal = first.goals[0]!;

    const updated = await updateGoalQueueItem(session(), {
      goalId: goal.id,
      objective: '  Publish docs  ',
    });

    expect(updated.goals).toHaveLength(1);
    expect(updated.goals[0]).toMatchObject({
      id: goal.id,
      objective: 'Publish docs',
      createdAt: goal.createdAt,
    });
    expect(updated.goals[0]?.updatedAt).not.toBe(goal.updatedAt);
  });

  it('updates the completion criterion, preserves it when omitted, and clears it on empty', async () => {
    const first = await appendGoalQueueItem(session(), { objective: 'Draft docs' });
    const goal = first.goals[0]!;

    const withCriterion = await updateGoalQueueItem(session(), {
      goalId: goal.id,
      objective: 'Draft docs',
      completionCriterion: '  the docs are published  ',
    });
    expect(withCriterion.goals[0]).toMatchObject({ completionCriterion: 'the docs are published' });

    const preserved = await updateGoalQueueItem(session(), {
      goalId: goal.id,
      objective: 'Publish docs',
    });
    expect(preserved.goals[0]).toMatchObject({
      objective: 'Publish docs',
      completionCriterion: 'the docs are published',
    });

    const cleared = await updateGoalQueueItem(session(), {
      goalId: goal.id,
      objective: 'Publish docs',
      completionCriterion: '',
    });
    expect(cleared.goals[0]).not.toHaveProperty('completionCriterion');
    expect((await readGoalQueue(session())).goals[0]).not.toHaveProperty('completionCriterion');
  });

  it('removes an upcoming goal by id', async () => {
    const first = await appendGoalQueueItem(session(), { objective: 'First' });
    const second = await appendGoalQueueItem(session(), { objective: 'Second' });

    const snapshot = await removeGoalQueueItem(session(), { goalId: first.goals[0]!.id });

    expect(snapshot.goals).toEqual([second.goals[1]!]);
  });

  it('restores a removed upcoming goal at the front without duplicating it', async () => {
    const first = await appendGoalQueueItem(session(), { objective: 'First' });
    await appendGoalQueueItem(session(), { objective: 'Second' });
    const removed = first.goals[0]!;
    await removeGoalQueueItem(session(), { goalId: removed.id });

    const restored = await restoreGoalQueueItem(session(), removed);
    expect(restored.goals.map((goal) => goal.objective)).toEqual(['First', 'Second']);

    const deduped = await restoreGoalQueueItem(session(), removed);
    expect(deduped.goals.map((goal) => goal.objective)).toEqual(['First', 'Second']);
  });

  it('moves an upcoming goal up and down', async () => {
    const first = await appendGoalQueueItem(session(), { objective: 'First' });
    await appendGoalQueueItem(session(), { objective: 'Second' });
    const third = await appendGoalQueueItem(session(), { objective: 'Third' });

    const movedUp = await moveGoalQueueItem(session(), {
      goalId: third.goals[2]!.id,
      direction: 'up',
    });
    expect(movedUp.goals.map((goal) => goal.objective)).toEqual(['First', 'Third', 'Second']);

    const movedDown = await moveGoalQueueItem(session(), {
      goalId: first.goals[0]!.id,
      direction: 'down',
    });
    expect(movedDown.goals.map((goal) => goal.objective)).toEqual(['Third', 'First', 'Second']);
  });

  it('rejects empty and over-long objectives', async () => {
    await expect(appendGoalQueueItem(session(), { objective: '  ' })).rejects.toMatchObject({
      code: ErrorCodes.GOAL_OBJECTIVE_EMPTY,
    });
    await expect(
      appendGoalQueueItem(session(), { objective: 'x'.repeat(4001) }),
    ).rejects.toMatchObject({
      code: ErrorCodes.GOAL_OBJECTIVE_TOO_LONG,
    });
  });

  it('drops malformed entries and keeps valid ones without rewriting the file', async () => {
    await mkdir(dir, { recursive: true });
    const raw = JSON.stringify({
      version: 1,
      goals: [
        { bad: true },
        {
          id: 'g1',
          objective: 'Keep',
          createdAt: '2026-01-01T00:00:00.000Z',
          updatedAt: '2026-01-01T00:00:00.000Z',
        },
      ],
    });
    await writeFile(join(dir, QUEUE_FILE), raw, 'utf-8');

    await expect(readGoalQueue(session())).resolves.toEqual({
      goals: [
        {
          id: 'g1',
          objective: 'Keep',
          createdAt: '2026-01-01T00:00:00.000Z',
          updatedAt: '2026-01-01T00:00:00.000Z',
        },
      ],
    });
    await expect(readFile(join(dir, QUEUE_FILE), 'utf-8')).resolves.toBe(raw);
  });

  it('rejects queue files with an unsupported version without touching them', async () => {
    await mkdir(dir, { recursive: true });
    const raw = JSON.stringify({ version: 999, goals: [] });
    await writeFile(join(dir, QUEUE_FILE), raw, 'utf-8');

    await expect(readGoalQueue(session())).rejects.toThrow('Unsupported goal queue version 999');
    await expect(readFile(join(dir, QUEUE_FILE), 'utf-8')).resolves.toBe(raw);
  });

  it('does not clear the queue file when JSON cannot be parsed', async () => {
    const partial = '{"version":1,"goals":[';
    await mkdir(dir, { recursive: true });
    await writeFile(join(dir, QUEUE_FILE), partial, 'utf-8');

    await expect(readGoalQueue(session())).rejects.toThrow('Invalid JSON in goal queue');
    await expect(readFile(join(dir, QUEUE_FILE), 'utf-8')).resolves.toBe(partial);
  });

  it('throws when the session summary does not expose a session directory', async () => {
    await expect(readGoalQueue({ id: 'missing', summary: undefined })).rejects.toThrow(
      'Session missing does not expose a session directory',
    );
  });

  it('throws a goal-not-found error when the target item is missing', async () => {
    await expect(removeGoalQueueItem(session(), { goalId: 'missing' })).rejects.toBeInstanceOf(
      KimiError,
    );
    await expect(removeGoalQueueItem(session(), { goalId: 'missing' })).rejects.toMatchObject({
      code: ErrorCodes.GOAL_NOT_FOUND,
    });
  });
});
