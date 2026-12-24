import type {
  OAuthQuotaResetCard,
  OAuthQuotaResetCardEligibilityResult,
  OAuthQuotaResetCardsResult,
  OAuthQuotaResetCardUseResult,
} from '@moonshot-ai/agent-core-v2/features/auth/oauthProtocol';
import type { z } from 'zod';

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
