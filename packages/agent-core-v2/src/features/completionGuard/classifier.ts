import { extractText, type ToolCall, type ToolMessage } from '@moonshot-ai/core/llm/message';

import type { EffectiveChecksConfig } from './completionGuardConfig';
import type { BlockerInfo } from './types';

export type ClassifiedToolKind = 'edit' | 'verify' | 'other';

export interface ShellEditInfo {
  readonly targets: readonly string[];
  readonly estimatedLines: number;
  readonly firstMutationIndex: number;
}

export interface ClassifiedToolCall {
  readonly kind: ClassifiedToolKind;
  readonly target: string | undefined;
  readonly cmd: string | undefined;
  readonly shellEdits?: ShellEditInfo;
}

function parseJsonObject(raw: string | null): Record<string, unknown> | undefined {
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

export function extractEditedPath(args: Record<string, unknown> | undefined): string | undefined {
  if (args === undefined) return undefined;
  for (const key of ['path', 'file_path', 'filePath', 'target_file', 'targetFile', 'file']) {
    const value = args[key];
    if (typeof value === 'string' && value.trim().length > 0) {
      return value.trim();
    }
  }
  const patch = args['patch'];
  if (typeof patch === 'string') {
    const match = /\*\*\*\s+(?:Update|Add|Delete)\s+File:\s*(.+)/.exec(patch);
    if (match?.[1] !== undefined) return match[1].trim();
  }
  return undefined;
}

export function extractShellCommand(args: Record<string, unknown> | undefined): string | undefined {
  if (args === undefined) return undefined;
  for (const key of ['command', 'cmd', 'script']) {
    const value = args[key];
    if (typeof value === 'string' && value.trim().length > 0) {
      return value.trim();
    }
  }
  return undefined;
}

const SHELL_SOURCE_PATH_RE =
  /(?:[A-Za-z]:[\\/]|\.{1,2}[\\/]|\/)?(?:[\w.@+-]+[\\/])*[\w.@+-]+\.(?:rs|ts|tsx|js|jsx|mjs|cjs|py|go|toml|json|md|css|scss|html|sh|yml|yaml|sql|c|cc|cpp|h|hpp|java|kt|rb|php|swift)(?![A-Za-z0-9_])/gi;

const SHELL_SCRIPT_WRITE_RE =
  /(?:\.write_text\s*\(|\.write_bytes\s*\(|\bopen\s*\([^)]*['"][rbtu]*[wax][rbtu+]*['"]|\b(?:fs\.)?(?:writeFile|appendFile|writeFileSync|appendFileSync)\s*\(|\bFile\.write\s*\(|\bshutil\.(?:copy|copyfile|move|rmtree)\s*\(|\bos\.(?:replace|rename|remove|unlink)\s*\()/;

function isIgnoredShellTarget(raw: string): boolean {
  const normalized = raw.trim().replace(/^['"]|['"]$/g, '').replaceAll('\\', '/');
  if (normalized.length === 0) return true;
  if (normalized.includes('://') || normalized.startsWith('$') || normalized.startsWith('%')) return true;
  const lower = normalized.toLowerCase();
  if (lower === '/dev/null' || lower.startsWith('/dev/') || lower.startsWith('/tmp/')) return true;
  if (lower.includes('/tmp/') || lower.includes('/var/tmp/')) return true;
  return false;
}

function collectShellTargets(text: string): string[] {
  const out: string[] = [];
  for (const match of text.match(SHELL_SOURCE_PATH_RE) ?? []) {
    const target = match.replace(/^['"]|['"]$/g, '');
    if (!isIgnoredShellTarget(target)) out.push(target);
  }
  return out;
}

function isTrackedRedirectionTarget(raw: string): boolean {
  if (isIgnoredShellTarget(raw)) return false;
  const target = raw.trim().replace(/^['"]|['"]$/g, '');
  return /\.(?:rs|ts|tsx|js|jsx|mjs|cjs|py|go|toml|json|md|css|scss|html|sh|yml|yaml|sql|c|cc|cpp|h|hpp|java|kt|rb|php|swift)$/i.test(target);
}

function pushWriteTarget(out: string[], raw: string): void {
  const target = raw.trim().replace(/^['"]|['"]$/g, '');
  if (target.length === 0 || isIgnoredShellTarget(target)) return;
  out.push(target);
}

function collectInterpreterWriteTargets(slice: string): string[] {
  const out: string[] = [];
  const pathVars = new Map<string, string>();
  for (const match of slice.matchAll(
    /\b([A-Za-z_]\w*)\s*=\s*Path\(\s*['"]([^'"]+)['"]\s*\)/g,
  )) {
    if (match[1] !== undefined && match[2] !== undefined) pathVars.set(match[1], match[2]);
  }
  for (const match of slice.matchAll(
    /Path\(\s*['"]([^'"]+)['"]\s*\)\s*\.\s*(?:write_text|write_bytes)\s*\(/g,
  )) {
    if (match[1] !== undefined) pushWriteTarget(out, match[1]);
  }
  for (const match of slice.matchAll(/\bPath\(\s*['"]([^'"]+)['"]\s*\)\s*\.\s*open\(\s*['"]([^'"]+)['"]/g)) {
    if (match[1] !== undefined && match[2] !== undefined && /[wax+]/.test(match[2])) pushWriteTarget(out, match[1]);
  }
  for (const match of slice.matchAll(/\b([A-Za-z_]\w*)\s*\.\s*(?:write_text|write_bytes)\s*\(/g)) {
    const target = match[1] === undefined ? undefined : pathVars.get(match[1]);
    if (target !== undefined) pushWriteTarget(out, target);
  }
  for (const match of slice.matchAll(
    /\b(?:open|Bun\.write|Deno\.writeTextFile|writeFile|writeFileSync|appendFile|appendFileSync)\s*\(\s*(?:Path\(\s*)?['"]([^'"]+)['"]\s*(?:\)\s*)?(?:,\s*['"]([^'"]+)['"])?/g,
  )) {
    if (match[1] === undefined) continue;
    const mode = match[2];
    if (/\bopen\b/.test(match[0]) && mode !== undefined && !/[wax+]/.test(mode)) continue;
    pushWriteTarget(out, match[1]);
  }
  for (const match of slice.matchAll(
    /\b(?:shutil\.(?:copy|copyfile|move)|os\.(?:replace|rename))\s*\(\s*['"][^'"]+['"]\s*,\s*['"]?([^'"),\s]+)['"]?/g,
  )) {
    if (match[1] !== undefined) pushWriteTarget(out, match[1]);
  }
  for (const match of slice.matchAll(/\bos\.(?:remove|unlink|rmdir)\s*\(\s*['"]([^'"]+)['"]/g)) {
    if (match[1] !== undefined) pushWriteTarget(out, match[1]);
  }
  for (const match of slice.matchAll(/\bshutil\.rmtree\s*\(\s*['"]([^'"]+)['"]/g)) {
    if (match[1] !== undefined) pushWriteTarget(out, match[1]);
  }
  return [...new Set(out)];
}

function detectShellEdits(cmd: string): ShellEditInfo | undefined {
  const targets = new Set<string>();
  const mutationIndices: number[] = [];
  const addTargets = (text: string): void => {
    for (const target of collectShellTargets(text)) targets.add(target);
  };

  const redirectionRe = /(?:^|[^0-9&<])>{1,2}\s*("[^"]+"|'[^']+'|[^\s;|&<>()]+)/g;
  for (const match of cmd.matchAll(redirectionRe)) {
    const raw = (match[1] ?? '').replace(/^['"]|['"]$/g, '');
    if (!isTrackedRedirectionTarget(raw)) continue;
    targets.add(raw);
    mutationIndices.push(match.index ?? 0);
  }

  const teeRe = /\btee\b([^;&|\n]*)/g;
  for (const match of cmd.matchAll(teeRe)) {
    let matched = false;
    for (const token of (match[1] ?? '').split(/\s+/).filter(Boolean)) {
      if (token.startsWith('-')) continue;
      const raw = token.replace(/^['"]|['"]$/g, '');
      if (!isTrackedRedirectionTarget(raw)) continue;
      targets.add(raw);
      matched = true;
    }
    if (matched) mutationIndices.push(match.index ?? 0);
  }

  const sedInPlaceRe =
    /\bsed\b[^;&|\n]*?(?:\s-i(?:\S*)?(?=\s|$|\||;|&)|\s--in-place(?:=\S+)?(?=\s|$|\||;|&))/g;
  for (const match of cmd.matchAll(sedInPlaceRe)) {
    const slice = cmd.slice(match.index ?? 0);
    const found = collectShellTargets(slice);
    if (found.length === 0) targets.add('<shell>');
    else for (const target of found) targets.add(target);
    mutationIndices.push(match.index ?? 0);
  }

  const perlInPlaceRe = /\bperl\b[^;&|\n]*?\s-[a-zA-Z]*i[a-zA-Z]*(?=\s|$|\||;|&)/g;
  for (const match of cmd.matchAll(perlInPlaceRe)) {
    const slice = cmd.slice(match.index ?? 0);
    const found = collectShellTargets(slice);
    if (found.length === 0) targets.add('<shell>');
    else for (const target of found) targets.add(target);
    mutationIndices.push(match.index ?? 0);
  }

  const interpreterRe = /\b(?:python3?|python2|node|deno|bun|ruby|php)\b/g;
  for (const match of cmd.matchAll(interpreterRe)) {
    const start = match.index ?? 0;
    const rest = cmd.slice(start);
    const firstLineEnd = rest.indexOf('\n');
    const firstLine = firstLineEnd < 0 ? rest : rest.slice(0, firstLineEnd);
    const isHeredoc = /<<-?\s*['"]?\w+['"]?/.test(firstLine);
    const boundary = isHeredoc ? null : /[;&|\n]/.exec(rest);
    const slice = boundary === null ? rest : rest.slice(0, boundary.index);
    if (!SHELL_SCRIPT_WRITE_RE.test(slice)) continue;
    const written = collectInterpreterWriteTargets(slice);
    if (written.length === 0) targets.add('<shell>');
    else for (const target of written) targets.add(target);
    mutationIndices.push(start);
  }

  const patchRe = /\b(?:git\s+apply|apply_patch)\b/g;
  for (const match of cmd.matchAll(patchRe)) {
    addTargets(cmd.slice(match.index ?? 0));
    if (targets.size === 0) targets.add('<shell>');
    mutationIndices.push(match.index ?? 0);
  }

  const formatterRe =
    /\b(?:prettier|eslint|biome|stylelint)\b[^;&|\n]*\s(?:--write|--fix|-w)(?=\s|$|\||;|&)/g;
  for (const match of cmd.matchAll(formatterRe)) {
    addTargets(cmd.slice(match.index ?? 0));
    if (targets.size === 0) targets.add('<shell>');
    mutationIndices.push(match.index ?? 0);
  }

  if (/\bcargo\s+fmt\b/.test(cmd) && !/\bcargo\s+fmt\b[^;&|\n]*--check/.test(cmd)) {
    mutationIndices.push(cmd.search(/\bcargo\s+fmt\b/));
    targets.add('<shell>');
  }

  if (/\brustfmt\b/.test(cmd) && !/\brustfmt\b[^;&|\n]*--check/.test(cmd)) {
    mutationIndices.push(cmd.search(/\brustfmt\b/));
    addTargets(cmd);
    if (targets.size === 0) targets.add('<shell>');
  }

  if (mutationIndices.length === 0) return undefined;
  const estimatedLines = Math.max(
    1,
    Math.min(400, cmd.split('\n').filter((line) => line.trim().length > 0).length),
  );
  return {
    targets: targets.size > 0 ? [...targets] : ['<shell>'],
    estimatedLines,
    firstMutationIndex: Math.min(...mutationIndices),
  };
}

const VERIFY_PREFIX = /(?:^|[;&|\n]+)\s*(?:timeout\s+(?:\S+\s+)?|env\s+|[a-z_][a-z0-9_]*=\S+\s+)*(?:(?:bun|npm|pnpm|yarn|uv)\s+run\s+|(?:yarn|npx|bunx|bun|node|deno)\s+(?:--bun\s+)?(?:[^\s;&|]+\/)*)?$/;
const PROBE_FLAG = /(?:^|\s)(?:--(?:version|help|showconfig|list|listtests|listfilesonly|collect-only|co|dry-run)|-h)(?=\s|$)/i;

function isProbe(candidate: string, args: string): boolean {
  if (PROBE_FLAG.test(args) || /(?:^|\s)-V(?:\s|$)/.test(args)) return true;
  if (/^(?:vue-tsc|tsc|vitest|jest|oxlint|eslint)$/.test(candidate) && /(?:^|\s)-v(?:\s|$)/.test(args)) {
    return true;
  }
  return candidate === 'vitest' && /^\s*list\b/.test(args);
}

export function findVerifyCommandIndex(
  cmd: string,
  patterns: readonly string[],
  goalCheckCmd: string,
): number {
  const lower = cmd.toLowerCase();
  const masked = cmd.replaceAll(/'[^']*'|"(?:\\.|[^"\\])*"/g, (value) => '_'.repeat(value.length));
  const unquoted = masked.toLowerCase();
  let best = -1;
  for (const pattern of [goalCheckCmd, ...patterns]) {
    const candidate = pattern.trim().toLowerCase();
    if (candidate.length === 0) continue;
    let index = lower.indexOf(candidate);
    while (index >= 0 && (best < 0 || index < best)) {
      const end = index + candidate.length;
      const after = lower[end];
      const namedScript = after === ':' && /^(?:bun|npm|pnpm|yarn) run (?:test|build|check|lint|e2e|typecheck)$/.test(candidate);
      if (
        (after === undefined || /[\s;&|]/.test(after) || namedScript) &&
        unquoted[index] === candidate[0] && VERIFY_PREFIX.test(unquoted.slice(0, index))
      ) {
        const args = masked.slice(end).split(/[;&|\n]/, 1)[0] ?? '';
        if (!isProbe(candidate, args)) {
          best = index;
          break;
        }
      }
      index = lower.indexOf(candidate, index + 1);
    }
  }
  return best;
}

export function classifyToolCall(
  call: Pick<ToolCall, 'name' | 'arguments'>,
  checks: EffectiveChecksConfig,
): ClassifiedToolCall {
  const nameLower = call.name.toLowerCase();
  const args = parseJsonObject(call.arguments);

  if (checks.editToolNames.has(nameLower)) {
    return {
      kind: 'edit',
      target: extractEditedPath(args),
      cmd: undefined,
    };
  }

  if (checks.shellToolNames.has(nameLower)) {
    const cmd = extractShellCommand(args);
    if (cmd !== undefined) {
      const shellEdits = detectShellEdits(cmd);
      const verifyIndex = findVerifyCommandIndex(cmd, checks.verifyPatterns, checks.goalCheckCmd);
      if (shellEdits !== undefined) {
        if (verifyIndex >= shellEdits.firstMutationIndex) {
          return { kind: 'verify', target: undefined, cmd, shellEdits };
        }
        return { kind: 'edit', target: shellEdits.targets[0], cmd, shellEdits };
      }
      if (verifyIndex >= 0) {
        return { kind: 'verify', target: undefined, cmd };
      }
    }
    return { kind: 'other', target: undefined, cmd };
  }

  return { kind: 'other', target: undefined, cmd: undefined };
}

const EXIT_CODE_PATTERNS: readonly RegExp[] = [
  /command\s+failed\s+with\s+exit\s+code\s*:\s*(-?\d+)/i,
  /(?:^|\n)\s*exit\s*(?:code|status)?(?:\s*[:=]\s*|\s+)(-?\d+)/i,
  /exited\s+with\s+(?:status\s+|code\s+)?(-?\d+)/i,
  /command\s+exited\s+with\s+(?:status\s+|code\s+)?(-?\d+)/i,
  /process\s+exited\s+with\s+(?:status\s+|code\s+)?(-?\d+)/i,
];

export function extractToolExitCode(message: ToolMessage): number | undefined {
  const text = extractText(message);
  for (const re of EXIT_CODE_PATTERNS) {
    const match = re.exec(text);
    if (match?.[1] !== undefined) {
      const code = Number.parseInt(match[1], 10);
      if (Number.isInteger(code)) return code;
    }
  }
  if (message.attributes?.isError === true) {
    return 1;
  }
  return undefined;
}

const HARD_TOOL_BLOCKER_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /\bpermission denied\b/i, label: 'permission_denied' },
  { re: /\beacces\b/i, label: 'eacces' },
  { re: /\bnot authenticated\b/i, label: 'not_authenticated' },
  { re: /\bmissing (?:api[_ ]?key|token|credential)/i, label: 'missing_credential' },
  { re: /\bunauthorized\b|\bhttp\s*401\b|\bhttp\s*403\b/i, label: 'auth_error' },
  { re: /\bcommand not found\b|\bis not recognized as an internal or external command\b/i, label: 'missing_tool' },
];

   
                                                                                           
                                                                               
                                             
   
const EXPLICIT_DECISION_BLOCKER_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /请(?:你)?(?:先)?(?:确认|拍板|选择|决定).{0,80}(?:方案|选项|还是|A|B|方向|哪一种|哪个)/s, label: 'user_decision_required' },
  { re: /需要(?:你|用户)(?:提供|确认|授权|登录|配置|决定)/, label: 'user_input_required' },
  { re: /无法继续[，,：:\s]*(?:因为|由于|缺少)/, label: 'explicit_hard_blocker' },
  { re: /\b(?:cannot proceed|blocked on|need your decision|please choose between|which option should i)\b/i, label: 'user_decision_required' },
  { re: /\bshould i\b.{1,120}\bor\b.{1,120}\?/is, label: 'user_decision_required' },
  { re: /\bplease confirm before i proceed\b/i, label: 'user_decision_required' },
  { re: /\b(?:missing credentials?|requires? (?:api key|login|approval|permission))\b/i, label: 'missing_credential_or_approval' },
];

const PSEUDO_BLOCKER_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /(?:要不要|是否|需不需要)(?:继续|推进|做下|进行下)/, label: 'ask_to_continue' },
  { re: /(?:下一批|下一个模块|下一会话|下个会话|待后续|后续再做)/, label: 'batch_or_session_deferral' },
  { re: /(?:一个会话做不完|单次会话.{0,12}上限|几天的活|工作量太大|体量太大)/, label: 'human_effort_estimate' },
  { re: /\b(?:shall i continue|would you like me to (?:continue|proceed)|ready for the next batch|too large for (?:one|a single) session|across multiple sessions|follow-up session)\b/i, label: 'ask_to_continue_or_defer' },
];

const UNBLOCKED_BACKLOG_RE =
  /(?:剩余|未完成|unported|未跑任何验证|尚未验证|红项\s*\d+|still remaining|left to port)/i;

export interface DetectBlockerOptions {
  readonly hasUnfinishedWork?: boolean;
}

const EXTERNAL_UNBLOCKABLE_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /\b(?:missing credentials?|requires? (?:api key|login|approval|permission))\b/i, label: 'missing_credential_or_approval' },
  { re: /需要(?:你|用户)(?:提供|授权|登录|配置)/, label: 'user_input_required' },
  { re: /无法继续[，,：:\s]*(?:因为|由于|缺少)/, label: 'explicit_hard_blocker' },
];

export function detectRealBlocker(
  assistantText: string,
  lastErrorText: string | undefined,
  options: DetectBlockerOptions = {},
): BlockerInfo {
  if (lastErrorText !== undefined) {
    for (const pattern of HARD_TOOL_BLOCKER_PATTERNS) {
      if (pattern.re.test(lastErrorText)) {
        return { blocked: true, reason: `tool_error:${pattern.label}`, kind: 'hard_tool_blocker' };
      }
    }
  }

  for (const pattern of EXTERNAL_UNBLOCKABLE_PATTERNS) {
    if (pattern.re.test(assistantText)) {
      return { blocked: true, reason: pattern.label, kind: 'decision_blocker' };
    }
  }

  for (const pattern of PSEUDO_BLOCKER_PATTERNS) {
    if (pattern.re.test(assistantText)) {
      return { blocked: false, reason: pattern.label, kind: 'pseudo_blocker_rejected' };
    }
  }

  if (options.hasUnfinishedWork === true) {
    for (const pattern of EXPLICIT_DECISION_BLOCKER_PATTERNS) {
      if (pattern.re.test(assistantText)) {
        return { blocked: false, reason: `unfinished_work:${pattern.label}`, kind: 'pseudo_blocker_rejected' };
      }
    }
  }

  for (const pattern of EXPLICIT_DECISION_BLOCKER_PATTERNS) {
    if (pattern.re.test(assistantText)) {
      return { blocked: true, reason: pattern.label, kind: 'decision_blocker' };
    }
  }

  if (UNBLOCKED_BACKLOG_RE.test(assistantText)) {
    return { blocked: false, reason: undefined, kind: 'none' };
  }

  return { blocked: false, reason: undefined, kind: 'none' };
}
