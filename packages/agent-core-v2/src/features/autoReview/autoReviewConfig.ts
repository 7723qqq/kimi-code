import { z } from 'zod';

export const AUTO_REVIEW_REVIEWER_ENV = 'KIMI_CODE_AUTO_REVIEW_REVIEWER';

export const AutoReviewReviewerSchema = z.enum(['llm', 'edge_necessary']);

export type AutoReviewReviewer = z.infer<typeof AutoReviewReviewerSchema>;

export const AutoReviewConfigSchema = z.object({
  model: z.string().min(1).optional(),
  effort: z.string().min(1).optional(),
  timeoutMs: z.number().int().min(1000).max(120000).optional(),
  reviewer: AutoReviewReviewerSchema.optional(),
});

export type AutoReviewConfig = z.infer<typeof AutoReviewConfigSchema>;
