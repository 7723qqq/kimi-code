import { createHash } from 'node:crypto';

import type {
  EditReceipt,
  FailedVerifyItem,
  ReadReceipt,
  SearchReceipt,
  VerifyDelta,
  VerifyReceipt,
} from './types';

export interface SemanticDigestResult {
  readonly kind: 'verify' | 'search' | 'read' | 'generic';
  readonly summary: string;
  readonly savedChars: number;
  readonly warningCount: number;
  readonly failedItems: readonly FailedVerifyItem[];
}

const MAX_DISTILL_LINE_CHARS = 4_096;
const MAX_DISTILL_SCAN_CHARS = 262_144;

function shortHash(text: string): string {
  return createHash('sha256').update(text).digest('hex').slice(0, 12);
}

const VERIFY_TOOL_CMD_RE =
  /\b(?:cargo\s+(?:check|test|clippy|build)|pytest|unittest|manifest\.py|bun\s+test|vitest|jest|npm\s+test|pnpm\s+test|go\s+test|tsc\b|typecheck|oxlint)\b/i;

const SEARCH_TOOL_ALIASES = new Set(['grep', 'glob', 'rg', 'search', 'find']);

const ANSI_ESCAPE_RE = /\u001B\[[0-9;]*[A-Za-z]/g;
const RUST_LOC_RE = /-->\s*([^\s:]+):(\d+)(?::\d+)?/;
const PY_LOC_RE = /File\s+"([^"]+)",\s+line\s+(\d+)/;
const TS_LOC_RE = /([^\s()]+?\.(?:ts|tsx|js|jsx|mjs|rs|go|py))\((\d+),\d+\)/;
const GENERIC_LOC_RE = /([^\s:()]+\.(?:rs|ts|tsx|js|jsx|go|py)):(\d+)(?::\d+)?/;
const ERROR_CODE_RE = /\b(error\[E\d+\]|TS\d{4}|ERR_[A-Z_]+|E\d{3,4}|NameError|TypeError|SyntaxError|AssertionError|ReferenceError|ValueError)\b/;
const RED_COUNT_RE = /\bRED:\s*(\d+)/i;
const WARNING_LINE_RE = /^(?:warning(?:\[[^\]]+\])?:|.*\bwarning\b:)/i;
const BUN_FAIL_RE = /^[✗×]\s+(.+?)(?:\s+\[\d+(?:\.\d+)?m?s\])?$/;
const VITEST_JEST_FAIL_RE = /^FAIL\s+([^\s]+(?:\.(?:test|spec)\.[a-z0-9]+)?)(?:\s+(.*))?$/;
const CARGO_TEST_FAIL_RE = /^test\s+([^\s]+)\s+\.\.\.\s+FAILED$/;
const ERROR_LINE_RE =
  /(?:error\[E\d+\]|^\s*error:|^[✗×]\s+|FAIL(?:ED)?\b|AssertionError|NameError|TypeError|SyntaxError|Traceback|panicked at)/i;

export function normalizeErrorText(raw: string, workspaceRoot?: string): string {
  let s = raw.replace(ANSI_ESCAPE_RE, '').replaceAll('\\', '/');
  if (workspaceRoot !== undefined && workspaceRoot.trim().length > 0) {
    const normRoot = workspaceRoot.replaceAll('\\', '/').replace(/\/+$/, '');
    s = s.replaceAll(normRoot, '<repo>');
  }
  s = s
    .replaceAll(/\b\d{4}-\d{2}-\d{2}[T\s]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?\b/g, '<ts>')
    .replaceAll(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, '<uuid>')
    .replaceAll(/[A-Za-z]:\/Users\/[^/\s"'():]+\/AppData\/Local\/Temp\/[^\s"'():]+/gi, '<tmp>')
    .replaceAll(/\/tmp\/[^\s"'():]+/g, '<tmp>')
    .replaceAll(/\b0x[0-9a-f]{4,}\b/gi, '<hex>')
    .replaceAll(/\b\d+(?:\.\d+)?\s*(?:ms|s)\b/g, '<dur>')
    .replaceAll(/:(\d+)(?::\d+)?\b/g, ':<line>')
    .replaceAll(/\(\d+,\d+\)/g, '(<line>)')
    .replaceAll(/\bline\s+\d+\b/gi, 'line <line>')
    .replaceAll(/\s+/g, ' ')
    .trim();
  return s;
}

export function computeCanonicalErrorSig(params: {
  readonly toolType: string;
  readonly errorCode?: string;
  readonly normalizedFile?: string;
  readonly normalizedMsg: string;
}): string {
  const payload = [
    params.toolType.toLowerCase(),
    (params.errorCode ?? '').toLowerCase(),
    (params.normalizedFile ?? '').replaceAll('\\', '/').toLowerCase(),
    params.normalizedMsg.slice(0, 160).toLowerCase(),
  ].join('|');
  return shortHash(payload);
}

export function computeExactInstanceKey(
  canonicalErrorSig: string,
  symbolOrTestName?: string,
): string {
  const suffix = (symbolOrTestName ?? '').replaceAll(/\s+/g, ' ').trim().toLowerCase().slice(0, 80);
  return suffix.length > 0 ? `${canonicalErrorSig}:${suffix}` : canonicalErrorSig;
}





function boundTextForRegex(raw: string): string {
  const lines = raw.split(/\r?\n/);
  const clamped: string[] = [];
  for (let i = 0; i < lines.length; i += 1) {
    const l = lines[i]!;
    clamped.push(
      l.length > MAX_DISTILL_LINE_CHARS
        ? `${l.slice(0, 200)} [line_clamped:${l.length}chars]`
        : l,
    );
  }
  const joined = clamped.join('\n');
  if (joined.length <= MAX_DISTILL_SCAN_CHARS) return joined;

  const picked: string[] = [];
  const headLines = clamped.slice(0, 150);
  const tailLines = clamped.slice(-150);
  picked.push(...headLines);
  for (let i = 150; i < clamped.length - 150; i += 1) {
    const l = clamped[i]!;
    if (ERROR_LINE_RE.test(l) || RED_COUNT_RE.test(l) || WARNING_LINE_RE.test(l)) {
      picked.push(l);
      if (picked.length > 1_200) break;
    }
  }
  picked.push(...tailLines);
  return picked.join('\n');
}

function parseExitCode(text: string, isError?: boolean): number {
  const m =
    /command\s+failed\s+with\s+exit\s+code\s*:\s*(-?\d+)/i.exec(text) ??
    /(?:^|\n)\s*exit\s*(?:code|status)?(?:\s*[:=]\s*|\s+)(-?\d+)/i.exec(text);
  if (m?.[1] !== undefined) {
    const n = Number.parseInt(m[1], 10);
    if (Number.isInteger(n)) return n;
  }
  return isError === true ? 1 : 0;
}

export function extractFailedVerifyItems(
  text: string,
  maxItems = 12,
  workspaceRoot?: string,
): FailedVerifyItem[] {
  const bounded = boundTextForRegex(text);
  const lines = bounded.split(/\r?\n/);
  const items: FailedVerifyItem[] = [];
  const seen = new Set<string>();

  for (let i = 0; i < lines.length && items.length < maxItems; i += 1) {
    const line = lines[i]!.replace(ANSI_ESCAPE_RE, '').trim();
    if (line.length === 0 || /^command\s+failed\s+with\s+exit\s+code/i.test(line)) continue;

     
    const bullet = /^[-*]\s*([^:\s]+):\s*(?:FAIL|ERROR)\b(.*)$/i.exec(line);
    if (bullet?.[1] !== undefined) {
      const id = bullet[1].trim();
      const loc =
        PY_LOC_RE.exec(line) ??
        RUST_LOC_RE.exec(line) ??
        TS_LOC_RE.exec(line) ??
        GENERIC_LOC_RE.exec(line);
      const file = loc?.[1];
      const lineNum = loc?.[2] !== undefined ? Number.parseInt(loc[2], 10) : undefined;
      const sig = `${id}:${(bullet[2] ?? '').trim().slice(0, 100)}`;
      const normMsg = normalizeErrorText(bullet[2] ?? line, workspaceRoot);
      const code = ERROR_CODE_RE.exec(line)?.[1];
      const canonicalErrorSig = computeCanonicalErrorSig({
        toolType: 'verify',
        errorCode: code,
        normalizedFile: file !== undefined ? normalizeErrorText(file, workspaceRoot) : undefined,
        normalizedMsg: normMsg,
      });
      const exactInstanceKey = computeExactInstanceKey(canonicalErrorSig, id);
      if (!seen.has(exactInstanceKey)) {
        seen.add(exactInstanceKey);
        items.push({
          id,
          file,
          line: lineNum,
          signature: sig,
          canonicalErrorSig,
          exactInstanceKey,
        });
      }
      continue;
    }

    const cargoMatch = CARGO_TEST_FAIL_RE.exec(line);
    const bunMatch = cargoMatch === null ? BUN_FAIL_RE.exec(line) : null;
    const jestMatch = cargoMatch === null && bunMatch === null ? VITEST_JEST_FAIL_RE.exec(line) : null;
    if (cargoMatch !== null || bunMatch !== null || jestMatch !== null) {
      const rawName = (cargoMatch?.[1] ?? bunMatch?.[1] ?? jestMatch?.[1] ?? '').trim();
      const file = jestMatch?.[1];
      const id = rawName.slice(0, 100);
      const normMsg = normalizeErrorText(line, workspaceRoot);
      const canonicalErrorSig = computeCanonicalErrorSig({
        toolType: 'verify',
        normalizedFile: file !== undefined ? normalizeErrorText(file, workspaceRoot) : undefined,
        normalizedMsg: normMsg,
      });
      const exactInstanceKey = computeExactInstanceKey(canonicalErrorSig, id);
      if (!seen.has(exactInstanceKey)) {
        seen.add(exactInstanceKey);
        items.push({
          id,
          file,
          line: undefined,
          signature: `${id}:${normMsg.slice(0, 100)}`,
          canonicalErrorSig,
          exactInstanceKey,
        });
      }
      continue;
    }

    if (ERROR_LINE_RE.test(line)) {
      const lookahead = `${line}\n${lines[i + 1] ?? ''}`;
      const loc =
        RUST_LOC_RE.exec(lookahead) ??
        PY_LOC_RE.exec(lookahead) ??
        TS_LOC_RE.exec(lookahead) ??
        GENERIC_LOC_RE.exec(lookahead);
      const file = loc?.[1];
      const lineNum = loc?.[2] !== undefined ? Number.parseInt(loc[2], 10) : undefined;
      const id =
        file !== undefined && lineNum !== undefined ? `${file}:${lineNum}` : `err_${items.length + 1}`;
      const sig = `${id}:${line.replaceAll(/\s+/g, ' ').slice(0, 120)}`;
      const normMsg = normalizeErrorText(line, workspaceRoot);
      const code = ERROR_CODE_RE.exec(line)?.[1];
      const canonicalErrorSig = computeCanonicalErrorSig({
        toolType: 'verify',
        errorCode: code,
        normalizedFile: file !== undefined ? normalizeErrorText(file, workspaceRoot) : undefined,
        normalizedMsg: normMsg,
      });
      const exactInstanceKey = computeExactInstanceKey(canonicalErrorSig, file ?? id);
      if (!seen.has(sig)) {
        seen.add(sig);
        items.push({
          id,
          file,
          line: lineNum,
          signature: sig,
          canonicalErrorSig,
          exactInstanceKey,
        });
      }
    }
  }
  return items;
}

export function extractSymbolsFromSource(text: string, maxSymbols = 12): string[] {
  const symbols: string[] = [];
  const seen = new Set<string>();
  const sample = text.length > MAX_DISTILL_SCAN_CHARS ? text.slice(0, MAX_DISTILL_SCAN_CHARS) : text;
  const re =
    /\b(?:export\s+(?:async\s+)?(?:function|class|interface|type|const)|pub\s+(?:async\s+)?(?:fn|struct|enum|trait|const)|def|class)\s+([A-Za-z_][A-Za-z0-9_]*)/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(sample)) !== null && symbols.length < maxSymbols) {
    const sym = match[1];
    if (sym !== undefined && sym.length >= 2 && !seen.has(sym)) {
      seen.add(sym);
      symbols.push(sym);
    }
  }
  return symbols;
}

export function computeVerifyDelta(
  prev: VerifyReceipt | undefined,
  currentItems: readonly FailedVerifyItem[],
): VerifyDelta | undefined {
  if (prev === undefined) return undefined;
  const keyOf = (i: FailedVerifyItem) => i.exactInstanceKey ?? i.signature;
  const prevSigs = new Set(prev.failedItems.map(keyOf));
  const currSigs = new Set(currentItems.map(keyOf));
  const fixed = [...prevSigs].filter((s) => !currSigs.has(s));
  const regressed = [...currSigs].filter((s) => !prevSigs.has(s));
  const unchanged = [...currSigs].filter((s) => prevSigs.has(s));
  return { fixed, regressed, unchanged };
}

function foldRepeatedWarnings(text: string): {
  readonly warningCount: number;
  readonly linesSample: string[];
} {
  let warningCount = 0;
  const counts = new Map<string, number>();
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.replace(ANSI_ESCAPE_RE, '').trim();
    if (line.length === 0 || !WARNING_LINE_RE.test(line)) continue;
    warningCount += 1;
    const norm = line.replaceAll(/\d+/g, '#').slice(0, 120);
    counts.set(norm, (counts.get(norm) ?? 0) + 1);
  }
  const linesSample = [...counts.entries()]
    .toSorted((a, b) => b[1] - a[1])
    .slice(0, 3)
    .map(([line, count]) => (count > 1 ? `${line} (x${count})` : line));
  return { warningCount, linesSample };
}

function isVerifyOutput(toolName: string, text: string, command?: string): boolean {
  if (command !== undefined && VERIFY_TOOL_CMD_RE.test(command)) return true;
  if (/^(?:bash|powershell|pwsh|shell|run_command|exec)$/i.test(toolName)) {
    return (
      RED_COUNT_RE.test(text) ||
      /\bGREEN:\s*\d+\/\d+/i.test(text) ||
      /\berror\[E\d+\]|\btest result:\s*(?:ok|FAILED)\b|\b\d+\s+passed\b/i.test(text)
    );
  }
  return false;
}






export function distillToolOutput(input: {
  readonly toolName: string;
  readonly outputText: string;
  readonly command?: string;
  readonly isError?: boolean;
  readonly prevWarningCount?: number;
  readonly workspaceRoot?: string;
}): SemanticDigestResult {
  const raw = input.outputText;
  const bounded = boundTextForRegex(raw);
  const lowerTool = input.toolName.toLowerCase();

  if (isVerifyOutput(input.toolName, bounded, input.command)) {
    const exitCode = parseExitCode(bounded, input.isError);
    const redMatch = RED_COUNT_RE.exec(bounded);
    const redCount = redMatch?.[1] !== undefined ? Number.parseInt(redMatch[1], 10) : undefined;
    const greenMatch = /\bGREEN:\s*(\d+\/\d+)/i.exec(bounded);
    const failedItems = extractFailedVerifyItems(bounded, 8, input.workspaceRoot);
    const warnings = foldRepeatedWarnings(bounded);
    const lines: string[] = [
      `[Digest:verify] exit=${exitCode}${greenMatch?.[1] ? ` green=${greenMatch[1]}` : ''}${redCount !== undefined ? ` red=${redCount}` : ''}`,
    ];
    if (failedItems.length > 0) {
      lines.push('failures:');
      for (const item of failedItems) {
        lines.push(`  - ${item.signature}`);
      }
    }
    if (warnings.warningCount > 0) {
      const unchangedNote =
        input.prevWarningCount !== undefined && input.prevWarningCount === warnings.warningCount
          ? ' (unchanged)'
          : '';
      lines.push(
        `warnings=${warnings.warningCount}${unchangedNote}: ${warnings.linesSample.join(' | ')}`,
      );
    }
    const summary = lines.join('\n');
    return {
      kind: 'verify',
      summary,
      savedChars: Math.max(0, raw.length - summary.length),
      warningCount: warnings.warningCount,
      failedItems,
    };
  }

  if (SEARCH_TOOL_ALIASES.has(lowerTool)) {
    const nonEmpty = bounded.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const pathCounts = new Map<string, number>();
    for (const line of nonEmpty) {
      const file =
        /^([^:\s]+):\d+/.exec(line)?.[1] ??
        (/^[\w./\\-]+\.[a-z0-9]+$/i.test(line) ? line : undefined);
      if (file !== undefined) {
        pathCounts.set(file, (pathCounts.get(file) ?? 0) + 1);
      }
    }
    const topPaths = [...pathCounts.entries()]
      .toSorted((a, b) => b[1] - a[1])
      .slice(0, 8)
      .map(([p, c]) => (c > 1 ? `${p} (${c})` : p));
    const summary = `[Digest:search] lines=${nonEmpty.length}${topPaths.length > 0 ? ` top_paths=${topPaths.join(', ')}` : ''}`;
    return {
      kind: 'search',
      summary,
      savedChars: Math.max(0, raw.length - summary.length),
      warningCount: 0,
      failedItems: [],
    };
  }

  if (/^(?:read|read_file|readfile|view_file|open_file)$/i.test(lowerTool)) {
    const lineCount = raw.split(/\r?\n/).length;
    const symbols = extractSymbolsFromSource(bounded, 10);
    const hash = shortHash(raw);
    const summary = `[Digest:read] lines=${lineCount} sha=${hash}${symbols.length > 0 ? ` symbols=${symbols.join(',')}` : ''}`;
    return {
      kind: 'read',
      summary,
      savedChars: Math.max(0, raw.length - summary.length),
      warningCount: 0,
      failedItems: [],
    };
  }

  const lineCount = raw.split(/\r?\n/).length;
  const summary = `[Digest:${lowerTool}] lines=${lineCount} chars=${raw.length}`;
  return {
    kind: 'generic',
    summary,
    savedChars: Math.max(0, raw.length - summary.length),
    warningCount: 0,
    failedItems: [],
  };
}

export function createReadReceipt(params: {
  readonly step: number;
  readonly toolCallId: string;
  readonly path: string;
  readonly content: string;
  readonly lineRange?: readonly [number, number];
}): ReadReceipt {
  return {
    kind: 'read',
    step: params.step,
    toolCallId: params.toolCallId,
    path: params.path,
    contentHash: shortHash(params.content),
    lineCount: params.content.split(/\r?\n/).length,
    symbols: extractSymbolsFromSource(params.content, 10),
    lineRange: params.lineRange,
  };
}

export function createVerifyReceipt(params: {
  readonly step: number;
  readonly toolCallId: string;
  readonly cmd: string;
  readonly outputText: string;
  readonly exitCode: number;
  readonly prevVerify?: VerifyReceipt;
  readonly spillRef?: string;
  readonly workspaceRoot?: string;
}): VerifyReceipt {
  const bounded = boundTextForRegex(params.outputText);
  const redMatch = RED_COUNT_RE.exec(bounded);
  const redCount = redMatch?.[1] !== undefined ? Number.parseInt(redMatch[1], 10) : undefined;
  const failedItems = extractFailedVerifyItems(bounded, 12, params.workspaceRoot);
  const warnings = foldRepeatedWarnings(bounded);
  return {
    kind: 'verify',
    step: params.step,
    toolCallId: params.toolCallId,
    cmd: params.cmd,
    exitCode: params.exitCode,
    redCount,
    failedItems,
    warningCount: warnings.warningCount,
    deltaVsPrev: computeVerifyDelta(params.prevVerify, failedItems),
    spillRef: params.spillRef,
  };
}

export function createSearchReceipt(params: {
  readonly step: number;
  readonly toolCallId: string;
  readonly toolName: string;
  readonly querySignature: string;
  readonly queryCanonicalKey?: string;
  readonly mutationEpoch?: number;
  readonly outputText: string;
  readonly duplicateOfStep?: number;
}): SearchReceipt {
  const lines = params.outputText.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const topPaths = [
    ...new Set(
      lines
        .map((l) => /^([^:\s]+):\d+/.exec(l)?.[1] ?? l)
        .filter((p) => p.length > 0 && p.length <= 120),
    ),
  ].slice(0, 6);
  return {
    kind: 'search',
    step: params.step,
    toolCallId: params.toolCallId,
    toolName: params.toolName,
    querySignature: params.querySignature,
    queryCanonicalKey: params.queryCanonicalKey,
    mutationEpoch: params.mutationEpoch,
    matchCount: lines.length,
    topPaths,
    duplicateOfStep: params.duplicateOfStep,
  };
}

export function createEditReceipt(params: {
  readonly step: number;
  readonly toolCallId: string;
  readonly path: string;
  readonly linesDelta: number;
  readonly diffStats?: string;
  readonly blindWrite: boolean;
  readonly readReceiptStep?: number;
  readonly isError: boolean;
  readonly errorSig?: string;
  readonly mutationEpoch?: number;
}): EditReceipt {
  return {
    kind: 'edit',
    step: params.step,
    toolCallId: params.toolCallId,
    path: params.path,
    linesDelta: params.linesDelta,
    diffStats: params.diffStats,
    blindWrite: params.blindWrite,
    readReceiptStep: params.readReceiptStep,
    isError: params.isError,
    errorSig: params.errorSig,
    mutationEpoch: params.mutationEpoch,
  };
}
