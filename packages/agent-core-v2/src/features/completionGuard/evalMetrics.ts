import { exportPreferencePairs, type ExportPreferenceOptions } from './dataset';
import type { GuardAuditEvent, ViolationCode } from './types';

export interface GuardModelEvalSummary {
  readonly modelKey: string;
  readonly turns: number;
  readonly cleanSolvedTurns: number;
  readonly resolvedTurns: number;
  readonly escalatedTurns: number;
  readonly cleanSolveRate: number;
  readonly overallSolveRate: number;
  readonly breakerEscalationRate: number;
  readonly intercepts: number;
  readonly pairedIntercepts: number;
  readonly recoveryRate3Step: number;
  readonly avgDiscountedReward: number | undefined;
  readonly cacheSamples: number;
  readonly avgCacheRetentionRatio: number | undefined;
  readonly cacheBustCount: number;
}

export interface GuardEvalReport {
  readonly totalEvents: number;
  readonly totalTurns: number;
  readonly cleanSolvedTurns: number;
  readonly recoveredTurns: number;
  readonly resolvedTurns: number;
  readonly escalatedTurns: number;
  readonly blockerTurns: number;
  readonly cleanSolveRate: number;
  readonly overallSolveRate: number;
  readonly breakerEscalationRate: number;
  readonly totalIntercepts: number;
  readonly pairedIntercepts: number;
  readonly recoveryRate3Step: number;
  readonly avgDiscountedReward: number | undefined;
  readonly cacheSamples: number;
  readonly avgCacheRetentionRatio: number | undefined;
  readonly cacheBustCount: number;
  readonly hostVerifyInjections: number;
  readonly compactionRehydrations: number;
  readonly recipePromotionRejections: number;
  readonly invariantWarnings: number;
  readonly autoDowngrades: number;
  readonly violationCounts: Readonly<Record<ViolationCode, number>>;
  readonly byModel: Readonly<Record<string, GuardModelEvalSummary>>;
}

interface TurnSummary {
  readonly modelKey: string;
  resolved: boolean;
  intercepted: boolean;
  escalated: boolean;
  blocker: boolean;
}

function round4(value: number): number {
  return Number(value.toFixed(4));
}

function isAuditEvent(raw: unknown): raw is GuardAuditEvent {
  if (typeof raw !== 'object' || raw === null) return false;
  const rec = raw as Record<string, unknown>;
  return (
    typeof rec['ts'] === 'string' &&
    typeof rec['agentId'] === 'string' &&
    typeof rec['turnId'] === 'number' &&
    typeof rec['step'] === 'number' &&
    typeof rec['kind'] === 'string'
  );
}

export function parseAuditJsonl(raw: string): GuardAuditEvent[] {
  const events: GuardAuditEvent[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.length === 0) continue;
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (isAuditEvent(parsed)) {
        events.push(parsed);
      }
    } catch {
      continue;
    }
  }
  return events;
}

function computeModelMetrics(
  modelKey: string,
  turns: readonly TurnSummary[],
  intercepts: number,
  pairs: ReturnType<typeof exportPreferencePairs>,
): GuardModelEvalSummary {
  const totalTurns = turns.length;
  let cleanSolvedTurns = 0;
  let resolvedTurns = 0;
  let escalatedTurns = 0;
  for (const turn of turns) {
    if (turn.resolved) {
      resolvedTurns += 1;
      if (!turn.intercepted && !turn.escalated) cleanSolvedTurns += 1;
    }
    if (turn.escalated) escalatedTurns += 1;
  }

  let scoredPairs = 0;
  let recoveredPairs = 0;
  let rewardSum = 0;
  let cacheSamples = 0;
  let cacheRatioSum = 0;
  let cacheBustCount = 0;

  for (const pair of pairs) {
    if (pair.discountedReward !== undefined) {
      scoredPairs += 1;
      rewardSum += pair.discountedReward;
      if (pair.discountedReward > 0) recoveredPairs += 1;
    }
    if (
      pair.cacheReadBefore !== undefined &&
      pair.cacheReadBefore > 0 &&
      pair.cacheReadAfter !== undefined
    ) {
      const ratio = pair.cacheReadAfter / pair.cacheReadBefore;
      cacheSamples += 1;
      cacheRatioSum += ratio;
      if (ratio < 0.5) cacheBustCount += 1;
    }
  }

  return {
    modelKey,
    turns: totalTurns,
    cleanSolvedTurns,
    resolvedTurns,
    escalatedTurns,
    cleanSolveRate: totalTurns === 0 ? 0 : round4(cleanSolvedTurns / totalTurns),
    overallSolveRate: totalTurns === 0 ? 0 : round4(resolvedTurns / totalTurns),
    breakerEscalationRate: totalTurns === 0 ? 0 : round4(escalatedTurns / totalTurns),
    intercepts,
    pairedIntercepts: pairs.length,
    recoveryRate3Step: scoredPairs === 0 ? 0 : round4(recoveredPairs / scoredPairs),
    avgDiscountedReward: scoredPairs === 0 ? undefined : round4(rewardSum / scoredPairs),
    cacheSamples,
    avgCacheRetentionRatio: cacheSamples === 0 ? undefined : round4(cacheRatioSum / cacheSamples),
    cacheBustCount,
  };
}

export function computeGuardEvalReport(
  events: readonly GuardAuditEvent[],
  options: ExportPreferenceOptions = {},
): GuardEvalReport {
  const turnsByKey = new Map<string, TurnSummary>();
  const interceptsByModel = new Map<string, number>();
  const violationCounts: Record<ViolationCode, number> = {
    unverified_edits: 0,
    verification_failed: 0,
    goal_remaining: 0,
    hallucinated_pass: 0,
    oracle_tampering: 0,
    stub_or_skeleton_added: 0,
    test_cheating_in_diff: 0,
    pseudo_blocker_rejected: 0,
    orphan_unwired_module: 0,
  };

  let totalIntercepts = 0;
  let hostVerifyInjections = 0;
  let compactionRehydrations = 0;
  let recipePromotionRejections = 0;
  let invariantWarnings = 0;
  let autoDowngrades = 0;

  for (const ev of events) {
    const modelKey = `${ev.provider}:${ev.model}`;
    const turnKey = `${ev.agentId}:${ev.turnId}`;
    let turn = turnsByKey.get(turnKey);
    if (turn === undefined) {
      turn = {
        modelKey,
        resolved: false,
        intercepted: false,
        escalated: false,
        blocker: false,
      };
      turnsByKey.set(turnKey, turn);
    }

    switch (ev.kind) {
      case 'allow_done':
        turn.resolved = true;
        break;
      case 'allow_blocker':
        turn.blocker = true;
        break;
      case 'intercept_continue':
        turn.intercepted = true;
        totalIntercepts += 1;
        interceptsByModel.set(modelKey, (interceptsByModel.get(modelKey) ?? 0) + 1);
        break;
      case 'observe_reject':
        turn.intercepted = true;
        break;
      case 'escalate_breaker':
        turn.escalated = true;
        break;
      case 'host_verify_injected':
        hostVerifyInjections += 1;
        break;
      case 'compaction_rehydrated':
        compactionRehydrations += 1;
        break;
      case 'recipe_promotion_rejected':
        recipePromotionRejections += 1;
        break;
      case 'invariant_warning':
        invariantWarnings += 1;
        break;
      case 'auto_downgrade_msg_only':
      case 'auto_downgrade_from_prefill':
        autoDowngrades += 1;
        break;
      default:
        break;
    }

    if (
      (ev.kind === 'intercept_continue' ||
        ev.kind === 'observe_reject' ||
        ev.kind === 'escalate_breaker') &&
      ev.violations !== undefined
    ) {
      for (const code of ev.violations) {
        violationCounts[code] += 1;
      }
    }
  }

  const pairingEvents: GuardAuditEvent[] = events.map((ev) =>
    ev.kind === 'intercept_continue' && ev.injectedThinking === undefined
      ? { ...ev, injectedThinking: '[msg_only]' }
      : ev,
  );
  const allPairs = exportPreferencePairs(pairingEvents, {
    requireToolCall: false,
    skipIdenticalThinking: false,
    ...options,
  });

  const turnsByModel = new Map<string, TurnSummary[]>();
  const allTurns = [...turnsByKey.values()];
  for (const turn of allTurns) {
    const list = turnsByModel.get(turn.modelKey) ?? [];
    list.push(turn);
    turnsByModel.set(turn.modelKey, list);
  }

  const pairsByModel = new Map<string, ReturnType<typeof exportPreferencePairs>>();
  for (const pair of allPairs) {
    const modelKey = `${pair.provider}:${pair.model}`;
    const list = pairsByModel.get(modelKey) ?? [];
    list.push(pair);
    pairsByModel.set(modelKey, list);
  }

  const allModelKeys = new Set<string>([
    ...turnsByModel.keys(),
    ...interceptsByModel.keys(),
    ...pairsByModel.keys(),
  ]);
  const byModel: Record<string, GuardModelEvalSummary> = {};
  for (const modelKey of [...allModelKeys].sort()) {
    byModel[modelKey] = computeModelMetrics(
      modelKey,
      turnsByModel.get(modelKey) ?? [],
      interceptsByModel.get(modelKey) ?? 0,
      pairsByModel.get(modelKey) ?? [],
    );
  }

  const aggregate = computeModelMetrics('all', allTurns, totalIntercepts, allPairs);
  let recoveredTurns = 0;
  let blockerTurns = 0;
  for (const turn of allTurns) {
    if (turn.resolved && turn.intercepted && !turn.escalated) recoveredTurns += 1;
    if (turn.blocker) blockerTurns += 1;
  }

  return {
    totalEvents: events.length,
    totalTurns: aggregate.turns,
    cleanSolvedTurns: aggregate.cleanSolvedTurns,
    recoveredTurns,
    resolvedTurns: aggregate.resolvedTurns,
    escalatedTurns: aggregate.escalatedTurns,
    blockerTurns,
    cleanSolveRate: aggregate.cleanSolveRate,
    overallSolveRate: aggregate.overallSolveRate,
    breakerEscalationRate: aggregate.breakerEscalationRate,
    totalIntercepts,
    pairedIntercepts: aggregate.pairedIntercepts,
    recoveryRate3Step: aggregate.recoveryRate3Step,
    avgDiscountedReward: aggregate.avgDiscountedReward,
    cacheSamples: aggregate.cacheSamples,
    avgCacheRetentionRatio: aggregate.avgCacheRetentionRatio,
    cacheBustCount: aggregate.cacheBustCount,
    hostVerifyInjections,
    compactionRehydrations,
    recipePromotionRejections,
    invariantWarnings,
    autoDowngrades,
    violationCounts,
    byModel,
  };
}

function pct(value: number): string {
  return `${(value * 100).toFixed(1)}%`;
}

export function formatGuardEvalReport(report: GuardEvalReport): string {
  const lines = [
    `CompletionGuard Eval (${report.totalEvents} events, ${report.totalTurns} turns)`,
    `- Clean Solve Rate: ${pct(report.cleanSolveRate)} (${report.cleanSolvedTurns}/${report.totalTurns}), Overall Solve: ${pct(report.overallSolveRate)}`,
    `- 3-Step Recovery Rate: ${pct(report.recoveryRate3Step)} (${report.pairedIntercepts} paired / ${report.totalIntercepts} intercepts, avgReward=${report.avgDiscountedReward ?? 'n/a'})`,
    `- Breaker Escalation Rate: ${pct(report.breakerEscalationRate)} (${report.escalatedTurns}/${report.totalTurns})`,
    `- KV Cache Retention: ${report.avgCacheRetentionRatio === undefined ? 'n/a' : pct(report.avgCacheRetentionRatio)} (samples=${report.cacheSamples}, busts=${report.cacheBustCount})`,
    `- Guard Health: hostVerify=${report.hostVerifyInjections}, rehydrate=${report.compactionRehydrations}, recipeRejected=${report.recipePromotionRejections}, invariants=${report.invariantWarnings}, downgrades=${report.autoDowngrades}`,
  ];
  const models = Object.values(report.byModel);
  if (models.length > 0) {
    lines.push('- By Model:');
    for (const m of models) {
      lines.push(
        `  * ${m.modelKey}: turns=${m.turns}, clean=${pct(m.cleanSolveRate)}, recover3=${pct(m.recoveryRate3Step)}, breaker=${pct(m.breakerEscalationRate)}, cache=${m.avgCacheRetentionRatio === undefined ? 'n/a' : pct(m.avgCacheRetentionRatio)}`,
      );
    }
  }
  return lines.join('\n');
}
