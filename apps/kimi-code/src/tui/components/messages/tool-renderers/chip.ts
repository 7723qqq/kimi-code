/**
 * Header chip providers — produce a short "stat" suffix appended to the
 * tool call header once a result has arrived. Chips own the *numeric*
 * summary (line counts, exit codes, byte sizes), so summary renderers
 * below don't repeat them.
 *
 * A chip returning `''` is suppressed; tools without an entry in the
 * registry get no chip at all.
 */

import { t } from '#/i18n';
import { computeDiffLines } from '#/tui/components/media/diff-preview';
import { OUTCOME_MAX_LINES } from '#/tui/constant/rendering';
import type { ToolCallBlockData, ToolResultBlockData } from '#/tui/types';
import { formatBytes } from '#/tui/utils/format-bytes';

import { formatGoalElapsed } from '../goal-format';
import { goalStatusChip } from './goal';
import { parseGlobOutput, parseGrepOutput, searchNoticeOnly } from './grep-output';
import { readMediaChip } from './media';
import { nonEmptyLines } from './outcome';
import { isSpilledToolOutput, strArg, stripSpillPointer } from './types';
import { waitForChip } from './wait-for';

export type ChipProvider = (
  toolCall: ToolCallBlockData,
  result: ToolResultBlockData,
  elapsedMs?: number | undefined,
) => string;

// `partial` marks a lower bound (`12+ files`) when the tool reported an incomplete result set.
function pluralize(n: number, singular: string, plural?: string, partial = false): string {
  return t('tui.statusMessages.chipMatches', {
    count: `${String(n)}${partial ? '+' : ''}`,
    label: n === 1 ? singular : (plural ?? `${singular}s`),
  });
}

export interface EditStats {
  readonly added: number;
  readonly removed: number;
}

export interface WriteStats {
  readonly lines: number;
}

export function computeEditStats(args: Record<string, unknown>): EditStats {
  const oldStr = strArg(args, 'old_string');
  const newStr = strArg(args, 'new_string');
  if (oldStr.length === 0 && newStr.length === 0) return { added: 0, removed: 0 };
  const diff = computeDiffLines(oldStr, newStr);
  let added = 0;
  let removed = 0;
  for (const line of diff) {
    if (line.kind === 'add') added++;
    else if (line.kind === 'delete') removed++;
  }
  return { added, removed };
}

export function computeWriteStats(args: Record<string, unknown>): WriteStats {
  const content = strArg(args, 'content');
  const normalized = content.endsWith('\n') ? content.slice(0, -1) : content;
  const lines = normalized.length > 0 ? normalized.split('\n').length : 0;
  return { lines };
}

export function formatEditChip(stats: EditStats): string {
  const parts: string[] = [];
  if (stats.added > 0) parts.push(`+${String(stats.added)}`);
  if (stats.removed > 0) parts.push(`-${String(stats.removed)}`);
  return parts.join(' ');
}

export function formatWriteChip(stats: WriteStats): string {
  return pluralize(stats.lines, 'line');
}

const editChip: ChipProvider = (toolCall) => {
  const stats = computeEditStats(toolCall.args);
  if (stats.added === 0 && stats.removed === 0) return '';
  return formatEditChip(stats);
};

const writeChip: ChipProvider = (toolCall) => formatWriteChip(computeWriteStats(toolCall.args));

const readChip: ChipProvider = (_toolCall, result) =>
  pluralize(nonEmptyLines(result.output).length, 'line');

const readOutputChip: ChipProvider = (toolCall, result) =>
  readMediaChip(toolCall, result) || readChip(toolCall, result);

// A collapsed Bash card shows its output whole when it fits the outcome
// rows; once one line stands in for the rest, the chip counts the hidden
// lines, not the total. A failed command keeps its multi-line preview, whose
// own trailer already counts what is left, so the chip stays out of its way.
const bashChip: ChipProvider = (_toolCall, result) => {
  if (result.is_error === true) return '';
  // Counted the way the outcome rows are, so whitespace-only rows neither
  // count as hidden nor leave the chip claiming more than the card holds.
  const lines = nonEmptyLines(result.output).length;
  return lines <= OUTCOME_MAX_LINES
    ? ''
    : pluralize(
        lines - 1,
        t('tui.statusMessages.chipMoreLine_one'),
        t('tui.statusMessages.chipMoreLine_other'),
      );
};

// Grep's default mode lists files, so the chip counts what the mode
// returns: files, or matches and the files they fall in. Unnumbered content
// with context flags mixes match and context rows, so only the file count
// is exact there.
const grepChip: ChipProvider = (toolCall, result) => {
  // A notice-only result (cut short, or only filtered sensitive files) is not
  // an empty search; the glance shows the notice and the chip stays out of
  // its way. A paginated count-mode page past the last row still carries
  // the totals, so the emptiness check reads the summary-backed file count.
  if (searchNoticeOnly(toolCall, result.output)) return '';
  const stats = parseGrepOutput(toolCall, result.output);
  if (stats.files === 0) return t('tui.statusMessages.chipNoMatches');
  if (stats.mode === 'files_with_matches') {
    return pluralize(stats.files, 'file', undefined, stats.partial);
  }
  if (stats.matches === null) return pluralize(stats.files, 'file', undefined, stats.partial);
  const matches = pluralize(stats.matches, 'match', 'matches', stats.partial);
  // A paginated content result only shows the files on its page.
  if (stats.filesPartial) return matches;
  return stats.files === 1
    ? t('tui.statusMessages.chipInOneFile', { matches })
    : `${matches} across ${pluralize(stats.files, 'file', undefined, stats.partial)}`;
};

const globChip: ChipProvider = (toolCall, result) => {
  if (searchNoticeOnly(toolCall, result.output)) return '';
  const { entries, partial } = parseGlobOutput(result.output);
  if (entries.length === 0) return t('tui.statusMessages.chipNoFiles');
  return pluralize(entries.length, 'file', undefined, partial);
};

const fetchChip: ChipProvider = (_toolCall, result) =>
  formatBytes(Buffer.byteLength(stripSpillPointer(result.output), 'utf8'));

const webSearchChip: ChipProvider = (_toolCall, result) => {
  const lines = result.output.split('\n').filter((l) => l.trim().length > 0);
  let count = 0;
  for (const line of lines) {
    if (/^\s*(\d+\.|[-*])\s+/.test(line)) count++;
  }
  if (count === 0)
    return lines.length === 0
      ? t('tui.statusMessages.chipNoResults')
      : t('tui.statusMessages.chipWebResult');
  return pluralize(count, 'result');
};

const goalStatusOutputChip: ChipProvider = (_toolCall, result) =>
  result.is_error ? '' : goalStatusChip(result.output);

const advisorChip: ChipProvider = (...args) => {
  const elapsedMs = args[2];
  return elapsedMs === undefined ? '' : formatGoalElapsed(elapsedMs);
};

const REGISTRY: Record<string, ChipProvider> = {
  Bash: bashChip,
  Edit: editChip,
  Write: writeChip,
  Read: readOutputChip,
  ReadMediaFile: readMediaChip,
  Grep: grepChip,
  Glob: globChip,
  FetchURL: fetchChip,
  WebSearch: webSearchChip,
  CreateGoal: goalStatusOutputChip,
  GetGoal: goalStatusOutputChip,
  WaitFor: waitForChip,
  advisor: advisorChip,
};

export function pickChip(toolName: string): ChipProvider | undefined {
  return REGISTRY[toolName];
}

/** The plain chip text for a finished result, for callers that style it themselves. */
export function chipText(
  toolCall: ToolCallBlockData,
  result: ToolResultBlockData,
  elapsedMs?: number | undefined,
): string {
  if (isSpilledToolOutput(result.output)) return '';
  return pickChip(toolCall.name)?.(toolCall, result, elapsedMs) ?? '';
}
