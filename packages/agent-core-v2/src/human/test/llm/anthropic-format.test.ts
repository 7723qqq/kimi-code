import { describe, expect, it } from 'bun:test';

import { UNKNOWN_CAPABILITY } from '#/llm/capability';
import type { LlmRemoteErrorMessage } from '#/llm/errors';
import { createMessageAccumulator, createUserMessage } from '#/llm/message';
import { createDecoder } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/decode';
import { encodeThinkingParams } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/lower';
import {
  createAnthropicRequester,
  prepareAnthropicRequest,
} from '#/llm/requester/bases/anthropic/requester';
import type { LlmRequestEvent } from '#/llm/requester/requester';

function parseErrorEvent(error: { type?: string; message?: string }): LlmRemoteErrorMessage {
  const errors: LlmRemoteErrorMessage[] = [];
  const decoder = createDecoder({
    onDelta: () => {},
    onFinish: () => {},
    onMessageId: () => {},
    onUsage: () => {},
    onToolCallEnd: () => {},
    onError: (message) => errors.push(message),
  });
  decoder.push({ type: 'error', error } as never);
  const [first] = errors;
  if (first === undefined) throw new Error('expected an error event');
  return first;
}

describe('anthropic stream error events', () => {
  it('maps overloaded_error to a retryable overloaded failure', () => {
    expect(parseErrorEvent({ type: 'overloaded_error', message: 'busy' })).toMatchObject({
      kind: 'overloaded',
      message: 'busy',
      retryable: true,
    });
  });

  it('maps rate_limit_error to a retryable rate_limit failure', () => {
    expect(parseErrorEvent({ type: 'rate_limit_error', message: 'slow down' })).toMatchObject({
      kind: 'rate_limit',
      retryable: true,
    });
  });

  it('maps quota errors to a non-retryable quota_exhausted failure', () => {
    expect(parseErrorEvent({ type: 'insufficient_quota', message: 'no credits' })).toMatchObject({
      kind: 'quota_exhausted',
      retryable: false,
    });
  });

  it('maps invalid_request_error to a non-retryable failure instead of retrying', () => {
    const error = parseErrorEvent({ type: 'invalid_request_error', message: 'bad request' });
    expect(error.retryable).toBe(false);
    expect(error.message).toBe('bad request');
  });

  it('maps authentication_error to a non-retryable auth failure', () => {
    expect(parseErrorEvent({ type: 'authentication_error', message: 'bad key' })).toMatchObject({
      kind: 'auth',
      retryable: false,
    });
  });
});

describe('anthropic budget thinking encoding', () => {
  it('encodes a budget for a supported effort', () => {
    expect(
      encodeThinkingParams({ effort: 'low' }, { provider: 'anthropic', name: 'claude-sonnet-4-5' }),
    ).toEqual({
      thinking: { type: 'enabled', budget_tokens: 1024 },
    });
  });

  it('rejects an effort with no budget mapping instead of sending budget-less enabled thinking', () => {
    expect(() =>
      encodeThinkingParams({ effort: 'max' }, { provider: 'anthropic', name: 'claude-sonnet-4-5' }),
    ).toThrow(
      'does not support thinking effort',
    );
  });
});

describe('anthropic non-streaming replay', () => {
  function collectEvent(
    accumulator: ReturnType<typeof createMessageAccumulator>,
    setFinish: (finish: string) => void,
  ) {
    return (event: LlmRequestEvent) => {
      if (event.type === 'llm.streaming.part') accumulator.push(event.part);
      if (event.type === 'llm.streaming.finish') setFinish(event.finish.finishReason);
    };
  }

  it('sends stream:false and replays the final message through the stream parser', async () => {
    const captured: Record<string, unknown>[] = [];
    const requester = createAnthropicRequester({
      clientFactory: () =>
        ({
          messages: {
            create: (params: Record<string, unknown>) => {
              captured.push(params);
              return {
                withResponse: () => Promise.resolve({
                  data: {
                    id: 'msg_1',
                    content: [
                      { type: 'thinking', thinking: 'why', signature: 'sig-1' },
                      { type: 'text', text: 'done' },
                      { type: 'tool_use', id: 't1', name: 'read', input: { path: 'x' } },
                    ],
                    usage: { input_tokens: 10, output_tokens: 5 },
                    stop_reason: 'tool_use',
                  },
                  response: new Response(null),
                }),
              };
            },
          },
        }) as never,
    });
    const accumulator = createMessageAccumulator();
    let finish: string | undefined;
    await requester.generate(
      { model: { provider: 'anthropic', model: 'test-model', capability: UNKNOWN_CAPABILITY }, stream: false },
      { messages: [createUserMessage('hi')] },
      {
        signal: new AbortController().signal,
        onEvent: collectEvent(accumulator, (value) => {
          finish = value;
        }),
      },
    );

    expect(captured[0]?.['stream']).toBe(false);
    expect(finish).toBe('tool_calls');
    const message = accumulator.finish();
    expect(message.content).toContainEqual(
      expect.objectContaining({ type: 'think', think: 'why', encrypted: 'sig-1' }),
    );
    expect(message.content).toContainEqual(expect.objectContaining({ type: 'text', text: 'done' }));
    expect(message.toolCalls).toEqual([
      expect.objectContaining({ id: 't1', name: 'read', arguments: '{"path":"x"}' }),
    ]);
  });
});

describe('anthropic frozen prefix cache breakpoint', () => {
  it('marks the frozen boundary message alongside system, tools, and tail', () => {
    const request = prepareAnthropicRequest({
      model: {
        provider: 'anthropic',
        model: 'claude-sonnet-4-6',
        capability: UNKNOWN_CAPABILITY,
      },
      systemPrompt: 'sys',
      tools: [{ name: 'bash', description: 'run', parameters: { type: 'object', properties: {} } }],
      stream: false,
      messages: [
        createUserMessage('u1'),
        { role: 'assistant', content: [{ type: 'text', text: 'a1' }], toolCalls: [] },
        {
          role: 'user',
          content: [{ type: 'text', text: 'frozen boundary' }],
          attributes: { frozenCacheBoundary: true },
        },
        { role: 'assistant', content: [{ type: 'text', text: 'a2' }], toolCalls: [] },
        createUserMessage('u3'),
      ],
    } as never);
    const params = request.params as unknown as {
      system?: Array<{ cache_control?: unknown }>;
      tools?: Array<{ cache_control?: unknown }>;
      messages: Array<{ content: Array<{ cache_control?: unknown }> }>;
    };
    expect(params.system?.[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.tools?.[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[2]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[4]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[1]?.content[0]?.cache_control).toBeUndefined();
    let breakpoints = 0;
    for (const message of params.messages) {
      breakpoints += message.content.filter((block) => block.cache_control !== undefined).length;
    }
    breakpoints += (params.tools ?? []).filter((tool) => tool.cache_control !== undefined).length;
    breakpoints += (params.system ?? []).filter((block) => block.cache_control !== undefined).length;
    expect(breakpoints).toBe(4);
  });

  it('never exceeds four cache breakpoints when frozenCacheBoundary merges into the tail', () => {
    const request = prepareAnthropicRequest({
      model: {
        provider: 'anthropic',
        model: 'claude-sonnet-4-6',
        capability: UNKNOWN_CAPABILITY,
      },
      systemPrompt: 'sys',
      tools: [{ name: 'bash', description: 'run', parameters: { type: 'object', properties: {} } }],
      stream: false,
      messages: [
        createUserMessage('u1'),
        { role: 'assistant', content: [{ type: 'text', text: 'a1' }], toolCalls: [] },
        createUserMessage('u2'),
        { role: 'assistant', content: [{ type: 'text', text: 'a2' }], toolCalls: [] },
        {
          role: 'user',
          content: [{ type: 'text', text: 'frozen boundary' }],
          attributes: { frozenCacheBoundary: true },
        },
        createUserMessage('merged tail'),
      ],
    } as never);
    const params = request.params as unknown as {
      system?: Array<{ cache_control?: unknown }>;
      tools?: Array<{ cache_control?: unknown }>;
      messages: Array<{ content: Array<{ cache_control?: unknown }> }>;
    };
    let breakpoints = 0;
    for (const message of params.messages) {
      breakpoints += message.content.filter((block) => block.cache_control !== undefined).length;
    }
    breakpoints += (params.tools ?? []).filter((tool) => tool.cache_control !== undefined).length;
    breakpoints += (params.system ?? []).filter((block) => block.cache_control !== undefined).length;
    expect(breakpoints).toBeLessThanOrEqual(4);
  });
});
