import { grandTotal, usageSourceOf, type TokenUsage } from '@moonshot-ai/core/llm/usage';
import { wrapSystemReminder } from '#/features/reminder/systemReminder';
import {
  buildCompactionContinuationText,
  truncateUserMessage,
} from '#/llm-adapter/contract/compaction';

import {
  boundInFlightTurn,
  defaultTokenEstimate,
  IN_FLIGHT_TURN_MAX_TOKENS,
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
  IN_FLIGHT_TURN_MAX_TOKENS,
  boundInFlightTurn,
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
  readonly anchorInputTokens?: number;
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
  readonly anchorInputTokens?: number;
  readonly keptUserMessageCount: number;
  readonly keptHeadUserMessageCount?: number;
  readonly appendedInjectionCount: number;
  readonly droppedCount?: number;
  readonly postCompactionBudget?: number;
  readonly protectedTailStart?: number;
  readonly retentionStrategy?: string;
  readonly inFlightTurn?: ContextMessage[];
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
    !isAssistantPlaceholder(message) &&
    message.origin?.kind !== 'compaction_summary' &&
    !(message.origin?.kind === 'injection' && message.origin.rearmOnCompaction === true);
  const inFlightBudget =
    input.postCompactionBudget === undefined || !Number.isFinite(input.postCompactionBudget)
      ? IN_FLIGHT_TURN_MAX_TOKENS
      : Math.min(IN_FLIGHT_TURN_MAX_TOKENS, Math.max(0, input.postCompactionBudget));
  const inFlightTurn = boundInFlightTurn(
    (input.inFlightTurn ?? []).filter(retainedInFlight),
    inFlightBudget,
    estimate,
  );
  const inFlightMessages = new Set<ContextMessage>(inFlightTurn);
  const suffix = [...retained.afterSummary, ...exemptTail].filter(
    (message) =>
      !inFlightMessages.has(message) &&
      (message.origin?.kind !== 'injection' || retainedInFlight(message)),
  );
  const retainedCallIds = new Set<string>();
  for (const message of [...retained.beforeSummary, ...inFlightTurn, ...suffix]) {
    if (message.role !== 'assistant') continue;
    for (const call of message.toolCalls) retainedCallIds.add(call.id);
  }
  const validSuffix = suffix.filter(
    (message) =>
      message.role !== 'tool' ||
      (message.toolCallId !== undefined && retainedCallIds.has(message.toolCallId)),
  );
  const effectiveSuffix = validSuffix.map(withoutWindowUsage);
  let appliedAnchorInputTokens: number | undefined;
  if (input.anchorInputTokens !== undefined) {
    const anchor = refreshRetainedAnchor(validSuffix[0], input.anchorInputTokens);
    if (anchor !== undefined) {
      effectiveSuffix[0] = anchor;
      appliedAnchorInputTokens = input.anchorInputTokens;
    }
  }
  const postSummary = withContinuationReminder(effectiveSuffix);
  const keptUserMessageCount = input.keptUserMessageCount ?? retained.keptUserMessageCount;
  const keptHeadUserMessageCount =
    input.keptHeadUserMessageCount ?? retained.keptHeadUserMessageCount;
  const appendedInjectionCount = effectiveSuffix.filter(
    (message) => message.origin?.kind === 'injection',
  ).length;
  const placedSummary = postSummary.length === 0
    ? summaryMessage
    : { ...summaryMessage, compactionRetainedAfter: postSummary.length };
  const retainedTurn = inFlightTurn.map(withoutWindowUsage);
  const messages = [...retained.beforeSummary, ...retainedTurn, placedSummary, ...postSummary];
  const tokensAfter = input.tokensAfter ?? projectCompactedTokens(messages, estimate);

  return {
    summary: input.summary,
    contextSummary,
    compactedCount: input.compactedCount,
    tokensBefore: input.tokensBefore,
    tokensAfter,
    ...(appliedAnchorInputTokens === undefined ? {} : { anchorInputTokens: appliedAnchorInputTokens }),
    keptUserMessageCount,
    keptHeadUserMessageCount,
    appendedInjectionCount,
    droppedCount: input.droppedCount,
    postCompactionBudget: input.postCompactionBudget,
    protectedTailStart: input.protectedTailStart,
    retentionStrategy: input.retentionStrategy,
    ...(retainedTurn.length === 0 ? {} : { inFlightTurn: retainedTurn }),
    messages,
  };
}

function withoutWindowUsage(message: ContextMessage): ContextMessage {
  if (message.role !== 'assistant') return message;
  if (message.usage === undefined && message.attributes?.['usage'] === undefined) return message;
  const { usage: _usage, attributes, ...rest } = message;
  if (attributes === undefined) return rest;
  const { usage: _attributeUsage, ...retained } = attributes;
  return { ...rest, attributes: retained };
}

export function currentWindowStart(history: readonly ContextMessage[]): number {
  for (let i = history.length - 1; i >= 0; i--) {
    const message = history[i];
    if (message?.origin?.kind !== 'compaction_summary') continue;
    const retained = Math.max(0, message.compactionRetainedAfter ?? 0);
    return Math.min(i + 1 + retained, history.length);
  }
  return 0;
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

function projectCompactedTokens(
  messages: readonly ContextMessage[],
  estimate: TokenEstimate,
): number {
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i]!;
    if (message.role !== 'assistant' || message.usage === undefined) continue;
    const total = grandTotal(message.usage);
    if (!Number.isFinite(total) || total <= 0) continue;
    return total + estimate.messages(messages.slice(i + 1));
  }
  return estimate.messages(messages);
}

function refreshRetainedAnchor(
  message: ContextMessage | undefined,
  inputTokens: number,
): ContextMessage | undefined {
  if (message?.role !== 'assistant' || message.usage === undefined) return undefined;
  const usage: TokenUsage = {
    inputOther: inputTokens,
    output: message.usage.output,
    inputCacheCreation: 0,
    source: usageSourceOf(message.usage) === 'estimated' ? 'estimated' : 'partial',
  };
  return { ...message, usage };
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
