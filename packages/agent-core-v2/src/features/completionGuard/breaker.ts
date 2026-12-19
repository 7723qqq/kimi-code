import { createHash } from 'node:crypto';

import type { GoalCheckResult, WorkState } from './types';

export function computeProgressSig(
  state: WorkState,
  goalCheck: GoalCheckResult | undefined,
): string {
  const normalizedTail = (state.lastVerifyTail ?? '')
    .replaceAll(/\s+/g, ' ')
    .trim()
    .slice(0, 240);
  const files = [...state.editedFiles].sort().join(',');
  const payload = [
    goalCheck?.redCount ?? 'na',
    goalCheck?.exitCode ?? 'na',
    state.lastVerifyExit ?? 'na',
    state.lastEditSeq,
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

export class ProgressBreaker {
  private lastSigByTurn = new Map<number, string>();
  private countByTurn = new Map<number, number>();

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

  clearTurn(turnId: number): void {
    this.lastSigByTurn.delete(turnId);
    this.countByTurn.delete(turnId);
  }

  clear(): void {
    this.lastSigByTurn.clear();
    this.countByTurn.clear();
  }
}
