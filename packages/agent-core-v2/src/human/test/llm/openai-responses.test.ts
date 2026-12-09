import { describe, expect, it } from 'bun:test';

import type { LlmRemoteErrorMessage } from '#/llm/errors';
import type { Message } from '#/llm/message';
import { createOpenAIResponsesFormat } from '#/llm/requester/bases/openai-responses/format';
import { lowerMessage } from '#/llm/requester/bases/openai-responses/lower';

function parseErrorEvent(event: Record<string, unknown>): LlmRemoteErrorMessage {
  const errors: LlmRemoteErrorMessage[] = [];
  const parse = createOpenAIResponsesFormat().createStreamParser();
  parse(event, {
    onDelta: () => {},
    onFinish: () => {},
    onError: (message) => errors.push(message),
  });
  const [first] = errors;
  if (first === undefined) throw new Error('expected an error event');
  return first;
}

describe('openai-responses stream error classification', () => {
  it('does not retry invalid_request errors', () => {
    const error = parseErrorEvent({
      type: 'error',
      code: 'invalid_request',
      message: 'bad request',
      param: null,
    });
    expect(error).toMatchObject({ kind: 'provider', retryable: false });
    expect(error.message).toContain('bad request');
  });

  it('maps overloaded codes to a retryable overloaded failure', () => {
    expect(
      parseErrorEvent({ type: 'error', code: 'overloaded_error', message: 'busy', param: null }),
    ).toMatchObject({ kind: 'overloaded', retryable: true });
  });

  it('maps embedded 400 status codes to a non-retryable failure', () => {
    const error = parseErrorEvent({
      type: 'error',
      code: 'server_error',
      message: 'upstream failed status_code=400',
      param: null,
    });
    expect(error.retryable).toBe(false);
  });

  it('maps embedded 529 status codes to overloaded', () => {
    expect(
      parseErrorEvent({
        type: 'error',
        code: 'server_error',
        message: 'upstream failed status_code=529',
        param: null,
      }),
    ).toMatchObject({ kind: 'overloaded', retryable: true });
  });

  it('keeps context overflow non-retryable', () => {
    expect(
      parseErrorEvent({
        type: 'error',
        code: 'context_length_exceeded',
        message: 'too long',
        param: null,
      }),
    ).toMatchObject({ kind: 'context_overflow', retryable: false });
  });
});

describe('openai-responses reasoning lowering', () => {
  const lower = (message: Message) =>
    lowerMessage(message, { modelName: 'gpt-5', extractText: false });

  it('drops reasoning items that carry neither summary text nor encrypted content', () => {
    const items = lower({
      role: 'assistant',
      content: [
        { type: 'think', think: '' },
        { type: 'text', text: 'answer' },
      ],
      toolCalls: [],
    });
    expect(items.some((item) => item.type === 'reasoning')).toBe(false);
  });

  it('replays encrypted-only reasoning with an empty summary list', () => {
    const items = lower({
      role: 'assistant',
      content: [
        { type: 'think', think: '', encrypted: 'enc-1' },
        { type: 'text', text: 'answer' },
      ],
      toolCalls: [],
    });
    expect(items).toContainEqual({ summary: [], type: 'reasoning', encrypted_content: 'enc-1' });
  });

  it('keeps non-empty summary text', () => {
    const items = lower({
      role: 'assistant',
      content: [
        { type: 'think', think: 'visible reasoning' },
        { type: 'text', text: 'answer' },
      ],
      toolCalls: [],
    });
    expect(items).toContainEqual({
      summary: [{ type: 'summary_text', text: 'visible reasoning' }],
      type: 'reasoning',
      encrypted_content: undefined,
    });
  });
});
