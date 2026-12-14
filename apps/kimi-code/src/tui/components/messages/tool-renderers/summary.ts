/**
 * Summary-style renderers — produce an inline glance for tools whose raw
 * output is high-volume but low-information (Grep, Glob). The numeric
 * summary (line counts, sizes) lives in the header chip (see chip.ts); the
 * glance is the collapsed card's outcome row, and the raw output only
 * appears when the global expand toggle is on.
 *
 * Errors always fall through to the truncated renderer so the user
 * sees the actual error message, not a synthetic summary.
 */

import type { Component } from '@moonshot-ai/pi-tui';
import { Text } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { OUTCOME_GLANCE_SAMPLES, OUTCOME_ROW_INDENT } from '#/tui/constant/rendering';
import { currentTheme } from '#/tui/theme';
import { shouldRenderToolResultsAsMarkdown } from '#/tui/utils/markdown-options';

import { CappedMarkdownComponent } from './capped-markdown';
import { parseGlobOutput, parseGrepOutput, searchNoticeOnly } from './grep-output';
import { outcomeRow, outcomeRows } from './outcome';
import { renderTruncated } from './truncated';
import { isSpilledToolOutput, CardOnly, type ResultRenderer } from './types';

interface Glance {
  readonly samples: string;
  readonly moreCount: number;
}

// `'fallback'` hands the result to the generic renderer: a search the tool cut
// short before any row is only its notice, which beats an exact-looking
// empty glance.
type GlanceFn = (
  toolCall: Parameters<ResultRenderer>[0],
  result: Parameters<ResultRenderer>[1],
) => Glance | null | 'fallback';

function withGlance(
  glance: GlanceFn | null,
  options?: { readonly markdownExpanded?: boolean },
): ResultRenderer {
  return (toolCall, result, ctx) => {
    // A spilled result is the truncation envelope, not data: its first line
    // tells the user the output was saved to a file.
    if (result.is_error || isSpilledToolOutput(result.output)) {
      return renderTruncated(toolCall, result, ctx);
    }

    const out: Component[] = [];
    // Collapsed: the glance is the card's outcome row — path samples in the
    // flexible middle and the "+N more" count in the fixed tail, so a width
    // cut drops samples, never the count. Expanded: one joined line above
    // the raw output.
    if (glance !== null) {
      const parts = glance(toolCall, result);
      if (parts === 'fallback') return renderTruncated(toolCall, result, ctx);
      if (parts !== null) {
        const tail =
          parts.moreCount > 0
            ? `, +${String(parts.moreCount)} ${t('tui.statusMessages.more')}`
            : '';
        out.push(
          ctx.expanded
            ? new CardOnly(new Text(currentTheme.dim(`${parts.samples}${tail}`), 2, 0))
            : outcomeRow(OUTCOME_ROW_INDENT, parts.samples, tail),
        );
      }
    }
    if (ctx.expanded && result.output.length > 0) {
      if (options?.markdownExpanded === true && shouldRenderToolResultsAsMarkdown()) {
        out.push(new CappedMarkdownComponent(result.output, Number.MAX_SAFE_INTEGER));
      } else {
        out.push(new Text(currentTheme.dim(result.output), 4, 0));
      }
    }
    return out;
  };
}

export const proseSummary: ResultRenderer = (toolCall, result, ctx) => {
  if (
    result.is_error !== true &&
    ctx.expanded &&
    result.output.length > 0 &&
    !isSpilledToolOutput(result.output) &&
    shouldRenderToolResultsAsMarkdown()
  ) {
    return [new CappedMarkdownComponent(result.output, Number.MAX_SAFE_INTEGER)];
  }
  return renderTruncated(toolCall, result, ctx);
};

function sampleList(labels: readonly string[], total = labels.length): Glance | null {
  if (labels.length === 0) return null;
  const samples = labels.slice(0, OUTCOME_GLANCE_SAMPLES);
  return { samples: samples.join(', '), moreCount: total - samples.length };
}

// Path samples in the shape the mode returns — `path`, `path:line` (the
// matched text is dropped), or `path:count` — with the tool's notices left
// out. A paginated result counts "+N more" against the tool-reported total,
// not just the page.
const grepGlance: GlanceFn = (toolCall, result) => {
  if (searchNoticeOnly(toolCall, result.output)) return 'fallback';
  const stats = parseGrepOutput(toolCall, result.output);
  const labels = stats.entries.map((entry) => entry.label);
  return sampleList(labels, Math.max(labels.length, stats.total));
};

const globGlance: GlanceFn = (toolCall, result) => {
  if (searchNoticeOnly(toolCall, result.output)) return 'fallback';
  return sampleList(parseGlobOutput(result.output).entries);
};

// ── Exports ──────────────────────────────────────────────────────────

// Tools whose chip already conveys everything — the body is empty in
// the collapsed state and only the raw output appears when expanded.
export const readSummary: ResultRenderer = withGlance(null);
export const fetchSummary: ResultRenderer = withGlance(null, { markdownExpanded: true });
export const webSearchSummary: ResultRenderer = withGlance(null);
export const thinkSummary: ResultRenderer = withGlance(null, { markdownExpanded: true });

// Edit and Write acknowledge success with one line the card already tells
// (`Replaced N occurrences in path`, `Wrote N bytes to path`): the header
// carries the path, the chip the size, and the call preview the change. Any
// other successful output (`No changes to make…`) is worth a row, shown the
// same way in both states so ctrl+o has nothing to add.
const FILE_CHANGE_ACK = /^(?:Replaced \d+ occurrences? in |(?:Wrote|Appended) \d+ bytes to )/;
export const fileChangeSummary: ResultRenderer = (toolCall, result, ctx) => {
  if (result.is_error) return renderTruncated(toolCall, result, ctx);
  if (FILE_CHANGE_ACK.test(result.output)) return [];
  return outcomeRows(result.output, 'first');
};

// Tools that benefit from inline path samples below the chip.
export const grepSummary: ResultRenderer = withGlance(grepGlance);
export const globSummary: ResultRenderer = withGlance(globGlance);

// ── GitHub read tools ──────────────────────────────────────────────────
// Engine outputs (github-shape.ts) are line-oriented: a JSON header line
// (`{items,total?}` for lists/searches/wrapped lists, `{entries,shown}` for
// the tree) followed by one projected JSON object per line; a single
// projected or raw JSON object; a file header + `---` + decoded text (or a
// header-only JSON for directories' siblings/binary files); or plain diff
// text. Every form may carry a trailing rate-limit notice line.

const GITHUB_RATE_NOTICE = '(GitHub rate limit remaining:';

function stripGitHubRateNotice(output: string): string {
  const lines = output.split('\n');
  while (lines.length > 0) {
    const last = lines[lines.length - 1] ?? '';
    if (last.trim().length === 0 || last.startsWith(GITHUB_RATE_NOTICE)) {
      lines.pop();
      continue;
    }
    break;
  }
  return lines.join('\n');
}

function parseJsonRecord(text: string): Record<string, unknown> | undefined {
  try {
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)) {
      return parsed as Record<string, unknown>;
    }
  } catch {
    return undefined;
  }
  return undefined;
}

function strField(record: Record<string, unknown>, key: string): string | undefined {
  const value = record[key];
  return typeof value === 'string' && value.length > 0 ? value : undefined;
}

function numField(record: Record<string, unknown>, key: string): number | undefined {
  const value = record[key];
  return typeof value === 'number' ? value : undefined;
}

function firstLineCapped(text: string, max: number): string {
  const line = text.split('\n')[0] ?? '';
  return line.length > max ? `${line.slice(0, max)}…` : line;
}

// Field precedence follows the github-shape.ts projectors: issue/PR
// (number+title, repo-prefixed for issue search), repo search (full_name),
// release (tag, projected from tag_name), PR file (filename), commit
// (short sha + message), comment (user + body), code search (repo:path),
// tree entry / file header (path), branch/run/job/check run/file listing
// (name), then raw-object identity fields (login/ref).
function gitHubSample(record: Record<string, unknown>): string | undefined {
  const number = numField(record, 'number');
  const title = strField(record, 'title');
  if (number !== undefined && title !== undefined) {
    const repo = strField(record, 'repo');
    return `${repo !== undefined ? `${repo} ` : ''}#${number} ${firstLineCapped(title, 80)}`;
  }
  const fullName = strField(record, 'full_name');
  if (fullName !== undefined) return fullName;
  const tag = strField(record, 'tag');
  if (tag !== undefined) return tag;
  const filename = strField(record, 'filename');
  if (filename !== undefined) return filename;
  const sha = strField(record, 'sha');
  const message = strField(record, 'message');
  if (sha !== undefined && message !== undefined) {
    return `${sha.slice(0, 7)} ${firstLineCapped(message, 60)}`;
  }
  const user = strField(record, 'user');
  const body = strField(record, 'body');
  if (user !== undefined && body !== undefined) return `${user}: ${firstLineCapped(body, 60)}`;
  const path = strField(record, 'path');
  const repo = strField(record, 'repo');
  if (path !== undefined && repo !== undefined) return `${repo}:${path}`;
  if (path !== undefined) return path;
  const name = strField(record, 'name');
  if (name !== undefined) return name;
  const login = strField(record, 'login');
  if (login !== undefined) return login;
  const ref = strField(record, 'ref');
  if (ref !== undefined) return ref;
  return title;
}

function gitHubListGlance(
  lines: readonly string[],
  header: Record<string, unknown>,
): Glance | 'fallback' {
  const total = numField(header, 'total') ?? numField(header, 'items') ?? numField(header, 'entries');
  const samples: string[] = [];
  for (const line of lines) {
    const record = parseJsonRecord(line);
    if (record === undefined) continue;
    const sample = gitHubSample(record);
    if (sample !== undefined) samples.push(sample);
  }
  if (samples.length === 0) return 'fallback';
  return sampleList(samples, total ?? samples.length) ?? 'fallback';
}

const githubGlance: GlanceFn = (toolCall, result) => {
  const text = stripGitHubRateNotice(result.output);
  const lines = text.split('\n').filter((line) => line.length > 0);
  if (lines.length === 0) return 'fallback';
  if (toolCall.name === 'GitHubGetPRDiff') {
    const paths = lines
      .filter((line) => line.startsWith('diff --git '))
      .map((line) => /^diff --git a\/.+ b\/(.+)$/.exec(line)?.[1] ?? line);
    return paths.length === 0 ? 'fallback' : (sampleList(paths) ?? 'fallback');
  }
  const [first, second] = lines;
  const header = first !== undefined ? parseJsonRecord(first) : undefined;
  if (second === '---') {
    const path = header !== undefined ? strField(header, 'path') : undefined;
    return path !== undefined ? (sampleList([path]) ?? 'fallback') : 'fallback';
  }
  if (
    header !== undefined &&
    (numField(header, 'items') !== undefined || numField(header, 'entries') !== undefined)
  ) {
    return gitHubListGlance(lines.slice(1), header);
  }
  const record = parseJsonRecord(text);
  if (record === undefined) return 'fallback';
  let sample = gitHubSample(record);
  if (sample !== undefined && record['binary'] === true) {
    const path = strField(record, 'path');
    if (path !== undefined) sample = `${path} (binary)`;
  }
  return sample !== undefined ? (sampleList([sample]) ?? 'fallback') : 'fallback';
};

export const githubSummary: ResultRenderer = withGlance(githubGlance);
