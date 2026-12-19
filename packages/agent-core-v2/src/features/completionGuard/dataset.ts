import type { GuardAuditEvent, ViolationCode } from './types';

/**
 * Ready-to-train SFT / DPO preference pair derived strictly from real runtime
 * intercept -> recovery audit events (closing the runtime -> training loop).
 */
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
  readonly rewardSource: 'delta_remaining' | 'tool_activity' | 'none';
  readonly cacheReadBefore: number | undefined;
  readonly cacheReadAfter: number | undefined;
}

export interface ExportPreferenceOptions {
  /** Only include pairs where the follow-up step actually invoked at least one tool. */
  readonly requireToolCall?: boolean;
}

function findNextRemainingAfter(
  events: readonly GuardAuditEvent[],
  startIndex: number,
  key: string,
): number | undefined {
  for (let i = startIndex; i < events.length; i += 1) {
    const ev = events[i]!;
    if (`${ev.agentId}:${ev.turnId}` !== key) continue;
    if (ev.kind === 'followup_step' && ev.remainingAfter !== undefined) {
      return ev.remainingAfter;
    }
    if (
      (ev.kind === 'intercept_continue' ||
        ev.kind === 'observe_reject' ||
        ev.kind === 'escalate_breaker') &&
      ev.remainingBefore !== undefined
    ) {
      return ev.remainingBefore;
    }
    if (ev.kind === 'allow_done') {
      return ev.remainingAfter ?? 0;
    }
  }
  return undefined;
}

export function exportPreferencePairs(
  events: readonly GuardAuditEvent[],
  options: ExportPreferenceOptions = {},
): CompletionPreferencePair[] {
  const requireToolCall = options.requireToolCall ?? true;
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

      const nextTools = ev.nextTools ?? [];
      if (requireToolCall && nextTools.length === 0) continue;

      const remainingAfter =
        ev.remainingAfter ?? findNextRemainingAfter(events, i + 1, key);
      const deltaRemaining =
        intercept.remainingBefore !== undefined && remainingAfter !== undefined
          ? remainingAfter - intercept.remainingBefore
          : undefined;
      let reward: number | undefined;
      let rewardSource: 'delta_remaining' | 'tool_activity' | 'none' = 'none';
      if (deltaRemaining !== undefined) {
        reward = deltaRemaining < 0 ? 1.0 : deltaRemaining === 0 ? 0.1 : -0.5;
        rewardSource = 'delta_remaining';
      } else if (nextTools.length > 0) {
        reward = 0.25;
        rewardSource = 'tool_activity';
      }

      pairs.push({
        ts: intercept.ts,
        agentId: intercept.agentId,
        provider: intercept.provider,
        model: intercept.model,
        turnId: intercept.turnId,
        interceptStep: intercept.step,
        violations: intercept.violations ?? [],
        objective: intercept.objective,
        hostVerifyInjected: intercept.hostVerifyInjected === true,
        rejectedThinking: intercept.originalThinkingTail,
        chosenThinking: intercept.injectedThinking,
        chosenNextTools: nextTools,
        remainingBefore: intercept.remainingBefore,
        remainingAfter,
        deltaRemaining,
        reward,
        rewardSource,
        cacheReadBefore: intercept.cacheReadBefore,
        cacheReadAfter: ev.cacheReadAfter,
      });
    }
  }

  return pairs;
}

export function preferencePairsToJsonl(pairs: readonly CompletionPreferencePair[]): string {
  return pairs.map((pair) => JSON.stringify(pair)).join('\n');
}
