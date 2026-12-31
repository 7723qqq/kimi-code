import { z } from 'zod';

import {
  GOAL_OPTIMIZER_MAX_OPTIONS,
  GOAL_OPTIMIZER_MAX_OPTION_LABEL_LENGTH,
  GOAL_OPTIMIZER_MAX_OUTPUT_LENGTH,
  GOAL_OPTIMIZER_MAX_QUESTION_LENGTH,
  GOAL_OPTIMIZER_MAX_QUESTIONS,
  type GoalOptimizerResult,
} from './goalOptimizer';

const optionSchema = z
  .object({
    id: z.string().min(1).max(64),
    label: z.string().min(1).max(GOAL_OPTIMIZER_MAX_OPTION_LABEL_LENGTH),
    description: z.string().max(GOAL_OPTIMIZER_MAX_OPTION_LABEL_LENGTH).optional(),
  })
  .strip();

const questionSchema = z
  .object({
    id: z.string().min(1).max(64),
    question: z.string().min(1).max(GOAL_OPTIMIZER_MAX_QUESTION_LENGTH),
    header: z.string().max(64).optional(),
    multiSelect: z.boolean().optional(),
    allowOther: z.boolean().optional(),
    options: z.array(optionSchema).min(1).max(GOAL_OPTIMIZER_MAX_OPTIONS),
  })
  .strip();

const questionsSchema = z
  .object({
    kind: z.literal('questions'),
    questions: z.array(questionSchema).min(1).max(GOAL_OPTIMIZER_MAX_QUESTIONS),
  })
  .strip();

const resultSchema = z
  .object({
    kind: z.literal('result'),
    objective: z.string().min(1).max(GOAL_OPTIMIZER_MAX_OUTPUT_LENGTH),
    completionCriterion: z.string().max(GOAL_OPTIMIZER_MAX_OUTPUT_LENGTH).optional(),
  })
  .strip();

const outputSchema = z.union([questionsSchema, resultSchema]);

export function parseGoalOptimizerOutput(text: string): GoalOptimizerResult | undefined {
  const json = extractJsonObject(text);
  if (json === undefined) return undefined;
  const parsed = outputSchema.safeParse(json);
  if (!parsed.success) return undefined;
  const value = parsed.data;
  if (value.kind === 'questions') {
    const ids = new Set<string>();
    for (const question of value.questions) {
      if (ids.has(question.id)) return undefined;
      ids.add(question.id);
    }
    return {
      kind: 'questions',
      questions: value.questions.map((question) => ({
        id: question.id,
        question: question.question,
        ...(question.header === undefined ? {} : { header: question.header }),
        ...(question.multiSelect === undefined ? {} : { multiSelect: question.multiSelect }),
        ...(question.allowOther === undefined ? {} : { allowOther: question.allowOther }),
        options: question.options.map((option) => ({
          id: option.id,
          label: option.label,
          ...(option.description === undefined ? {} : { description: option.description }),
        })),
      })),
    };
  }
  const criterion = value.completionCriterion?.trim();
  return {
    kind: 'result',
    objective: value.objective.trim(),
    ...(criterion === undefined || criterion.length === 0 ? {} : { completionCriterion: criterion }),
  };
}

function extractJsonObject(text: string): unknown {
  const trimmed = text.trim();
  const start = trimmed.indexOf('{');
  const end = trimmed.lastIndexOf('}');
  if (start < 0 || end <= start) return undefined;
  try {
    return JSON.parse(trimmed.slice(start, end + 1));
  } catch {
    return undefined;
  }
}
