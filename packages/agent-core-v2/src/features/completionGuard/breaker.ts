import { createHash } from 'node:crypto';

import type { GoalCheckResult, WorkState } from './types';

export const STALL_ACTIONS = {
  CONTINUE: 'continue',
  HARD_RESET: 'hard_reset',
  QUARANTINE_ITEM: 'quarantine_item',
  HARNESS_STALL_ABORT: 'harness_stall_abort',
} as const;

export type StallAction = (typeof STALL_ACTIONS)[keyof typeof STALL_ACTIONS];

export const DEFAULT_STALL_RESET_THRESHOLD = 2;
export const DEFAULT_POST_RESET_QUARANTINE_THRESHOLD = 2;
export const DEFAULT_CONSECUTIVE_QUARANTINE_ABORT_THRESHOLD = 3;

export function computeProgressSig(
  state: WorkState,
  goalCheck: GoalCheckResult | undefined,
): string {
  const normalizedTail = (state.lastVerifyTail ?? '')
    .replaceAll(/\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?/g, '<ts>')
    .replaceAll(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, '<uuid>')
    .replaceAll(/\b\d+(?:\.\d+)?\s*(?:ms|s)\b/g, '<dur>')
    .replaceAll(/\s+/g, ' ')
    .trim()
    .slice(0, 240);
  const files = [...state.editedFiles].toSorted().join(',');
  const payload = [
    goalCheck?.redCount ?? 'na',
    goalCheck?.exitCode ?? 'na',
    state.lastVerifyExit ?? 'na',
    state.verificationPending ? 'pending' : state.noTestsRan ? 'empty' : 'settled',
    files,
    normalizedTail,
  ].join('|');
  return createHash('sha256').update(payload).digest('hex').slice(0, 12);
}

export interface BreakerCheckResult {
  readonly escalate: boolean;
  readonly consecutiveNoProgress: number;
  readonly progressSig: string;
}

export interface StallEscalationDecision {
  readonly action: StallAction;
  readonly consecutiveStalls: number;
  readonly resetAttemptedForItem: boolean;
  readonly consecutiveQuarantinedItems: number;
}

export interface StallRecordInput {
  readonly itemId: string;
  readonly progressSig: string;
  readonly zeroToolTurn: boolean;
  readonly resetThreshold?: number;
  readonly postResetThreshold?: number;
  readonly abortQuarantineThreshold?: number;
}

interface ItemStallState {
  lastSig: string | undefined;
  consecutiveStalls: number;
  resetAttempted: boolean;
}

export class ProgressBreaker {
  private lastSigByTurn = new Map<number, string>();
  private countByTurn = new Map<number, number>();
  private itemStalls = new Map<string, ItemStallState>();
  private consecutiveQuarantinedItems = 0;

  recordStop(
    turnId: number,
    progressSig: string,
    maxStopsWithoutProgress: number,
  ): BreakerCheckResult {
    const previousSig = this.lastSigByTurn.get(turnId);
    const nextCount = previousSig === progressSig ? (this.countByTurn.get(turnId) ?? 0) + 1 : 1;
    this.lastSigByTurn.set(turnId, progressSig);
    this.countByTurn.set(turnId, nextCount);
    return {
      escalate: nextCount > maxStopsWithoutProgress,
      consecutiveNoProgress: nextCount,
      progressSig,
    };
  }

  recordItemStall(input: StallRecordInput): StallEscalationDecision {
    const resetThreshold = input.resetThreshold ?? DEFAULT_STALL_RESET_THRESHOLD;
    const postResetThreshold = input.postResetThreshold ?? DEFAULT_POST_RESET_QUARANTINE_THRESHOLD;
    const abortThreshold =
      input.abortQuarantineThreshold ?? DEFAULT_CONSECUTIVE_QUARANTINE_ABORT_THRESHOLD;

    const current = this.itemStalls.get(input.itemId) ?? {
      lastSig: undefined,
      consecutiveStalls: 0,
      resetAttempted: false,
    };

    const sameSigOrIdle = input.zeroToolTurn || current.lastSig === input.progressSig;
    const nextStalls = sameSigOrIdle ? current.consecutiveStalls + 1 : 1;
    current.lastSig = input.progressSig;
    current.consecutiveStalls = nextStalls;
    this.itemStalls.set(input.itemId, current);

    if (!current.resetAttempted && nextStalls >= resetThreshold) {
      current.resetAttempted = true;
      current.consecutiveStalls = 0;
      return {
        action: STALL_ACTIONS.HARD_RESET,
        consecutiveStalls: nextStalls,
        resetAttemptedForItem: true,
        consecutiveQuarantinedItems: this.consecutiveQuarantinedItems,
      };
    }

    if (current.resetAttempted && nextStalls >= postResetThreshold) {
      this.itemStalls.delete(input.itemId);
      this.consecutiveQuarantinedItems += 1;
      const action =
        this.consecutiveQuarantinedItems >= abortThreshold
          ? STALL_ACTIONS.HARNESS_STALL_ABORT
          : STALL_ACTIONS.QUARANTINE_ITEM;
      return {
        action,
        consecutiveStalls: nextStalls,
        resetAttemptedForItem: true,
        consecutiveQuarantinedItems: this.consecutiveQuarantinedItems,
      };
    }

    return {
      action: STALL_ACTIONS.CONTINUE,
      consecutiveStalls: nextStalls,
      resetAttemptedForItem: current.resetAttempted,
      consecutiveQuarantinedItems: this.consecutiveQuarantinedItems,
    };
  }

  recordItemProgress(itemId: string): void {
    this.itemStalls.delete(itemId);
    this.consecutiveQuarantinedItems = 0;
  }

  clearTurn(turnId: number): void {
    this.lastSigByTurn.delete(turnId);
    this.countByTurn.delete(turnId);
  }

  clear(): void {
    this.lastSigByTurn.clear();
    this.countByTurn.clear();
    this.itemStalls.clear();
    this.consecutiveQuarantinedItems = 0;
  }
}
