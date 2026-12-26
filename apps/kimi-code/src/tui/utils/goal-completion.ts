import type { GoalSnapshot } from '@moonshot-ai/kimi-code-sdk';

import { t } from '#/i18n';
import { formatTokenCount } from '#/utils/usage/usage-format';

interface GoalCompletionStats {
  readonly terminalReason?: string | undefined;
  readonly turnsUsed: number;
  readonly tokensUsed: number;
  readonly wallClockMs: number;
}

interface GoalCompletionFormatOptions {
  readonly compactElapsed?: boolean;
}

export function buildGoalCompletionMessage(
  goal: GoalSnapshot,
  options: GoalCompletionFormatOptions = {},
): string {
  return buildGoalCompletionMessageFromStats(goal, options);
}

export function buildGoalCompletionMessageFromStats(
  goal: GoalCompletionStats,
  options: GoalCompletionFormatOptions = {},
): string {
  const head = t('tui.messages.goalComplete', {
    reason: goal.terminalReason ? ` — ${goal.terminalReason}` : '',
  });
  const turns = t('tui.messages.goalCompleteTurns', {
    count: goal.turnsUsed,
    plural: goal.turnsUsed === 1 ? '' : 's',
  });
  const stats = t('tui.messages.goalCompleteSummary', {
    turns,
    elapsed: options.compactElapsed === true
      ? formatCompactElapsed(goal.wallClockMs)
      : formatElapsed(goal.wallClockMs),
    tokens: formatTokenCount(goal.tokensUsed),
  });
  return `${head}\n${stats}`;
}

function formatCompactElapsed(ms: number): string {
  const totalSeconds = Math.round(ms / 1000);
  if (totalSeconds < 60) return `${String(totalSeconds)}s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes < 60) return `${String(minutes)}m${String(seconds).padStart(2, '0')}s`;
  const hours = Math.floor(minutes / 60);
  return `${String(hours)}h${String(minutes % 60).padStart(2, '0')}m`;
}

function formatElapsed(ms: number): string {
  const totalSeconds = Math.round(ms / 1000);
  if (totalSeconds < 60)
    return t('tui.messages.goalFormat.elapsedSeconds', { count: totalSeconds });
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes < 60) {
    return t('tui.messages.goalFormat.elapsedMinutes', {
      minutes,
      seconds: String(seconds).padStart(2, '0'),
    });
  }
  const hours = Math.floor(minutes / 60);
  return t('tui.messages.goalFormat.elapsedHours', { hours, minutes: minutes % 60 });
}
