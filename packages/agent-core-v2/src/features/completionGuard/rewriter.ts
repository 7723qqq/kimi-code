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

import { ITEM_ROLLBACK_STATUSES } from '#/agent/checkpoint/checkpointService';
import type { VerifyDelta } from '#/features/returnShaping/types';
import type { EffectiveChecksConfig, EffectiveGuardPolicy, RewriteLanguage } from './completionGuardConfig';
import type { InvariantFinding } from './invariants';
import type {
  GoalCheckResult,
  HostVerifyInjection,
  RewritePlan,
  RollbackReceipt,
  VerifySource,
  Violation,
  WorkState,
} from './types';
import { suggestedVerifyCommand, verifyCommandCoversFiles } from './verifyScope';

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

function verificationAdvice(state: WorkState, lang: RewriteLanguage): string | undefined {
  if (state.verificationPending) {
    return lang === 'zh'
      ? '验证已在后台运行，请查看该任务的最终结果，避免重复启动。'
      : 'Verification is already running in the background. Check its final result instead of starting it again.';
  }
  const e2e = state.editedFiles.some((file) => /(?:^|[\\/])e2e[\\/]/i.test(file));
  const fixture = state.editedFiles.some((file) => /(?:^|[\\/])(?:__fixtures__|fixtures?)[\\/]/i.test(file));
  if (!state.noTestsRan && !e2e && !fixture) return undefined;
  const target = fixture
    ? (lang === 'zh' ? '引用该夹具的用例' : 'a test that uses the fixture')
    : (lang === 'zh' ? '覆盖改动的用例' : 'a test covering the changes');
  if (lang === 'zh') {
    const runner = e2e ? '项目的 E2E 测试命令' : '项目的测试命令';
    return `${state.noTestsRan ? '上次没有执行任何测试。' : ''}请用${runner}运行${target}，确认实际执行的用例数。`;
  }
  const runner = e2e ? "the project's E2E runner" : "the project's test runner";
  return `${state.noTestsRan ? 'No tests ran. ' : ''}Use ${runner} to run ${target} and confirm the test count.`;
}

function buildVerifyHint(
  state: WorkState,
  goalCheck: GoalCheckResult | undefined,
  goalCheckCmd?: string,
): string {
  const files = state.editedFiles;
  const lastVerifyCmd = state.lastVerifyCmd?.trim() ?? '';
  if (
    lastVerifyCmd.length > 0 && lastVerifyCmd.length <= 160 &&
    !/[;&|\r\n<>]/.test(lastVerifyCmd) &&
    (files.length === 0 || verifyCommandCoversFiles(lastVerifyCmd, files))
  ) {
    return lastVerifyCmd;
  }
  const trimmedGoalCmd = goalCheckCmd?.trim() ?? '';
  if (
    trimmedGoalCmd.length > 0 &&
    (files.length === 0 || goalCheckMatchesEdits(trimmedGoalCmd, files))
  ) {
    return trimmedGoalCmd;
  }
  const suggested = suggestedVerifyCommand(files);
  if (suggested !== undefined) return suggested;
  if (trimmedGoalCmd.length > 0) {
    return trimmedGoalCmd;
  }
  if (goalCheck !== undefined) {
    return 'the configured verification / goal-check command';
  }
  return 'the relevant build/test verification command';
}

export interface StepGuidanceInput {
  readonly state: WorkState;
  readonly policy: EffectiveGuardPolicy;
  readonly goalCheck?: GoalCheckResult;
  readonly remainingCount?: number;
  readonly activeItemLabel?: string;
  readonly findings?: readonly InvariantFinding[];
}

export function buildStepGuidance(input: StepGuidanceInput): string | undefined {
  const { state, policy } = input;
  const lang = policy.rewriteLanguage;
  const verifyHint = buildVerifyHint(state, input.goalCheck, policy.checks.goalCheckCmd);
  const edited = formatEditedShort(state.editedFiles);
  const lineNote =
    state.unverifiedLines > 0
      ? lang === 'zh'
        ? `（约 ${state.unverifiedLines} 行）`
        : ` (~${state.unverifiedLines} lines)`
      : '';
  const hasUnverified = state.editedFiles.length > 0;
  const hasFailed = state.lastVerifyExit !== undefined && state.lastVerifyExit !== 0;
  const parts: string[] = [];
  const advice = verificationAdvice(state, lang);
  const needsVerification = hasUnverified || hasFailed;
  if (needsVerification && advice !== undefined && (!hasFailed || state.verificationPending || state.noTestsRan)) {
    parts.push(advice);
  } else if (hasFailed) {
    const errorLine = extractErrorHeadline(state.lastVerifyTail);
    const errorLoc = extractErrorLocation(state.lastVerifyTail);
    if (lang === 'zh') {
      const locPart = errorLoc !== undefined ? `，位置 ${errorLoc}` : '';
      const errPart = errorLine !== undefined ? `：${errorLine}` : '';
      parts.push(
        `进度检查：上次验证失败（exit ${state.lastVerifyExit}${locPart}${errPart}）。先修复该问题，再重跑 ${verifyHint}。`,
      );
    } else {
      const locPart = errorLoc !== undefined ? ` at ${errorLoc}` : '';
      const errPart = errorLine !== undefined ? `: ${errorLine}` : '';
      parts.push(
        `Progress check: last verification failed (exit ${state.lastVerifyExit}${locPart}${errPart}). Fix that first, then re-run ${verifyHint}.`,
      );
    }
  } else if (hasUnverified) {
    if (lang === 'zh') {
      parts.push(
        `进度检查：已修改 ${edited}${lineNote}，尚未验证。下一步：运行 ${verifyHint} 验证这些改动，验证后再总结。`,
      );
    } else {
      parts.push(
        `Progress check: edited ${edited}${lineNote}, not verified yet. Next: run ${verifyHint} to verify these edits before summarizing.`,
      );
    }
  }
  const remaining = input.remainingCount ?? 0;
  if (remaining > 0 || input.activeItemLabel !== undefined) {
    const itemPart =
      input.activeItemLabel !== undefined ? ` (current: ${input.activeItemLabel})` : '';
    const zhItemPart =
      input.activeItemLabel !== undefined ? `（当前：${input.activeItemLabel}）` : '';
    if (lang === 'zh') {
      parts.push(`目标进度：仍有 ${remaining > 0 ? `${remaining} 项` : '未完成项'}${zhItemPart}。`);
    } else {
      parts.push(
        `Goal progress: ${remaining > 0 ? `${remaining} item(s)` : 'unfinished item(s)'} remain${itemPart}.`,
      );
    }
  }
  for (const finding of input.findings ?? []) {
    if (finding.code === 'unverified_line_budget') continue;
    parts.push(`Guard(${finding.code}): ${finding.message}`);
  }
  return parts.length === 0 ? undefined : parts.join(' ');
}

const ANSI_ESCAPE_RE = /\u001B\[[0-9;]*[A-Za-z]/g;

function stripAnsi(text: string): string {
  return text.replace(ANSI_ESCAPE_RE, '');
}

function extractErrorHeadline(tail: string | undefined): string | undefined {
  if (tail === undefined) return undefined;
  const clean = stripAnsi(tail);
  const lines = clean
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
  const clean = stripAnsi(tail);
  const rust = /-->\s*([^\s:]+:\d+(?::\d+)?)/.exec(clean);
  if (rust?.[1] !== undefined) return rust[1];
  const py = /File\s+"([^"]+)",\s+line\s+(\d+)/.exec(clean);
  if (py?.[1] !== undefined && py[2] !== undefined) return `${py[1]}:${py[2]}`;
  const ts = /([^\s()]+?\.(?:ts|tsx|js|jsx|mjs|rs|go|py))\((\d+),(\d+)\)/.exec(clean);
  if (ts?.[1] !== undefined && ts[2] !== undefined) return `${ts[1]}:${ts[2]}:${ts[3]}`;
  const generic = /([^\s:()]+\.(?:rs|ts|tsx|js|jsx|go|py):\d+(?::\d+)?)/.exec(clean);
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

const MAX_STEERING_SUFFIX_CHARS = 380;

function clipSteeringText(raw: string, maxChars: number): string {
  const cleaned = raw.replaceAll(/\s+/g, ' ').trim();
  return cleaned.length <= maxChars ? cleaned : `${cleaned.slice(0, maxChars - 3)}...`;
}

function buildCognitiveSteeringSuffix(
  lang: RewriteLanguage,
  options?: {
    readonly verifyDelta?: VerifyDelta;
    readonly eliminatedHypotheses?: readonly string[];
    readonly priorRecipeHint?: string;
    readonly consecutiveNoProgress?: number;
  },
): string {
  const parts: string[] = [];
  const delta = options?.verifyDelta;
  const noProgress = options?.consecutiveNoProgress ?? 0;
  if (delta !== undefined) {
    if (delta.regressed.length > 0) {
      const sample = delta.regressed
        .slice(0, 2)
        .map((s) => clipSteeringText(s, 48))
        .join(', ');
      parts.push(
        lang === 'zh'
          ? `【差分反思】上一步改动引入了 ${delta.regressed.length} 项新回归（${sample}），优先检查最近修改的副作用或回退该改动。`
          : ` Diff critique: the last edit introduced ${delta.regressed.length} regression(s) (${sample}); inspect side effects of your recent change or revert it before proceeding.`,
      );
    } else if (delta.fixed.length > 0 && delta.unchanged.length > 0) {
      parts.push(
        lang === 'zh'
          ? `【差分反思】方向正确，已收敛 ${delta.fixed.length} 项；保留已有改动，按同一模式推进剩余 ${delta.unchanged.length} 项。`
          : ` Diff critique: converging (${delta.fixed.length} fixed); keep existing edits intact and apply the same pattern to the remaining ${delta.unchanged.length} item(s).`,
      );
    } else if (delta.fixed.length === 0 && delta.unchanged.length > 0 && noProgress >= 1) {
      parts.push(
        lang === 'zh'
          ? `【差分反思】上一步改动未消除任何红项（${delta.unchanged.length} 项未变），说明尚未触及根因，停止微调。`
          : ` Diff critique: last edit fixed 0 items (${delta.unchanged.length} unchanged); root cause is elsewhere—stop tweaking the same spot.`,
      );
    }
  }

  const eliminated = (options?.eliminatedHypotheses ?? [])
    .map((h) => clipSteeringText(h, 64))
    .filter((h) => h.length > 0)
    .slice(0, 2);
  if (eliminated.length > 0) {
    const list = eliminated.join(' / ');
    parts.push(
      lang === 'zh'
        ? `【已证伪路径】勿再重复：${list}。先用 Read/Grep 核实证据，再提出一个正交的新假设。`
        : ` Ruled-out paths (do not retry): ${list}. Use Read/Grep for fresh evidence and form an orthogonal hypothesis before editing.`,
    );
  } else if (noProgress >= 2) {
    parts.push(
      lang === 'zh'
        ? `【换支提醒】已连续 ${noProgress} 步无进展，切换为侦察模式：先 Read/Grep 检查上游调用与真实定义，提出与前两次不同的新假设后再改。`
        : ` Pivot required: ${noProgress} consecutive steps made no progress. Switch to recon mode—use Read/Grep to inspect upstream callers/definitions and form a genuinely different hypothesis before editing.`,
    );
  }

  if (options?.priorRecipeHint !== undefined && options.priorRecipeHint.trim().length > 0) {
    const hint = clipSteeringText(options.priorRecipeHint, 100);
    parts.push(
      lang === 'zh'
        ? `【历史参考（先核实再采用）】同类报错曾通过以下方式解决：${hint}。`
        : ` Prior hint (verify before applying): a similar failure was previously resolved via: ${hint}.`,
    );
  }

  if (parts.length === 0) return '';
  const joined = parts.join('');
  return joined.length <= MAX_STEERING_SUFFIX_CHARS
    ? joined
    : `${joined.slice(0, MAX_STEERING_SUFFIX_CHARS - 3)}...`;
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
    readonly findings?: readonly InvariantFinding[];
    readonly verifyDelta?: VerifyDelta;
    readonly rollbackReceipt?: RollbackReceipt;
    readonly eliminatedHypotheses?: readonly string[];
    readonly priorRecipeHint?: string;
    readonly consecutiveNoProgress?: number;
  },
): string {
  const verifyHint = buildVerifyHint(state, goalCheck, goalCheckCmd);
  const edited = formatEditedShort(state.editedFiles);
  const hasHallucinated = violations.some((v) => v.code === 'hallucinated_pass');
  const oracleViolation = violations.find((v) => v.code === 'oracle_tampering');
  const cheatViolation = violations.find(
    (v) => v.code === 'stub_or_skeleton_added' || v.code === 'test_cheating_in_diff',
  );
  const pseudoBlockerViolation = violations.find((v) => v.code === 'pseudo_blocker_rejected');
  const orphanViolation = violations.find((v) => v.code === 'orphan_unwired_module');
  const hasFailed = violations.some((v) => v.code === 'verification_failed');
  const hasUnverified = violations.some((v) => v.code === 'unverified_edits');
  const hasRemaining = violations.some((v) => v.code === 'goal_remaining');
  const findings = options?.findings ?? [];
  const hasBlindWrite = findings.some((f) => f.code === 'blind_write');
  const hasRedundantLoop = findings.some((f) => f.code === 'redundant_action_loop');
  const invariantNoteZh =
    (hasBlindWrite ? ' 注意：先读取目标文件上下文再修改，避免盲改。' : '') +
    (hasRedundantLoop ? ' 停止重复相同无效调用，换一种定位或修复策略。' : '');
  const invariantNoteEn =
    (hasBlindWrite ? ' Read target file context before editing instead of blind-writing.' : '') +
    (hasRedundantLoop ? ' Stop repeating the same failing call; change approach.' : '');
  const hostRan = options?.hostVerifyAlreadyRan === true;
  const diagTail = hostRan ? (options?.hostVerifyOutput ?? state.lastVerifyTail) : state.lastVerifyTail;
  const errorLine = extractErrorHeadline(diagTail);
  const errorLoc = extractErrorLocation(diagTail);
  const nextHint =
    options?.activeItemLabel ?? extractNextRemainingHint(goalCheck, state.lastAssistantText);
  if (!hostRan && !oracleViolation && !cheatViolation && !orphanViolation && !options?.rollbackReceipt) {
    const advice = verificationAdvice(state, lang);
    if (advice && (state.verificationPending || state.noTestsRan || (hasUnverified && !hasFailed && !hasRemaining))) {
      return advice;
    }
  }
  const remainingNoteEn =
    goalCheck?.redCount ? ` (${goalCheck.redCount} items still remain.)` : '';
  const remainingNoteZh =
    goalCheck?.redCount ? `（仍有 ${goalCheck.redCount} 项未清零。）` : '';
  const quarantineEn =
    options?.quarantinedItemId !== undefined
      ? ` Quarantined stuck item "${options.quarantinedItemId}"; pivot immediately to the next item.`
      : '';
  const quarantineZh =
    options?.quarantinedItemId !== undefined
      ? ` 已隔离卡住项 "${options.quarantinedItemId}"，立即切换到下一项。`
      : '';
  const steering = buildCognitiveSteeringSuffix(lang, options);

  if (lang === 'zh') {
    const contradiction = hasHallucinated
      ? '【状态矛盾】上一版草稿声称已通过验证，但客观轨迹显示仍未验证/验证失败/仍有红项。'
      : '';
    if (oracleViolation !== undefined) {
      return `${contradiction}停一下——刚才的改动触发了不可变裁判门禁（${clipSteeringText(oracleViolation.message, 160)}）。禁止删除/弱化既有测试断言、跳过用例或放宽 tsconfig/lint 严格度；立即恢复被篡改的测试或配置契约，改为修复真实业务代码；全部修改完成后再运行 ${verifyHint} 验证。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
    }
    if (cheatViolation !== undefined) {
      return `${contradiction}停一下——diff 静态探针拦截了作弊或占位实现（${clipSteeringText(cheatViolation.message, 160)}）。移除 todo!/unimplemented!/占位异常/@ts-ignore 等绕过写法，按真实逻辑补齐完整实现；全部修改完成后再运行 ${verifyHint} 验证。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
    }
    if (orphanViolation !== undefined) {
      return `${contradiction}停一下——接线门禁检测到孤儿模块（${clipSteeringText(orphanViolation.message, 160)}）。将该模块接入真实入口/调用链；全部修改完成后再运行 ${verifyHint} 验证，不要提交无人引用的孤立文件。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
    }
    if (pseudoBlockerViolation !== undefined && !hasFailed && !hasUnverified) {
      const targetPart = nextHint !== undefined ? `当前未完成项：${nextHint}。` : '';
      return `${contradiction}停一下——当前仍有未完成项，不要询问“要不要继续”或按人类工时主动分批收尾。${targetPart}直接调用工具继续推进；完成全部剩余工作后再运行 ${verifyHint} 验证。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
    }
    if (hostRan) {
      if (errorLoc !== undefined || (goalCheck !== undefined && !goalCheck.ok && nextHint === undefined)) {
        const locPart = errorLoc !== undefined ? `，位置 ${errorLoc}` : '';
        const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
        return `${contradiction}宿主刚刚已执行 ${verifyHint}（exit ${goalCheck?.exitCode ?? '非0'}）${locPart}${errDetail}。不要重复运行验证或浏览目录，直接读取并修复上述报错位置。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
      }
      if (nextHint !== undefined) {
        const firstTok = extractFirstItemToken(nextHint);
        const locateZh =
          firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
            ? `直接用 rg/grep 搜索 "${firstTok}" 定位并补齐`
            : `直接读取并处理 ${nextHint}`;
        return `${contradiction}宿主刚刚已执行 ${verifyHint}，当前仍未清零${remainingNoteZh}${quarantineZh}已知未完成项：${nextHint}。不要在修改前重复运行 ${verifyHint} 或 ls/pwd/find，${locateZh}。${invariantNoteZh}${steering}`;
      }
      return `${contradiction}宿主刚刚已执行 ${verifyHint}${remainingNoteZh}不要重复运行验证或浏览目录，直接处理失败/剩余项。${invariantNoteZh}${steering}`;
    }
    if (hasFailed) {
      const locPart = errorLoc !== undefined ? `，位置 ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
      return `${contradiction}停一下——不要先跑 ls/pwd/find。最近验证以退出码 ${state.lastVerifyExit ?? '非0'} 失败${locPart}${errDetail}。直接读取并修复该报错位置；完成全部剩余修改后，再运行 ${verifyHint} 验证；目标尚未达成，不要输出总结汇报。${remainingNoteZh}${quarantineZh}${invariantNoteZh}${steering}`;
    }
    if (hasUnverified && !hasRemaining) {
      return `${contradiction}停一下——我刚改完 ${edited}${state.unverifiedLines > 0 ? `（约 ${state.unverifiedLines} 行）` : ''} 还没验证。不要先跑 ls、pwd、find 或查 manifest，下一步直接调用工具运行 ${verifyHint} 验证这些改动；完成条件尚未满足，不要提前汇报收工。${remainingNoteZh}${invariantNoteZh}${steering}`;
    }
    if (hasRemaining) {
      if (nextHint !== undefined) {
        const firstTok = extractFirstItemToken(nextHint);
        const locateZh =
          firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
            ? `直接用 rg/grep 搜索 "${firstTok}" 定位文件`
            : `直接读取并处理 ${nextHint}`;
        return `${contradiction}停一下——不要先跑 ls、pwd、find 或重新搜索 manifest，也不要输出总结汇报。${quarantineZh}当前目标尚未清零${remainingNoteZh}已知未完成项：${nextHint}。${locateZh}；完成全部剩余项后再运行 ${verifyHint} 验证。${invariantNoteZh}${steering}`;
      }
      return `${contradiction}停一下——不要先跑无意义的 ls/pwd/find，也不要输出总结汇报。当前目标尚未达成${remainingNoteZh}直接调用工具继续处理剩余项；全部完成后再运行 ${verifyHint} 验证。${invariantNoteZh}${steering}`;
    }
    return `${contradiction}停一下——完成条件尚未满足，不要输出总结汇报。直接调用工具继续推进；完成全部剩余工作后再运行 ${verifyHint} 验证。${invariantNoteZh}${steering}`;
  }

  const contradictionEn = hasHallucinated
    ? 'CONTRADICTION: the previous draft claimed verification passed, but objective tool state shows it did NOT. '
    : '';
  const rollbackReceipt = options?.rollbackReceipt;
  if (rollbackReceipt !== undefined) {
    return `${contradictionEn}${formatRollbackReceipt(rollbackReceipt, lang, verifyHint)}${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (oracleViolation !== undefined) {
    return `${contradictionEn}Stop — my recent diff tripped the immutable oracle gate (${clipSteeringText(oracleViolation.message, 160)}). Do NOT weaken/remove existing test assertions, skip tests, or relax tsconfig/lint strictness; restore the test/config contract immediately, fix the real implementation instead; re-run ${verifyHint} once all fixes are in place.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (cheatViolation !== undefined) {
    return `${contradictionEn}Stop — diff anti-cheat blocked a stub or suppression (${clipSteeringText(cheatViolation.message, 160)}). Remove todo!/unimplemented!/NotImplementedError/@ts-ignore/skip bypasses, implement the real logic completely; re-run ${verifyHint} once all fixes are in place.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (orphanViolation !== undefined) {
    return `${contradictionEn}Stop — wiring gate detected an unwired orphan module (${clipSteeringText(orphanViolation.message, 160)}). Wire it into its real entrypoint/caller; verify with ${verifyHint} once the wiring is complete instead of leaving dead standalone files.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (pseudoBlockerViolation !== undefined && !hasFailed && !hasUnverified) {
    const targetPart = nextHint !== undefined ? ` Remaining item(s): ${nextHint}.` : '';
    return `${contradictionEn}Stop — work is still unfinished; do NOT ask whether to continue or defer batches based on human effort estimates.${targetPart} Continue with the remaining work directly; once everything is complete, verify with ${verifyHint}.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (hostRan) {
    if (errorLoc !== undefined || (goalCheck !== undefined && !goalCheck.ok && nextHint === undefined)) {
      const locPart = errorLoc !== undefined ? ` at ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? ` (${errorLine})` : '';
      return `${contradictionEn}Verification ${verifyHint} JUST ran above (exit ${goalCheck?.exitCode ?? 'non-zero'})${locPart}${errDetail}. Do NOT re-run ${verifyHint} before editing and do NOT run ls/pwd/find. Read/fix that exact failing item directly.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
    }
    if (nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const locateEn =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `Use rg/grep or Read directly for "${firstTok}" (do not guess paths or run ls/pwd/find)`
          : `Open and fix/port ${nextHint} directly`;
      return `${contradictionEn}Verification ${verifyHint} JUST ran above${remainingNoteEn}${quarantineEn} Known failing/remaining item(s): ${nextHint}. Do NOT re-run ${verifyHint} before making edits. ${locateEn}.${invariantNoteEn}${steering}`;
    }
    return `${contradictionEn}Verification ${verifyHint} JUST ran above${remainingNoteEn} Do NOT re-run it before editing or run ls/pwd/find; read/fix the reported failure(s) directly.${invariantNoteEn}${steering}`;
  }
  if (hasFailed) {
    const locPart = errorLoc !== undefined ? ` at ${errorLoc}` : '';
    const errDetail = errorLine !== undefined ? ` (${errorLine})` : '';
    return `${contradictionEn}Do NOT run ls, pwd, or find first — verification already failed with exit ${state.lastVerifyExit ?? 'non-zero'}${locPart}${errDetail}. Read/fix that exact location directly; once all remaining changes are in place, re-run ${verifyHint}. The completion condition is NOT met; do not summarize or stop.${remainingNoteEn}${quarantineEn}${invariantNoteEn}${steering}`;
  }
  if (hasUnverified && !hasRemaining) {
    const lineNote = state.unverifiedLines > 0 ? ` (~${state.unverifiedLines} lines)` : '';
    return `${contradictionEn}Do NOT run ls, pwd, find, or search for manifest first. I have not verified ${edited}${lineNote} yet. The immediate unblocked step is strictly running ${verifyHint} via tool call to verify those edits. The completion condition is NOT met; do not summarize or stop.${remainingNoteEn}${invariantNoteEn}${steering}`;
  }
  if (hasRemaining) {
    if (nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const locateEn =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `Use rg/grep for "${firstTok}" to locate its source/target path directly (do not guess paths or run ls/pwd/find)`
          : `Open and port ${nextHint} directly`;
      return `${contradictionEn}Do NOT run ls, pwd, find, or search for manifest first, and do not summarize or stop.${quarantineEn} The completion condition is NOT met${remainingNoteEn} Known remaining item(s): ${nextHint}. ${locateEn}. Complete all remaining items first, then re-run ${verifyHint} to verify.${invariantNoteEn}${steering}`;
    }
    return `${contradictionEn}Do NOT run needless ls, pwd, or find, and do not summarize or stop. The completion condition is NOT met${remainingNoteEn} Continue with all remaining items directly; once everything is complete, re-run ${verifyHint} to verify.${invariantNoteEn}${steering}`;
  }
  return `${contradictionEn}The completion condition is NOT met. Do not summarize or stop; continue with the remaining work, then run ${verifyHint} via tool call once it is complete.${invariantNoteEn}${steering}`;
}

export function formatRollbackReceipt(
  receipt: RollbackReceipt,
  lang: RewriteLanguage,
  verifyHint: string,
): string {
  const codes = receipt.violationCodes.join(', ');
  const touched = [...receipt.restoredTracked, ...receipt.removedUntracked];
  const fileSummary =
    touched.length === 0 ? 'none' : formatEditedShort(touched);
  if (receipt.status === ITEM_ROLLBACK_STATUSES.HEAD_MOVED) {
    return lang === 'zh'
      ? `[回滚未执行 ${receipt.attempt}/${receipt.maxAttempts}] 检测到回合内 HEAD 已移动，无法自动回滚。违规码：${codes}。请直接修复违规或撤回问题提交后再运行 ${verifyHint}。`
      : `[Rollback skipped ${receipt.attempt}/${receipt.maxAttempts}] HEAD moved during this turn; automatic rollback was refused. Violations: ${codes}. Fix the issue or revert the bad commit directly, then re-run ${verifyHint}.`;
  }
  if (lang === 'zh') {
    const restoredPart =
      receipt.restoredTracked.length > 0
        ? `已恢复：${formatEditedShort(receipt.restoredTracked)}`
        : '';
    const removedPart =
      receipt.removedUntracked.length > 0
        ? `已删除新建：${formatEditedShort(receipt.removedUntracked)}`
        : '';
    const details = [restoredPart, removedPart].filter((part) => part.length > 0).join('；');
    return `[回滚记录 ${receipt.attempt}/${receipt.maxAttempts}] 违规码：${codes}。本段改动已回滚至上一绿灯快照（${details || fileSummary}），不要假定此前编辑仍在磁盘上。请按完整要求重新实现并通过 ${verifyHint}。`;
  }
  const restoredPart =
    receipt.restoredTracked.length > 0
      ? `restored=${formatEditedShort(receipt.restoredTracked)}`
      : '';
  const removedPart =
    receipt.removedUntracked.length > 0
      ? `removed=${formatEditedShort(receipt.removedUntracked)}`
      : '';
  const details = [restoredPart, removedPart].filter((part) => part.length > 0).join(', ');
  return `[Rollback receipt ${receipt.attempt}/${receipt.maxAttempts}] Violations: ${codes}. Reverted changes back to the last green snapshot (${details || fileSummary}); do not assume previous edits remain on disk. Re-implement cleanly and verify with ${verifyHint}.`;
}

function hostVerificationNudge(verify: HostVerifyInjection, lang: RewriteLanguage): string {
  if (verify.timedOut) {
    return lang === 'zh'
      ? `[宿主执行 ${verify.command} 超时] 不要盲目改代码；先确认命令为何挂起或缩小验证范围，再继续。`
      : `[Host command ${verify.command} timed out] Do not blindly edit code to fix a timeout; diagnose why it hung or run a narrower check.`;
  }
  return lang === 'zh'
    ? `[宿主已执行 ${verify.command}] 请勿重复运行验证；直接修复/补齐上述输出中的失败项或剩余项。`
    : `[Host ran ${verify.command}] Do NOT re-run verification before editing; directly fix/port the failing or remaining item(s) shown above.`;
}

export function buildUserNudge(
  violations: readonly Violation[],
  lang: RewriteLanguage,
  state?: WorkState,
  goalCheckCmd?: string,
  goalCheck?: GoalCheckResult,
  activeItemLabel?: string,
  rollbackReceipt?: RollbackReceipt,
  consecutiveNoProgress = 1,
): string {
  const oracleViolation = violations.find((v) => v.code === 'oracle_tampering');
  const cheatViolation = violations.find(
    (v) => v.code === 'stub_or_skeleton_added' || v.code === 'test_cheating_in_diff',
  );
  const pseudoBlockerViolation = violations.find((v) => v.code === 'pseudo_blocker_rejected');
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
  const prefixZh = '[完成检查] ';
  const prefixEn = '[Completion check] ';

  if (rollbackReceipt !== undefined) {
    return `${lang === 'zh' ? prefixZh : prefixEn}${formatRollbackReceipt(rollbackReceipt, lang, verifyHint)}`;
  }

  const orphan = violations.find((v) => v.code === 'orphan_unwired_module');
  if (state && !oracleViolation && !cheatViolation && !orphan) {
    const prefix = lang === 'zh' ? prefixZh : prefixEn;
    const onlyMissingProof = hasUnverified && !hasRemaining && !hasFailed;
    if (onlyMissingProof && !state.verificationPending && consecutiveNoProgress > 1) {
      return lang === 'zh'
        ? `${prefix}仍缺少验证结果。请查找覆盖改动的现有用例，或用最小复现检查实际行为。`
        : `${prefix}Still missing a verification result. Find a test that exercises the change or run a minimal reproduction.`;
    }
    if (onlyMissingProof || state.verificationPending || state.noTestsRan) {
      const advice = verificationAdvice(state, lang);
      if (advice !== undefined) {
        if (state.editedFiles.length === 0) return `${prefix}${advice}`;
        const edited = formatEditedShort(state.editedFiles);
        return lang === 'zh' ? `${prefix}待验证：${edited}。${advice}` : `${prefix}${edited}: ${advice}`;
      }
    }
  }

  if (lang === 'zh') {
    if (oracleViolation !== undefined) {
      return `${prefixZh}不可变裁判门禁拦截：${clipSteeringText(oracleViolation.message, 160)}。恢复被修改的测试/配置契约，改为修复业务代码；全部修复完成后再重跑 ${verifyHint}。`;
    }
    if (cheatViolation !== undefined) {
      return `${prefixZh}反作弊探针拦截：${clipSteeringText(cheatViolation.message, 160)}。移除占位/跳过/类型压制代码，补齐真实实现；全部修复完成后再重跑 ${verifyHint}。`;
    }
    if (pseudoBlockerViolation !== undefined && !hasFailed && !hasUnverified) {
      return `${prefixZh}仍有未完成项，请直接继续处理；全部完成后再运行 ${verifyHint} 验证。`;
    }
    if (hasFailed) {
      const locPart = errorLoc !== undefined ? ` @ ${errorLoc}` : '';
      const errDetail = errorLine !== undefined ? `：${errorLine}` : '';
      return `${prefixZh}验证失败（exit ${state?.lastVerifyExit ?? '非0'}${locPart}${errDetail}）。请修复该位置；完成剩余修改后再重跑 ${verifyHint}。`;
    }
    if (hasUnverified && !hasRemaining && state !== undefined) {
      return `${prefixZh}未验证改动：${formatEditedShort(state.editedFiles)}。完成前请运行 ${verifyHint}。`;
    }
    if (hasRemaining && nextHint !== undefined) {
      const firstTok = extractFirstItemToken(nextHint);
      const actionZh =
        firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
          ? `可用 rg/grep 搜索 "${firstTok}"`
          : `请继续处理剩余项`;
      return `${prefixZh}已知剩余项：${nextHint}。${actionZh}。`;
    }
    return `${prefixZh}${violations.map((v) => v.message).join('；')}。请继续处理未完成工作。`;
  }

  if (oracleViolation !== undefined) {
    return `${prefixEn}Immutable oracle gate rejected diff: ${clipSteeringText(oracleViolation.message, 160)}. Restore test/config invariants, fix the production code instead; re-run ${verifyHint} once all fixes are in place.`;
  }
  if (cheatViolation !== undefined) {
    return `${prefixEn}Diff anti-cheat rejected change: ${clipSteeringText(cheatViolation.message, 160)}. Remove stubs/skips/suppressions, implement real logic; re-run ${verifyHint} once all fixes are in place.`;
  }
  if (pseudoBlockerViolation !== undefined && !hasFailed && !hasUnverified) {
    return `${prefixEn}Unfinished work remains; continue with the remaining work, then verify with ${verifyHint}.`;
  }
  if (hasFailed) {
    const locPart = errorLoc !== undefined ? ` @ ${errorLoc}` : '';
    const errDetail = errorLine !== undefined ? `: ${errorLine}` : '';
    return `${prefixEn}Verification failed (exit ${state?.lastVerifyExit ?? 'non-zero'}${locPart}${errDetail}). Fix that location; once all remaining changes are in place, re-run ${verifyHint}.`;
  }
  if (hasUnverified && !hasRemaining && state !== undefined) {
    return `${prefixEn}Unverified edits: ${formatEditedShort(state.editedFiles)}. Run ${verifyHint} before finishing.`;
  }
  if (hasRemaining && nextHint !== undefined) {
    const firstTok = extractFirstItemToken(nextHint);
    const actionEn =
      firstTok !== undefined && !firstTok.includes('/') && !firstTok.includes('\\')
        ? `Search for "${firstTok}" with rg/grep`
        : `Continue with the remaining work`;
    return `${prefixEn}Known remaining item(s): ${nextHint}. ${actionEn}.`;
  }
  return `${prefixEn}${violations.map((v) => v.message).join('; ')}. Continue with the remaining work.`;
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
  readonly rollbackReceipt?: RollbackReceipt;
  readonly progressSig: string;
  readonly consecutiveNoProgress: number;
  readonly verifyCmd?: string;
  readonly verifySource?: VerifySource;
  readonly verifyDelta?: VerifyDelta;
  readonly eliminatedHypotheses?: readonly string[];
  readonly priorRecipeHint?: string;
}

export function buildRewritePlan(input: BuildPlanInput): RewritePlan {
  const { policy, state, violations, goalCheck } = input;
  const verifyCmd = input.verifyCmd ?? policy.checks.goalCheckCmd;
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
  const hasStructuralGate =
    input.rollbackReceipt !== undefined ||
    violations.some(
      (v) =>
        v.code === 'oracle_tampering' ||
        v.code === 'stub_or_skeleton_added' ||
        v.code === 'test_cheating_in_diff' ||
        v.code === 'orphan_unwired_module',
    );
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
          verifyCmd,
          {
            activeItemLabel: input.activeItemLabel,
            quarantinedItemId: input.quarantinedItemId,
            rollbackReceipt: input.rollbackReceipt,
            hostVerifyAlreadyRan,
            hostVerifyOutput: hostVerify?.outputText,
            findings: input.findings,
            verifyDelta: input.verifyDelta,
            eliminatedHypotheses: input.eliminatedHypotheses,
            priorRecipeHint: input.priorRecipeHint,
            consecutiveNoProgress: input.consecutiveNoProgress,
          },
        )
      : undefined,
    userNudge: !includeUserNudge
      ? undefined
      : hostVerifyAlreadyRan && !hasStructuralGate
        ? hostVerificationNudge(hostVerify, policy.rewriteLanguage)
        : buildUserNudge(
            violations,
            policy.rewriteLanguage,
            state,
            input.verifySource === 'inferred_verify' ? undefined : verifyCmd,
            goalCheck,
            input.activeItemLabel,
            input.rollbackReceipt,
            input.consecutiveNoProgress,
          ),
    useThinkingRewrite,
    usePrefillOnly,
    hostVerify,
    violations,
    invariants: (input.findings ?? []).map((f) => f.code),
    originalThinkingTail: state.lastAssistantThink?.slice(-500),
    ledgerInlineTag: input.ledgerInlineTag,
    quarantinedItemId: input.quarantinedItemId,
    activeItemLabel: input.activeItemLabel,
    rollbackReceipt: input.rollbackReceipt,
    progressSig: input.progressSig,
    consecutiveNoProgress: input.consecutiveNoProgress,
    remainingBefore: goalCheck?.redCount,
    cacheReadBefore: state.lastAssistantUsage?.inputCacheRead,
    verifySource: input.verifySource,
    verifyCmd: verifyCmd.length > 0 ? verifyCmd : undefined,
    createdAt: new Date().toISOString(),
  };
}

export function clampRewritePlanToPolicy(
  plan: RewritePlan,
  policy: EffectiveGuardPolicy,
): RewritePlan {
  const allowPrefill = policy.mode === 'prefill_thinking' && policy.supportsPrefill;
  const usePrefillOnly = plan.usePrefillOnly && allowPrefill;
  const allowThinking =
    usePrefillOnly ||
    (policy.thinkingMutable &&
      (policy.mode === 'thinking_only' || policy.mode === 'thinking_and_msg'));
  const useThinkingRewrite = plan.useThinkingRewrite && allowThinking;

  if (usePrefillOnly === plan.usePrefillOnly && useThinkingRewrite === plan.useThinkingRewrite) {
    return plan;
  }

  const fallbackNudge =
    plan.userNudge ??
    (plan.hostVerify !== undefined
      ? hostVerificationNudge(plan.hostVerify, policy.rewriteLanguage)
      : buildUserNudge(
          plan.violations,
          policy.rewriteLanguage,
          undefined,
          plan.verifyCmd,
          undefined,
          plan.activeItemLabel,
          plan.rollbackReceipt,
        ));

  return {
    ...plan,
    mode: policy.mode,
    usePrefillOnly,
    useThinkingRewrite,
    rewrittenThinking: useThinkingRewrite ? plan.rewrittenThinking : undefined,
    userNudge: usePrefillOnly ? undefined : fallbackNudge,
    stripPrematureText: usePrefillOnly || policy.stripPrematureText,
  };
}

function rewriteAssistantContent(
  message: AssistantMessage,
  plan: RewritePlan,
  fallbackReasoningKey: string | undefined,
): ContentPart[] {
  if (plan.usePrefillOnly && plan.rewrittenThinking !== undefined) {
    const prefillText =
      plan.hostVerify === undefined && plan.ledgerInlineTag !== undefined && !plan.rewrittenThinking.includes(plan.ledgerInlineTag)
        ? `${plan.rewrittenThinking}\n${plan.ledgerInlineTag}`
        : plan.rewrittenThinking;
    const prefill: ThinkPart = {
      type: 'think',
      think: prefillText,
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

  for (let i = 0; i < message.content.length; i += 1) {
    const part = message.content[i]!;
    if (plan.useThinkingRewrite && plan.rewrittenThinking !== undefined && part.type === 'think') {
      if (i !== lastThinkIndex) continue;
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

function resolveTargetAssistantIndex(messages: readonly Message[], plannedIndex: number): number {
  if (plannedIndex >= 0 && plannedIndex < messages.length && messages[plannedIndex]?.role === 'assistant') {
    return plannedIndex;
  }
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    if (messages[i]?.role === 'assistant') return i;
  }
  return -1;
}

export function applyRewritePlan(
  messages: readonly Message[],
  plan: RewritePlan,
  fallbackReasoningKey?: string,
): readonly Message[] {
  const out = messages.slice();
  const idx = resolveTargetAssistantIndex(out, plan.targetAssistantIndex);
  const target = idx >= 0 ? out[idx] : undefined;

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

   
                                                                                                   
                                                                                                 
                                                                
   
export function trailingToolStart(messages: readonly Message[]): number {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    if (messages[index]!.role !== 'tool') return index + 1;
  }
  return 0;
}

export function injectInlineLedgerIntoLastTool(
  messages: readonly Message[],
  inlineTag: string,
  extraNote?: string,
  minIndex = 0,
): readonly Message[] | undefined {
  for (let i = messages.length - 1; i >= minIndex; i -= 1) {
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
