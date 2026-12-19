import { describe, expect, it } from 'bun:test';

import type { ContextMessage } from '#/agent/contextMemory/types';
import {
  COMPACTION_TOOL_RESULT_STUB,
  planCompactionCut,
} from '#/agent/fullCompaction/fullCompactionService';
import type { ToolCall } from '#/llm-adapter/contract/message';

function user(text: string): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text }],
    toolCalls: [],
  };
}

function assistant(inputTokens: number, toolCalls: readonly ToolCall[] = []): ContextMessage {
  return {
    role: 'assistant',
    content: [],
    toolCalls: [...toolCalls],
    usage: {
      inputOther: inputTokens,
      inputCacheRead: 0,
      inputCacheCreation: 0,
      output: 0,
    },
  };
}

function tool(toolCallId: string, text: string): ContextMessage {
  return {
    role: 'tool',
    content: [{ type: 'text', text }],
    toolCalls: [],
    toolCallId,
  };
}

function call(id: string): ToolCall {
  return { type: 'function', id, name: 'Read', arguments: '{}' };
}

describe('planCompactionCut', () => {
  it('summarizes the history when no measured assistant anchor exists', () => {
    const history = [user('first'), assistant(0), user('second')].map((message) => ({
      ...message,
      usage: undefined,
    }));

    const cut = planCompactionCut(history);

    expect(cut).toEqual({
      anchorIndex: -1,
      summaryPrefix: history,
      toolStubs: [],
      compactedCount: history.length,
    });
  });

  it('keeps the measured assistant anchor and pairs every following tool result', () => {
    const calls = [call('call-1'), call('call-2')];
    const history = [
      user('request'),
      assistant(100, calls),
      tool('call-1', 'first result'),
      tool('call-2', 'second result'),
      user('next request'),
    ];

    const cut = planCompactionCut(history);

    expect(cut.anchorIndex).toBe(1);
    expect(cut.summaryPrefix).toEqual(history.slice(0, 2));
    expect(cut.compactedCount).toBe(4);
    expect(cut.toolStubs).toEqual([
      {
        role: 'tool',
        content: [{ type: 'text', text: COMPACTION_TOOL_RESULT_STUB }],
        toolCalls: [],
        toolCallId: 'call-1',
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: COMPACTION_TOOL_RESULT_STUB }],
        toolCalls: [],
        toolCallId: 'call-2',
      },
    ]);
  });

  it('does not consume a suffix when the anchor has no tool calls', () => {
    const history = [user('request'), assistant(100), user('next request')];

    const cut = planCompactionCut(history);

    expect(cut.anchorIndex).toBe(1);
    expect(cut.summaryPrefix).toEqual(history.slice(0, 2));
    expect(cut.toolStubs).toEqual([]);
    expect(cut.compactedCount).toBe(2);
  });
});
