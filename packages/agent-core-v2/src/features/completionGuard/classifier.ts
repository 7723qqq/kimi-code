import { extractText, type ToolCall, type ToolMessage } from '@moonshot-ai/core/llm/message';

import type { EffectiveChecksConfig } from './completionGuardConfig';
import type { BlockerInfo } from './types';

export type ClassifiedToolKind = 'edit' | 'verify' | 'other';

export interface ClassifiedToolCall {
  readonly kind: ClassifiedToolKind;
  readonly target: string | undefined;
  readonly cmd: string | undefined;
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

function matchesVerifyCommand(
  cmd: string,
  patterns: readonly string[],
  goalCheckCmd: string,
): boolean {
  const lower = cmd.toLowerCase();
  const goalLower = goalCheckCmd.trim().toLowerCase();
  if (goalLower.length > 0 && lower.includes(goalLower)) {
    return true;
  }
  return patterns.some((pattern) => {
    const p = pattern.trim().toLowerCase();
    return p.length > 0 && lower.includes(p);
  });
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
    if (cmd !== undefined && matchesVerifyCommand(cmd, checks.verifyPatterns, checks.goalCheckCmd)) {
      return { kind: 'verify', target: undefined, cmd };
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

/**
 * Only treats genuine external blockers or explicit decision requests as valid stop gates.
 * Progress-report lists ("未完成", "剩余", "未跑验证") and bare polite tails ("要我继续吗？")
 * are intentionally NOT treated as blockers.
 */
const EXPLICIT_DECISION_BLOCKER_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /请(?:你)?(?:先)?(?:确认|拍板|选择|决定).{0,80}(?:方案|选项|还是|A|B|方向|哪一种|哪个)/s, label: 'user_decision_required' },
  { re: /需要(?:你|用户)(?:提供|确认|授权|登录|配置|决定)/, label: 'user_input_required' },
  { re: /无法继续[，,：:\s]*(?:因为|由于|缺少)/, label: 'explicit_hard_blocker' },
  { re: /\b(?:cannot proceed|blocked on|need your decision|please choose between|which option should i)\b/i, label: 'user_decision_required' },
  { re: /\bshould i\b.{1,120}\bor\b.{1,120}\?/is, label: 'user_decision_required' },
  { re: /\bplease confirm before i proceed\b/i, label: 'user_decision_required' },
  { re: /\b(?:missing credentials?|requires? (?:api key|login|approval|permission))\b/i, label: 'missing_credential_or_approval' },
];

const UNBLOCKED_BACKLOG_RE =
  /(?:剩余|未完成|unported|未跑任何验证|尚未验证|红项\s*\d+|still remaining|left to port)/i;

export function detectRealBlocker(
  assistantText: string,
  lastErrorText: string | undefined,
): BlockerInfo {
  if (lastErrorText !== undefined) {
    for (const pattern of HARD_TOOL_BLOCKER_PATTERNS) {
      if (pattern.re.test(lastErrorText)) {
        return { blocked: true, reason: `tool_error:${pattern.label}` };
      }
    }
  }

  for (const pattern of EXPLICIT_DECISION_BLOCKER_PATTERNS) {
    if (pattern.re.test(assistantText)) {
      return { blocked: true, reason: pattern.label };
    }
  }

  if (UNBLOCKED_BACKLOG_RE.test(assistantText)) {
    return { blocked: false, reason: undefined };
  }

  return { blocked: false, reason: undefined };
}
