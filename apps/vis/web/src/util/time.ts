import { t } from '../i18n';
import type { AgentRecord } from '../types';

export function parseTimestamp(value: string | number | undefined): number | null {
  if (value === undefined || value === '') return null;
  if (typeof value === 'number') return Number.isFinite(value) ? value : null;
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/** Epoch-ms timestamp carried by a wire record, or `undefined` when its kind
 *  has none. `AgentRecord` is a union whose members do not all declare
 *  `time` (the fork-only `context.replace_tool_result` legacy record omits
 *  it), so callers cannot read `record.time` directly. */
export function recordTime(record: AgentRecord): number | undefined {
  return 'time' in record ? record.time : undefined;
}

/** Format an epoch-ms timestamp as a short relative string ("2m ago", "3h ago"). */
export function formatRelativeTime(epochMs: number): string {
  if (!epochMs || !Number.isFinite(epochMs)) return '—';
  const diff = Date.now() - epochMs;
  if (diff < 0) return t('time.justNow');
  const s = Math.floor(diff / 1000);
  if (s < 60) return t('time.secondsAgo', { count: s });
  const m = Math.floor(s / 60);
  if (m < 60) return t('time.minutesAgo', { count: m });
  const h = Math.floor(m / 60);
  if (h < 24) return t('time.hoursAgo', { count: h });
  const d = Math.floor(h / 24);
  if (d < 30) return t('time.daysAgo', { count: d });
  const mo = Math.floor(d / 30);
  if (mo < 12) return t('time.monthsAgo', { count: mo });
  return t('time.yearsAgo', { count: Math.floor(mo / 12) });
}

/** Format an epoch-ms timestamp as ISO-ish local time (YYYY-MM-DD HH:MM:SS). */
export function formatAbsoluteTime(epochMs: number): string {
  if (!epochMs || !Number.isFinite(epochMs)) return '—';
  const d = new Date(epochMs);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** Format an epoch-ms timestamp as HH:MM:SS (wall clock). */
export function formatWallClock(epochMs: number): string {
  if (!epochMs || !Number.isFinite(epochMs)) return '--:--:--';
  const d = new Date(epochMs);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** Format a duration in ms as a compact human string (e.g. "840ms", "2.4s", "1m03s"). */
export function formatDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return '—';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  if (ms < 60000) return `${(ms / 1000).toFixed(1)}s`;
  const m = Math.floor(ms / 60000);
  const s = Math.floor((ms % 60000) / 1000);
  return `${m}m${String(s).padStart(2, '0')}s`;
}

/** Format a token count compactly (e.g. "512", "12.4k", "1.20M"). */
export function formatTokens(n: number | null | undefined): string {
  if (n === null || n === undefined || !Number.isFinite(n)) return '—';
  if (n < 1000) return String(n);
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`;
  return `${(n / 1_000_000).toFixed(2)}M`;
}
