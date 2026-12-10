// Historical coverage: issue #4584; PR #4586 and #4628.
import { describe, expect, it } from 'bun:test';

import { openAIProtocol } from '#/llm/builtin/protocol/openai/index';
import { kimiOpenAIProtocol } from '#/llm/builtin/provider/kimi/protocol';
import { createUserMessage, type ToolDescription } from '#/llm/message';

import { asyncChunks, doneOutcome, openAIChunk, runGenerate, TEST_MODEL, testModule } from '../harness';

describe('LLM streamed tool-call boundaries', () => {
  it('as a user, I want every streamed tool call to emit one complete tool_call_end', async () => {
    const protocol = {
      ...openAIProtocol,
      sendStream: async () => ({
        body: asyncChunks([
          openAIChunk({
            tool_calls: [{
              index: 0,
              id: 'call_1',
              type: 'function',
              function: { name: 'weather', arguments: '{"city":"Paris"}' },
            }],
          }),
          openAIChunk({
            tool_calls: [{
              index: 1,
              id: 'call_2',
              type: 'function',
              function: { name: 'search', arguments: '{"query":"news"}' },
            }],
          }),
          openAIChunk({}, {
            finishReason: 'tool_calls',
            usage: { prompt_tokens: 2, completion_tokens: 4 },
          }),
        ]),
        headers: {},
      }),
    };
    const result = await runGenerate(protocol, {
      module: testModule(),
    });

    expect(doneOutcome(result.outcome).message.toolCalls.map((call) => call.id)).toEqual(['call_1', 'call_2']);
    expect(result.events.filter((event) => event.type === 'llm.delta.tool_call_end').map((event) => event.toolCall.id)).toEqual([
      'call_1',
      'call_2',
    ]);
    expect(result.events.filter((event) => event.type === 'llm.delta.tool_call_end').map((event) => event.index)).toEqual([0, 1]);
  });
});

describe('OpenAI passthrough fields', () => {
  const tools: ToolDescription[] = [
    {
      name: 'first',
      description: 'First',
      parameters: { type: 'object', properties: {} },
    },
    {
      name: 'second',
      description: 'Second',
      parameters: { type: 'object', properties: {} },
    },
  ];
  const key = 'test-model';

  function protocolWithChunks(chunks: readonly Record<string, unknown>[]) {
    return {
      ...openAIProtocol,
      sendStream: async () => ({ body: asyncChunks(chunks), headers: {} }),
    };
  }

  it('preserves passthrough fields from single-chunk parallel tool calls', async () => {
    const result = await runGenerate(protocolWithChunks([
      openAIChunk({
        role: 'assistant',
        tool_calls: [{
          index: 0,
          id: 'call_1',
          type: 'function',
          function: { name: 'first', arguments: '{"city":"Paris"}' },
          extra_content: { google: { thought_signature: 'sig-1' } },
        }],
      }),
      openAIChunk({
        role: 'assistant',
        tool_calls: [{
          index: 1,
          id: 'call_2',
          type: 'function',
          function: { name: 'second', arguments: '{"city":"Tokyo"}' },
        }],
      }),
      openAIChunk({ content: '', role: 'assistant' }, { finishReason: 'tool_calls' }),
    ]), { module: testModule({ profile: { tools } }) });

    const message = doneOutcome(result.outcome).message;
    expect(message.toolCalls.map((call) => call.passthrough)).toEqual([
      { [key]: { extra_content: { google: { thought_signature: 'sig-1' } } } },
      undefined,
    ]);
    expect(result.events.filter((event) => event.type === 'llm.delta.part').map((event) => event.part.type)).toEqual([
      'function',
      'function',
    ]);
    expect(result.events.filter((event) => event.type === 'llm.delta.tool_call_end').map((event) => event.toolCall.id)).toEqual([
      'call_1',
      'call_2',
    ]);
  });

  it('preserves passthrough fields from single-chunk indexless tool calls', async () => {
    const result = await runGenerate(protocolWithChunks([
      openAIChunk({
        role: 'assistant',
        tool_calls: [{
          id: 'call_no_index',
          type: 'function',
          function: { name: 'first', arguments: '{}' },
          extra_content: { google: { thought_signature: 'sig-no-index' } },
        }],
      }),
      openAIChunk({ role: 'assistant' }, { finishReason: 'tool_calls' }),
    ]), { module: testModule({ profile: { tools } }) });

    const calls = doneOutcome(result.outcome).message.toolCalls;
    expect(calls).toHaveLength(1);
    expect(calls[0]?.id).toBe('call_no_index');
    expect(calls[0]?.passthrough).toEqual({
      [key]: { extra_content: { google: { thought_signature: 'sig-no-index' } } },
    });
  });

  it('replays passthrough fields only to the same base URL and model and keeps them when switching back', async () => {
    const first = await runGenerate(protocolWithChunks([
      openAIChunk({
        content: [{ type: 'text', text: '', extra_content: { google: { thought_signature: 'sig-part' } } }],
        tool_calls: [{
          index: 0,
          id: 'call_1',
          type: 'function',
          function: { name: 'first', arguments: '{}' },
          extra_content: { google: { thought_signature: 'sig-tool' } },
        }],
      }),
      openAIChunk({}, { finishReason: 'tool_calls' }),
    ]), { module: testModule({ profile: { tools } }) });
    const assistant = doneOutcome(first.outcome).message;
    const followUpMessages = [
      createUserMessage('hi'),
      assistant,
      { role: 'tool' as const, toolCallId: 'call_1', content: [{ type: 'text' as const, text: 'ok' }] },
    ];
    const signed = {
      role: 'assistant',
      content: [{ type: 'text', text: '', extra_content: { google: { thought_signature: 'sig-part' } } }],
      tool_calls: [{
        id: 'call_1',
        type: 'function',
        function: { name: 'first', arguments: '{}' },
        extra_content: { google: { thought_signature: 'sig-tool' } },
      }],
    };
    const stripped = {
      role: 'assistant',
      content: null,
      tool_calls: [{
        id: 'call_1',
        type: 'function',
        function: { name: 'first', arguments: '{}' },
      }],
    };
    const kimiStripped = { role: 'assistant', tool_calls: stripped.tool_calls };
    const assistantOf = (encoded: unknown): unknown => {
      const messages = (encoded as { params: { messages: readonly { readonly role: string }[] } }).params.messages;
      return messages.find((message) => message.role === 'assistant');
    };
    const otherModel = { ...TEST_MODEL, spec: { ...TEST_MODEL.spec, name: 'other-model' } };
    const kimiModel = { ...TEST_MODEL, spec: { ...TEST_MODEL.spec, provider: 'kimi', name: 'kimi-for-coding' } };
    expect([
      assistantOf(openAIProtocol.encode(testModule({ profile: { tools }, messages: followUpMessages }))),
      assistantOf(openAIProtocol.encode(testModule({ model: otherModel, profile: { tools }, messages: followUpMessages }))),
      assistantOf(kimiOpenAIProtocol.encode(testModule({ model: kimiModel, profile: { tools }, messages: followUpMessages }))),
      assistantOf(openAIProtocol.encode(testModule({ profile: { tools }, messages: followUpMessages }))),
    ]).toEqual([signed, stripped, kimiStripped, signed]);
  });
});
