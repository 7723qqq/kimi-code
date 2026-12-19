import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  type AssistantMessage,
  type ContentPart,
  type Message,
  type ThinkPart,
  type ToolCall,
  type ToolMessage,
} from '@moonshot-ai/core/llm/message';

import type { EffectiveChecksConfig, EffectiveGuardPolicy, RewriteLanguage } from './completionGuardConfig';
import type { InvariantFinding } from './invariants';
import type { GoalCheckResult, HostVerifyInjection, RewritePlan, Violation, WorkState } from './types';

export const DISCARDED_SUMMARY_PLACEHOLDER =
  '[draft summary discarded before verification]';

function goalCheckMatchesEdits(goalCheckCmd: string, editedFiles: readonly string[]): boolean {
  const cmd = goalCheckCmd.toLowerCase();
  if (editedFiles.length === 0) return true;
  if (editedFiles.some((f) => f.endsWith('.py')) && /\bpython3?\b/.test(cmd)) return true;
  if (editedFiles.some((f) => f.endsWith('.rs')) && /\bcargo\b/.test(cmd)) return true;
  if (
    editedFiles.some((f) => /\.(?:ts|tsx|js|jsx|mjs)$/.test(f)) &&
    /\b(?:bun|node|npm|pnpm|yarn|vitest|jest|tsc)\b/.test(cmd)
  ) {
    return true;
  }
  return false;
}

function buildVerifyHint(
  state: WorkState,
  goalCheck: GoalCheckResult | undefined,
  goalCheckCmd?: string,
): string {
  if (state.lastVerifyCmd !== undefined && state.lastVerifyCmd.trim().length > 0) {
    return state.lastVerifyCmd.trim();
  }
  const trimmedGoalCmd = goalCheckCmd?.trim() ?? '';
  if (trimmedGoalCmd.length > 0 && goalCheckMatchesEdits(trimmedGoalCmd, state.editedFiles)) {
    return trimmedGoalCmd;
  }
  if (state.editedFiles.some((f) => f.endsWith('.rs'))) {
    return 'cargo check / cargo test';
  }
  if (state.editedFiles.some((f) => f.endsWith('.ts') || f.endsWith('.tsx'))) {
    return 'bun test';
  }
  if (state.editedFiles.some((f) => f.endsWith('.py'))) {
    return 'pytest';
  }
  if (trimmedGoalCmd.length > 0) {
    return trimmedGoalCmd;
  }
  if (goalCheck !== undefined) {
    return 'the configured verification / goal-check command';
  }
  return 'the relevant build/test verification command';
}

function extractErrorHeadline(tail: string | undefined): string | undefined {
  if (tail === undefined) return undefined;
  const lines = tail
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !/^command failed with exit code/i.test(line));
  const prioritized = lines.find((line) =>
    /(?:error\[E\d+\]|error:|fail(?:ed)?|assertion|traceback|cannot find|not found|typeerror)/i.test(line),
  );
  const picked = prioritized ?? lines[0];
  if (picked === undefined) return undefined;
  return picked.length <= 160 ? picked : `${picked.slice(0, 157)}...`;
}

function extractErrorLocation(tail: string | undefined): string | undefined {
  if (tail === undefined) return undefined;
  const rust = /-->\s*([^\s:]+:\d+(?::\d+)?)/.exec(tail);
  if (rust?.[1] !== undefined) return rust[1];
  const py = /File\s+"([^"]+)",\s+line\s+(\d+)/.exec(tail);
  if (py?.[1] !== undefined && py[2] !== undefined) return `${py[1]}:${py[2]}`;
  const ts = /([^\s()]+?\.(?:ts|tsx|js|jsx|mjs|rs|go|py))\((\d+),(\d+)\)/.exec(tail);
  if (ts?.[1] !== undefined && ts[2] !== undefined) return `${ts[1]}:${ts[2]}:${ts[3]}`;
  const generic = /([^\s:()]+\.(?:rs|ts|tsx|js|jsx|go|py):\d+(?::\d+)?)/.exec(tail);
  return generic?.[1];
}

function cleanHint(raw: string): string {
  const trimmed = raw.replaceAll(/\s+/g, ' ').trim().replace(/[。；;,.]+$/, '');
  return trimmed.length <= 180 ? trimmed : `${trimmed.slice(0, 177)}...`;
}

export function extractNextRemainingHint(
  goalCheck: GoalCheckResult | undefined,
  lastAssistantText: string,
): string | undefined {
  const sources = [
    goalCheck !== undefined ? `${goalCheck.stdoutTail}\n${goalCheck.stderrTail}` : '',
    lastAssistantText,
  ];
  for (const src of sources) {
    if (src.trim().length === 0) continue;
    const inlineMatch =
      /(?:unported|remaining|未完成|还剩|剩余)\s*[:：]?\s*([^\n]+)/i.exec(src);
    if (inlineMatch?.[1] !== undefined) {
      const candidate = cleanHint(
        inlineMatch[1].replace(/^\d+\s*行?\s*红项[；;，,\s]*/, ''),
      );
      if (candidate.length > 0 && !/^\d+\s*$/.test(candidate)) {
        return candidate;
      }
    }
    const bulletItems: string[] = [];
    for (const line of src.split(/\r?\n/)) {
      const m = /^\s*[-*]\s*([^:\n]{1,60}):\s*(?:unported|FAIL|missing)/i.exec(line);
      if (m?.[1] !== undefined) {
        bulletItems.push(m[1].trim());
        if (bulletItems.length >= 3) break;
      }
    }
    if (bulletItems.length > 0) {
      return cleanHint(bulletItems.join(', '));
    }
  }
  return undefined;
}

function extractFirstItemToken(nextHint: string | undefined): string | undefined {
  if (nextHint === undefined) return undefined;
  return nextHint.split(/[,\s;；、()（）]+/).find((tok) => tok.length >= 3);
}

function formatEditedShort(files: readonly string[]): string {
  if (files.length === 0) return 'none';
  if (files.length <= 4) return files.join(', ');
  return `${files.slice(0, 4).join(', ')} (+${files.length - 4} more)`;
}

function resolveHostVerifyToolName(
  messages: readonly Message[],
  checks: EffectiveChecksConfig,
): string {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i]!;
    if (msg.role !== 'assistant') continue;
    for (let j = msg.toolCalls.length - 1; j >= 0; j -= 1) {
      const name = msg.toolCalls[j]!.name;
      if (checks.shellToolNames.has(name.toLowerCase())) {
        return name;
      }
    }
  }
  if (checks.shellToolNames.has('bash')) return 'Bash';
  if (checks.shellToolNames.has('powershell')) return 'PowerShell';
  if (checks.shellToolNames.has('shell')) return 'shell';
  const first = checks.shellToolNames.values().next().value;
  return first ?? 'Bash';
}

export function buildHostVerifyInjection(
  goalCheck: GoalCheckResult | undefined,
  goalCheckCmd: string,
  messages: readonly Message[],
  checks: EffectiveChecksConfig,
): HostVerifyInjection | undefined {
  const cmd = goalCheckCmd.trim();
  if (goalCheck === undefined || cmd.length === 0) return undefined;
  if (goalCheck.exitCode === null && !goalCheck.timedOut) return undefined;

  const exitCode = goalCheck.exitCode ?? (goalCheck.timedOut ? 124 : 1);
  const parts: string[] = [];
  if (goalCheck.stdoutTail.trim().length > 0) {
    parts.push(goalCheck.stdoutTail.trim());
  }
  if (goalCheck.stderrTail.trim().length > 0) {
    parts.push(goalCheck.stderrTail.trim());
  }
  if (goalCheck.timedOut) {
    parts.push(`Timed out after ${checks.goalCheckTimeoutMs}ms.`);
  }
  parts.push(
    exitCode === 0
      ? 'Command executed successfully.'
      : `Command failed with exit code: ${exitCode}.`,
  );

  return {
    command: cmd,
    toolName: resolveHostVerifyToolName(messages, checks),
    exitCode,
    outputText: parts.join('\n'),
    redCount: goalCheck.redCount,
    timedOut: goalCheck.timedOut,
  };
}

export function buildRewrittenThinking(
  state: WorkState,
  violations: readonly Violation[],
  goalCheck: GoalCheckResult | undefined,
  lang: RewriteLanguage,
  goalCheckCmd?: string,
  options?: {
    readonly activeItemLabel?: string;
    readonly quarantinedItemId?: string;
    readonly hostVerifyAlreadyRan?: boolean;
    readonly hostVerifyOutput?: string;
  },
): string {
  const verifyHint = buildVerifyHint(state, goalCheck, goalCheckCmd);
  const edited = formatEditedShort(state.editedFiles);
  const hasHallucinated = violations.some((v) => v.code === 'hallucinated_pass');
  const hasFailed = violations.some((v) => v.code === 'verification_failed');
  const hasUnverified = violations.some((v) => v.code === 'unverified_edits');
  const hasRemaining = violations.some((v) => v.code === 'goal_remaining');
  const hostRan = options?.hostVerifyAlreadyRan === true;
  const diagTail = hostRan ? (options?.hostVerifyOutput ?? state.lastVerifyTail) : state.lastVerifyTail;
  const errorLine = extractErrorHeadline(diagTail);
  const errorLoc = extractErrorLocation(diagTail);
  const nextHint =
    options?.activeItemLabel ?? extractNextRemainingHint(goalCheck, state.lastAssistantText);
  const remainingNoteEn =
    goalCheck?.redCount !== undefined ? ` (${goalCheck.redCount} items still remain.)` : '';
  const remainingNoteZh =
    goalCheck?.redCount !== undefined ? `（仍有 ${goalCheck.redCount} 项未清零。）` : '';
  const quarantineEn =
    options?.quarantinedItemId !== undefined
      ? ` Quarantined stuck item "${options.quarantinedItemId}"; pivot immediately to the next item.`
      : '';
  const quarantineZh =
    options?.quarantinedItemId !== undefined
      ? ` 已隔离卡住项 "${options.quarantinedItemId}"，立即切换到下一项。`
      : '';

  if (lang === 'zh') {
    const contradiction = hasHallucinated
      ? '【状态矛盾】上一版草稿声称已通过验证，但客观轨迹显示仍未验证/验证失败/仍有红项。'
      : '';
    if (hostRan) {
      if (errorLoc !== undefined || (goalCheck !== undefined && !goalCheck.ok && nextHint === undefined)) {
        const locPart = errorLoc !== undefined ? `，位置 ${errorLoc}` : '';
        const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
        return `${contradiction}宿主刚刚已执行 ${verifyHint}（exit ${goalCheck?.exitCode ?? '非0'}）${locPart}${errDetail}。不要重复运行验证或浏览目录，直接读取并修复上述报错位置。${remainingNoteZh}${quarantineZh}`;
      }
      if (nextHint !== undefined) {
        const firstTok = extractFirstItemToken(nextHint);
        const locateZh =
          firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
            ? `直接用 rg/grep 搜索 "${firstTok}" 定位并补齐`
            : `直接读取并处理 ${nextHint}`;
        return `${contradiction}宿主刚刚已执行 ${verifyHint}，当前仍未清零${remainingNoteZh}${quarantineZh}已知未完成项：${nextHint}。不要在修改前重复运行 ${verifyHint} 或 ls/pwd/find，${locateZh}。`;
      }
      return `${contradiction}宿主刚刚已执行 ${verifyHint}${remainingNoteZh}不要重复运行验证或浏览目录，直接处理失败/剩余项。`;
    }
    if (hasFailed) {
      const locPart = errorLoc !== undefined ? `，位置 ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
      return `${contradiction}停一下——不要先跑 ls/pwd/find。最近验证以退出码 ${state.lastVerifyExit ?? '非0'} 失败${locPart}${errDetail}。直接读取并修复该报错位置，随后重新运行 ${verifyHint}；目标尚未达成，不要输出总结汇报。${remainingNoteZh}${quarantineZh}`;
    }
    if (hasUnverified) {
      return `${contradiction}停一下——我刚改完 ${edited}${state.unverifiedLines > 0 ? `（约 ${state.unverifiedLines} 行）` : ''} 还没验证。不要先跑 ls、pwd、find 或查 manifest，下一步直接调用工具运行 ${verifyHint} 验证这些改动；完成条件尚未满足，不要提前汇报收工。${remainingNoteZh}`;
    }
    if (hasRemaining) {
      if (nextHint !== undefined) {
        const firstTok = extractFirstItemToken(nextHint);
        const locateZh =
          firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
            ? `直接用 rg/grep 搜索 "${firstTok}" 定位文件`
            : `直接读取并处理 ${nextHint}`;
        return `${contradiction}停一下——不要先跑 ls、pwd、find 或重新搜索 manifest，也不要输出总结汇报。${quarantineZh}当前目标尚未清零${remainingNoteZh}已知未完成项：${nextHint}。${locateZh}，完成并验证后再继续推进。`;
      }
      return `${contradiction}停一下——不要先跑无意义的 ls/pwd/find，也不要输出总结汇报。当前目标尚未达成${remainingNoteZh}直接调用工具继续处理下一个未完成项，完成后再运行 ${verifyHint} 验证。`;
    }
    return `${contradiction}停一下——完成条件尚未满足，不要输出总结汇报。直接调用工具运行 ${verifyHint} 并继续推进。`;
  }

  const contradictionEn = hasHallucinated
    ? 'CONTRADICTION: the previous draft claimed verification passed, but objective tool state shows it did NOT. '
    : '';
  if (hostRan) {
    if (errorLoc !== undefined || (goalCheck !== undefined && !goalCheck.ok && nextHint === undefined)) {
      const locPart = errorLoc !== undefined ? ` at ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? ` (${errorLine})` : '';
      return `${contradictionEn}Verification ${verifyHint} JUST ran above (exit ${goalCheck?.exitCode ?? 'non-zero'})${locPart}${errDetail}. Do NOT re-run ${verifyHint} before editing and do NOT run ls/pwd/find. Read/fix that exact failing item directly.${remainingNoteEn}${quarantineEn}`;
    }
    if (nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const locateEn =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `Use rg/grep or Read directly for "${firstTok}" (do not guess paths or run ls/pwd/find)`
          : `Open and fix/port ${nextHint} directly`;
      return `${contradictionEn}Verification ${verifyHint} JUST ran above${remainingNoteEn}${quarantineEn} Known failing/remaining item(s): ${nextHint}. Do NOT re-run ${verifyHint} before making edits. ${locateEn}.`;
    }
    return `${contradictionEn}Verification ${verifyHint} JUST ran above${remainingNoteEn} Do NOT re-run it before editing or run ls/pwd/find; read/fix the reported failure(s) directly.`;
  }
  if (hasFailed) {
    const locPart = errorLoc !== undefined ? ` at ${errorLoc}` : '';
    const errDetail = errorLine !== undefined ? ` (${errorLine})` : '';
    return `${contradictionEn}Do NOT run ls, pwd, or find first — verification already failed with exit ${state.lastVerifyExit ?? 'non-zero'}${locPart}${errDetail}. Read/fix that exact location directly and re-run ${verifyHint}. The completion condition is NOT met; do not summarize or stop.${remainingNoteEn}${quarantineEn}`;
  }
  if (hasUnverified) {
    const lineNote = state.unverifiedLines > 0 ? ` (~${state.unverifiedLines} lines)` : '';
    return `${contradictionEn}Do NOT run ls, pwd, find, or search for manifest first. I have not verified ${edited}${lineNote} yet. The immediate unblocked step is strictly running ${verifyHint} via tool call to verify those edits. The completion condition is NOT met; do not summarize or stop.${remainingNoteEn}`;
  }
  if (hasRemaining) {
    if (nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const locateEn =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `Use rg/grep for "${firstTok}" to locate its source/target path directly (do not guess paths or run ls/pwd/find)`
          : `Open and port ${nextHint} directly`;
      return `${contradictionEn}Do NOT run ls, pwd, find, or search for manifest first, and do not summarize or stop.${quarantineEn} The completion condition is NOT met${remainingNoteEn} Known remaining item(s): ${nextHint}. ${locateEn}, then re-run ${verifyHint}.`;
    }
    return `${contradictionEn}Do NOT run needless ls, pwd, or find, and do not summarize or stop. The completion condition is NOT met${remainingNoteEn} Immediately call tools to complete the next remaining item, then re-run ${verifyHint}.`;
  }
  return `${contradictionEn}The completion condition is NOT met. Do not summarize or stop; run ${verifyHint} directly via tool call.`;
}

export function buildUserNudge(
  violations: readonly Violation[],
  lang: RewriteLanguage,
  state?: WorkState,
  goalCheckCmd?: string,
  goalCheck?: GoalCheckResult,
  activeItemLabel?: string,
): string {
  const hasHallucinated = violations.some((v) => v.code === 'hallucinated_pass');
  const hasFailed = violations.some((v) => v.code === 'verification_failed');
  const hasUnverified = violations.some((v) => v.code === 'unverified_edits');
  const hasRemaining = violations.some((v) => v.code === 'goal_remaining');
  const errorLine = state !== undefined ? extractErrorHeadline(state.lastVerifyTail) : undefined;
  const errorLoc = state !== undefined ? extractErrorLocation(state.lastVerifyTail) : undefined;
  const nextHint =
    activeItemLabel ??
    (state !== undefined
      ? extractNextRemainingHint(goalCheck, state.lastAssistantText)
      : extractNextRemainingHint(goalCheck, ''));
  const verifyHint =
    state !== undefined
      ? buildVerifyHint(state, goalCheck, goalCheckCmd)
      : 'the verification command';
  const prefixZh = hasHallucinated ? '[校验矛盾：草稿声称通过但客观未通过] ' : '[校验未通过] ';
  const prefixEn = hasHallucinated
    ? '[Completion check — draft falsely claimed pass] '
    : '[Completion check] ';

  if (lang === 'zh') {
    if (hasFailed) {
      const locPart = errorLoc !== undefined ? ` @ ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
      return `${prefixZh}验证失败（exit ${state?.lastVerifyExit ?? '非0'}${locPart}${errDetail}）。直接修复该位置并重跑 ${verifyHint}（跳过目录浏览）。`;
    }
    if (hasUnverified && state !== undefined) {
      return `${prefixZh}未验证改动：${formatEditedShort(state.editedFiles)}。直接运行 ${verifyHint}（跳过目录浏览）。`;
    }
    if (hasRemaining && nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const actionZh =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `直接用 rg/grep 搜索 "${firstTok}"`
          : `直接处理第一项`;
      return `${prefixZh}已知剩余项：${nextHint}。${actionZh}（跳过 ls/pwd/find 与 manifest 搜索）。`;
    }
    return `${prefixZh}${violations.map((v) => v.message).join('；')}。直接调用工具继续，不要汇报收工。`;
  }

  if (hasFailed) {
    const locPart = errorLoc !== undefined ? ` @ ${errorLoc}` : '';
    const errDetail = errorLine !== undefined ? `: ${errorLine}` : '';
    return `${prefixEn}Verification failed (exit ${state?.lastVerifyExit ?? 'non-zero'}${locPart}${errDetail}). Fix that location and re-run ${verifyHint} directly.`;
  }
  if (hasUnverified && state !== undefined) {
    return `${prefixEn}Unverified edits: ${formatEditedShort(state.editedFiles)}. Run ${verifyHint} directly first (skip directory listing).`;
  }
  if (hasRemaining && nextHint !== undefined) {
    const firstTok = extractFirstItemToken(nextHint);
    const actionEn =
      firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
        ? `Search directly with rg/grep for "${firstTok}" (do not guess paths or run ls/pwd/find)`
        : `Proceed directly with the first item (skip ls/pwd/find and manifest search)`;
    return `${prefixEn}Known remaining item(s): ${nextHint}. ${actionEn}.`;
  }
  return `${prefixEn}${violations.map((v) => v.message).join('; ')}. Call tools directly to continue.`;
}

export interface BuildPlanInput {
  readonly turnId: number;
  readonly targetStep: number;
  readonly state: WorkState;
  readonly policy: EffectiveGuardPolicy;
  readonly violations: readonly Violation[];
  readonly findings?: readonly InvariantFinding[];
  readonly goalCheck: GoalCheckResult | undefined;
  readonly hostVerify?: HostVerifyInjection;
  readonly ledgerInlineTag?: string;
  readonly activeItemLabel?: string;
  readonly quarantinedItemId?: string;
  readonly progressSig: string;
  readonly consecutiveNoProgress: number;
}

export function buildRewritePlan(input: BuildPlanInput): RewritePlan {
  const { policy, state, violations, goalCheck } = input;
  const usePrefillOnly = policy.mode === 'prefill_thinking' && policy.supportsPrefill;
  const useThinkingRewrite =
    usePrefillOnly ||
    (policy.thinkingMutable &&
      (policy.mode === 'thinking_only' || policy.mode === 'thinking_and_msg'));
  const includeUserNudge =
    !usePrefillOnly &&
    (policy.mode === 'msg_only' || policy.mode === 'thinking_and_msg');

  const hostVerify = input.hostVerify;
  const hostVerifyAlreadyRan = hostVerify !== undefined;
  return {
    turnId: input.turnId,
    targetStep: input.targetStep,
    targetAssistantIndex: state.lastAssistantIndex,
    mode: policy.mode,
    rewriteLanguage: policy.rewriteLanguage,
    stripPrematureText: usePrefillOnly || policy.stripPrematureText,
    rewrittenThinking: useThinkingRewrite
      ? buildRewrittenThinking(
          state,
          violations,
          goalCheck,
          policy.rewriteLanguage,
          policy.checks.goalCheckCmd,
          {
            activeItemLabel: input.activeItemLabel,
            quarantinedItemId: input.quarantinedItemId,
            hostVerifyAlreadyRan,
            hostVerifyOutput: hostVerify?.outputText,
          },
        )
      : undefined,
    userNudge: includeUserNudge
      ? hostVerifyAlreadyRan
        ? policy.rewriteLanguage === 'zh'
          ? `[宿主已执行 ${hostVerify.command}] 请勿重复运行验证；直接修复/补齐上述输出中的失败项或剩余项。`
          : `[Host ran ${hostVerify.command}] Do NOT re-run verification before editing; directly fix/port the failing or remaining item(s) shown above.`
        : buildUserNudge(
            violations,
            policy.rewriteLanguage,
            state,
            policy.checks.goalCheckCmd,
            goalCheck,
            input.activeItemLabel,
          )
      : undefined,
    useThinkingRewrite,
    usePrefillOnly,
    hostVerify,
    violations,
    invariants: (input.findings ?? []).map((f) => f.code),
    originalThinkingTail: state.lastAssistantThink?.slice(-500),
    ledgerInlineTag: input.ledgerInlineTag,
    quarantinedItemId: input.quarantinedItemId,
    activeItemLabel: input.activeItemLabel,
    progressSig: input.progressSig,
    consecutiveNoProgress: input.consecutiveNoProgress,
    remainingBefore: goalCheck?.redCount,
    cacheReadBefore: state.lastAssistantUsage?.inputCacheRead,
    createdAt: new Date().toISOString(),
  };
}

function rewriteAssistantContent(
  message: AssistantMessage,
  plan: RewritePlan,
  fallbackReasoningKey: string | undefined,
): ContentPart[] {
  if (plan.usePrefillOnly && plan.rewrittenThinking !== undefined) {
                                                                                                          
    const prefill: ThinkPart = {
      type: 'think',
      think: plan.rewrittenThinking,
      ...(fallbackReasoningKey === undefined ? {} : { reasoningKey: fallbackReasoningKey }),
    };
    return [prefill];
  }

  const nextParts: ContentPart[] = [];
  let replacedThink = false;
  let lastThinkIndex = -1;

  if (plan.useThinkingRewrite && plan.rewrittenThinking !== undefined) {
    for (let i = 0; i < message.content.length; i += 1) {
      if (message.content[i]?.type === 'think') lastThinkIndex = i;
    }
  }

  let replacedText = false;
  for (let i = 0; i < message.content.length; i += 1) {
    const part = message.content[i]!;
    if (
      plan.useThinkingRewrite &&
      plan.rewrittenThinking !== undefined &&
      part.type === 'think' &&
      i === lastThinkIndex
    ) {
      const updated: ThinkPart = {
        ...part,
        think: plan.rewrittenThinking,
      };
                                                                                                                 
      delete updated.encrypted;
      delete updated.redacted;
      delete updated.hidden;
      if (updated.reasoningKey === undefined && fallbackReasoningKey !== undefined) {
        updated.reasoningKey = fallbackReasoningKey;
      }
      nextParts.push(updated);
      replacedThink = true;
      continue;
    }
    if (plan.stripPrematureText && part.type === 'text') {
      if (!replacedText) {
        nextParts.push({ ...part, text: DISCARDED_SUMMARY_PLACEHOLDER });
        replacedText = true;
      }
      continue;
    }
    nextParts.push(part);
  }

  if (plan.useThinkingRewrite && plan.rewrittenThinking !== undefined && !replacedThink) {
    const inserted: ThinkPart = {
      type: 'think',
      think: plan.rewrittenThinking,
      ...(fallbackReasoningKey === undefined ? {} : { reasoningKey: fallbackReasoningKey }),
    };
    nextParts.unshift(inserted);
  }

  return nextParts;
}

export function applyRewritePlan(
  messages: readonly Message[],
  plan: RewritePlan,
  fallbackReasoningKey?: string,
): readonly Message[] {
  const out = messages.slice();
  const idx = plan.targetAssistantIndex;
  const target = idx >= 0 && idx < out.length ? out[idx] : undefined;

  if (target !== undefined && target.role === 'assistant') {
    if (plan.hostVerify !== undefined) {
      const verifyCallId = `cg_verify_${plan.turnId}_${plan.targetStep}`;
      const verifyCall: ToolCall = {
        type: 'function',
        id: verifyCallId,
        name: plan.hostVerify.toolName,
        arguments: JSON.stringify({ command: plan.hostVerify.command }),
      };
      const callThink: ContentPart[] = plan.useThinkingRewrite
        ? [
            {
              type: 'think',
              think:
                plan.rewriteLanguage === 'zh'
                  ? `先直接运行 ${plan.hostVerify.command} 获取客观验证结果。`
                  : `Running ${plan.hostVerify.command} directly to inspect objective verification state.`,
              ...(fallbackReasoningKey === undefined ? {} : { reasoningKey: fallbackReasoningKey }),
            },
          ]
        : target.content.filter((part) => part.type === 'think');
      out[idx] = {
        ...target,
        content: callThink,
        toolCalls: [verifyCall],
      };
      if (idx < out.length - 1) {
        out.splice(idx + 1);
      }

      const resultSections: string[] = [
        `[Host verification executed: ${plan.hostVerify.command}]`,
        plan.hostVerify.outputText,
      ];
      if (plan.ledgerInlineTag !== undefined) {
        resultSections.push(plan.ledgerInlineTag);
      }
      if (!plan.usePrefillOnly && plan.userNudge !== undefined && plan.userNudge.length > 0) {
        resultSections.push(plan.userNudge);
      }
      const verifyToolMsg = createToolMessage(
        verifyCallId,
        resultSections.join('\n\n'),
        plan.hostVerify.exitCode === 0 ? undefined : { isError: true },
      );
      out.push(verifyToolMsg);

      if (plan.usePrefillOnly && plan.rewrittenThinking !== undefined) {
        const prefillMsg = createAssistantMessage(
          [
            {
              type: 'think',
              think: plan.rewrittenThinking,
              ...(fallbackReasoningKey === undefined ? {} : { reasoningKey: fallbackReasoningKey }),
            },
          ],
          [],
        );
        out.push(prefillMsg);
      }
      return out;
    }

    const updatedAssistant: AssistantMessage = {
      ...target,
      content: rewriteAssistantContent(target, plan, fallbackReasoningKey),
      ...(plan.usePrefillOnly ? { toolCalls: [] } : {}),
    };
    out[idx] = updatedAssistant;
    if (plan.usePrefillOnly && idx < out.length - 1) {
                                                                                      
      out.splice(idx + 1);
    }
  }

  if (plan.userNudge !== undefined && plan.userNudge.length > 0) {
    const nudgeText =
      plan.ledgerInlineTag !== undefined
        ? `${plan.userNudge}\n${plan.ledgerInlineTag}`
        : plan.userNudge;
    const nudge = createUserMessage(nudgeText);
    nudge.attributes = {
      source: 'completion_guard',
      bypassMaxSteps: false,
    };
    out.push(nudge);
  }

  return out;
}

   
                                                                                                   
                                                                                                 
                                                                
   
export function injectInlineLedgerIntoLastTool(
  messages: readonly Message[],
  inlineTag: string,
  extraNote?: string,
): readonly Message[] | undefined {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i]!;
    if (msg.role !== 'tool') continue;
    const existingText = msg.content
      .filter((p) => p.type === 'text')
      .map((p) => p.text)
      .join('\n');
    if (existingText.includes(inlineTag)) return undefined;
    const payload = extraNote !== undefined ? `${inlineTag}\n${extraNote}` : inlineTag;
    const updated: ToolMessage = {
      ...msg,
      content: [...msg.content, { type: 'text', text: `\n\n${payload}` }],
    };
    const out = messages.slice();
    out[i] = updated;
    return out;
  }
  return undefined;
}

const THINKING_REJECTION_RE =
  /\b(?:invalid\s+signature|signature\s+mismatch|thinking\s+block|redacted_thinking|modified\s+thinking|unsigned\s+thinking|reasoning_content)\b/i;

const PREFILL_REJECTION_RE =
  /\b(?:prefill|assistant\s+message\s+(?:cannot|must\s+not)\s+be\s+last|conversation\s+must\s+end\s+with\s+(?:a\s+)?user)\b/i;

function errorToText(error: unknown): string {
  if (error === undefined || error === null) return '';
  return typeof error === 'string'
    ? error
    : error instanceof Error
      ? `${error.name} ${error.message}`
      : JSON.stringify(error);
}

function looksHttp400(text: string): boolean {
  return (
    /\b400\b/.test(text) ||
    /invalid_request_error/i.test(text) ||
    /bad\s*request/i.test(text)
  );
}

export function isThinkingTamperRejection(error: unknown): boolean {
  const text = errorToText(error);
  return looksHttp400(text) && THINKING_REJECTION_RE.test(text);
}

export function isPrefillRejection(error: unknown): boolean {
  const text = errorToText(error);
  return looksHttp400(text) && PREFILL_REJECTION_RE.test(text);
}
