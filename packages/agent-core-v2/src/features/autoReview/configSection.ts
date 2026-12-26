import { registerConfigSection } from '#/app/config/configSectionContributions';

import {
  AUTO_REVIEW_REVIEWER_ENV,
  AutoReviewConfigSchema,
  type AutoReviewConfig,
  type AutoReviewReviewer,
} from './autoReviewConfig';

export {
  AUTO_REVIEW_REVIEWER_ENV,
  AutoReviewConfigSchema,
  type AutoReviewConfig,
  type AutoReviewReviewer,
} from './autoReviewConfig';

export const AUTO_REVIEW_SECTION = 'autoReview';

export function parseAutoReviewReviewer(value: string | undefined): AutoReviewReviewer | undefined {
  if (value === undefined) return undefined;
  const normalized = value.trim().toLowerCase();
  if (normalized === 'llm' || normalized === 'edge_necessary') return normalized;
  return undefined;
}

export interface AutoReviewReviewerEnvironment {
  readonly getEnv: (name: string) => string | undefined;
}

export function resolveAutoReviewReviewer(
  config: Pick<AutoReviewConfig, 'reviewer'> | undefined,
  environment: AutoReviewReviewerEnvironment | undefined,
): AutoReviewReviewer {
  const fromEnv = parseAutoReviewReviewer(environment?.getEnv(AUTO_REVIEW_REVIEWER_ENV));
  if (fromEnv !== undefined) return fromEnv;
  return config?.reviewer ?? 'llm';
}

registerConfigSection(AUTO_REVIEW_SECTION, AutoReviewConfigSchema);
