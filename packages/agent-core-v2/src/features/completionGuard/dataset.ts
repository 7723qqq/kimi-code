import { computeShapedReward } from './edgeJudge';
import type { GuardAuditEvent, ViolationCode } from './types';

const DEFAULT_DISCOUNT_GAMMA = 0.7;
const DEFAULT_HORIZON_K = 3;
export const INFERRED_VERIFY_REWARD_WEIGHT = 0.6;

export interface CompletionPreferencePair {
  readonly ts: string;
  readonly agentId: string;
  readonly provider: string;
  readonly model: string;
  readonly turnId: number;
  readonly interceptStep: number;
  readonly violations: readonly ViolationCode[];
  readonly objective: string | undefined;
  readonly hostVerifyInjected: boolean;
  readonly rejectedThinking: string | undefined;
  readonly chosenThinking: string;
  readonly chosenNextTools: readonly string[];
  readonly remainingBefore: number | undefined;
  readonly remainingAfter: number | undefined;
  readonly deltaRemaining: number | undefined;
  readonly reward: number | undefined;
   
  readonly discountedReward: number | undefined;
  readonly rewardSource: 'delta_remaining' | 'inferred_verify' | 'tool_activity' | 'none';
   
  readonly errorCountAtStep: number | undefined;
  readonly consecutiveFails: number | undefined;
  readonly cacheReadBefore: number | undefined;
  readonly cacheReadAfter: number | undefined;
  readonly lazyViolation?: boolean;
  readonly maskedVerify?: boolean;
  readonly shapedReward?: number;
}

export interface ExportPreferenceOptions {
  readonly requireToolCall?: boolean;
  readonly discountGamma?: number;
  readonly horizonSteps?: number;
  readonly minReward?: number;
  readonly skipIdenticalThinking?: boolean;
}

function collectFutureRemainings(
  events: readonly GuardAuditEvent[],
  startIndex: number,
  key: string,
  maxPoints: number,
): number[] {
  const out: number[] = [];
  for (let i = startIndex; i < events.length && out.length < maxPoints; i += 1) {
    const ev = events[i]!;
    if (`${ev.agentId}:${ev.turnId}` !== key) continue;
    if (ev.kind === 'followup_step' && ev.remainingAfter !== undefined) {
      out.push(ev.remainingAfter);
    } else if (
      (ev.kind === 'intercept_continue' ||
        ev.kind === 'observe_reject' ||
        ev.kind === 'escalate_breaker') &&
      ev.remainingBefore !== undefined
    ) {
      out.push(ev.remainingBefore);
    } else if (ev.kind === 'allow_done') {
      out.push(ev.remainingAfter ?? 0);
      break;
    }
  }
  return out;
}

function hasImmediateBreakerEscalation(
  events: readonly GuardAuditEvent[],
  startIndex: number,
  key: string,
): boolean {
  for (let i = startIndex; i < events.length; i += 1) {
    const ev = events[i]!;
    if (`${ev.agentId}:${ev.turnId}` !== key) continue;
    if (ev.kind === 'escalate_breaker') return true;
    if (ev.kind === 'intercept_continue' || ev.kind === 'allow_done') return false;
  }
  return false;
}

export function exportPreferencePairs(
  events: readonly GuardAuditEvent[],
  options: ExportPreferenceOptions = {},
): CompletionPreferencePair[] {
  const requireToolCall = options.requireToolCall ?? true;
  const skipIdenticalThinking = options.skipIdenticalThinking ?? true;
  const gamma = options.discountGamma ?? DEFAULT_DISCOUNT_GAMMA;
  const horizonK = Math.max(1, options.horizonSteps ?? DEFAULT_HORIZON_K);
  const pendingByKey = new Map<string, GuardAuditEvent>();
  const pairs: CompletionPreferencePair[] = [];

  for (let i = 0; i < events.length; i += 1) {
    const ev = events[i]!;
    const key = `${ev.agentId}:${ev.turnId}`;
    if (ev.kind === 'intercept_continue' && ev.injectedThinking !== undefined) {
      pendingByKey.set(key, ev);
      continue;
    }
    if (ev.kind === 'followup_step') {
      const intercept = pendingByKey.get(key);
      if (intercept === undefined || intercept.injectedThinking === undefined) continue;
      pendingByKey.delete(key);

      if (
        skipIdenticalThinking &&
        intercept.originalThinkingTail !== undefined &&
        intercept.originalThinkingTail.trim() === intercept.injectedThinking.trim()
      ) {
        continue;
      }

      const nextTools = ev.nextTools ?? [];
      if (requireToolCall && nextTools.length === 0) continue;

      const future = collectFutureRemainings(events, i + 1, key, horizonK);
      const remainingAfter = ev.remainingAfter ?? future[0];
      const deltaRemaining =
        intercept.remainingBefore !== undefined && remainingAfter !== undefined
          ? remainingAfter - intercept.remainingBefore
          : undefined;
      const escalated = hasImmediateBreakerEscalation(events, i + 1, key);
      let reward: number | undefined;
      let discountedReward: number | undefined;
      let rewardSource: 'delta_remaining' | 'inferred_verify' | 'tool_activity' | 'none' = 'none';
      const inferred = intercept.verifySource === 'inferred_verify';
      if (deltaRemaining !== undefined) {
        const weight = inferred ? INFERRED_VERIFY_REWARD_WEIGHT : 1;
        const base = escalated ? -1.0 : deltaRemaining < 0 ? 1.0 : deltaRemaining === 0 ? 0.1 : -0.5;
        reward = Number((base * weight).toFixed(4));
        rewardSource = inferred ? 'inferred_verify' : 'delta_remaining';
        const series =
          ev.remainingAfter !== undefined
            ? [ev.remainingAfter, ...future.slice(0, horizonK - 1)]
            : future.slice(0, horizonK);
        let prevRem = intercept.remainingBefore!;
        let sum = 0;
        for (let k = 0; k < series.length; k += 1) {
          const cur = series[k]!;
          sum += gamma ** k * (prevRem - cur);
          prevRem = cur;
        }
        const rawDiscounted = Number((sum * weight).toFixed(4));
        discountedReward = escalated && rawDiscounted >= 0 ? -0.5 : rawDiscounted;
      } else if (nextTools.length > 0) {
        reward = escalated ? -1.0 : 0.25;
        discountedReward = escalated ? -0.5 : 0.25;
        rewardSource = 'tool_activity';
      }

      if (options.minReward !== undefined && (reward === undefined || reward < options.minReward)) {
        continue;
      }

      const pairViolations = intercept.violations ?? [];
      const lazyViolation = pairViolations.some(
        (code) =>
          code === 'oracle_tampering' ||
          code === 'stub_or_skeleton_added' ||
          code === 'test_cheating_in_diff' ||
          code === 'hallucinated_pass',
      );
      const maskedVerify = pairViolations.includes('test_cheating_in_diff');
      const shapedReward =
        reward !== undefined
          ? computeShapedReward({
              baseReward: reward,
              lazyViolation,
              maskedVerify,
              reworkSteps: intercept.consecutiveNoProgress ?? 0,
            })
          : undefined;
      pairs.push({
        ts: intercept.ts,
        agentId: intercept.agentId,
        provider: intercept.provider,
        model: intercept.model,
        turnId: intercept.turnId,
        interceptStep: intercept.step,
        violations: pairViolations,
        objective: intercept.objective,
        hostVerifyInjected: intercept.hostVerifyInjected === true,
        rejectedThinking: intercept.originalThinkingTail,
        chosenThinking: intercept.injectedThinking,
        chosenNextTools: nextTools,
        remainingBefore: intercept.remainingBefore,
        remainingAfter,
        deltaRemaining,
        reward,
        discountedReward,
        rewardSource,
        errorCountAtStep: intercept.remainingBefore,
        consecutiveFails: intercept.consecutiveNoProgress,
        cacheReadBefore: intercept.cacheReadBefore,
        cacheReadAfter: ev.cacheReadAfter,
        lazyViolation,
        maskedVerify,
        shapedReward,
      });
    }
  }

  return pairs;
}

export function preferencePairsToJsonl(pairs: readonly CompletionPreferencePair[]): string {
  return pairs.map((pair) => JSON.stringify(pair)).join('\n');
}
