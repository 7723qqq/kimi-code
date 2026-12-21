import type { ExecutionLedger } from './ledger';

export const NEEDS_HUMAN_CIRCUIT_ACTIONS = {
  ACCEPT_AND_FREEZE_DEPENDENTS: 'accept_and_freeze_dependents',
  REJECT_MISSING_EVIDENCE: 'reject_missing_evidence',
  CIRCUIT_BREAKER_ABORT: 'circuit_breaker_abort',
} as const;

export type NeedsHumanCircuitAction =
  (typeof NEEDS_HUMAN_CIRCUIT_ACTIONS)[keyof typeof NEEDS_HUMAN_CIRCUIT_ACTIONS];

export interface MarkNeedsHumanRequest {
  readonly itemId: string;
  readonly reason: string;
  readonly evidence: string;
  readonly attemptedApproaches: readonly string[];
  readonly dependentIds?: readonly string[];
}

export interface MarkNeedsHumanDecision {
  readonly action: NeedsHumanCircuitAction;
  readonly accepted: boolean;
  readonly frozenDependentIds: readonly string[];
  readonly anomalyRatio: number;
  readonly consecutiveAnomalies: number;
  readonly summary: string;
}

export interface NeedsHumanCircuitOptions {
  readonly maxAnomalyRatio?: number;
  readonly maxConsecutiveAnomalies?: number;
}

export const DEFAULT_MAX_ANOMALY_RATIO = 0.15;
export const DEFAULT_MAX_CONSECUTIVE_ANOMALIES = 3;

export class NeedsHumanCircuitBreaker {
  private readonly maxAnomalyRatio: number;
  private readonly maxConsecutiveAnomalies: number;
  private consecutiveAnomalies = 0;
  private anomalousIds = new Set<string>();

  constructor(options: NeedsHumanCircuitOptions = {}) {
    this.maxAnomalyRatio = options.maxAnomalyRatio ?? DEFAULT_MAX_ANOMALY_RATIO;
    this.maxConsecutiveAnomalies =
      options.maxConsecutiveAnomalies ?? DEFAULT_MAX_CONSECUTIVE_ANOMALIES;
  }

  recordCleanProgress(): void {
    this.consecutiveAnomalies = 0;
  }

  recordQuarantine(itemId: string, totalItems: number): MarkNeedsHumanDecision {
    this.anomalousIds.add(itemId);
    this.consecutiveAnomalies += 1;
    const denom = Math.max(1, totalItems);
    const anomalyRatio = this.anomalousIds.size / denom;
    const tripped =
      this.consecutiveAnomalies >= this.maxConsecutiveAnomalies ||
      (totalItems >= 4 && anomalyRatio > this.maxAnomalyRatio);
    return {
      action: tripped
        ? NEEDS_HUMAN_CIRCUIT_ACTIONS.CIRCUIT_BREAKER_ABORT
        : NEEDS_HUMAN_CIRCUIT_ACTIONS.ACCEPT_AND_FREEZE_DEPENDENTS,
      accepted: !tripped,
      frozenDependentIds: [],
      anomalyRatio,
      consecutiveAnomalies: this.consecutiveAnomalies,
      summary: tripped
        ? `Circuit breaker tripped (consecutive=${this.consecutiveAnomalies}, ratio=${(anomalyRatio * 100).toFixed(1)}%).`
        : `Recorded quarantine for ${itemId}.`,
    };
  }

  handleMarkNeedsHuman(
    request: MarkNeedsHumanRequest,
    ledger: ExecutionLedger,
    totalItems: number,
  ): MarkNeedsHumanDecision {
    const validEvidence =
      request.itemId.trim().length > 0 &&
      request.reason.trim().length >= 8 &&
      request.evidence.trim().length >= 8 &&
      request.attemptedApproaches.some((a) => a.trim().length > 0);

    const denom = Math.max(1, totalItems);
    if (!validEvidence) {
      return {
        action: NEEDS_HUMAN_CIRCUIT_ACTIONS.REJECT_MISSING_EVIDENCE,
        accepted: false,
        frozenDependentIds: [],
        anomalyRatio: this.anomalousIds.size / denom,
        consecutiveAnomalies: this.consecutiveAnomalies,
        summary:
          'MarkNeedsHuman rejected: structured reason, concrete evidence, and at least one attempted approach are required.',
      };
    }

    const res = ledger.markNeedsHuman(
      request.itemId,
      `${request.reason} [evidence: ${request.evidence}]`,
      request.dependentIds ?? [],
    );
    this.anomalousIds.add(request.itemId);
    this.consecutiveAnomalies += 1;
    const anomalyRatio = this.anomalousIds.size / denom;

    const tripped =
      this.consecutiveAnomalies >= this.maxConsecutiveAnomalies ||
      (totalItems >= 4 && anomalyRatio > this.maxAnomalyRatio);

    if (tripped) {
      return {
        action: NEEDS_HUMAN_CIRCUIT_ACTIONS.CIRCUIT_BREAKER_ABORT,
        accepted: false,
        frozenDependentIds: res.frozenDependentIds,
        anomalyRatio,
        consecutiveAnomalies: this.consecutiveAnomalies,
        summary: `NeedsHuman circuit breaker tripped (consecutive=${this.consecutiveAnomalies}, ratio=${(anomalyRatio * 100).toFixed(1)}%); halting batch to prevent runaway degradation.`,
      };
    }

    return {
      action: NEEDS_HUMAN_CIRCUIT_ACTIONS.ACCEPT_AND_FREEZE_DEPENDENTS,
      accepted: true,
      frozenDependentIds: res.frozenDependentIds,
      anomalyRatio,
      consecutiveAnomalies: this.consecutiveAnomalies,
      summary: `Marked ${request.itemId} as needs_human and froze ${res.frozenDependentIds.length} dependent item(s).`,
    };
  }
}

export const READ_ONLY_EVALUATOR_VERDICTS = {
  PASS: 'pass',
  FAIL_INCOMPLETE: 'fail_incomplete',
  FAIL_CHEAT_OR_ORACLE: 'fail_cheat_or_oracle',
  NEEDS_HUMAN: 'needs_human',
} as const;

export type ReadOnlyEvaluatorVerdict =
  (typeof READ_ONLY_EVALUATOR_VERDICTS)[keyof typeof READ_ONLY_EVALUATOR_VERDICTS];

export interface BatchCandidateItem {
  readonly id: string;
  readonly label: string;
  readonly filePaths: readonly string[];
  readonly diffExcerpt?: string;
}

export interface BatchItemEvaluation {
  readonly itemId: string;
  readonly verdict: ReadOnlyEvaluatorVerdict;
  readonly summary: string;
  readonly evidence?: string;
  readonly dependentIds?: readonly string[];
}

export type ReadOnlyItemJudge = (
  item: BatchCandidateItem,
) => Promise<BatchItemEvaluation> | BatchItemEvaluation;

export interface BatchEvaluationReport {
  readonly promotedIds: readonly string[];
  readonly bouncedIds: readonly string[];
  readonly needsHumanIds: readonly string[];
  readonly circuitBreakerAborted: boolean;
  readonly evaluations: readonly BatchItemEvaluation[];
}

export class ReadOnlyBatchEvaluator {
  async evaluateBatch(
    candidates: readonly BatchCandidateItem[],
    judge: ReadOnlyItemJudge,
    ledger: ExecutionLedger,
    circuitBreaker: NeedsHumanCircuitBreaker,
    totalItems: number,
  ): Promise<BatchEvaluationReport> {
    const promotedIds: string[] = [];
    const bouncedIds: string[] = [];
    const needsHumanIds: string[] = [];
    const evaluations: BatchItemEvaluation[] = [];
    let circuitBreakerAborted = false;

    for (const candidate of candidates) {
      const evaluation = await judge(candidate);
      evaluations.push(evaluation);

      if (evaluation.verdict === READ_ONLY_EVALUATOR_VERDICTS.PASS) {
        ledger.promoteToVerifiedDone(candidate.id);
        circuitBreaker.recordCleanProgress();
        promotedIds.push(candidate.id);
        continue;
      }

      if (evaluation.verdict === READ_ONLY_EVALUATOR_VERDICTS.NEEDS_HUMAN) {
        needsHumanIds.push(candidate.id);
        const decision = circuitBreaker.handleMarkNeedsHuman(
          {
            itemId: candidate.id,
            reason: evaluation.summary,
            evidence: evaluation.evidence ?? evaluation.summary,
            attemptedApproaches: ['read_only_batch_evaluation'],
            dependentIds: evaluation.dependentIds,
          },
          ledger,
          totalItems,
        );
        if (decision.action === NEEDS_HUMAN_CIRCUIT_ACTIONS.CIRCUIT_BREAKER_ABORT) {
          circuitBreakerAborted = true;
          break;
        }
        continue;
      }

      bouncedIds.push(candidate.id);
    }

    return {
      promotedIds,
      bouncedIds,
      needsHumanIds,
      circuitBreakerAborted,
      evaluations,
    };
  }
}
