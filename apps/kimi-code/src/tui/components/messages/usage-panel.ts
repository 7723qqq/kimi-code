/**
 * UsagePanelComponent — wraps pre-coloured `/usage` lines in the shared
 * panel frame with a left indent, so every command-triggered panel (usage,
 * status, MCP, plugins, goal) renders the same box language.
 */

import { formatDuration } from '@moonshot-ai/kimi-code-account';
import type { SessionUsage, TokenUsage } from '@moonshot-ai/kimi-code-sdk';
import type { Component } from '@moonshot-ai/pi-tui';
import { visibleWidth } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { renderPanelFrame } from '#/tui/components/chrome/panel-frame';
import { currentTheme } from '#/tui/theme';
import { sanitizeShellOutput } from '#/tui/utils/shell-output';
import type { ColorToken } from '#/tui/theme';
import { isRenderCacheEnabled } from '#/tui/utils/render-cache';
import {
  formatTokenCount,
  ratioSeverity,
  renderProgressBar,
  safeUsageRatio,
  usagePercent,
  type QuotaUsageRow,
} from '#/utils/usage/usage-format';

type Colorize = (text: string) => string;

/**
 * Collapse a (possibly multi-line) message into a single line. The panels in
 * this family render each returned string as exactly one boxed row, so an
 * embedded newline would drop the trailing text to column 0 and punch through
 * the rounded border. Folding every run of whitespace to a single space keeps
 * the text on one row, which the panel then truncates to the available width.
 */
export function foldToSingleLine(text: string): string {
  return sanitizeShellOutput(text).trim().replaceAll(/\s+/g, ' ');
}

/** Pad `text` to `width` visible columns (CJK-safe, unlike `padEnd`). */
function padEndVisible(text: string, width: number): string {
  return text + ' '.repeat(Math.max(0, width - visibleWidth(text)));
}

export function usageRowResetHint(row: QuotaUsageRow, nowMs: number = Date.now()): string | undefined {
  const resetAt = row.resetAt;
  if (resetAt === undefined) return undefined;
  const parsed = Date.parse(resetAt);
  if (!Number.isFinite(parsed)) return undefined;
  const diffSec = Math.floor((parsed - nowMs) / 1000);
  if (diffSec <= 0) return t('tui.messages.usagePanel.reset');
  return t('tui.messages.usagePanel.resetsIn', { duration: formatDuration(diffSec) });
}

export interface BoosterWalletInfo {
  readonly balanceCents: number;
  readonly totalCents: number;
  readonly monthlyChargeLimitEnabled: boolean;
  readonly monthlyChargeLimitCents: number;
  readonly monthlyUsedCents: number;
  readonly currency: string;
}

export interface ManagedUsageReport {
  readonly rows: readonly QuotaUsageRow[];
  readonly extraUsage?: BoosterWalletInfo | null;
}

export interface UsageReportOptions {
  readonly sessionUsage?: SessionUsage;
  readonly sessionUsageError?: string;
  readonly contextUsage: number;
  readonly contextTokens: number;
  readonly maxContextTokens: number;
  readonly managedUsage?: ManagedUsageReport;
  readonly managedUsageError?: string;
  /** Wall clock in epoch ms for the reset hints; defaults to `Date.now()`. */
  readonly nowMs?: number;
}

export interface ManagedUsageReportLineOptions {
  readonly managedUsage?: ManagedUsageReport;
  readonly managedUsageError?: string;
  /** Wall clock in epoch ms for the reset hints; defaults to `Date.now()`. */
  readonly nowMs?: number;
}

function usageNumber(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0;
}

function usageInputTotal(usage: TokenUsage): number {
  return (
    usageNumber(usage.inputOther) +
    usageNumber(usage.inputCacheRead) +
    usageNumber(usage.inputCacheCreation)
  );
}

export interface SessionUsageRow {
  readonly label: string;
  readonly input: number;
  readonly output: number;
}

export function sessionUsageRows(usage: SessionUsage | undefined): SessionUsageRow[] {
  const byModel = (usage as { readonly byModel?: Record<string, TokenUsage> } | undefined)
    ?.byModel;
  const rows = Object.entries(byModel ?? {}).map(([label, row]) => ({
    label,
    input: usageInputTotal(row),
    output: usageNumber(row.output),
  }));
  if (rows.length > 1) {
    rows.push({
      label: 'total',
      input: rows.reduce((sum, row) => sum + row.input, 0),
      output: rows.reduce((sum, row) => sum + row.output, 0),
    });
  }
  return rows;
}

function buildSessionUsageSection(
  usage: SessionUsage | undefined,
  error: string | undefined,
  value: Colorize,
  muted: Colorize,
  errorStyle: Colorize,
): string[] {
  if (error !== undefined) return [errorStyle(`  ${foldToSingleLine(error)}`)];
  const byModel = (usage as { readonly byModel?: Record<string, TokenUsage> } | undefined)?.byModel;
  const entries = Object.entries(byModel ?? {});
  if (entries.length === 0) return [muted(`  ${t('tui.messages.usagePanel.noTokenUsage')}`)];

  const lines: string[] = [];
  let totalInput = 0;
  let totalOutput = 0;
  for (const [model, row] of entries) {
    const input = usageInputTotal(row);
    const output = usageNumber(row.output);
    totalInput += input;
    totalOutput += output;
    lines.push(
      `  ${muted(model)}  ${t('tui.messages.usagePanel.input')} ${value(formatTokenCount(input))}  ${t('tui.messages.usagePanel.output')} ${value(
        formatTokenCount(output),
      )}  ${t('tui.messages.usagePanel.total')} ${value(formatTokenCount(input + output))}`,
    );
  }
  if (entries.length > 1) {
    lines.push(
      `  ${muted(t('tui.messages.usagePanel.total'))}  ${t('tui.messages.usagePanel.input')} ${value(formatTokenCount(totalInput))}  ${t('tui.messages.usagePanel.output')} ${value(
        formatTokenCount(totalOutput),
      )}  ${t('tui.messages.usagePanel.total')} ${value(formatTokenCount(totalInput + totalOutput))}`,
    );
  }
  return lines;
}

function buildManagedUsageSection(
  usage: ManagedUsageReport | undefined,
  error: string | undefined,
  accent: Colorize,
  value: Colorize,
  muted: Colorize,
  errorStyle: Colorize,
  nowMs: number,
): string[] {
  if (error !== undefined)
    return [
      accent(t('tui.messages.usagePanel.planUsage')),
      errorStyle(`  ${foldToSingleLine(error)}`),
    ];
  if (usage === undefined) return [];
  const { rows } = usage;
  if (rows.length === 0) {
    return [
      accent(t('tui.messages.usagePanel.planUsage')),
      muted(`  ${t('tui.messages.usagePanel.noUsageData')}`),
    ];
  }

  const labels = rows.map((r) => r.name);
  const labelWidth = Math.max(10, ...labels.map((l) => visibleWidth(l)));
  const rowRatio = (r: QuotaUsageRow): number => safeUsageRatio(r.usedRatio);
  const pctOf = (r: QuotaUsageRow): string => `${Math.round(rowRatio(r) * 100)}% used`;
  const pctWidth = Math.max(...rows.map((r) => visibleWidth(pctOf(r))));

  const out: string[] = [accent(t('tui.messages.usagePanel.planUsage'))];
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i]!;
    const ratioUsed = rowRatio(row);
    const bar = renderProgressBar(ratioUsed, 20);
    const pct = pctOf(row);
    const barColoured = currentTheme.fg(severityColor(ratioSeverity(ratioUsed)), bar);
    const label = padEndVisible(labels[i]!, labelWidth);
    const resetHint = usageRowResetHint(row, nowMs);
    const resetStr = resetHint !== undefined ? `  ${muted(resetHint)}` : '';
    out.push(
      `  ${muted(label)}  ${barColoured}  ${value(padEndVisible(pct, pctWidth))}${resetStr}`,
    );
    const breakdown = row.breakdown;
    if (breakdown !== undefined) {
      const kimi = Math.round(safeUsageRatio(breakdown.kimiRatio) * 100);
      const code = Math.round(safeUsageRatio(breakdown.codeRatio) * 100);
      out.push(
        `  ${' '.repeat(labelWidth)}  ${muted(`kimi ${String(kimi)}% · code ${String(code)}%`)}`,
      );
    }
  }
  return out;
}

export function severityColor(sev: 'ok' | 'warn' | 'danger'): 'success' | 'warning' | 'error' {
  return sev === 'danger' ? 'error' : sev === 'warn' ? 'warning' : 'success';
}

function currencySymbol(currency: string): string {
  switch (currency.toUpperCase()) {
    case 'CNY':
      return '¥';
    case 'USD':
      return '$';
    default:
      return '';
  }
}

interface CurrencyParts {
  readonly symbol: string;
  readonly number: string;
}

function formatCurrencyParts(cents: number, currency: string): CurrencyParts {
  const symbol = currencySymbol(currency);
  const main = cents / 100;
  const formatted = main.toFixed(2);
  return symbol.length > 0
    ? { symbol, number: formatted }
    : { symbol: '', number: `${formatted} ${currency}` };
}

export interface ExtraUsageRows {
  readonly limitRatio?: number;
  readonly rows: readonly { readonly label: string; readonly cell: string }[];
}

export function extraUsageRows(extraUsage: BoosterWalletInfo): ExtraUsageRows {
  const hasMonthlyLimit =
    extraUsage.monthlyChargeLimitEnabled && extraUsage.monthlyChargeLimitCents > 0;

  const balance = formatCurrencyParts(extraUsage.balanceCents, extraUsage.currency);
  const used = formatCurrencyParts(extraUsage.monthlyUsedCents, extraUsage.currency);
  const rows: Array<{ label: string; symbol: string; number: string }> = [];
  let limitRatio: number | undefined;

  if (hasMonthlyLimit) {
    limitRatio = Math.max(
      0,
      Math.min(extraUsage.monthlyUsedCents / extraUsage.monthlyChargeLimitCents, 1),
    );
    const limit = formatCurrencyParts(extraUsage.monthlyChargeLimitCents, extraUsage.currency);
    rows.push({ label: t('tui.messages.usagePanel.usedThisMonth'), ...used });
    rows.push({ label: t('tui.messages.usagePanel.monthlyLimit'), ...limit });
    rows.push({ label: t('tui.messages.usagePanel.balance'), ...balance });
  } else {
    rows.push({ label: t('tui.messages.usagePanel.usedThisMonth'), ...used });
    rows.push({
      label: t('tui.messages.usagePanel.monthlyLimit'),
      symbol: '',
      number: t('tui.messages.usagePanel.unlimited'),
    });
    rows.push({ label: t('tui.messages.usagePanel.balance'), ...balance });
  }

  const numberWidth = Math.max(
    0,
    ...rows.filter((r) => r.symbol.length > 0).map((r) => visibleWidth(r.number)),
  );
  return {
    limitRatio,
    rows: rows.map(({ label, symbol, number }) => ({
      label,
      cell: symbol.length > 0 ? symbol + number.padStart(numberWidth, ' ') : number,
    })),
  };
}

export function buildExtraUsageSection(
  extraUsage: BoosterWalletInfo | undefined | null,
  accent: Colorize,
  value: Colorize,
  muted: Colorize,
): string[] {
  if (extraUsage === undefined || extraUsage === null) return [];
  const { limitRatio, rows } = extraUsageRows(extraUsage);
  const labelWidth = Math.max(...rows.map((r) => visibleWidth(r.label)));
  const lines: string[] = [accent(t('tui.messages.usagePanel.extraUsage'))];
  if (limitRatio !== undefined) {
    const bar = renderProgressBar(limitRatio, 20);
    lines.push(`  ${currentTheme.fg(severityColor(ratioSeverity(limitRatio)), bar)}`);
  }
  for (const r of rows) lines.push(`  ${muted(padEndVisible(r.label, labelWidth))}  ${value(r.cell)}`);
  return lines;
}

export function buildManagedUsageReportLines(options: ManagedUsageReportLineOptions): string[] {
  const accent = (text: string) => currentTheme.boldFg('primary', text);
  const value = (text: string) => currentTheme.fg('text', text);
  const muted = (text: string) => currentTheme.fg('textDim', text);
  const errorStyle = (text: string) => currentTheme.fg('error', text);

  return buildManagedUsageSection(
    options.managedUsage,
    options.managedUsageError,
    accent,
    value,
    muted,
    errorStyle,
    options.nowMs ?? Date.now(),
  );
}

export function buildUsageReportLines(options: UsageReportOptions): string[] {
  const accent = (text: string) => currentTheme.boldFg('primary', text);
  const value = (text: string) => currentTheme.fg('text', text);
  const muted = (text: string) => currentTheme.fg('textDim', text);
  const errorStyle = (text: string) => currentTheme.fg('error', text);

  const lines: string[] = [
    accent(t('tui.messages.usagePanel.sessionUsage')),
    ...buildSessionUsageSection(
      options.sessionUsage,
      options.sessionUsageError,
      value,
      muted,
      errorStyle,
    ),
  ];

  if (options.maxContextTokens > 0) {
    const ratio = safeUsageRatio(options.contextUsage);
    const bar = renderProgressBar(ratio, 20);
    const pct = `${String(usagePercent(options.contextTokens, options.maxContextTokens))}%`;
    const barColoured = currentTheme.fg(severityColor(ratioSeverity(ratio)), bar);
    lines.push('');
    lines.push(accent(t('tui.messages.usagePanel.contextWindow')));
    lines.push(
      `  ${barColoured}  ${value(pct.padStart(6, ' '))}  ` +
        muted(
          `(${formatTokenCount(options.contextTokens)} / ${formatTokenCount(
            options.maxContextTokens,
          )})`,
        ),
    );
  }

  const managedSection = buildManagedUsageReportLines({
    managedUsage: options.managedUsage,
    managedUsageError: options.managedUsageError,
    nowMs: options.nowMs,
  });
  if (managedSection.length > 0) {
    lines.push('');
    lines.push(...managedSection);
  }

  const extraSection = buildExtraUsageSection(
    options.managedUsage?.extraUsage,
    accent,
    value,
    muted,
  );
  if (extraSection.length > 0) {
    lines.push('');
    lines.push(...extraSection);
  }

  return lines;
}

export class UsagePanelComponent implements Component {
  /** Cached coloured lines; rebuilt from `buildLines` on every invalidate. */
  private lines: readonly string[];
  /** Rendered box, memoized per width; only `invalidate` repaints the body. */
  private renderCache: { width: number; lines: string[] } | undefined;

  constructor(
    private readonly buildLines: () => readonly string[],
    private readonly borderToken: ColorToken,
    private readonly title: string = t('tui.messages.usagePanel.title'),
  ) {
    this.lines = buildLines();
  }

  invalidate(): void {
    // Report bodies embed palette colours, so a theme switch must re-run the
    // builder to repaint the cached lines (the data itself is captured).
    this.lines = this.buildLines();
    this.renderCache = undefined;
  }

  render(width: number): string[] {
    const safeWidth = Math.max(0, width);
    if (safeWidth <= 0) return [''];

    if (
      isRenderCacheEnabled() &&
      this.renderCache !== undefined &&
      this.renderCache.width === safeWidth
    ) {
      return this.renderCache.lines;
    }

    const paint = (s: string): string => currentTheme.fg(this.borderToken, s);
    const rendered = renderPanelFrame({
      title: this.title,
      body: this.lines,
      width: safeWidth,
      // One paint for border and title: the SGR structure of the emitted box
      // must stay exactly as it was before the frame was shared.
      paint,
      titlePaint: paint,
    });
    if (isRenderCacheEnabled()) this.renderCache = { width: safeWidth, lines: rendered };
    return rendered;
  }
}
