import { createHash } from 'node:crypto';

import { extractText, type Message } from '@moonshot-ai/core/llm/message';

import { createEditReceipt, createReadReceipt, createSearchReceipt } from './distiller';
import type { ReturnReceipt } from './types';

const READ_NAMES = new Set(['read', 'read_file', 'readfile', 'view_file', 'open_file']);
const EDIT_NAMES = new Set([
  'write',
  'write_file',
  'writefile',
  'edit',
  'edit_file',
  'editfile',
  'str_replace_file',
  'strreplacefile',
  'replace_in_file',
  'apply_patch',
  'multi_edit',
  'multiedit',
]);
const SEARCH_NAMES = new Set(['grep', 'glob', 'rg', 'search', 'find']);
const SHELL_NAMES = new Set(['bash', 'sh', 'shell', 'run_command', 'exec', 'pwsh', 'powershell', 'terminal']);

const MUTATING_SHELL_RE =
  /\b(?:git\s+(?:checkout|restore|reset|pull|merge|rebase|apply|cherry-pick|stash\s+pop)|sed\s+-i|perl\s+-pi|prettier\s+--write|eslint\s+--fix|gofmt\s+-w|cargo\s+fmt|mv\s+|rm\s+|cp\s+|touch\s+|mkdir\s+|python\d*\s+-c\s+.*write|node\s+-e\s+.*writeFile)/i;

function parseArgs(raw: string | null): Record<string, unknown> | undefined {
  if (raw === null || raw.trim().length === 0) return undefined;
  try {
    const parsed: unknown = JSON.parse(raw);
    return typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : undefined;
  } catch {
    return undefined;
  }
}

function pathFromArgs(args: Record<string, unknown> | undefined): string | undefined {
  if (args === undefined) return undefined;
  for (const key of ['path', 'file_path', 'filePath', 'target_file', 'targetFile', 'file']) {
    const v = args[key];
    if (typeof v === 'string' && v.trim().length > 0) return v.trim();
  }
  return undefined;
}

function numArg(args: Record<string, unknown> | undefined, keys: readonly string[]): number | undefined {
  if (args === undefined) return undefined;
  for (const k of keys) {
    const v = args[k];
    if (typeof v === 'number' && Number.isFinite(v)) return Math.floor(v);
  }
  return undefined;
}

function lineRangeFromArgs(
  args: Record<string, unknown> | undefined,
  content: string,
): readonly [number, number] | undefined {
  const start = numArg(args, ['start_line', 'startLine', 'StartLine', 'offset', 'line_offset']);
  const end = numArg(args, ['end_line', 'endLine', 'EndLine']);
  const limit = numArg(args, ['limit', 'n_lines', 'maxLines']);
  const lineCount = Math.max(1, content.split(/\r?\n/).length);
  if (start !== undefined && end !== undefined && end >= start) {
    return [Math.max(1, start), end];
  }
  if (start !== undefined && limit !== undefined && limit > 0) {
    const s = Math.max(1, start);
    return [s, s + limit - 1];
  }
  if (start !== undefined) {
    const s = Math.max(1, start);
    return [s, s + lineCount - 1];
  }
  return [1, lineCount];
}

function computeDiffStats(args: Record<string, unknown> | undefined): {
  readonly linesDelta: number;
  readonly diffStats: string;
} {
  if (args === undefined) return { linesDelta: 0, diffStats: '+0/-0' };
  const newVal =
    args['content'] ?? args['new_text'] ?? args['newText'] ?? args['new_string'] ?? args['newString'];
  const oldVal = args['old_text'] ?? args['oldText'] ?? args['old_string'] ?? args['oldString'];
  const newLines = typeof newVal === 'string' && newVal.length > 0 ? newVal.split(/\r?\n/).length : 0;
  const oldLines = typeof oldVal === 'string' && oldVal.length > 0 ? oldVal.split(/\r?\n/).length : 0;
  return {
    linesDelta: newLines - oldLines,
    diffStats: `+${newLines}/-${oldLines}`,
  };
}

export function canonicalSearchArgsKey(
  toolName: string,
  args: Record<string, unknown> | undefined,
  rawArgs: string | null,
  mutationEpoch: number,
): string {
  let canonical: string;
  if (args !== undefined) {
    const keys = Object.keys(args).toSorted();
    canonical = keys
      .map((k) => `${k}=${JSON.stringify(args[k])}`)
      .join('&');
  } else {
    canonical = (rawArgs ?? '').replaceAll(/\s+/g, ' ').trim();
  }
  const hash = createHash('sha256').update(canonical).digest('hex').slice(0, 12);
  return `${toolName.toLowerCase()}:${hash}:ep${mutationEpoch}`;
}

export function isMutatingShellCommand(command: string): boolean {
  if (command.trim().length === 0) return false;
  return MUTATING_SHELL_RE.test(command) || /(?:^|[^>&])>{1,2}\s*[^\s&|]+/.test(command);
}




export function computeSpillRecallRate(
  messages: readonly Message[],
  spilledPaths: ReadonlySet<string>,
): { readonly recalled: number; readonly totalSpilled: number; readonly rate: number } {
  const totalSpilled = spilledPaths.size;
  if (totalSpilled === 0) return { recalled: 0, totalSpilled: 0, rate: 0 };
  const normSpilled = new Set([...spilledPaths].map((p) => p.replaceAll('\\', '/').toLowerCase()));
  const hit = new Set<string>();
  for (const msg of messages) {
    if (msg.role !== 'assistant') continue;
    for (const call of msg.toolCalls) {
      const text = (call.arguments ?? '').replaceAll('\\', '/').toLowerCase();
      for (const sp of normSpilled) {
        if (text.includes(sp)) hit.add(sp);
      }
    }
  }
  return {
    recalled: hit.size,
    totalSpilled,
    rate: Number((hit.size / totalSpilled).toFixed(4)),
  };
}






export function collectReturnReceipts(
  messages: readonly Message[],
  options?: {
    readonly afterSeq?: number;
    readonly readToolNames?: ReadonlySet<string>;
    readonly editToolNames?: ReadonlySet<string>;
    readonly externalMutationCount?: number;
  },
): {
  readonly receipts: ReturnReceipt[];
  readonly lastSeq: number;
  readonly workspaceMutationEpoch: number;
} {
  const afterSeq = options?.afterSeq ?? 0;
  const readSet = options?.readToolNames ?? READ_NAMES;
  const editSet = options?.editToolNames ?? EDIT_NAMES;

  const callsById = new Map<
    string,
    {
      readonly seq: number;
      readonly nameLower: string;
      readonly toolName: string;
      readonly args: Record<string, unknown> | undefined;
      readonly rawArgs: string | null;
      readonly sig: string;
    }
  >();
  const readStepByPath = new Map<string, number>();
  const searchStepByCanonical = new Map<string, number>();
  const receipts: ReturnReceipt[] = [];
  let seq = 0;
  let workspaceMutationEpoch = options?.externalMutationCount ?? 0;

  for (const msg of messages) {
    if (msg.role === 'assistant') {
      for (const call of msg.toolCalls) {
        seq += 1;
        const nameLower = call.name.toLowerCase();
        const sig = `${nameLower}:${(call.arguments ?? '').replaceAll(/\s+/g, ' ').trim().slice(0, 140)}`;
        callsById.set(call.id, {
          seq,
          nameLower,
          toolName: call.name,
          args: parseArgs(call.arguments),
          rawArgs: call.arguments,
          sig,
        });
      }
      continue;
    }

    if (msg.role !== 'tool') continue;
    const meta = callsById.get(msg.toolCallId);
    if (meta === undefined) continue;
    const text = extractText(msg);
    const isError = msg.attributes?.isError === true;

    if (SHELL_NAMES.has(meta.nameLower) && !isError) {
      const cmd =
        typeof meta.args?.['command'] === 'string'
          ? meta.args['command']
          : typeof meta.args?.['cmd'] === 'string'
            ? meta.args['cmd']
            : typeof meta.args?.['CommandLine'] === 'string'
              ? meta.args['CommandLine']
              : '';
      if (isMutatingShellCommand(cmd)) {
        workspaceMutationEpoch += 1;
      }
      continue;
    }

    if (readSet.has(meta.nameLower)) {
      const path = pathFromArgs(meta.args);
      if (path !== undefined && !isError) {
        const norm = path.replaceAll('\\', '/').toLowerCase();
        if (meta.seq > afterSeq) {
          receipts.push(
            createReadReceipt({
              step: meta.seq,
              toolCallId: msg.toolCallId,
              path,
              content: text,
              lineRange: lineRangeFromArgs(meta.args, text),
            }),
          );
        }
        readStepByPath.set(norm, meta.seq);
      }
      continue;
    }

    if (editSet.has(meta.nameLower)) {
      const path = pathFromArgs(meta.args);
      if (!isError) workspaceMutationEpoch += 1;
      if (path !== undefined && meta.seq > afterSeq) {
        const norm = path.replaceAll('\\', '/').toLowerCase();
        const readStep = readStepByPath.get(norm);
        const errorSig = isError
          ? text.split(/\r?\n/).find((l) => l.trim().length > 0)?.trim().slice(0, 120)
          : undefined;
        const { linesDelta, diffStats } = computeDiffStats(meta.args);
        receipts.push(
          createEditReceipt({
            step: meta.seq,
            toolCallId: msg.toolCallId,
            path,
            linesDelta,
            diffStats,
            blindWrite: readStep === undefined,
            readReceiptStep: readStep,
            isError,
            errorSig,
            mutationEpoch: workspaceMutationEpoch,
          }),
        );
      }
      continue;
    }

    if (SEARCH_NAMES.has(meta.nameLower)) {
      const queryCanonicalKey = canonicalSearchArgsKey(
        meta.toolName,
        meta.args,
        meta.rawArgs,
        workspaceMutationEpoch,
      );
      const prevStep = searchStepByCanonical.get(queryCanonicalKey);
      if (meta.seq > afterSeq) {
        receipts.push(
          createSearchReceipt({
            step: meta.seq,
            toolCallId: msg.toolCallId,
            toolName: meta.toolName,
            querySignature: meta.sig,
            queryCanonicalKey,
            mutationEpoch: workspaceMutationEpoch,
            outputText: text,
            duplicateOfStep: prevStep,
          }),
        );
      }
      if (prevStep === undefined) {
        searchStepByCanonical.set(queryCanonicalKey, meta.seq);
      }
    }
  }

  return { receipts, lastSeq: seq, workspaceMutationEpoch };
}
