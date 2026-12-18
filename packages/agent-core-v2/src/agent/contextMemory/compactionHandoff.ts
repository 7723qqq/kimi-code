import { wrapSystemReminder } from '#/features/reminder/systemReminder';
import {
  buildCompactionContinuationText,
  truncateUserMessage,
} from '#/llm-adapter/contract/compaction';

import {
  defaultTokenEstimate,
  isRealUserInput,
  resolveCompactionRetentionStrategy,
  type CompactionRetentionStrategy,
  type TokenEstimate,
} from './compactionRetention';
import summaryPrefixTemplate from './compaction-summary-prefix.md?raw';
import type { ContextMessage } from './types';

export {
  buildCompactionContinuationText,
  replaceMessageText,
} from '#/llm-adapter/contract/compaction';

export {
  COMPACT_USER_MESSAGE_HEAD_TOKENS,
  COMPACT_USER_MESSAGE_MAX_TOKENS,
  COMPACTION_ELISION_VARIANT,
  COMPACTION_SUFFIX_ELISION_VARIANT,
  HEAD_TAIL_RETENTION_STRATEGY_ID,
  buildCompactionElisionText,
  collectCompactableUserMessages,
  compactionUserMessageDisposition,
  createCompactionElisionMessage,
  createCompactionSuffixElisionMessage,
  defaultCompactionRetention,
  defaultTokenEstimate,
  isCompactionSummaryMessage,
  isRealUserInput,
  resolveCompactionRetentionStrategy,
  selectCompactionUserMessages,
  truncatePendingUserMessage,
  type CompactionRetentionInput,
  type CompactionRetentionResult,
  type CompactionRetentionStrategy,
  type CompactionUserSelection,
  type TokenEstimate,
} from './compactionRetention';

export const COMPACTION_SUMMARY_PREFIX = summaryPrefixTemplate.trimEnd();
export const COMPACTION_CONTINUATION_VARIANT = 'compaction_continuation';

export interface ContextCompactionShapeInput {
  readonly summary: string;
  readonly legacySummaryMessage?: ContextMessage;
  readonly contextSummary?: string;
  readonly inFlightTurn?: readonly ContextMessage[];
  readonly compactedCount: number;
  readonly tokensBefore: number;
  readonly tokensAfter?: number;
  readonly summaryOutputTokens?: number;
  readonly requestOverheadTokens?: number;
  readonly keptUserMessageCount?: number;
  readonly keptHeadUserMessageCount?: number;
  readonly droppedCount?: number;
  readonly legacyTail?: boolean;
  readonly postCompactionBudget?: number;
  readonly protectedTailStart?: number;
  readonly retentionStrategy?: string;
}

export interface ContextCompactionShape {
  readonly summary: string;
  readonly contextSummary: string;
  readonly compactedCount: number;
  readonly tokensBefore: number;
  readonly tokensAfter: number;
  readonly keptUserMessageCount: number;
  readonly keptHeadUserMessageCount?: number;
  readonly appendedInjectionCount: number;
  readonly droppedCount?: number;
  readonly postCompactionBudget?: number;
  readonly protectedTailStart?: number;
  readonly retentionStrategy?: string;
  readonly messages: readonly ContextMessage[];
}

export function buildContextCompactionShape(
  history: readonly ContextMessage[],
  input: ContextCompactionShapeInput,
  estimate: TokenEstimate = defaultTokenEstimate,
  retentionStrategy?: CompactionRetentionStrategy,
): ContextCompactionShape {
  if (usesLegacyTailShape(input)) {
    const contextSummary = input.contextSummary ?? input.summary;
    const messages = [
      input.legacySummaryMessage ?? createCompactionSummaryMessage(contextSummary),
      ...history.slice(input.compactedCount),
    ];
    return {
      summary: input.summary,
      contextSummary,
      compactedCount: input.compactedCount,
      tokensBefore: input.tokensBefore,
      tokensAfter: input.tokensAfter ?? estimate.messages(messages),
      keptUserMessageCount: 0,
      appendedInjectionCount: 0,
      droppedCount: input.droppedCount,
      messages,
    };
  }

  const committed = history.filter((message) => !isAssistantPlaceholder(message));
  const protectedStart = Math.min(
    Math.max(input.protectedTailStart ?? committed.length, input.compactedCount),
    committed.length,
  );
  const retentionHistory = committed.slice(0, protectedStart);
  const exemptTail = committed.slice(protectedStart);
  const contextSummary = input.contextSummary ?? input.summary;
  const summaryMessage = createCompactionSummaryMessage(contextSummary);
  const strategy = retentionStrategy ?? resolveCompactionRetentionStrategy(input.retentionStrategy);
  const retained = strategy.retain({
    history: retentionHistory,
    compactedCount: input.compactedCount,
    droppedCount: input.droppedCount,
    summaryMessage,
    maxTokens: input.postCompactionBudget ?? Number.POSITIVE_INFINITY,
    estimate,
  });
  const retainedInFlight = (message: ContextMessage): boolean =>
    !(message.origin?.kind === 'injection' && message.origin.rearmOnCompaction === true);
  const inFlightTurn = (input.inFlightTurn ?? []).filter(retainedInFlight);
  const inFlightMessages = new Set<ContextMessage>(inFlightTurn);
  const suffix = [...retained.afterSummary, ...exemptTail].filter(
    (message) =>
      !inFlightMessages.has(message) &&
      (message.origin?.kind !== 'injection' || retainedInFlight(message)),
  );
  const postSummary = withContinuationReminder(suffix);
  const keptUserMessageCount = input.keptUserMessageCount ?? retained.keptUserMessageCount;
  const keptHeadUserMessageCount =
    input.keptHeadUserMessageCount ?? retained.keptHeadUserMessageCount;
  const appendedInjectionCount = suffix.filter(
    (message) => message.origin?.kind === 'injection',
  ).length;
  const messages = [...retained.beforeSummary, ...inFlightTurn, summaryMessage, ...postSummary];
  const tokensAfter =
    input.tokensAfter ??
    (input.requestOverheadTokens ?? 0) +
      (input.summaryOutputTokens ?? estimate.text(contextSummary)) +
      estimate.messages([...retained.beforeSummary, ...inFlightTurn, ...postSummary]);

  return {
    summary: input.summary,
    contextSummary,
    compactedCount: input.compactedCount,
    tokensBefore: input.tokensBefore,
    tokensAfter,
    keptUserMessageCount,
    keptHeadUserMessageCount,
    appendedInjectionCount,
    droppedCount: input.droppedCount,
    postCompactionBudget: input.postCompactionBudget,
    protectedTailStart: input.protectedTailStart,
    retentionStrategy: input.retentionStrategy,
    messages,
  };
}

export function compactionProtectedTailStart(
  history: readonly ContextMessage[],
  originalLength: number,
): number {
  let count = 0;
  const limit = Math.min(Math.max(originalLength, 0), history.length);
  for (let index = 0; index < limit; index++) {
    const entry = history[index];
    if (entry !== undefined && !isAssistantPlaceholder(entry)) count += 1;
  }
  return count;
}

function isAssistantPlaceholder(message: ContextMessage): boolean {
  return (
    message.role === 'assistant' &&
    message.partial === true &&
    message.content.length === 0 &&
    message.toolCalls.length === 0
  );
}

function withContinuationReminder(suffix: readonly ContextMessage[]): ContextMessage[] {
  const lateStart = suffix.findLastIndex((message) => message.role !== 'user') + 1;
  const exchange = suffix.slice(0, lateStart);
  const late = suffix.slice(lateStart);
  if (late.some(isRealUserInput)) return [...suffix];
  if (!isToolExchangeClosed(exchange)) return [...suffix];
  return [...exchange, createCompactionContinuationMessage(), ...late];
}

function isToolExchangeClosed(messages: readonly ContextMessage[]): boolean {
  const index = messages.findLastIndex((message) => message.role === 'assistant');
  const assistant = messages[index];
  if (assistant?.role !== 'assistant') return true;
  const answered = messages.slice(index + 1).filter((message) => message.role === 'tool').length;
  return assistant.toolCalls.length <= answered;
}

export function buildCompactionSummaryText(summary: string): string {
  const suffix = summary.trim();
  return wrapSystemReminder(
    `${COMPACTION_SUMMARY_PREFIX}\n${suffix.length > 0 ? suffix : '(no summary available)'}`,
  );
}

export function createCompactionSummaryMessage(text: string): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text }],
    toolCalls: [],
    origin: { kind: 'compaction_summary' },
  };
}

export function createCompactionContinuationMessage(): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text: buildCompactionContinuationText() }],
    toolCalls: [],
    origin: { kind: 'injection', variant: COMPACTION_CONTINUATION_VARIANT },
  };
}

export function selectRecentUserMessages<T extends ContextMessage>(
  messages: readonly T[],
  maxTokens: number = 20_000,
  estimateMessage: (message: T) => number = defaultTokenEstimate.message,
): T[] {
  const selected: T[] = [];
  let remaining = maxTokens;
  for (let i = messages.length - 1; i >= 0 && remaining > 0; i--) {
    const message = messages[i];
    if (message === undefined) continue;
    const tokens = estimateMessage(message);
    if (tokens <= remaining) {
      selected.push(message);
      remaining -= tokens;
    } else {
      selected.push(truncateUserMessage(message, remaining));
      break;
    }
  }
  selected.reverse();
  return selected;
}

function usesLegacyTailShape(input: ContextCompactionShapeInput): boolean {
  return input.legacyTail === true;
}
