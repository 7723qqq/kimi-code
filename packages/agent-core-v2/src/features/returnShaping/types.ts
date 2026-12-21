export type ReturnReceiptKind = 'read' | 'verify' | 'search' | 'edit' | 'assistant';

export type ThinkClass = 'decision' | 'exploration' | 'falsified' | 'premature_wrapup';

export interface FailedVerifyItem {
  readonly id: string;
  readonly file: string | undefined;
  readonly line: number | undefined;
  readonly signature: string;
   
  readonly canonicalErrorSig?: string;
   
  readonly exactInstanceKey?: string;
}

export interface VerifyDelta {
  readonly fixed: readonly string[];
  readonly regressed: readonly string[];
  readonly unchanged: readonly string[];
}

export interface ReadReceipt {
  readonly kind: 'read';
  readonly step: number;
  readonly toolCallId: string;
  readonly path: string;
  readonly contentHash: string;
  readonly lineCount: number;
  readonly symbols: readonly string[];
  readonly lineRange?: readonly [number, number];
  readonly supersededByStep?: number;
}

export interface VerifyReceipt {
  readonly kind: 'verify';
  readonly step: number;
  readonly toolCallId: string;
  readonly cmd: string;
  readonly exitCode: number;
  readonly redCount: number | undefined;
  readonly failedItems: readonly FailedVerifyItem[];
  readonly warningCount: number;
  readonly deltaVsPrev?: VerifyDelta;
  readonly spillRef?: string;
}

export interface SearchReceipt {
  readonly kind: 'search';
  readonly step: number;
  readonly toolCallId: string;
  readonly toolName: string;
  readonly querySignature: string;
  readonly queryCanonicalKey?: string;
  readonly mutationEpoch?: number;
  readonly matchCount: number;
  readonly topPaths: readonly string[];
  readonly duplicateOfStep?: number;
}

export interface EditReceipt {
  readonly kind: 'edit';
  readonly step: number;
  readonly toolCallId: string;
  readonly path: string;
  readonly linesDelta: number;
  readonly diffStats?: string;
  readonly blindWrite: boolean;
  readonly readReceiptStep?: number;
  readonly verifiedByStep?: number;
  readonly isError: boolean;
  readonly errorSig?: string;
  readonly mutationEpoch?: number;
}

export interface AssistantReceipt {
  readonly kind: 'assistant';
  readonly step: number;
  readonly thinkClass: ThinkClass;
  readonly hasSignature: boolean;
  readonly summary: string;
}

export type ReturnReceipt =
  | ReadReceipt
  | VerifyReceipt
  | SearchReceipt
  | EditReceipt
  | AssistantReceipt;

export interface VerifiedChangeEntry {
  readonly path: string;
  readonly summary: string;
  readonly verifyExit: 0;
  readonly symbols?: readonly string[];
  readonly diffStats?: string;
  readonly verifyCmdHash?: string;
}

export interface EliminatedHypothesis {
  readonly target: string;
  readonly tried: string;
  readonly errorSig: string;
  readonly dependsOnPaths?: readonly string[];
  readonly status?: 'active' | 'stale_hint';
}

export interface OpenFacts {
  readonly unverifiedFiles: readonly string[];
  readonly activeFails: readonly string[];
  readonly quarantined: readonly string[];
}

export interface FactCard {
  readonly epochId: string;
  readonly stepRange: readonly [number, number];
  readonly createdAtMutationEpoch?: number;
  readonly backRef: {
    readonly wireLines?: readonly [number, number];
    readonly spillRefs: readonly string[];
  };
  readonly verifiedChanges: readonly VerifiedChangeEntry[];
  readonly eliminatedHypotheses: readonly EliminatedHypothesis[];
  readonly establishedConstraints?: readonly string[];
  readonly openFacts: OpenFacts;
}

export interface BreakEvenInputs {
  readonly cachedPrefixTokens: number;
  readonly mutationOffsetTokens: number;
  readonly savedTokens: number;
   
  readonly cardOverheadTokens?: number;
   
  readonly inputPriceRatio?: number;
   
  readonly cacheWriteMultiplier?: number;
   
  readonly cacheReadMultiplier?: number;
  readonly remainingEstSteps: number;
}

export interface EpochFoldDecision {
  readonly shouldFold: boolean;
  readonly reason:
    | 'hot_keep'
    | 'cache_missed'
    | 'piggyback_invalidation'
    | 'price_cliff'
    | 'soft_watermark'
    | 'hard_watermark'
    | 'epoch_gain';
  readonly breakEvenSteps: number;
  readonly estimatedSavingsTokens: number;
  readonly netSavedTokens?: number;
  readonly netBenefitRatio?: number;
}

export type TaskShape =
  | 'bulk_fix'
  | 'single_bug'
  | 'refactor'
  | 'feature_impl'
  | 'exploration';

export interface AdaptiveModelStats {
  readonly samples: number;
  readonly hallucinatedPassRate: number;
  readonly blindWriteFailRate: number;
  readonly prefillDriftRate: number;
  readonly stallRate: number;
  readonly lastUpdatedAt: string;
  readonly hallucinatedPassFails?: number;
  readonly hallucinatedPassTotal?: number;
  readonly blindWriteFails?: number;
  readonly blindWriteTotal?: number;
  readonly prefillDriftFails?: number;
  readonly prefillDriftTotal?: number;
  readonly stallFails?: number;
  readonly stallTotal?: number;
  readonly tightenedFlags?: {
    readonly forceHostVerify?: boolean;
    readonly strictBlindWrite?: boolean;
    readonly strictStall?: boolean;
    readonly disablePrefillForDrift?: boolean;
  };
  readonly lastSwitchStep?: number;
  readonly sessionsSinceDowngrade?: number;
}

export interface AdaptivePolicyOverrides {
  readonly forceHostVerify: boolean;
  readonly proactiveEditThreshold: number;
  readonly proactiveLineThreshold: number;
  readonly maxAttemptsPerItem: number;
  readonly disablePrefillForDrift: boolean;
}

export interface VerifiedRecipe {
  readonly id: string;
  readonly scopeKey: string;
  readonly errorSig: string;
  readonly hint: string;
  readonly verifyCmd: string | undefined;
  readonly confirmedCount: number;
  readonly updatedAt: string;
  readonly filePath?: string;
  readonly treeHash?: string;
  readonly stage?: 'staging' | 'promoted';
  readonly diffStats?: string;
}

export interface HandoffBundle {
  readonly createdAt: string;
  readonly objective: string | undefined;
  readonly remainingCount: number | undefined;
  readonly unverifiedFiles: readonly string[];
  readonly quarantinedIds: readonly string[];
  readonly recentFactCards: readonly FactCard[];
  readonly activeMemories: readonly string[];
  readonly nextActionHint: string | undefined;
}
