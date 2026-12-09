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

describe('openai-responses done reconciliation', () => {
  function collect(events: readonly Record<string, unknown>[]): {
    texts: string[];
    thinks: string[];
    errors: LlmRemoteErrorMessage[];
  } {
    const texts: string[] = [];
    const thinks: string[] = [];
    const errors: LlmRemoteErrorMessage[] = [];
    const parse = createOpenAIResponsesFormat().createStreamParser();
    for (const event of events) {
      parse(event, {
        onDelta: (part) => {
          if (part.type === 'text') texts.push(part.text);
          if (part.type === 'think') thinks.push(part.think);
        },
        onFinish: () => {},
        onError: (message) => errors.push(message),
      });
    }
    return { texts, thinks, errors };
  }

  it('emits only the missing suffix when output_text.done repeats streamed text', () => {
    const { texts } = collect([
      { type: 'response.output_text.delta', item_id: 'msg1', output_index: 0, delta: 'Hel' },
      { type: 'response.output_text.done', item_id: 'msg1', output_index: 0, text: 'Hello' },
    ]);
    expect(texts).toEqual(['Hel', 'lo']);
  });

  it('emits the full text when a gateway sends only the done event', () => {
    const { texts } = collect([
      { type: 'response.output_text.done', item_id: 'msg1', output_index: 0, text: 'full text' },
    ]);
    expect(texts).toEqual(['full text']);
  });

  it('does not duplicate text when the done payload diverges from streamed deltas', () => {
    const { texts } = collect([
      { type: 'response.output_text.delta', item_id: 'msg1', output_index: 0, delta: 'Hel' },
      { type: 'response.output_text.done', item_id: 'msg1', output_index: 0, text: 'XYZ' },
    ]);
    expect(texts).toEqual(['Hel']);
  });

  it('reconciles reasoning summary done text against deltas', () => {
    const { thinks } = collect([
      { type: 'response.reasoning_summary_part.added', item_id: 'rs1', output_index: 0 },
      {
        type: 'response.reasoning_summary_text.delta',
        item_id: 'rs1',
        output_index: 0,
        summary_index: 0,
        delta: 'abc',
      },
      {
        type: 'response.reasoning_summary_text.done',
        item_id: 'rs1',
        output_index: 0,
        summary_index: 0,
        text: 'abcdef',
      },
    ]);
    expect(thinks.join('')).toBe('abcdef');
  });

  it('surfaces malformed events through onError instead of throwing', () => {
    const { errors } = collect([{ type: 'response.output_text.delta', item_id: 'msg1' }]);
    expect(errors).toHaveLength(1);
    expect(errors[0]).toMatchObject({ kind: 'provider', retryable: false });
  });
});

describe('openai-responses developer role', () => {
  const systemMessage: Message = {
    role: 'system',
    content: [{ type: 'text', text: 'be terse' }],
  };

  it('uses developer for the gpt-5 family', () => {
    const items = lowerMessage(systemMessage, { modelName: 'gpt-5.1-codex', extractText: false });
    expect(items[0]).toMatchObject({ role: 'developer' });
  });

  it('keeps system for models outside the developer families', () => {
    const items = lowerMessage(systemMessage, { modelName: 'gpt-4o', extractText: false });
    expect(items[0]).toMatchObject({ role: 'system' });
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
