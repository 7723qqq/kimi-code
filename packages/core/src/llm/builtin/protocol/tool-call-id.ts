import type { Message } from '@moonshot-ai/core/llm/message';
import { sanitizeToolCallId } from '@moonshot-ai/core/llm/protocol/kit/ids';
import {
  legalizeToolCallIds,
  type ToolCallIdPolicy,
} from '@moonshot-ai/core/llm/protocol/rules/tool-call-ids';

export { sanitizeToolCallId } from '@moonshot-ai/core/llm/protocol/kit/ids';

export function sanitizeOpenAIResponsesCallId(id: string, maxLength?: number): string {
  const [callId] = id.split('|', 1);
  return sanitizeToolCallId(callId ?? id, maxLength);
}

export function normalizeToolCallIdsForProvider(
  messages: readonly Message[],
  policy: ToolCallIdPolicy,
): Message[] {
  return [...legalizeToolCallIds(messages, policy)];
}
