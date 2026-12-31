import type { ContextMessage } from '#/agent/contextMemory/types';
import type { Message } from '@moonshot-ai/core/llm/message';

export function isModelTurn(message: ContextMessage | Message): boolean {
  return message.role === 'assistant' && (message.content.length > 0 || message.toolCalls.length > 0);
}

export function countModelTurns(messages: readonly (ContextMessage | Message)[], start = 0): number {
  let count = 0;
  for (let i = start; i < messages.length; i++) {
    const message = messages[i];
    if (message !== undefined && isModelTurn(message)) count++;
  }
  return count;
}

export function modelTurnThreshold(limit: number | undefined, ratio = 0.8): number {
  return limit === undefined ? Number.POSITIVE_INFINITY : Math.max(1, Math.floor(limit * ratio));
}

export function boundedTurnTail(
  messages: readonly ContextMessage[],
  maxTurns: number,
): readonly ContextMessage[] {
  let remaining = maxTurns;
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i];
    if (message === undefined || !isModelTurn(message)) continue;
    if (remaining-- > 0) continue;
    const pending = new Set<string>();
    return messages.slice(i + 1).filter((entry) => {
      if (entry.role === 'assistant') {
        for (const call of entry.toolCalls) pending.add(call.id);
      }
      return entry.role !== 'tool' || (entry.toolCallId !== undefined && pending.delete(entry.toolCallId));
    });
  }
  return messages;
}
