import {
  ADVISOR_OVERFLOW_TEXT,
  ADVISOR_STEERED_TEXT,
  ADVISOR_TIMED_OUT_TEXT,
  ADVISOR_TRUNCATED_NOTE,
  ADVISOR_UNAVAILABLE_TEXT,
} from '@moonshot-ai/agent-core-v2';

import { t } from '#/i18n';
import { BRAILLE_SPINNER_FRAMES, BRAILLE_SPINNER_INTERVAL_MS } from '#/tui/constant/rendering';
import { currentTheme } from '#/tui/theme';
import { shouldRenderToolResultsAsMarkdown } from '#/tui/utils/markdown-options';
import { formatElapsed } from '#/tui/utils/tool-call-format';
import type { ToolCallBlockData, ToolResultBlockData } from '#/tui/types';

import { CappedMarkdownComponent } from './capped-markdown';
import { renderTruncated } from './truncated';
import type { ResultRenderer } from './types';
import { isSpilledToolOutput, PREVIEW_LINES } from './types';

const ADVISOR_WAITING_HINT_MS = 35_000;

function extractAdvisorModel(description: string | undefined): string | undefined {
  if (description === undefined) return undefined;
  const match = /\(([^)]+)\)\s*$/.exec(description);
  const alias = match?.[1]?.trim();
  return alias === undefined || alias.length === 0 ? undefined : alias;
}

export const advisorSummary: ResultRenderer = (toolCall, result, ctx) => {
  if (
    result.is_error === true ||
    isSpilledToolOutput(result.output) ||
    !shouldRenderToolResultsAsMarkdown()
  ) {
    return renderTruncated(toolCall, result, ctx);
  }
  return [
    new CappedMarkdownComponent(
      result.output,
      ctx.expanded ? Number.MAX_SAFE_INTEGER : PREVIEW_LINES,
    ),
  ];
};

export function buildAdvisorHeader(options: {
  readonly toolCall: ToolCallBlockData;
  readonly result: ToolResultBlockData | undefined;
  readonly bullet: string;
  readonly chip: string;
  readonly elapsedMs?: number | undefined;
}): string | undefined {
  const { toolCall, result, bullet, chip, elapsedMs } = options;
  if (toolCall.name !== 'advisor') return undefined;

  const model = extractAdvisorModel(toolCall.description);
  const modelText = model === undefined ? '' : currentTheme.dimFg('textDim', ` (${model})`);

  if (result === undefined) {
    if (elapsedMs === undefined) {
      return `${bullet}${currentTheme.boldFg('primary', t('tui.messages.advisorConsulting'))}${modelText}`;
    }
    const frame =
      BRAILLE_SPINNER_FRAMES[
        Math.floor(elapsedMs / BRAILLE_SPINNER_INTERVAL_MS) % BRAILLE_SPINNER_FRAMES.length
      ] ?? BRAILLE_SPINNER_FRAMES[0];
    const elapsedText = currentTheme.dimFg(
      'textDim',
      ` · ${formatElapsed(Math.floor(elapsedMs / 1000))}`,
    );
    const waitingText =
      elapsedMs >= ADVISOR_WAITING_HINT_MS
        ? currentTheme.dimFg('textDim', ` · ${t('tui.messages.advisorWaiting')}`)
        : '';
    return `${currentTheme.fg('primary', `${frame} `)}${currentTheme.boldFg('primary', t('tui.messages.advisorConsulting'))}${modelText}${elapsedText}${waitingText}`;
  }
  if (result.is_error === true) {
    if (result.output === ADVISOR_TIMED_OUT_TEXT) {
      return `${bullet}${currentTheme.boldFg('warning', t('tui.messages.advisorTimedOut'))}${modelText}${chip}`;
    }
    if (result.output === ADVISOR_OVERFLOW_TEXT) {
      return `${bullet}${currentTheme.boldFg('error', t('tui.messages.advisorOverflow'))}${modelText}${chip}`;
    }
    if (result.output === ADVISOR_UNAVAILABLE_TEXT) {
      return `${bullet}${currentTheme.boldFg('error', t('tui.messages.advisorUnavailable'))}${modelText}${chip}`;
    }
    return `${bullet}${currentTheme.boldFg('error', t('tui.messages.advisorFailed'))}${modelText}${chip}`;
  }
  if (result.output === ADVISOR_STEERED_TEXT) {
    return `${bullet}${currentTheme.boldFg('primary', t('tui.messages.advisorConsulted'))}${modelText}${currentTheme.dimFg('textDim', t('tui.messages.advisorSteeredSuffix'))}${chip}`;
  }
  if (result.output.includes(ADVISOR_TRUNCATED_NOTE)) {
    return `${bullet}${currentTheme.boldFg('primary', t('tui.messages.advisorConsulted'))}${modelText}${currentTheme.dimFg('textDim', t('tui.messages.advisorTruncatedSuffix'))}${chip}`;
  }
  return `${bullet}${currentTheme.boldFg('primary', t('tui.messages.advisorConsulted'))}${modelText}${chip}`;
}
