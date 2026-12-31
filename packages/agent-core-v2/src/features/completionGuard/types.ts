import type { TokenUsage } from '@moonshot-ai/core/llm/usage';

import type { ItemRollbackStatus } from '#/agent/checkpoint/checkpointService';

import type { CompletionGuardMode, RewriteLanguage } from './completionGuardConfig';
import type { InvariantCode } from './invariants';

export const HARD_ROLLBACK_VIOLATION_CODES = [
  'oracle_tampering',
  'stub_or_skeleton_added',
  'test_cheating_in_diff',
] as const;

export type HardRollbackViolationCode = (typeof HARD_ROLLBACK_VIOLATION_CODES)[number];

export interface RollbackReceipt {
  readonly status: ItemRollbackStatus;
  readonly itemId: string;
  readonly violationCodes: readonly ViolationCode[];
  readonly restoredTracked: readonly string[];
  readonly removedUntracked: readonly string[];
  readonly attempt: number;
  readonly maxAttempts: number;
  readonly patchBackupPath?: string;
}

export type ViolationCode =
  | 'unverified_edits'
  | 'verification_failed'
  | 'goal_remaining'
  | 'hallucinated_pass'
  | 'oracle_tampering'
  | 'stub_or_skeleton_added'
  | 'test_cheating_in_diff'
  | 'pseudo_blocker_rejected'
  | 'orphan_unwired_module';

export interface Violation {
  readonly code: ViolationCode;
  readonly message: string;
  readonly details?: Readonly<Record<string, unknown>>;
}

export interface RepeatedActionInfo {
  readonly signature: string;
  readonly toolName: string;
  readonly count: number;
}

export interface WorkState {
  readonly seq: number;
  readonly messageCount: number;
  readonly editedFiles: readonly string[];
  readonly allEditedFiles?: readonly string[];
  readonly readFiles: readonly string[];
  readonly blindWrites: readonly string[];
  readonly unverifiedLines: number;
  readonly unverifiedEditCount?: number;
  readonly lastEditSeq: number;
  readonly lastVerifySeq: number;
  readonly lastVerifyExit: number | undefined;
  readonly lastVerifyCmd: string | undefined;
  readonly lastVerifyTail: string | undefined;
  readonly verificationPending?: boolean;
  readonly noTestsRan?: boolean;
  readonly lastErrorText: string | undefined;
  readonly invalidToolArgErrors: number;
  readonly repeatedAction: RepeatedActionInfo | undefined;
  readonly lastAssistantIndex: number;
  readonly lastAssistantText: string;
  readonly lastAssistantThinkIndex: number;
  readonly lastAssistantThink: string | undefined;
  readonly lastAssistantReasoningKey: string | undefined;
  readonly lastAssistantUsage: TokenUsage | undefined;
  readonly historyReasoningKey: string | undefined;
}

export interface GoalCheckResult {
  readonly ok: boolean;
  readonly redCount: number | undefined;
  readonly exitCode: number | null;
  readonly stdoutTail: string;
  readonly stderrTail: string;
  readonly timedOut: boolean;
  readonly error: string | undefined;
}

export const BLOCKER_KINDS = {
  NONE: 'none',
  HARD_TOOL_BLOCKER: 'hard_tool_blocker',
  DECISION_BLOCKER: 'decision_blocker',
  PSEUDO_BLOCKER_REJECTED: 'pseudo_blocker_rejected',
} as const;

export type BlockerKind = (typeof BLOCKER_KINDS)[keyof typeof BLOCKER_KINDS];

export interface BlockerInfo {
  readonly blocked: boolean;
  readonly reason: string | undefined;
  readonly kind?: BlockerKind;
}

export type StopVerdict =
  | { readonly type: 'allow' }
  | { readonly type: 'reject'; readonly violations: readonly Violation[] }
  | { readonly type: 'escalate'; readonly reason: string; readonly violations: readonly Violation[] };

export interface HostVerifyInjection {
  readonly command: string;
  readonly toolName: string;
  readonly exitCode: number;
  readonly outputText: string;
  readonly redCount: number | undefined;
  readonly timedOut: boolean;
}

export type VerifySource = 'goal_check' | 'inferred_verify';

export interface RewritePlan {
  readonly turnId: number;
  readonly targetStep: number;
  readonly targetAssistantIndex: number;
  readonly mode: CompletionGuardMode;
  readonly rewriteLanguage: RewriteLanguage;
  readonly stripPrematureText: boolean;
  readonly rewrittenThinking: string | undefined;
  readonly userNudge: string | undefined;
  readonly useThinkingRewrite: boolean;
  readonly usePrefillOnly: boolean;
  readonly hostVerify: HostVerifyInjection | undefined;
  readonly violations: readonly Violation[];
  readonly invariants: readonly InvariantCode[];
  readonly originalThinkingTail: string | undefined;
  readonly ledgerInlineTag: string | undefined;
  readonly quarantinedItemId: string | undefined;
  readonly activeItemLabel: string | undefined;
  readonly rollbackReceipt?: RollbackReceipt | undefined;
  readonly progressSig: string;
  readonly consecutiveNoProgress: number;
  readonly remainingBefore: number | undefined;
  readonly cacheReadBefore: number | undefined;
  readonly verifySource: VerifySource | undefined;
  readonly verifyCmd: string | undefined;
  readonly createdAt: string;
}

export type GuardAuditEventKind =
  | 'observe_reject'
  | 'observe_allow'
  | 'intercept_continue'
  | 'escalate_breaker'
  | 'allow_done'
  | 'allow_blocker'
  | 'followup_step'
  | 'host_verify_injected'
  | 'proactive_ledger_injected'
  | 'compaction_rehydrated'
  | 'item_quarantined'
  | 'item_rolled_back'
  | 'invariant_warning'
  | 'auto_downgrade_msg_only'
  | 'auto_downgrade_from_prefill'
  | 'recipe_promotion_rejected'
  | 'stale_plan_dropped';

export interface GuardAuditEvent {
  readonly ts: string;
  readonly agentId: string;
  readonly turnId: number;
  readonly step: number;
  readonly provider: string;
  readonly model: string;
  readonly mode: CompletionGuardMode;
  readonly kind: GuardAuditEventKind;
  readonly violations?: readonly ViolationCode[];
  readonly invariants?: readonly InvariantCode[];
  readonly blockerReason?: string;
  readonly progressSig?: string;
  readonly consecutiveNoProgress?: number;
  readonly usedThinkingRewrite?: boolean;
  readonly usedPrefillOnly?: boolean;
  readonly hostVerifyInjected?: boolean;
  readonly downgradedToMsgOnly?: boolean;
  readonly quarantinedItemId?: string;
  readonly activeItemLabel?: string;
  readonly objective?: string;
  readonly unverifiedLines?: number;
  readonly originalThinkingTail?: string;
  readonly injectedThinking?: string;
  readonly nextTools?: readonly string[];
  readonly remainingBefore?: number;
  readonly remainingAfter?: number;
  readonly cacheReadBefore?: number;
  readonly cacheReadAfter?: number;
  readonly verifySource?: VerifySource;
  readonly reason?: string;
  readonly rollbackStatus?: ItemRollbackStatus;
  readonly rollbackCount?: number;
  readonly patchBackupPath?: string;
  readonly restoredFilesCount?: number;
  readonly edgeGuardMode?: 'shadow' | 'warn' | 'block';
  readonly edgeRisky?: boolean;
  readonly edgeConfidence?: number;
  readonly edgeSource?: 'deterministic' | 'npu' | 'gpu';
  readonly edgeEscalated?: boolean;
  readonly edgeOnlyBlock?: boolean;
  readonly edgeFix?: string;
  readonly edgeSpinLoop?: boolean;
  readonly edgeSpinRedirect?: string;
}
