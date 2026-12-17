/**
 * Low-profile transcript markers for the autonomous goal loop.
 *
 * Lifecycle changes (paused / resumed / cancelled) and `no_progress` verdicts
 * render as a single dim line — `○ Goal paused` — that expands (ctrl+o, shared
 * with tool output) to show the reason when there is one. Terminal outcomes use
 * the richer completion card (the `/goal` box), not this marker.
 */

import { GoalPauseReason, isGoalPauseReason } from '@moonshot-ai/kimi-code-sdk/lite';
import type { GoalChange } from '@moonshot-ai/kimi-code-sdk';
import { truncateToWidth, type Component } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { STATUS_BULLET, STATUS_DOT } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import type { ColorToken } from '#/tui/theme';
import { wrapText as wrap } from '#/tui/utils/wrap-text';

const HEAD_INDENT = '  ';
const DETAIL_INDENT = '    ';

type GoalMarkerActor = 'user' | 'model' | 'runtime' | 'system';

interface GoalMarkerOptions {
  readonly marker?: string;
  readonly textToken?: ColorToken;
  readonly expandable?: boolean;
  readonly indent?: string;
  readonly leadingBlank?: boolean;
}

export class GoalMarkerComponent implements Component {
  private expanded = false;
  private readonly marker: string;
  private readonly textToken: ColorToken;
  private readonly expandable: boolean;
  private readonly indent: string;
  private readonly leadingBlank: boolean;

  constructor(
    private readonly headline: string,
    private readonly detail: string | undefined,
    private readonly accentToken: ColorToken,
    options: GoalMarkerOptions = {},
  ) {
    this.marker = options.marker ?? STATUS_DOT;
    this.textToken = options.textToken ?? 'textDim';
    this.expandable = options.expandable ?? true;
    this.indent = options.indent ?? HEAD_INDENT;
    this.leadingBlank = options.leadingBlank ?? false;
  }

  invalidate(): void {}

  setExpanded(expanded: boolean): void {
    this.expanded = expanded;
  }

  hasHiddenContent(): boolean {
    return this.expandable && this.detail !== undefined && this.detail.length > 0;
  }

  isExpanded(): boolean {
    return this.expanded;
  }

  omitsExpandHint(): boolean {
    return true;
  }

  render(width: number): string[] {
    const dot = currentTheme.fg(this.accentToken, this.marker);
    const head = currentTheme.fg(this.textToken, this.headline);
    const hasDetail = this.detail !== undefined && this.detail.length > 0;
    if (!hasDetail) return this.clampToWidth([`${this.indent}${dot} ${head}`], width);

    if (!this.expandable) {
      return this.clampToWidth([`${this.indent}${dot} ${head}`], width);
    }
    if (!this.expanded) {
      return this.clampToWidth(
        [`${this.indent}${dot} ${head} ${currentTheme.fg('textMuted', '(ctrl+o)')}`],
        width,
      );
    }
    const out = [`${this.indent}${dot} ${head}`];
    const wrapWidth = Math.max(20, width - DETAIL_INDENT.length);
    for (const line of wrap(this.detail!, wrapWidth)) {
      out.push(DETAIL_INDENT + currentTheme.fg('textDim', line));
    }
    return this.clampToWidth(out, width);
  }

  private clampToWidth(lines: string[], width: number): string[] {
    const withBlank = this.withLeadingBlank(lines);
    if (width <= 0) return withBlank.map(() => '');
    return withBlank.map((line) => truncateToWidth(line, width));
  }

  private withLeadingBlank(lines: string[]): string[] {
    return this.leadingBlank ? ['', ...lines] : lines;
  }
}

/**
 * Builds a marker for a lifecycle change (paused / resumed / blocked), or `null`
 * when the change should be silent (a `completion` change posts its own message,
 * not a marker). `expanded` seeds the initial ctrl+o state.
 */
export function buildGoalMarker(
  change: GoalChange,
  expanded: boolean,
  actor?: GoalMarkerActor,
): GoalMarkerComponent | null {
  const spec = markerSpec(change, actor);
  if (spec === null) return null;
  const marker = new GoalMarkerComponent(
    spec.headline,
    spec.detail ?? change.reason,
    spec.accentToken,
    spec.options,
  );
  marker.setExpanded(expanded);
  return marker;
}

function markerSpec(
  change: GoalChange,
  actor?: GoalMarkerActor,
): {
  headline: string;
  accentToken: ColorToken;
  detail?: string | undefined;
  options?: GoalMarkerOptions | undefined;
} | null {
  if (change.kind === 'judge') {
    if (
      change.judgePhase === 'completed' &&
      change.judgeMode === 'checkin' &&
      change.judgeOk === false &&
      change.judgeImpossible !== true
    ) {
      return {
        headline: t('tui.messages.goalMarkers.judgeCheckRejected'),
        accentToken: 'warning',
        detail: change.reason,
      };
    }
    return null;
  }
  if (change.kind === 'lifecycle') {
    switch (change.status) {
      case 'paused':
        return prominentMarker(pausedHeadline(change.reason, actor), 'warning');
      case 'active':
        return prominentMarker(resumedHeadline(actor), 'primary');
      case 'blocked':
        // The system stopped pursuing the goal; resumable via `/goal resume`.
        return { headline: t('tui.messages.goalMarkers.blocked'), accentToken: 'warning' };
      default:
        return null;
    }
  }
  return null; // completion -> posts its own message, not a marker
}

function prominentMarker(headline: string, accentToken: ColorToken) {
  return {
    headline,
    accentToken,
    detail: undefined,
    options: {
      marker: STATUS_BULLET.trimEnd(),
      textToken: accentToken,
      expandable: false,
      indent: '',
      leadingBlank: true,
    },
  };
}

/**
 * The engine's pause reasons are C3 (a value code branches on), not copy: they
 * arrive as English sentences and are matched against `GoalPauseReason`. Map
 * each stable constant to its own locale entry so a Chinese UI shows Chinese
 * instead of interpolating the English sentence the engine produced.
 */
const PAUSE_REASON_KEYS: Readonly<Record<string, string>> = {
  [GoalPauseReason.RATE_LIMIT]: 'pausedReasonRateLimit',
  [GoalPauseReason.PROVIDER_CONNECTION]: 'pausedReasonProviderConnection',
  [GoalPauseReason.PROVIDER_AUTH]: 'pausedReasonProviderAuth',
  [GoalPauseReason.PROVIDER_API]: 'pausedReasonProviderApi',
  [GoalPauseReason.MODEL_CONFIG]: 'pausedReasonModelConfig',
  [GoalPauseReason.RUNTIME]: 'pausedReasonRuntime',
  [GoalPauseReason.CONTINUATION_FAILURE]: 'pausedReasonContinuationFailure',
  [GoalPauseReason.PROVIDER_FILTERED]: 'pausedReasonProviderFiltered',
};

function pauseReasonLabel(reason: string): string {
  for (const [constant, key] of Object.entries(PAUSE_REASON_KEYS)) {
    if (!reason.startsWith(constant)) continue;
    // The engine appends detail after a colon (`<reason>: <detail>`). The
    // reason itself is translated; the detail is provider text and rides along
    // verbatim, so a diagnostic keeps the specifics it was carrying.
    const detail = reason.slice(constant.length);
    return `${t(`tui.messages.goalMarkers.${key}`)}${detail}`;
  }
  return lowercaseFirst(reason);
}

function pausedHeadline(reason: string | undefined, actor: GoalMarkerActor | undefined): string {
  if (reason === GoalPauseReason.INTERRUPTION)
    return t('tui.messages.goalMarkers.pausedInterruption');
  if (actor === 'user') return t('tui.messages.goalMarkers.pausedByUser');
  if (reason !== undefined && isGoalPauseReason(reason)) {
    return t('tui.messages.goalMarkers.pausedWithLowerReason', {
      reason: pauseReasonLabel(reason),
    });
  }
  if (reason !== undefined && reason.length > 0) {
    return t('tui.messages.goalMarkers.pausedWithReason', { reason });
  }
  if (actor === 'model') return t('tui.messages.goalMarkers.pausedByAgent');
  return t('tui.messages.goalMarkers.pausedGeneric');
}

function resumedHeadline(actor: GoalMarkerActor | undefined): string {
  if (actor === 'user') return t('tui.messages.goalMarkers.resumedByUser');
  if (actor === 'model') return t('tui.messages.goalMarkers.resumedByAgent');
  return t('tui.messages.goalMarkers.resumedGeneric');
}

function lowercaseFirst(text: string): string {
  return text.length === 0 ? text : `${text[0]!.toLowerCase()}${text.slice(1)}`;
}
