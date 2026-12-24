import { extractText, type Message } from '@moonshot-ai/core/llm/message';
import type { TokenUsage } from '@moonshot-ai/core/llm/usage';
import { basename } from 'pathe';

import { classifyToolCall, extractEditedPath, extractShellCommand, extractToolExitCode } from './classifier';
import type { EffectiveChecksConfig } from './completionGuardConfig';
import type { RepeatedActionInfo, WorkState } from './types';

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

function collectShellReadPaths(cmd: string): string[] {
  const paths: string[] = [];
  if (/\b(?:cat|sed|head|tail|type|get-content|for\s+%f)\b/i.test(cmd)) {
    const tokens = cmd.match(/[\w./\\-]+\.(?:ts|tsx|js|jsx|mjs|rs|py|go|toml|json)/gi) ?? [];
    for (const tok of tokens) paths.push(tok);
  }
  return paths;
}

function normalizeActionSignature(name: string, rawArgs: string | null): string {
  const compact = (rawArgs ?? '').replaceAll(/\s+/g, ' ').trim().slice(0, 140);
  return `${name}:${compact}`;
}

const INVALID_ARG_ERROR_RE =
  /(?:path\s+(?:is\s+)?required|old_text\s+not\s+found|invalid\s+json|cannot\s+be\s+empty|missing\s+required)/i;

interface PendingCallMeta {
  readonly kind: 'edit' | 'verify' | 'other';
  readonly target: string | undefined;
  readonly cmd: string | undefined;
  readonly seq: number;
  readonly estimatedLines: number;
  readonly isEdit: boolean;
}

export interface DeriveWorkStateOptions {
  readonly editWatermarkSeq?: number;
}

export function deriveWorkState(
  messages: readonly Message[],
  checks: EffectiveChecksConfig,
  options?: DeriveWorkStateOptions,
): WorkState {
  const watermarkSeq = options?.editWatermarkSeq;
  let seq = 0;
  const editedFiles = new Set<string>();
  const allEditedFiles = new Set<string>();
  const readFiles = new Set<string>();
  const readStems = new Set<string>();
  const blindWrites = new Set<string>();
  const actionCountsSinceEdit = new Map<string, { toolName: string; count: number }>();

  let unverifiedLines = 0;
  let lastEditSeq = 0;
  let lastVerifySeq = 0;
  let lastVerifyExit: number | undefined;
  let lastVerifyCmd: string | undefined;
  let lastVerifyTail: string | undefined;
  let lastErrorText: string | undefined;
  let invalidToolArgErrors = 0;

  let lastAssistantIndex = -1;
  let lastAssistantText = '';
  let lastAssistantThinkIndex = -1;
  let lastAssistantThink: string | undefined;
  let lastAssistantReasoningKey: string | undefined;
  let lastAssistantUsage: TokenUsage | undefined = undefined;
  let historyReasoningKey: string | undefined;

  const callsById = new Map<string, PendingCallMeta>();

  for (let i = 0; i < messages.length; i += 1) {
    const message = messages[i]!;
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
        if (isEdit) {
          const targets =
            shellEdits !== undefined && shellEdits.targets.length > 0
              ? [...shellEdits.targets]
              : [classified.target ?? `<edited:${call.name}>`];
          const est =
            shellEdits !== undefined
              ? shellEdits.estimatedLines
              : estimateEditedLines(call.arguments);
          if (!beforeWatermark) {
            lastEditSeq = seq;
            unverifiedLines += est;
            for (const target of targets) {
              editedFiles.add(target);
              allEditedFiles.add(target);
              if (target.startsWith('<')) continue;
              const stem = stemOfPath(target);
              if (!readFiles.has(target) && !readStems.has(stem)) {
                blindWrites.add(target);
              } else {
                blindWrites.delete(target);
              }
            }
          }
          callsById.set(call.id, {
            kind: classified.kind,
            target: targets[0],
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
          unverifiedLines += reportedLines - meta.estimatedLines;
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
                                                                                                
          continue;
        }
        lastVerifySeq = Math.max(lastVerifySeq, meta.seq);
        lastVerifyCmd = meta.cmd;
        lastVerifyTail = tailOf(text);
        if (exitCode !== undefined) {
          lastVerifyExit = exitCode;
          if (exitCode === 0) {
            editedFiles.clear();
            blindWrites.clear();
            unverifiedLines = 0;
            invalidToolArgErrors = 0;
            lastErrorText = undefined;
          }
        } else if (message.attributes?.isError === true) {
          lastVerifyExit = 1;
        } else {
          const hasFailureText =
            /^(?:FAIL\s|FAILED\b|\(fail\)\s|ERROR\[E\d+\]:|AssertionError:|Traceback \(most recent call last\):)/m.test(
              text,
            ) || /^\s*[1-9]\d*\s+(?:fail|failed|failures?)\b/im.test(text);
          lastVerifyExit = hasFailureText ? 1 : 0;
          if (!hasFailureText) {
            editedFiles.clear();
            blindWrites.clear();
            unverifiedLines = 0;
            invalidToolArgErrors = 0;
            lastErrorText = undefined;
          }
        }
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
    lastEditSeq,
    lastVerifySeq,
    lastVerifyExit,
    lastVerifyCmd,
    lastVerifyTail,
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
