import { Text, type Component } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { currentTheme } from '#/tui/theme';

import { truncateOneLine } from '../truncated-header-line';
import { SPEC_VERIFICATION_FAILED_OUTPUT_PREFIX } from './protocol-anchors';
import { renderTruncated } from './truncated';
import type { ResultRenderer } from './types';

const MAX_ITEMS = 5;

export const specSubmitResultRenderer: ResultRenderer = (toolCall, result, ctx) => {
  const output = result.output ?? '';
  if (!output || ctx.expanded) return renderTruncated(toolCall, result, ctx);
  if (!result.is_error) {
    return [new Text(currentTheme.dim(`  ${t('tui.messages.toolCall.specVerifyPassed')}`), 0, 0)];
  }
  const lines = output.split('\n');
  const headline = lines.find((line) => line.trim().length > 0) ?? '';
  const iteration = headline.startsWith(`${SPEC_VERIFICATION_FAILED_OUTPUT_PREFIX} (round `);
  const reason = headline.startsWith(SPEC_VERIFICATION_FAILED_OUTPUT_PREFIX)
    ? headline.slice(SPEC_VERIFICATION_FAILED_OUTPUT_PREFIX.length).replace(/^[:：]\s*/, '').trim()
    : headline.trim();
  const title = t('tui.messages.toolCall.specVerifyFailed');
  const headlineText = iteration
    ? truncateOneLine(headline, 160)
    : reason.length > 0
      ? `${title}: ${truncateOneLine(reason, 120)}`
      : title;
  const components: Component[] = [
    new Text(currentTheme.fg(iteration ? 'warning' : 'error', `  ${headlineText}`), 0, 0),
  ];
  const items = lines.filter((line) => line.startsWith('- ')).slice(0, MAX_ITEMS);
  for (const item of items) {
    components.push(new Text(currentTheme.dim(`  ${truncateOneLine(item, 160)}`), 0, 0));
  }
  if (items.length === 0) {
    const second = lines.slice(1).find((line) => line.trim().length > 0);
    if (second !== undefined) {
      components.push(new Text(currentTheme.dim(`  ${truncateOneLine(second, 160)}`), 0, 0));
    }
  }
  return components;
};
