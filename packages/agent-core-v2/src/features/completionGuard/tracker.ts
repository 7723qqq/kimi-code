import { createHash } from 'node:crypto';
import { extractText, type Message } from '@moonshot-ai/core/llm/message';
import type { TokenUsage } from '@moonshot-ai/core/llm/usage';
import { basename } from 'pathe';

import { classifyToolCall, extractEditedPath, extractShellCommand, extractToolExitCode } from './classifier';
import type { EffectiveChecksConfig } from './completionGuardConfig';
import { isEmptyTestRun } from './implicitVerify';
import type { RepeatedActionInfo, WorkState } from './types';
import { isVerifiableEditTarget } from './verifyScope';

const MAX_TAIL_CHARS = 600;

function tailOf(text: string): string {
  const trimmed = text.trim();
  return trimmed.length <= MAX_TAIL_CHARS ? trimmed : trimmed.slice(trimmed.length - MAX_TAIL_CHARS);
}

function stemOfPath(filePath: string): string {
  const base = basename(filePath.replaceAll('\\', '/')).toLowerCase();
  const dot = base.lastIndexOf('.');
  return dot > 0 ? base.slice(0, dot) : base;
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

function estimateEditedLines(rawArgs: string | null): number {
  const args = parseJsonObject(rawArgs);
  if (args === undefined) return 0;
  for (const key of ['content', 'new_text', 'newText', 'new_string', 'newString', 'patch']) {
    const value = args[key];
    if (typeof value === 'string' && value.length > 0) {
      return value.split(/\r?\n/).length;
    }
  }
  return 0;
}

function parseWroteLines(text: string): number | undefined {
  const match = /\bwrote\s+(\d+)\s+lines?\b/i.exec(text);
  if (match?.[1] !== undefined) {
    const n = Number.parseInt(match[1], 10);
    if (Number.isInteger(n) && n > 0) return n;
  }
  return undefined;
}

function normalizeShellTarget(raw: string): string {
  return raw
    .trim()
    .replace(/^['"]|['"]$/g, '')
    .replaceAll('\\', '/')
    .replace(/^\.\//, '');
}

function relativeToRoot(raw: string, workspaceRoot: string | undefined): string {
  const normalized = normalizeShellTarget(raw);
  if (workspaceRoot === undefined || workspaceRoot.trim().length === 0) return normalized;
  const root = normalizeShellTarget(workspaceRoot).replace(/\/$/, '');
  const foldedRoot = process.platform === 'win32' ? root.toLowerCase() : root;
  const folded = process.platform === 'win32' ? normalized.toLowerCase() : normalized;
  if (folded === foldedRoot) return '';
  if (folded.startsWith(`${foldedRoot}/`)) return normalized.slice(root.length + 1);
  return normalized;
}

function targetsMatch(left: string, right: string, workspaceRoot: string | undefined): boolean {
  const a = relativeToRoot(left, workspaceRoot).toLowerCase();
  const b = relativeToRoot(right, workspaceRoot).toLowerCase();
  if (a.length === 0 || b.length === 0) return false;
  return a === b || a.endsWith(`/${b}`) || b.endsWith(`/${a}`);
}

function collectDeletedShellTargets(cmd: string): string[] {
  const out: string[] = [];
  const re = /\b(?:(?:git\s+rm)|(?:remove-item)|rm|unlink|del|erase)\b([^;&|\n]*)/gi;
  for (const match of cmd.matchAll(re)) {
    const segment = match[1] ?? '';
    for (const rawToken of segment.split(/\s+/)) {
      const token = rawToken.trim();
      if (token.length === 0) continue;
      if (token.startsWith('-') || token.startsWith('/')) continue;
      if (token.includes('*') || token.includes('?') || token.includes('$')) continue;
      if (!/\.[A-Za-z0-9]+$/.test(token)) continue;
      out.push(normalizeShellTarget(token));
    }
  }
  return out;
}

function collectShellReadPaths(cmd: string): string[] {
  const paths: string[] = [];
  if (/\b(?:cat|sed|head|tail|type|get-content|for\s+%f)\b/i.test(cmd)) {
    const tokens = cmd.match(/[\w./\\-]+\.(?:ts|tsx|js|jsx|mjs|rs|py|go|toml|json)/gi) ?? [];
    for (const tok of tokens) paths.push(tok);
  }
  return paths;
}

function normalizeActionSignature(name: string, rawArgs: string | null): string {
  const compact = (rawArgs ?? '').replaceAll(/\s+/g, ' ').trim();
  const digest = createHash('sha256').update(compact).digest('hex').slice(0, 16);
  return `${name}:${digest}`;
}

const INVALID_ARG_ERROR_RE =
  /(?:path\s+(?:is\s+)?required|old_text\s+not\s+found|invalid\s+json|cannot\s+be\s+empty|missing\s+required)/i;

interface PendingCallMeta {
  readonly kind: 'edit' | 'verify' | 'other';
  readonly target: string | undefined;
  readonly verifiableTargets: readonly string[];
  readonly cmd: string | undefined;
  readonly seq: number;
  readonly estimatedLines: number;
  readonly isEdit: boolean;
}

export interface DeriveWorkStateOptions {
  readonly editWatermarkSeq?: number;
  readonly workspaceRoot?: string;
}

export function deriveWorkState(
  messages: readonly Message[],
  checks: EffectiveChecksConfig,
  options?: DeriveWorkStateOptions,
): WorkState {
  const watermarkSeq = options?.editWatermarkSeq;
  const workspaceRoot = options?.workspaceRoot;
  const unverifiedLinesByTarget = new Map<string, number>();
  let unverifiedLines = 0;
  let seq = 0;
  const editedFiles = new Set<string>();
  const allEditedFiles = new Set<string>();
  const readFiles = new Set<string>();
  const readStems = new Set<string>();
  const blindWrites = new Set<string>();
  const actionCountsSinceEdit = new Map<string, { toolName: string; count: number }>();

  let unverifiedEditCount = 0;
  let lastEditSeq = 0;
  let lastVerifySeq = 0;
  let lastVerifyExit: number | undefined;
  let lastVerifyCmd: string | undefined;
  let lastVerifyTail: string | undefined;
  let lastErrorText: string | undefined;
  let invalidToolArgErrors = 0;

  const addUnverifiedLines = (target: string, amount: number): void => {
    if (amount <= 0) return;
    unverifiedLinesByTarget.set(target, (unverifiedLinesByTarget.get(target) ?? 0) + amount);
    unverifiedLines += amount;
  };

  const backgroundChecks = new Map<string, { meta: PendingCallMeta; taskId?: string }>();
  let noTestsRan = false;
  const recordVerification = (meta: PendingCallMeta, text: string, exit: number): void => {
    if (meta.seq < lastVerifySeq || meta.seq < lastEditSeq) return;
    noTestsRan = isEmptyTestRun(text);
    if (noTestsRan && exit === 0) return;
    lastVerifySeq = meta.seq;
    lastVerifyCmd = meta.cmd;
    lastVerifyTail = tailOf(text);
    lastVerifyExit = exit;
    if (exit !== 0) return;
    actionCountsSinceEdit.clear();
    editedFiles.clear();
    blindWrites.clear();
    unverifiedLinesByTarget.clear();
    unverifiedEditCount = 0;
    unverifiedLines = 0;
    invalidToolArgErrors = 0;
    lastErrorText = undefined;
  };

  let lastAssistantIndex = -1;
  let lastAssistantText = '';
  let lastAssistantThinkIndex = -1;
  let lastAssistantThink: string | undefined;
  let lastAssistantReasoningKey: string | undefined;
  let lastAssistantUsage: TokenUsage | undefined = undefined;
  let historyReasoningKey: string | undefined;

  const callsById = new Map<string, PendingCallMeta>();
  const failedCalls = new Set<string>();
  for (const message of messages) {
    if (message.role === 'tool' && message.attributes?.isError) failedCalls.add(message.toolCallId);
  }

  for (let i = 0; i < messages.length; i += 1) {
    const message = messages[i]!;
    if (message.role === 'user' && message.attributes?.source === 'async-tool') {
      const { toolCallId, origin } = message.attributes;
      if (toolCallId === undefined || origin?.kind !== 'task' || !('status' in origin)) continue;
      const check = backgroundChecks.get(toolCallId);
      if (!check || !('taskId' in origin) || typeof origin.taskId !== 'string') continue;
      if (check.taskId !== undefined && check.taskId !== origin.taskId) continue;
      const status = origin.status;
      if (status !== 'completed' && status !== 'failed' && status !== 'killed' &&
        status !== 'timed_out' && status !== 'lost') continue;
      backgroundChecks.delete(toolCallId);
      recordVerification(check.meta, extractText(message), status === 'completed' ? 0 : 1);
      continue;
    }
    if (message.role === 'assistant') {
      lastAssistantIndex = i;
      lastAssistantText = extractText(message);
      lastAssistantUsage = message.attributes?.usage;
      lastAssistantThinkIndex = -1;
      lastAssistantThink = undefined;
      lastAssistantReasoningKey = undefined;

      for (let p = 0; p < message.content.length; p += 1) {
        const part = message.content[p]!;
        if (part.type === 'think') {
          lastAssistantThinkIndex = p;
          lastAssistantThink = part.think;
          if (part.reasoningKey !== undefined) {
            lastAssistantReasoningKey = part.reasoningKey;
            historyReasoningKey = part.reasoningKey;
          }
        }
      }

      for (const call of message.toolCalls) {
        seq += 1;
        const classified = classifyToolCall(call, checks);
        const args = parseJsonObject(call.arguments);
        const nameLower = call.name.toLowerCase();
        const shellEdits = classified.shellEdits;
        const isEdit = classified.kind === 'edit' || shellEdits !== undefined;

        if (checks.readToolNames.has(nameLower)) {
          const readPath = extractEditedPath(args);
          if (readPath !== undefined) {
            readFiles.add(readPath);
            readStems.add(stemOfPath(readPath));
          }
        } else if (checks.shellToolNames.has(nameLower) && shellEdits === undefined) {
          const cmd = extractShellCommand(args);
          if (cmd !== undefined) {
            for (const p of collectShellReadPaths(cmd)) {
              readFiles.add(p);
              readStems.add(stemOfPath(p));
            }
          }
        }

        const sig = normalizeActionSignature(call.name, call.arguments);
        const beforeWatermark = watermarkSeq !== undefined && seq <= watermarkSeq;
        if (!isEdit && checks.shellToolNames.has(nameLower)) {
          const cmd = extractShellCommand(args);
          const deleted = cmd === undefined ? [] : collectDeletedShellTargets(cmd);
          if (deleted.length > 0 && !beforeWatermark) {
            for (const target of [...editedFiles]) {
              if (!deleted.some((candidate) => targetsMatch(target, candidate, workspaceRoot))) continue;
              editedFiles.delete(target);
              blindWrites.delete(target);
              unverifiedLinesByTarget.delete(target);
            }
            let remaining = 0;
            for (const file of editedFiles) remaining += unverifiedLinesByTarget.get(file) ?? 0;
            unverifiedLines = remaining;
          }
        }
        if (isEdit) {
          const targets =
            shellEdits !== undefined && shellEdits.targets.length > 0
              ? [...shellEdits.targets]
              : [classified.target ?? `<edited:${call.name}>`];
          const est =
            shellEdits !== undefined
              ? shellEdits.estimatedLines
              : estimateEditedLines(call.arguments);
          const verifiableTargets = targets.filter((target) =>
            isVerifiableEditTarget(target, workspaceRoot),
          );
          if (!beforeWatermark && (shellEdits !== undefined || !failedCalls.has(call.id))) {
            for (const target of targets) allEditedFiles.add(target);
            if (verifiableTargets.length > 0) {
              lastEditSeq = seq;
              unverifiedEditCount += 1;
              noTestsRan = false;
              const perTarget = Math.max(1, Math.ceil(est / verifiableTargets.length));
              for (const target of verifiableTargets) {
                editedFiles.add(target);
                addUnverifiedLines(target, perTarget);
                const stem = stemOfPath(target);
                if (!readFiles.has(target) && !readStems.has(stem)) {
                  blindWrites.add(target);
                } else {
                  blindWrites.delete(target);
                }
              }
            }
          }
          callsById.set(call.id, {
            kind: classified.kind,
            target: targets[0],
            verifiableTargets,
            cmd: classified.cmd,
            seq,
            estimatedLines: est,
            isEdit: true,
          });
        } else {
          if (!beforeWatermark) {
            const prev = actionCountsSinceEdit.get(sig);
            actionCountsSinceEdit.set(sig, {
              toolName: call.name,
              count: (prev?.count ?? 0) + 1,
            });
          }
          callsById.set(call.id, {
            kind: classified.kind,
            target: classified.target,
            verifiableTargets: [],
            cmd: classified.cmd,
            seq,
            estimatedLines: 0,
            isEdit: false,
          });
        }
      }
      continue;
    }

    if (message.role === 'tool') {
      const meta = callsById.get(message.toolCallId);
      if (meta !== undefined && watermarkSeq !== undefined && meta.seq <= watermarkSeq) {
        continue;
      }
      const text = extractText(message);
      const exitCode = extractToolExitCode(message);

      const isFailure =
        message.attributes?.isError === true || (exitCode !== undefined && exitCode !== 0);

      if (meta?.isEdit) {
        const reportedLines = parseWroteLines(text);
        if (reportedLines !== undefined && reportedLines > meta.estimatedLines) {
          const target = meta.verifiableTargets[0];
          if (target !== undefined) addUnverifiedLines(target, reportedLines - meta.estimatedLines);
        }
        if (!isFailure) {
          actionCountsSinceEdit.clear();
          invalidToolArgErrors = 0;
        }
      }

      if (isFailure) {
        lastErrorText = tailOf(text);
        if (INVALID_ARG_ERROR_RE.test(text)) {
          invalidToolArgErrors += 1;
        }
      } else {
                                                                                             
                                                                     
        lastErrorText = undefined;
      }

      if (meta?.kind === 'verify') {
        if (message.attributes?.detached === true) {
          const taskId = /^task_id:\s*(\S+)/m.exec(text)?.[1];
          backgroundChecks.set(message.toolCallId, { meta, taskId });
          continue;
        }
        const hasFailureText =
          /^(?:FAIL\s|FAILED\b|\(fail\)\s|ERROR\[E\d+\]:|AssertionError:|Traceback \(most recent call last\):)/m.test(text) ||
          /^\s*[1-9]\d*\s+(?:fail|failed|failures?)\b/im.test(text);
        const exit = isFailure && !exitCode ? 1 : (exitCode ?? (hasFailureText ? 1 : 0));
        recordVerification(meta, text, exit);
      }
    }
  }

  let repeatedAction: RepeatedActionInfo | undefined;
  for (const [signature, entry] of actionCountsSinceEdit) {
    if (entry.count >= 2 && (repeatedAction === undefined || entry.count > repeatedAction.count)) {
      repeatedAction = { signature, toolName: entry.toolName, count: entry.count };
    }
  }

  return {
    seq,
    messageCount: messages.length,
    editedFiles: [...editedFiles],
    allEditedFiles: [...allEditedFiles],
    readFiles: [...readFiles],
    blindWrites: [...blindWrites],
    unverifiedLines,
    unverifiedEditCount,
    lastEditSeq,
    lastVerifySeq,
    lastVerifyExit,
    lastVerifyCmd,
    lastVerifyTail,
    verificationPending: [...backgroundChecks.values()].some(
      ({ meta }) => meta.seq >= lastEditSeq && meta.seq > lastVerifySeq,
    ),
    noTestsRan,
    lastErrorText,
    invalidToolArgErrors,
    repeatedAction,
    lastAssistantIndex,
    lastAssistantText,
    lastAssistantThinkIndex,
    lastAssistantThink,
    lastAssistantReasoningKey,
    lastAssistantUsage,
    historyReasoningKey,
  };
}
