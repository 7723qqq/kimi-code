import type { ContentPart, ToolCall } from '../llm/message';
import { estimateTokensForMessage } from '../llm/tokens';
import { wrapSystemReminder } from '../utils/systemReminder';
import { extractText, truncateTextToTokens } from './compactionText';
import { isUserPromptSubmitHookPart } from './hookParts';
import { isSkillActivationPart } from './origin';

export const COMPACT_USER_MESSAGE_MAX_TOKENS = 20_000;
export const COMPACT_USER_MESSAGE_HEAD_TOKENS = 2_000;

export interface CompactionUserSelection<T> {
  readonly head: T[];
  readonly tail: T[];
  readonly elided: boolean;
  readonly omittedTokens: number;
}

export function buildCompactionElisionText(
  omittedTokens: number,
  options: { readonly hasHead?: boolean; readonly droppedBeforeSummary?: boolean } = {},
): string {
  const hasHead = options.hasHead ?? true;
  if (options.droppedBeforeSummary === true) {
    return wrapSystemReminder(
      `Some of this conversation's user messages (roughly ${String(omittedTokens)} tokens) were omitted during compaction. Messages dropped before summarization to fit the model window are NOT covered by the summary; the remaining omitted messages are covered by the compaction summary at the end of the conversation.`,
    );
  }
  if (!hasHead) {
    return wrapSystemReminder(
      `Some of this conversation's earlier user messages (roughly ${String(omittedTokens)} tokens) were omitted here during compaction; any messages below this note are the most recent user input. The omitted content is covered by the compaction summary at the end of the conversation.`,
    );
  }
  return wrapSystemReminder(
    `Some of this conversation's user messages were omitted here during compaction: the messages above this note are the oldest user input, the messages below are the most recent, and roughly ${String(omittedTokens)} tokens in between were dropped. The omitted content is covered by the compaction summary at the end of the conversation.`,
  );
}

export function buildCompactionContinuationText(): string {
  return wrapSystemReminder(
    'Context compaction is complete — continue the work that was in progress when it began.',
  );
}

export function selectLegacyCompactionUserMessages<
  T extends { role: string; content: ContentPart[]; toolCalls?: readonly ToolCall[] },
>(
  messages: readonly T[],
  maxTokens: number = COMPACT_USER_MESSAGE_MAX_TOKENS,
  headTokens: number = COMPACT_USER_MESSAGE_HEAD_TOKENS,
  estimateMessage: (message: T) => number = estimateTokensForMessage,
): CompactionUserSelection<T> {
  const [first, ...rest] = messages;
  if (first === undefined) {
    return { head: [], tail: [], elided: false, omittedTokens: 0 };
  }
  let restTotal = 0;
  for (const message of rest) {
    restTotal += estimateMessage(message);
  }
  if (restTotal <= maxTokens) {
    return { head: [], tail: [first, ...rest], elided: false, omittedTokens: 0 };
  }

  const headBudget = Math.min(Math.max(headTokens, 0), maxTokens);
  const tailBudget = maxTokens - headBudget;
  const tail: T[] = [];
  let tailRemaining = tailBudget;
  let headEndExclusive = rest.length;
  for (let i = rest.length - 1; i >= 0 && tailRemaining > 0; i--) {
    const message = rest[i]!;
    const tokens = estimateMessage(message);
    if (tokens <= tailRemaining) {
      tail.push(message);
      tailRemaining -= tokens;
      headEndExclusive = i;
      continue;
    }
    break;
  }
  tail.reverse();

  const head: T[] = [first];
  let headRemaining = headBudget;
  for (const message of rest.slice(0, headEndExclusive)) {
    if (headRemaining <= 0) break;
    const tokens = estimateMessage(message);
    if (tokens <= headRemaining) {
      head.push(message);
      headRemaining -= tokens;
      continue;
    }
    break;
  }

  let keptRestTokens = 0;
  for (const message of tail) keptRestTokens += estimateMessage(message);
  for (const message of head.slice(1)) keptRestTokens += estimateMessage(message);
  return { head, tail, elided: true, omittedTokens: Math.max(0, restTotal - keptRestTokens) };
}

export function replaceMessageText<
  T extends { content: ContentPart[]; toolCalls?: readonly ToolCall[] },
>(message: T, text: string): T {
  return {
    ...message,
    content: [
      ...message.content.filter(
        (part) => isUserPromptSubmitHookPart(part) || isSkillActivationPart(part),
      ),
      { type: 'text', text },
    ],
    toolCalls: [],
  } as unknown as T;
}

export function truncateUserMessage<
  T extends { role: string; content: ContentPart[]; toolCalls?: readonly ToolCall[] },
>(message: T, maxTokens: number): T {
  return replaceMessageText(message, truncateTextToTokens(extractText(message.content), maxTokens));
}
