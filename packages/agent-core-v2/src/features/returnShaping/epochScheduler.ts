import type { BreakEvenInputs, EpochFoldDecision } from './types';

export const DEFAULT_CACHE_TTL_MS = 5 * 60 * 1000;
export const DEFAULT_INPUT_TO_CACHE_READ_RATIO = 10;
export const DEFAULT_CACHE_WRITE_MULTIPLIER = 1.0;
export const DEFAULT_CACHE_READ_MULTIPLIER = 0.1;
export const DEFAULT_SOFT_WATERMARK_RATIO = 0.65;
export const DEFAULT_HARD_WATERMARK_RATIO = 0.82;
export const DEFAULT_MIN_EPOCH_GAIN_TOKENS = 12_000;
export const DEFAULT_PRICE_CLIFF_RATIO = 0.95;

function resolveMultipliers(inputs: {
  readonly inputPriceRatio?: number;
  readonly cacheWriteMultiplier?: number;
  readonly cacheReadMultiplier?: number;
}): { readonly writeMult: number; readonly readMult: number } {
  if (inputs.cacheWriteMultiplier !== undefined || inputs.cacheReadMultiplier !== undefined) {
    const readMult = Math.max(0.001, inputs.cacheReadMultiplier ?? DEFAULT_CACHE_READ_MULTIPLIER);
    const writeMult = Math.max(readMult, inputs.cacheWriteMultiplier ?? DEFAULT_CACHE_WRITE_MULTIPLIER);
    return { writeMult, readMult };
  }
  const ratio = Math.max(1.01, inputs.inputPriceRatio ?? DEFAULT_INPUT_TO_CACHE_READ_RATIO);
  return { writeMult: 1.0, readMult: 1 / ratio };
}

export function computeBreakEvenHorizon(inputs: BreakEvenInputs): number {
  const netSaved = Math.max(0, inputs.savedTokens - (inputs.cardOverheadTokens ?? 0));
  if (netSaved <= 0) return Number.POSITIVE_INFINITY;
  const suffixToRewrite = Math.max(0, inputs.cachedPrefixTokens - inputs.mutationOffsetTokens - netSaved);
  if (suffixToRewrite === 0) return 0;
  const { writeMult, readMult } = resolveMultipliers(inputs);
  if (writeMult <= readMult) return 0;
  return Number(((suffixToRewrite * (writeMult - readMult)) / (netSaved * readMult)).toFixed(4));
}

export function estimateRemainingSteps(input: {
  readonly remainingRedCount?: number;
  readonly emaStepsPerRed?: number;
  readonly currentStep?: number;
  readonly maxSteps?: number;
  readonly minSteps?: number;
  readonly maxClipSteps?: number;
}): number {
  const minSteps = input.minSteps ?? 2;
  const maxClip = input.maxClipSteps ?? 60;
  if (input.remainingRedCount !== undefined) {
    if (input.remainingRedCount <= 0) return minSteps;
    const perItem = Math.max(1, input.emaStepsPerRed ?? 3.5);
    return Math.min(maxClip, Math.max(minSteps, Math.round(input.remainingRedCount * perItem)));
  }
  const budgetLeft = (input.maxSteps ?? 40) - (input.currentStep ?? 0);
  return Math.max(minSteps, Math.min(20, budgetLeft));
}

export interface FoldCandidateCut {
  readonly cutOffsetTokens: number;
  readonly cutMessageIndex: number;
  readonly grossRemovedTokens: number;
  readonly cardOverheadTokens?: number;
  readonly expectedRetryAvoided?: number;
  readonly stepCostInInputEquivTokens?: number;
}

export interface OptimalCutResult {
  readonly best: FoldCandidateCut;
  readonly netSaveInputEquivTokens: number;
  readonly breakEvenSteps: number;
  readonly netSavedTokens: number;
}

export function scanOptimalFoldCut(
  candidates: readonly FoldCandidateCut[],
  context: {
    readonly cachedPrefixTokens: number;
    readonly remainingEstSteps: number;
    readonly inputPriceRatio?: number;
    readonly cacheWriteMultiplier?: number;
    readonly cacheReadMultiplier?: number;
    readonly isFreeWindow?: boolean;
  },
): OptimalCutResult | undefined {
  if (candidates.length === 0) return undefined;
  const { writeMult, readMult } = resolveMultipliers(context);
  const ordered = candidates.toSorted((a, b) => b.cutOffsetTokens - a.cutOffsetTokens);

  let winner: OptimalCutResult | undefined;
  for (const cand of ordered) {
    const netSavedTokens = Math.max(0, cand.grossRemovedTokens - (cand.cardOverheadTokens ?? 0));
    if (netSavedTokens <= 0) continue;
    const suffixToRewrite = context.isFreeWindow
      ? 0
      : Math.max(0, context.cachedPrefixTokens - cand.cutOffsetTokens - netSavedTokens);
    const futureReadGain = context.remainingEstSteps * netSavedTokens * readMult;
    const rewritePenalty = suffixToRewrite * Math.max(0, writeMult - readMult);
    const retryGain =
      Math.max(0, cand.expectedRetryAvoided ?? 0) * (cand.stepCostInInputEquivTokens ?? 0);
    const netSave = futureReadGain - rewritePenalty + retryGain;
    const breakEvenSteps = context.isFreeWindow
      ? 0
      : computeBreakEvenHorizon({
          cachedPrefixTokens: context.cachedPrefixTokens,
          mutationOffsetTokens: cand.cutOffsetTokens,
          savedTokens: cand.grossRemovedTokens,
          cardOverheadTokens: cand.cardOverheadTokens,
          cacheWriteMultiplier: writeMult,
          cacheReadMultiplier: readMult,
          remainingEstSteps: context.remainingEstSteps,
        });
    if (winner === undefined || netSave > winner.netSaveInputEquivTokens) {
      winner = {
        best: cand,
        netSaveInputEquivTokens: Number(netSave.toFixed(2)),
        breakEvenSteps,
        netSavedTokens,
      };
    }
  }
  return winner;
}

export interface EpochPolicyInput {
  readonly cacheAgeMs: number | null;
  readonly cacheTtlMs?: number;
  readonly contextUsageRatio: number;
  readonly cachedPrefixTokens: number;
  readonly mutationOffsetTokens: number;
  readonly estimatedSavingsTokens: number;
  readonly cardOverheadTokens?: number;
  readonly remainingEstSteps: number;
  readonly inputPriceRatio?: number;
  readonly cacheWriteMultiplier?: number;
  readonly cacheReadMultiplier?: number;
  readonly softWatermarkRatio?: number;
  readonly hardWatermarkRatio?: number;
  readonly minEpochGainTokens?: number;
  readonly epochClosedByVerifyGreen?: boolean;
  readonly piggybackInvalidation?: boolean;
  readonly contextPriceCliffTokens?: number;
  readonly estimatedRetryAvoidedTokens?: number;
}

export function evaluateEpochFold(input: EpochPolicyInput): EpochFoldDecision {
  const ttlMs = input.cacheTtlMs ?? DEFAULT_CACHE_TTL_MS;
  const softWatermark = input.softWatermarkRatio ?? DEFAULT_SOFT_WATERMARK_RATIO;
  const hardWatermark = input.hardWatermarkRatio ?? DEFAULT_HARD_WATERMARK_RATIO;
  const minGain = input.minEpochGainTokens ?? DEFAULT_MIN_EPOCH_GAIN_TOKENS;
  const netSavedTokens = Math.max(0, input.estimatedSavingsTokens - (input.cardOverheadTokens ?? 0));

  if (netSavedTokens <= 0) {
    return {
      shouldFold: false,
      reason: 'hot_keep',
      breakEvenSteps: Number.POSITIVE_INFINITY,
      estimatedSavingsTokens: 0,
      netSavedTokens: 0,
    };
  }

   
  if (input.piggybackInvalidation === true) {
    return {
      shouldFold: true,
      reason: 'piggyback_invalidation',
      breakEvenSteps: 0,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
    };
  }

   
  if (input.cacheAgeMs !== null && input.cacheAgeMs >= ttlMs) {
    return {
      shouldFold: true,
      reason: 'cache_missed',
      breakEvenSteps: 0,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
    };
  }

   
  if (
    input.contextPriceCliffTokens !== undefined &&
    input.contextPriceCliffTokens > 0 &&
    input.cachedPrefixTokens >= input.contextPriceCliffTokens * DEFAULT_PRICE_CLIFF_RATIO
  ) {
    return {
      shouldFold: true,
      reason: 'price_cliff',
      breakEvenSteps: 0,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
    };
  }

  const breakEvenSteps = computeBreakEvenHorizon({
    cachedPrefixTokens: input.cachedPrefixTokens,
    mutationOffsetTokens: input.mutationOffsetTokens,
    savedTokens: input.estimatedSavingsTokens,
    cardOverheadTokens: input.cardOverheadTokens,
    inputPriceRatio: input.inputPriceRatio,
    cacheWriteMultiplier: input.cacheWriteMultiplier,
    cacheReadMultiplier: input.cacheReadMultiplier,
    remainingEstSteps: input.remainingEstSteps,
  });

  if (input.contextUsageRatio >= hardWatermark) {
    return {
      shouldFold: true,
      reason: 'hard_watermark',
      breakEvenSteps,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
    };
  }

  const { writeMult, readMult } = resolveMultipliers(input);
  const suffixToRewrite = Math.max(
    0,
    input.cachedPrefixTokens - input.mutationOffsetTokens - netSavedTokens,
  );
  const futureGain = input.remainingEstSteps * netSavedTokens * readMult;
  const retryBonus = Math.max(0, input.estimatedRetryAvoidedTokens ?? 0);
  const penalty = suffixToRewrite * Math.max(0, writeMult - readMult);
  const netBenefitRatio = penalty > 0 ? Number(((futureGain + retryBonus) / penalty).toFixed(3)) : Number.POSITIVE_INFINITY;

  if (
    input.contextUsageRatio >= softWatermark &&
    netSavedTokens >= minGain / 2 &&
    (breakEvenSteps <= Math.max(input.remainingEstSteps, 12) || futureGain + retryBonus >= penalty)
  ) {
    return {
      shouldFold: true,
      reason: 'soft_watermark',
      breakEvenSteps,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
      netBenefitRatio,
    };
  }

  if (
    input.epochClosedByVerifyGreen === true &&
    netSavedTokens >= minGain &&
    (breakEvenSteps <= input.remainingEstSteps || futureGain + retryBonus >= penalty)
  ) {
    return {
      shouldFold: true,
      reason: 'epoch_gain',
      breakEvenSteps,
      estimatedSavingsTokens: input.estimatedSavingsTokens,
      netSavedTokens,
      netBenefitRatio,
    };
  }

  return {
    shouldFold: false,
    reason: 'hot_keep',
    breakEvenSteps,
    estimatedSavingsTokens: input.estimatedSavingsTokens,
    netSavedTokens,
    netBenefitRatio,
  };
}
