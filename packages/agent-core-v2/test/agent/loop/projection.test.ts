import { describe, expect, it } from 'bun:test';

import { createToolMessage, type ToolCall } from '@moonshot-ai/core/llm/message';
import { toolOutcomeMessage } from '@moonshot-ai/core/loop/tool/outcome';
import type { ToolResult } from '@moonshot-ai/core/tool/types';
import type { ContextMessage } from '#/agent/contextMemory/types';
import {
  contextFromHistoryEntry,
  historyFromContextPreservingToolNotes,
} from '#/agent/loop/history';
import { projectMessages } from '@moonshot-ai/core/llm/protocol/rules/structure';
import { shouldRenderWallTime } from '#/agent/contextMemory/toolResultRender';
import { toolResultDataToReturn } from '#/agent/toolExecutor/toolResult';
import type { ExecutableToolResult } from '#test/harness/legacyTypes';

const toLegacyToolReturn = (result: any, name: string) => toolResultDataToReturn(result, name);


const NOTE = '<system>The change is applied; there is no need to Read the file back to check it.</system>';
const CALL_ID = 'call_1';
const toolCall = (name: string): ToolCall => ({ type: 'function', id: CALL_ID, name, arguments: '{}' });

function calling(name: string): ContextMessage {
  return {
    role: 'assistant',
    content: [],
    toolCalls: [toolCall(name)],
  };
}

function sentLive(name: string, result: ExecutableToolResult, durationMs?: number): unknown {
  const returned = toLegacyToolReturn(result, name);
  const settled: ToolResult = {
    toolCallId: CALL_ID,
    content: returned.content,
    outcome: returned.outcome === 'failed'
      ? { type: 'failed', error: { outcome: 'failed', type: 'error', phase: 'execute', reason: returned.reason } }
      : { type: 'success' },
    ...(typeof result.note === 'string' ? { note: result.note } : {}),
    ...(durationMs === undefined ? {} : { durationMs }),
  };
  const message = contextFromHistoryEntry(toolOutcomeMessage(toolCall(name), settled));
  return projectMessages([calling(name), message] as never, { renderWallTime: shouldRenderWallTime }).at(-1);
}

function sentAfterResume(name: string, result: ExecutableToolResult, durationMs?: number): unknown {
  const output = result.output;
  const message = {
    ...createToolMessage(CALL_ID, typeof output === 'string' ? output : [...output]),
    isError: result.isError,
    note: result.note,
    durationMs,
  } as ContextMessage;
  return projectMessages([calling(name), message] as never, { renderWallTime: shouldRenderWallTime }).at(-1);
}

describe('a tool result with a note', () => {
  it.each([
    ['a Write that succeeded', 'Write', { output: 'Wrote 8 bytes to out.txt', note: NOTE }, undefined],
    ['an Edit that succeeded', 'Edit', { output: 'Replaced 1 occurrence in notes.txt', note: NOTE }, undefined],
    ['a failed tool', 'Write', { output: 'Permission denied: out.txt', isError: true, note: NOTE }, undefined],
    [
      'a tool that shows its wall time',
      'Bash',
      { output: 'done', note: '<system>Output truncated.</system>' },
      1500,
    ],
    [
      'a tool whose output the executor reported as empty',
      'Write',
      { output: 'Tool output is empty.', note: NOTE },
      undefined,
    ],
  ] as [string, string, ExecutableToolResult, number | undefined][])(
    'is sent the same after the session is restored as it was live: %s',
    (_label, name, result, durationMs) => {
      expect(sentAfterResume(name, result, durationMs)).toEqual(sentLive(name, result, durationMs));
    },
  );
});

describe('tool result notes survive history round-trips exactly', () => {
  const cases: readonly [string, string, string][] = [
    ['empty output and empty note', '', ''],
    ['output ending with the note text', `cat log.txt\n${NOTE}`, NOTE],
    ['output equal to the note', NOTE, NOTE],
    ['plain output with a note', 'plain output', NOTE],
  ];
  for (const [label, output, note] of cases) {
    it(label, () => {
      const original: ContextMessage = {
        role: 'tool',
        content: [{ type: 'text', text: output }],
        toolCallId: CALL_ID,
        toolCalls: [],
        note,
      };
      const message = historyFromContextPreservingToolNotes([original])[0] as Parameters<
        typeof contextFromHistoryEntry
      >[0];
      const restored = contextFromHistoryEntry(message);
      expect(restored.content).toEqual(original.content);
      expect(restored.note).toBe(note);
    });
  }
});
