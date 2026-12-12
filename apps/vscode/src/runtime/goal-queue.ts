import { randomUUID } from 'node:crypto';
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

import { t } from '../i18n';

const GOAL_QUEUE_FILE = 'upcoming-goals.json';
const GOAL_QUEUE_VERSION = 1;
const MAX_GOAL_LENGTH = 4000;

export interface UpcomingGoal {
  readonly id: string;
  readonly objective: string;
  readonly completionCriterion?: string;
  readonly createdAt: string;
  readonly updatedAt: string;
}

interface GoalQueueFile {
  readonly version: typeof GOAL_QUEUE_VERSION;
  readonly goals: readonly UpcomingGoal[];
}

export function goalQueuePath(sessionDir: string): string {
  return join(sessionDir, GOAL_QUEUE_FILE);
}

export async function readGoalQueue(sessionDir: string): Promise<UpcomingGoal[]> {
  const file = await readQueueFile(sessionDir);
  return [...file.goals];
}

export async function appendGoalQueueItem(
  sessionDir: string,
  input: { readonly objective: string; readonly completionCriterion?: string },
): Promise<UpcomingGoal> {
  const objective = normalizeText(input.objective, t('goalQueue.objectiveLabel'));
  const completionCriterion = normalizeOptionalText(
    input.completionCriterion,
    t('goalQueue.criterionLabel'),
  );
  const state = await readQueueFile(sessionDir);
  const now = new Date().toISOString();
  const goal: UpcomingGoal = {
    id: randomUUID(),
    objective,
    ...(completionCriterion !== undefined ? { completionCriterion } : {}),
    createdAt: now,
    updatedAt: now,
  };
  await writeQueueFile(sessionDir, { version: GOAL_QUEUE_VERSION, goals: [...state.goals, goal] });
  return goal;
}

export async function removeGoalQueueItem(sessionDir: string, goalId: string): Promise<void> {
  const state = await readQueueFile(sessionDir);
  if (!state.goals.some((goal) => goal.id === goalId)) return;
  await writeQueueFile(sessionDir, {
    version: GOAL_QUEUE_VERSION,
    goals: state.goals.filter((goal) => goal.id !== goalId),
  });
}

async function readQueueFile(sessionDir: string): Promise<GoalQueueFile> {
  const filePath = goalQueuePath(sessionDir);
  let raw: string;
  try {
    raw = await readFile(filePath, 'utf-8');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') {
      return { version: GOAL_QUEUE_VERSION, goals: [] };
    }
    throw error;
  }
  const parsed: unknown = JSON.parse(raw);
  if (!isRecord(parsed) || parsed['version'] !== GOAL_QUEUE_VERSION) {
    throw new Error(t('goalQueue.unsupportedFile', { path: filePath }));
  }
  const goals = Array.isArray(parsed['goals']) ? parsed['goals'].filter(isUpcomingGoal) : [];
  return { version: GOAL_QUEUE_VERSION, goals };
}

async function writeQueueFile(sessionDir: string, file: GoalQueueFile): Promise<void> {
  const filePath = goalQueuePath(sessionDir);
  await mkdir(dirname(filePath), { recursive: true });
  const tmpPath = `${filePath}.${process.pid}.tmp`;
  await writeFile(tmpPath, `${JSON.stringify(file, null, 2)}\n`, 'utf-8');
  await rename(tmpPath, filePath);
}

function normalizeText(value: string, label: string): string {
  const trimmed = value.trim();
  if (trimmed.length === 0) throw new Error(t('goalQueue.mustNotBeEmpty', { label }));
  if (trimmed.length > MAX_GOAL_LENGTH) {
    throw new Error(t('goalQueue.tooLong', { label, max: MAX_GOAL_LENGTH }));
  }
  return trimmed;
}

function normalizeOptionalText(value: string | undefined, label: string): string | undefined {
  if (value === undefined) return undefined;
  const trimmed = value.trim();
  if (trimmed.length === 0) return undefined;
  if (trimmed.length > MAX_GOAL_LENGTH) {
    throw new Error(t('goalQueue.tooLong', { label, max: MAX_GOAL_LENGTH }));
  }
  return trimmed;
}

function isUpcomingGoal(value: unknown): value is UpcomingGoal {
  if (!isRecord(value)) return false;
  return (
    isNonEmptyString(value['id']) &&
    isNonEmptyString(value['objective']) &&
    (value['completionCriterion'] === undefined || isNonEmptyString(value['completionCriterion'])) &&
    isNonEmptyString(value['createdAt']) &&
    isNonEmptyString(value['updatedAt'])
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0;
}
