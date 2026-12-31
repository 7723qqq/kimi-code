import type {
  FsDiffRequest,
  FsDiffResponse,
  FsGitRevisionRequest,
  FsGitRevisionResponse,
  FsGitStatusRequest,
  FsGitStatusResponse,
} from '@moonshot-ai/agent-core-v2/project/projectFs/fs';
import type {
  OAuthQuotaResetCard,
  OAuthQuotaResetCardEligibilityResult,
  OAuthQuotaResetCardsResult,
  OAuthQuotaResetCardUseResult,
} from '@moonshot-ai/agent-core-v2/features/auth/oauthProtocol';
import type { z } from 'zod';

import type {
  fsDiffRequestSchema,
  fsDiffResponseSchema,
  fsGitRevisionRequestSchema,
  fsGitRevisionResponseSchema,
  fsGitStatusRequestSchema,
  fsGitStatusResponseSchema,
} from '../src/protocol/project-fs';
import type {
  oauthQuotaResetCardEligibilityResultSchema,
  oauthQuotaResetCardSchema,
  oauthQuotaResetCardsResultSchema,
  oauthQuotaResetCardUseResultSchema,
} from '../src/protocol/rest-oauth';

type MutableDeep<T> = T extends readonly (infer U)[]
  ? MutableDeep<U>[]
  : T extends object
    ? { -readonly [K in keyof T]: MutableDeep<T[K]> }
    : T;

type AssertWire<TSchema extends z.ZodType, TEngine> = ([
  z.infer<TSchema>,
] extends [MutableDeep<TEngine>]
  ? true
  : never) &
  ([MutableDeep<TEngine>] extends [z.infer<TSchema>] ? true : never);

export const _oauthQuotaResetCard: AssertWire<
  typeof oauthQuotaResetCardSchema,
  OAuthQuotaResetCard
> = true;
export const _oauthQuotaResetCards: AssertWire<
  typeof oauthQuotaResetCardsResultSchema,
  OAuthQuotaResetCardsResult
> = true;
export const _oauthQuotaResetEligibility: AssertWire<
  typeof oauthQuotaResetCardEligibilityResultSchema,
  OAuthQuotaResetCardEligibilityResult
> = true;
export const _oauthQuotaResetUse: AssertWire<
  typeof oauthQuotaResetCardUseResultSchema,
  OAuthQuotaResetCardUseResult
> = true;
export const _fsGitStatusReq: AssertWire<typeof fsGitStatusRequestSchema, FsGitStatusRequest> = true;
export const _fsGitStatus: AssertWire<typeof fsGitStatusResponseSchema, FsGitStatusResponse> = true;
export const _fsGitRevisionReq: AssertWire<typeof fsGitRevisionRequestSchema, FsGitRevisionRequest> = true;
export const _fsGitRevisionRes: AssertWire<typeof fsGitRevisionResponseSchema, FsGitRevisionResponse> = true;
export const _fsDiffReq: AssertWire<typeof fsDiffRequestSchema, FsDiffRequest> = true;
export const _fsDiffRes: AssertWire<typeof fsDiffResponseSchema, FsDiffResponse> = true;
