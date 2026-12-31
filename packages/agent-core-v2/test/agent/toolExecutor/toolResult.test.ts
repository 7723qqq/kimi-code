import { describe, expect, it } from 'bun:test';

import type { ContentPart } from '@moonshot-ai/core/llm/message';
import { textToolContent } from '@moonshot-ai/core/tool/tool-executor';
import type { ToolResult } from '@moonshot-ai/core/tool/types';

import type { AgentToolAfterContext } from '#/agent/toolExecutor/toolExecutor';
import {
  toolResultDataOf,
  toolResultDataToReturn,
  toolResultDataToToolResult,
  type AgentToolResultData,
} from '#/agent/toolExecutor/toolResult';

const text = (value: string): ContentPart => ({ type: 'text', text: value });
const image: ContentPart = { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AAAA' } };

function afterContext(result: ToolResult, fields: Readonly<Record<string, unknown>> = {}): AgentToolAfterContext {
  return {
    call: { type: 'function', id: 'call_1', name: 'probe', arguments: '{}' },
    taskId: 'task_1',
    args: {},
    context: { origin: 'loop', turnId: 1 },
    signal: new AbortController().signal,
    prepared: undefined,
    fields,
    result,
    set: () => undefined,
    defer: () => undefined,
  };
}

const success: ToolResult = {
  toolCallId: 'call_1',
  content: textToolContent('raw'),
  outcome: { type: 'success' },
};

const failedAfter = (reason: string): ToolResult['outcome'] => ({
  type: 'failed',
  error: { outcome: 'failed', type: 'error', phase: 'after-execute', reason, data: undefined },
});

interface ToolResultCase {
  readonly label: string;
  readonly previous: ToolResult;
  readonly data: AgentToolResultData;
  readonly expectedContent: ContentPart[];
  readonly expectedOutcome: ToolResult['outcome'];
  readonly expectedNote: string | undefined;
}

describe('toolResultDataToToolResult', () => {
  const cases: readonly ToolResultCase[] = [
    {
      label: 'success keeps the note out of content',
      previous: success,
      data: { output: 'payload', note: 'done note' },
      expectedContent: [text('payload')],
      expectedOutcome: { type: 'success' },
      expectedNote: 'done note',
    },
    {
      label: 'failure keeps the note out of content and derives its reason from the body',
      previous: success,
      data: { output: [text('bad output'), image], note: 'failed note', isError: true },
      expectedContent: [text('bad output'), image],
      expectedOutcome: failedAfter('bad output'),
      expectedNote: 'failed note',
    },
    {
      label: 'media-only failure falls back to a generic reason without borrowing the note',
      previous: success,
      data: { output: [image], note: 'failed note', isError: true },
      expectedContent: [image],
      expectedOutcome: failedAfter('Tool "probe" returned an error.'),
      expectedNote: 'failed note',
    },
    {
      label: 'empty string note stays a structured note without adding a blank content part',
      previous: success,
      data: { output: 'body', note: '' },
      expectedContent: [text('body')],
      expectedOutcome: { type: 'success' },
      expectedNote: '',
    },
    {
      label: 'success without a note overrides a stale note on the input result',
      previous: { ...success, content: [...success.content, text('stale')], note: 'stale' },
      data: { output: 'fresh' },
      expectedContent: [text('fresh')],
      expectedOutcome: { type: 'success' },
      expectedNote: undefined,
    },
    {
      label: 'failure without a note overrides a stale note on the input result',
      previous: { ...success, note: 'stale' },
      data: { output: 'broken', isError: true },
      expectedContent: [text('broken')],
      expectedOutcome: failedAfter('broken'),
      expectedNote: undefined,
    },
    {
      label: 'non-string note is ignored',
      previous: success,
      data: { output: 'plain', note: 42 as unknown as string },
      expectedContent: [text('plain')],
      expectedOutcome: { type: 'success' },
      expectedNote: undefined,
    },
  ];
  it.each(cases)('$label', ({ previous, data, expectedContent, expectedOutcome, expectedNote }) => {
    expect(toolResultDataToReturn(data, 'probe').content).toEqual(expectedContent);
    const converted = toolResultDataToToolResult(afterContext(previous), data);
    expect(converted.content).toEqual(expectedContent);
    expect(converted.outcome).toEqual(expectedOutcome);
    expect(converted.note).toBe(expectedNote);
    expect(Object.hasOwn(converted, 'note')).toBe(true);
  });
});

describe('toolResultDataOf', () => {
  it('reads body content directly without stripping a trailing part that matches the note', () => {
    const context = afterContext(
      { ...success, content: [text('first'), text('second')] },
      { note: 'second' },
    );
    expect(toolResultDataOf(context, true)).toEqual({ output: 'firstsecond', note: 'second' });
  });
});
