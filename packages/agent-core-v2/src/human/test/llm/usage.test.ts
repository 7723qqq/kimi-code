import { describe, expect, it } from 'bun:test';

import { createDecoder as createAnthropicDecoder } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/decode';
import { createDecoder as createOpenAIDecoder } from '@moonshot-ai/core/llm/builtin/protocol/openai/decode';

import type { TokenUsage } from '#/llm/usage';

function createSink() {
  const usages: Partial<TokenUsage>[] = [];
  const sink = {
    onDelta: () => {},
    onFinish: () => {},
    onMessageId: () => {},
    onUsage: (usage: Partial<TokenUsage>) => usages.push(usage),
    onError: () => {},
    onToolCallEnd: () => {},
  };
  return { sink, usages };
}

describe('openAI stream usage', () => {
  it('emits usage from the usage chunk', () => {
    const { sink, usages } = createSink();
    const decoder = createOpenAIDecoder(sink);
    const raw = { prompt_tokens: 120, completion_tokens: 30, total_tokens: 150 };
    decoder.push({ choices: [], usage: raw });
    expect(usages).toEqual([
      { inputOther: 120, output: 30, inputCacheRead: undefined, inputCacheCreation: 0, raw },
    ]);
  });

  it('falls back to choice usage when the top level is absent', () => {
    const { sink, usages } = createSink();
    const decoder = createOpenAIDecoder(sink);
    const raw = { prompt_tokens: 5, completion_tokens: 1 };
    decoder.push({ choices: [{ delta: { content: 'ok' }, usage: raw }] });
    expect(usages).toEqual([
      { inputOther: 5, output: 1, inputCacheRead: undefined, inputCacheCreation: 0, raw },
    ]);
  });

  it('prefers top-level usage over choice usage', () => {
    const { sink, usages } = createSink();
    const decoder = createOpenAIDecoder(sink);
    const topLevel = { prompt_tokens: 120, completion_tokens: 30 };
    const choice = { prompt_tokens: 5, completion_tokens: 1 };
    decoder.push({ choices: [{ delta: { content: 'ok' }, usage: choice }], usage: topLevel });
    expect(usages).toEqual([
      { inputOther: 120, output: 30, inputCacheRead: undefined, inputCacheCreation: 0, raw: topLevel },
    ]);
  });

  it('splits cached tokens out of the prompt total', () => {
    const { sink, usages } = createSink();
    const decoder = createOpenAIDecoder(sink);
    const raw = {
      prompt_tokens: 200,
      completion_tokens: 50,
      prompt_tokens_details: { cached_tokens: 80 },
      completion_tokens_details: { reasoning_tokens: 12 },
    };
    decoder.push({ usage: raw });
    expect(usages).toEqual([
      { inputOther: 120, output: 50, inputCacheRead: 80, inputCacheCreation: 0, raw },
    ]);
  });

  it('emits nothing for chunks without usage', () => {
    const { sink, usages } = createSink();
    const decoder = createOpenAIDecoder(sink);
    decoder.push({ choices: [] });
    decoder.push({ choices: [{ delta: { content: 'ok' } }], usage: null });
    expect(usages).toEqual([]);
  });
});

describe('anthropic stream usage', () => {
  it('emits message_start input usage and message_delta output usage as they arrive', () => {
    const { sink, usages } = createSink();
    const decoder = createAnthropicDecoder(sink);
    const startRaw = {
      input_tokens: 500,
      output_tokens: 1,
      cache_read_input_tokens: 300,
      cache_creation_input_tokens: 100,
    };
    const deltaRaw = { output_tokens: 87 };
    decoder.push({ type: 'message_start', message: { usage: startRaw } } as never);
    decoder.push({ type: 'message_delta', usage: deltaRaw } as never);
    expect(usages).toEqual([
      {
        inputOther: 500,
        inputCacheRead: 300,
        inputCacheCreation: 100,
        raw: startRaw,
      },
      { output: 87, raw: deltaRaw },
    ]);
  });

  it('emits a message_delta usage on its own', () => {
    const { sink, usages } = createSink();
    const decoder = createAnthropicDecoder(sink);
    const raw = { output_tokens: 87 };
    decoder.push({ type: 'message_delta', usage: raw } as never);
    expect(usages).toEqual([{ output: 87, raw }]);
  });

  it('emits nothing for events without usage', () => {
    const { sink, usages } = createSink();
    const decoder = createAnthropicDecoder(sink);
    decoder.push({ type: 'content_block_delta', delta: { text: 'hi' } } as never);
    expect(usages).toEqual([]);
  });
});
