import assert from 'node:assert/strict';
import { describe, expect, it } from 'bun:test';

import {
  createAssistantMessage,
  createMessageAccumulator,
  createSystemMessage,
  createToolMessage,
  createUserMessage,
  type AssistantMessage,
  type Message,
  type StreamedMessagePart,
  type ToolCall,
} from '@moonshot-ai/core/llm/message';
import { openAIProtocol } from '#/llm/builtin/protocol/openai/index';
import { SyntaxRequestFormatError } from '@moonshot-ai/core/llm/protocol/errors';
import type { LlmModule, Protocol } from '#/llm/protocol/protocol';
import { emptyResponseError } from '#/llm/policy/settle';
import type { LlmModelSpec } from '@moonshot-ai/core/llm/request';
import {
  NO_FINISH,
  type FinishInfo,
  type LlmRemoteErrorMessage,
  type TokenUsage,
} from '@moonshot-ai/core/llm/response';
import {
  addUsage,
  emptyUsage,
  grandTotal,
  inputTotal,
  mergeUsagePatch,
  usageSourceOf,
} from '@moonshot-ai/core/llm/usage';

import {
  asyncChunks,
  doneOutcome,
  failedOutcome,
  runGenerate,
  testModule,
} from './harness';

interface FakeChunk {
  readonly id?: string;
  readonly text?: string;
  readonly part?: StreamedMessagePart;
  readonly tool?: ToolCall;
  readonly usage?: Partial<TokenUsage>;
  readonly finish?: FinishInfo;
}

function fakeProtocol(
  options: {
    chunks?: readonly FakeChunk[];
    encode?: (module: LlmModule) => unknown;
    sendStream?: Protocol['sendStream'];
    emitToolCallEnd?: boolean;
    retryable?: boolean;
  } = {},
): Protocol {
  const chunks = options.chunks ?? [];
  const decode = (chunk: FakeChunk, sink: Parameters<Protocol['decoder']>[1]): void => {
    if (chunk.id !== undefined) sink.onMessageId(chunk.id);
    if (chunk.part !== undefined) sink.onDelta(chunk.part);
    if (chunk.text !== undefined) sink.onDelta({ type: 'text', text: chunk.text });
    if (chunk.tool !== undefined) {
      sink.onDelta(chunk.tool);
      if (options.emitToolCallEnd !== false) sink.onToolCallEnd(chunk.tool._streamIndex);
    }
    if (chunk.usage !== undefined) sink.onUsage(chunk.usage);
    if (chunk.finish !== undefined) sink.onFinish(chunk.finish);
  };
  return {
    media: { kinds: {} },
    encode: options.encode ?? ((module) => module.content.messages),
    client: () => null,
    send: async () => ({
      body: chunks,
      headers: { 'x-request-id': 'req-success' },
    }),
    sendStream: options.sendStream ?? (async () => ({
      body: asyncChunks(chunks),
      headers: { 'x-request-id': 'req-success' },
    })),
    decoder: (_module, sink) => ({
      push: (chunk) => {
        decode(chunk, sink);
      },
      end: () => {},
    }),
    replay: (response) => response,
    requestId: (headers) => headers['x-request-id'],
    decodeError: (error): LlmRemoteErrorMessage => ({
      kind: 'provider',
      message: error instanceof Error ? error.message : String(error),
      retryable: options.retryable ?? false,
    }),
  };
}

function accumulatedMessage(parts: readonly StreamedMessagePart[]): AssistantMessage {
  const accumulator = createMessageAccumulator();
  for (const part of parts) accumulator.push(part);
  return accumulator.finish();
}

describe('tool argument settlement', () => {
  it('normalizes malformed deferred tool arguments without retrying or injecting corrections', async () => {
    const encoded: (readonly Message[])[] = [];
    let attempts = 0;
    const protocol = fakeProtocol({
      encode: (module) => {
        encoded.push(module.content.messages);
        return module.content.messages;
      },
      sendStream: async () => {
        attempts += 1;
        const tool: ToolCall = {
          type: 'function',
          id: 'call-deferred',
          name: 'weather',
          arguments: '{"city":',
        };
        return {
          body: asyncChunks([
            { tool },
            { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
          ]),
        };
      },
    });
    const module = testModule({
      messages: [createUserMessage('weather?')],
      profile: {
        tools: [{
          name: 'weather',
          description: 'Get weather',
          parameters: {
            type: 'object',
            properties: { city: { type: 'string' } },
            required: ['city'],
          },
          deferred: true,
        }],
      },
    });
    const generated = await runGenerate(protocol, {
      module,
      maxAttemptsPerStep: 2,
    });

    expect(attempts).toBe(1);
    const [call] = doneOutcome(generated.outcome).message.toolCalls;
    expect(call?.argumentsError).toContain('Received arguments:\n{"city":');
    expect(call).toMatchObject({
      name: 'weather',
      arguments: '{}',
      argumentsError: expect.stringContaining('Tool arguments are not valid JSON:'),
    });
    expect(generated.events.filter((event) => event.type === 'llm.delta.tool_call_end')).toMatchObject([
      { toolCall: call },
    ]);
    expect(generated.events.some((event) => event.type === 'llm.retry')).toBe(false);
    expect(encoded).toEqual([[createUserMessage('weather?')]]);

    attempts = 0;
    const infinite = await runGenerate(protocol, { module, infiniteRetry: true });
    expect(attempts).toBe(1);
    expect(doneOutcome(infinite.outcome).message.toolCalls[0]).toEqual(call);
    expect(infinite.events.some((event) => event.type === 'llm.retry')).toBe(false);
  });

  it('passes schema-invalid object arguments for disclosed tools through unchanged without retrying', async () => {
    const encoded: (readonly Message[])[] = [];
    let attempts = 0;
    const messages = [
      createUserMessage('weather?'),
      createSystemMessage('Loaded: weather', undefined, [{
        name: 'weather',
        description: 'Get weather',
        parameters: {
          type: 'object',
          properties: { city: { type: 'string' } },
          required: ['city'],
          additionalProperties: false,
        },
      }]),
    ];
    const protocol = fakeProtocol({
      encode: (module) => {
        encoded.push(module.content.messages);
        return module.content.messages;
      },
      sendStream: async () => {
        attempts += 1;
        const tool: ToolCall = {
          type: 'function',
          id: 'call-disclosed',
          name: 'weather',
          arguments: '{"city":42}',
        };
        return {
          body: asyncChunks([
            { tool },
            { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
          ]),
        };
      },
    });
    const generated = await runGenerate(protocol, {
      module: testModule({ messages }),
      maxAttemptsPerStep: 2,
    });

    expect(attempts).toBe(1);
    expect(doneOutcome(generated.outcome).message.toolCalls).toEqual([{
      type: 'function',
      id: 'call-disclosed',
      name: 'weather',
      arguments: '{"city":42}',
    }]);
    expect(generated.events.some((event) => event.type === 'llm.retry')).toBe(false);
    expect(encoded).toEqual([messages]);
  });

  it('passes calls to tools missing from the visible declarations through to execution', async () => {
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-ghost', name: 'ghost', arguments: '{"city":"sf"}' } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule(),
      maxAttemptsPerStep: 1,
    });

    expect(doneOutcome(generated.outcome).message.toolCalls).toMatchObject([
      { name: 'ghost', arguments: '{"city":"sf"}' },
    ]);

    const empty = await runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-ghost-empty', name: 'ghost', arguments: null } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule(),
      maxAttemptsPerStep: 1,
    });
    expect(doneOutcome(empty.outcome).message.toolCalls).toEqual([{
      type: 'function',
      id: 'call-ghost-empty',
      name: 'ghost',
      arguments: null,
    }]);
  });

  it('passes object arguments through unchanged across unload and reload boundaries', async () => {
    const weatherV1 = {
      name: 'weather',
      description: 'Get weather v1',
      parameters: {
        type: 'object',
        properties: { city: { type: 'string' } },
        required: ['city'],
      },
    };
    const weatherV2 = {
      name: 'weather',
      description: 'Get weather v2',
      parameters: {
        type: 'object',
        properties: { zip: { type: 'number' } },
        required: ['zip'],
      },
    };
    const unload = createSystemMessage([{
      type: 'text',
      text: 'The available tools changed during this session.',
      meta: { kind: 'tool_lifecycle', added: [], removed: ['weather'] },
    }]);
    const run = (messages: readonly Message[], args: string) => runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-boundary', name: 'weather', arguments: args } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({ messages }),
      maxAttemptsPerStep: 1,
    });

    for (const [messages, args] of [
      [[createUserMessage('hi'), createSystemMessage('Loaded: weather', undefined, [weatherV1]), unload], '{"city":42}'],
      [[
        createUserMessage('hi'),
        createSystemMessage('Loaded: weather', undefined, [weatherV1]),
        unload,
        createSystemMessage('Loaded: weather', undefined, [weatherV2]),
      ], '{"city":"sf"}'],
      [[
        createUserMessage('hi'),
        createSystemMessage('Loaded: weather', undefined, [weatherV1]),
        unload,
        createSystemMessage('Loaded: weather', undefined, [weatherV2]),
      ], '{"zip":94107}'],
    ] as const) {
      const outcome = doneOutcome((await run(messages, args)).outcome);
      expect(outcome.message.toolCalls).toEqual([{
        type: 'function',
        id: 'call-boundary',
        name: 'weather',
        arguments: args,
      }]);
    }
  });

  it('passes object arguments through unchanged when one message discloses a tool twice', async () => {
    const weatherV1 = {
      name: 'weather',
      description: 'Get weather v1',
      parameters: {
        type: 'object',
        properties: { city: { type: 'string' } },
        required: ['city'],
      },
    };
    const weatherV2 = {
      name: 'weather',
      description: 'Get weather v2',
      parameters: {
        type: 'object',
        properties: { zip: { type: 'number' } },
        required: ['zip'],
      },
    };
    const run = (args: string) => runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-duplicate', name: 'weather', arguments: args } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({
        messages: [
          {
            role: 'system',
            content: [{ type: 'text', text: 'declared tools' }],
            tools: [
              {
                name: 'weather',
                description: 'weather',
                parameters: {
                  type: 'object',
                  properties: { city: { type: 'string' } },
                  required: ['city'],
                },
              },
            ],
          },
          createUserMessage('hi'),
        ],
        profile: { tools: [] },
      }),
    });

    for (const args of ['{"city":"sf"}', '{"zip":94107}']) {
      expect(doneOutcome((await run(args)).outcome).message.toolCalls).toEqual([{
        type: 'function',
        id: 'call-duplicate',
        name: 'weather',
        arguments: args,
      }]);
    }
  });

  it('keeps empty and omitted arguments as emitted without argumentsError', async () => {
    for (const args of [null, '']) {
      const generated = await runGenerate(fakeProtocol({
        chunks: [
          { tool: { type: 'function', id: 'call-noop', name: 'noop', arguments: args } },
          { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
        ],
      }), {
        module: testModule({
          messages: [
            createUserMessage('hi'),
            createSystemMessage('Loaded: noop', undefined, [{
              name: 'noop',
              description: 'No-op',
              parameters: { type: 'object', properties: {} },
            }]),
          ],
        }),
      });

      expect(doneOutcome(generated.outcome).message.toolCalls).toEqual([{
        type: 'function',
        id: 'call-noop',
        name: 'noop',
        arguments: args,
      }]);
    }
  });

  it.each([
    ['null', 'Tool arguments must be a JSON object.'],
    ['[]', 'Tool arguments must be a JSON object.'],
    ['42', 'Tool arguments must be a JSON object.'],
    ['"text"', 'Tool arguments must be a JSON object.'],
    ['true', 'Tool arguments must be a JSON object.'],
    ['   ', 'Tool arguments are not valid JSON:'],
    ['{"city":', 'Tool arguments are not valid JSON:'],
  ])('normalizes non-object arguments %s into an empty object with argumentsError', async (args, reason) => {
    for (const stream of [true, false]) {
      const generated = await runGenerate(fakeProtocol({
        chunks: [
          { tool: { type: 'function', id: 'call-arguments', name: 'weather', arguments: args } },
          { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
        ],
      }), {
        module: testModule({
          profile: {
            tools: [{
              name: 'weather',
              description: 'Get weather',
              parameters: { type: 'object', properties: {} },
            }],
          },
        }),
        stream,
      });

      const [call] = doneOutcome(generated.outcome).message.toolCalls;
      expect(call?.argumentsError).toContain(`\n\nReceived arguments:\n${args}`);
      expect(call).toMatchObject({
        type: 'function',
        id: 'call-arguments',
        name: 'weather',
        arguments: '{}',
        argumentsError: expect.stringContaining(reason),
      });
      expect(generated.events.filter((event) => event.type === 'llm.delta.tool_call_end')).toMatchObject([
        { toolCall: call },
      ]);
      expect(generated.events.some((event) => event.type === 'llm.retry')).toBe(false);
    }
  });

  it('retries transient failures with backoff and salvages assistant text on terminal failure', async () => {
    const encoded: (readonly Message[])[] = [];
    let attempts = 0;
    const profile = {
      tools: [{
        name: 'weather',
        description: 'Get weather',
        parameters: {
          type: 'object',
          properties: { city: { type: 'string' } },
          required: ['city'],
        },
      }],
    };
    const protocol = fakeProtocol({
      retryable: true,
      encode: (module) => {
        encoded.push(module.content.messages);
        return module.content.messages;
      },
      sendStream: async () => {
        attempts += 1;
        if (attempts === 1) throw new Error('temporary 429');
        const tool: ToolCall = {
          type: 'function',
          id: 'call-weather',
          name: 'weather',
          arguments: '{"city":"sf"}',
        };
        return {
          body: asyncChunks([
            { tool },
            { usage: { inputOther: 4, output: 3 } },
            { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
          ]),
        };
      },
    });
    const generated = await runGenerate(protocol, {
      module: testModule({ profile }),
      maxAttemptsPerStep: 3,
    });

    expect(attempts).toBe(2);
    expect(doneOutcome(generated.outcome).usage).toMatchObject({ inputOther: 4, output: 3 });
    expect(generated.events.filter((event) => event.type === 'llm.retry').map((event) => event.reason)).toEqual([
      'backoff',
    ]);
    expect(encoded).toHaveLength(2);
    expect(encoded[1]).toEqual(encoded[0]);

    const interrupted = fakeProtocol({
      retryable: false,
      sendStream: async () => ({
        headers: {},
        body: (async function* () {
          yield { part: { type: 'text', text: 'I will call weather' } } satisfies FakeChunk;
          throw new Error('stream reset');
        })(),
      }),
    });
    const rejected = failedOutcome((await runGenerate(interrupted, {
      module: testModule({ profile }),
      maxAttemptsPerStep: 1,
    })).outcome);
    expect(rejected.message?.content).toEqual([{ type: 'text', text: 'I will call weather' }]);
    expect(rejected.message?.toolCalls).toEqual([]);
  });

  it('normalizes finalized calls when tool-call-end is missing or arrives before later deltas', async () => {
    const profile = {
      tools: [{
        name: 'weather',
        description: 'Get weather',
        parameters: {
          type: 'object',
          properties: { city: { type: 'string' } },
          required: ['city'],
        },
      }],
    };
    const missingBoundary = await runGenerate(fakeProtocol({
      emitToolCallEnd: false,
      chunks: [
        { tool: { type: 'function', id: 'call-missing', name: 'weather', arguments: 'null' } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), { module: testModule({ profile }) });
    const [missingCall] = doneOutcome(missingBoundary.outcome).message.toolCalls;
    expect(missingCall).toMatchObject({
      id: 'call-missing',
      arguments: '{}',
      argumentsError: expect.stringContaining('Tool arguments must be a JSON object.'),
    });
    expect(missingBoundary.events.filter((event) => event.type === 'llm.delta.tool_call_end')).toMatchObject([
      { toolCall: missingCall },
    ]);

    const completed = await runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-interleaved', name: 'weather', arguments: '{"city":', _streamIndex: 0 } },
        { part: { type: 'tool_call_part', argumentsPart: '"sf"}', index: 0 } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), { module: testModule({ profile }) });
    expect(doneOutcome(completed.outcome).message.toolCalls).toEqual([{
      type: 'function',
      id: 'call-interleaved',
      name: 'weather',
      arguments: '{"city":"sf"}',
    }]);
    expect(completed.events.filter((event) => event.type === 'llm.delta.tool_call_end')).toMatchObject([
      { index: 0, toolCall: { id: 'call-interleaved' } },
    ]);

    const missingCompletion = await runGenerate(fakeProtocol({
      emitToolCallEnd: false,
      chunks: [
        { tool: { type: 'function', id: 'call-missing-valid', name: 'weather', arguments: '{"city":"sf"}' } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), { module: testModule({ profile }) });
    expect(doneOutcome(missingCompletion.outcome).message.toolCalls).toMatchObject([
      { id: 'call-missing-valid', arguments: '{"city":"sf"}' },
    ]);
    expect(missingCompletion.events.filter((event) => event.type === 'llm.delta.tool_call_end')).toMatchObject([
      { toolCall: { id: 'call-missing-valid' } },
    ]);
  });

  it('passes calls through when a tool parameter schema cannot compile', async () => {
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { tool: { type: 'function', id: 'call-broken', name: 'broken', arguments: '{}' } },
        { finish: { finishReason: 'tool_calls', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({
        profile: {
          tools: [{
            name: 'broken',
            description: 'Broken schema',
            parameters: { $ref: '#/definitions/missing' },
          }],
        },
      }),
    });
    expect(doneOutcome(generated.outcome).message.toolCalls).toMatchObject([
      { id: 'call-broken', name: 'broken', arguments: '{}' },
    ]);
    expect(generated.events.some((event) => event.type === 'llm.retry')).toBe(false);
  });

  it('emits ordered facts and gives streaming and replay the same final Message semantics', async () => {
    const finish = { finishReason: 'tool_calls', rawFinishReason: 'stop' } as const;
    const tool: ToolCall = {
      type: 'function',
      id: 'call_1',
      name: 'weather',
      arguments: '{}',
      _streamIndex: 0,
    };
    const protocol = fakeProtocol({
      chunks: [
        { id: 'msg-1', text: 'hello' },
        { tool },
        {
          usage: { inputOther: 8, output: 2, inputCacheCreation: 0 },
          finish,
        },
      ],
    });

    const streamed = await runGenerate(protocol, { module: testModule() });
    const done = doneOutcome(streamed.outcome);
    expect(done.message).toMatchObject({
      role: 'assistant',
      content: [{ type: 'text', text: 'hello' }],
      toolCalls: [{
        type: 'function',
        id: 'call_1',
        name: 'weather',
        arguments: '{}',
      }],
      attributes: {
        source: 'llm',
        model: { provider: 'test', model: 'test-model' },
        finish,
        messageId: 'msg-1',
      },
    });
    expect(done.usage).toMatchObject({ inputOther: 8, output: 2 });
    expect(done.requestId).toBe('req-success');
    expect(done.timing).toMatchObject({
      firstTokenLatencyMs: expect.any(Number),
      streamDurationMs: expect.any(Number),
    });
    expect(streamed.events.map((event) => event.type)).toEqual([
      'llm.started',
      'llm.requested',
      'llm.delta.response_header',
      'llm.delta.request_id',
      'llm.delta.message_id',
      'llm.delta.part',
      'llm.delta.part',
      'llm.delta.tool_call_end',
      'llm.delta.usage',
      'llm.delta.finish',
      'llm.delta.timing',
      'llm.ended',
    ]);
    expect(streamed.events.at(-1)).toMatchObject({ type: 'llm.ended', outcome: done });

    const replayed = doneOutcome((await runGenerate(protocol, {
      module: testModule(),
      stream: false,
    })).outcome);
    expect(replayed.message).toEqual(done.message);
    expect(replayed.usage).toEqual(done.usage);
    expect(replayed.finish).toEqual(done.finish);
    expect(replayed.requestId).toBe(done.requestId);

    const encoded = openAIProtocol.encode(testModule({
      messages: [
        createUserMessage('run tool', { promptId: 'p-1', origin: { kind: 'user' } }),
        createAssistantMessage([], [{ type: 'function', id: 'call_1', name: 'weather', arguments: '{}' }]),
        createToolMessage('call_1', 'boom', { isError: true, stopTurn: true }),
      ],
    }));
    expect(encoded.params.messages).toEqual([
      { role: 'user', content: 'run tool' },
      {
        role: 'assistant',
        content: null,
        tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'weather', arguments: '{}' } }],
      },
      {
        role: 'tool',
        tool_call_id: 'call_1',
        content: '<system>ERROR: Tool execution failed.</system>\nboom',
      },
    ]);
  });

  it('classifies empty and thinking-only responses without rejecting visible output', () => {
    const model: LlmModelSpec = { provider: 'test', name: 'test-model' };
    const empty = accumulatedMessage([]);
    expect(emptyResponseError(empty, model, NO_FINISH)).toMatchObject({
      kind: 'empty_response',
      finishReason: null,
      rawFinishReason: null,
      retryable: true,
    });
    expect(emptyResponseError(empty, model, {
      finishReason: 'filtered',
      rawFinishReason: 'content_filter',
    })).toMatchObject({ kind: 'empty_response', retryable: false });
    expect(
      emptyResponseError(accumulatedMessage([{ type: 'think', think: 'reasoning' }]), model, NO_FINISH)
        ?.message,
    ).toContain('only thinking content');
    expect(
      emptyResponseError(accumulatedMessage([{ type: 'text', text: '  \n' }]), model, NO_FINISH),
    ).toBeNull();
    expect(
      emptyResponseError(
        accumulatedMessage([
          { type: 'think', think: 'reasoning' },
          { type: 'text', text: ' ' },
        ]),
        model,
        NO_FINISH,
      )?.message,
    ).toContain('only thinking content');
    expect(
      emptyResponseError(accumulatedMessage([{ type: 'text', text: 'hi' }]), model, NO_FINISH),
    ).toBeNull();
    expect(
      emptyResponseError(
        accumulatedMessage([{ type: 'function', id: 'call_1', name: 'tool', arguments: '{}' }]),
        model,
        NO_FINISH,
      ),
    ).toBeNull();
  });

  it('classifies commentary-only responses but accepts final text in any non-commentary phase', () => {
    const model: LlmModelSpec = { provider: 'test', name: 'test-model' };
    const commentaryOnly = accumulatedMessage([
      { type: 'text', text: 'Checking', meta: { phase: 'commentary' } },
    ]);
    const error = emptyResponseError(commentaryOnly, model, NO_FINISH);
    expect(error?.kind).toBe('empty_response');
    expect(error?.retryable).toBe(true);
    expect(error?.message).toContain('only pre-tool commentary');
    expect(
      emptyResponseError(
        accumulatedMessage([
          { type: 'think', think: 'reasoning' },
          { type: 'text', text: 'Checking', meta: { phase: 'commentary' } },
        ]),
        model,
        NO_FINISH,
      )?.message,
    ).toContain('only pre-tool commentary');
    expect(
      emptyResponseError(
        accumulatedMessage([
          { type: 'text', text: 'Checking', meta: { phase: 'commentary' } },
          { type: 'text', text: 'Done', meta: { phase: 'final_answer' } },
        ]),
        model,
        NO_FINISH,
      ),
    ).toBeNull();
    expect(
      emptyResponseError(
        accumulatedMessage([
          { type: 'text', text: 'Checking', meta: { phase: 'commentary' } },
          { type: 'text', text: 'Done' },
        ]),
        model,
        NO_FINISH,
      ),
    ).toBeNull();
    expect(
      emptyResponseError(
        accumulatedMessage([
          { type: 'text', text: 'Checking', meta: { phase: 'commentary' } },
          { type: 'function', id: 'call_1', name: 'tool', arguments: '{}' },
        ]),
        model,
        NO_FINISH,
      ),
    ).toBeNull();
  });

  it('rejects repeated output even when the provider returned visible content', async () => {
    const model: LlmModelSpec = { provider: 'test', name: 'test-model' };
    const finish = { finishReason: 'other', rawFinishReason: 'repeat' } as const;
    for (const message of [
      accumulatedMessage([{ type: 'text', text: 'repeated text' }]),
      accumulatedMessage([{ type: 'function', id: 'call_1', name: 'tool', arguments: '{}' }]),
    ]) {
      expect(emptyResponseError(message, model, finish)).toMatchObject({
        kind: 'empty_response',
        rawFinishReason: 'repeat',
        retryable: true,
        message: expect.stringContaining('repeated output'),
      });
    }

    const repeated = failedOutcome((await runGenerate(fakeProtocol({
      chunks: [{ text: 'repeated text', finish }],
    }), { module: testModule() })).outcome);
    expect(repeated.error).toMatchObject({
      kind: 'empty_response',
      rawFinishReason: 'repeat',
      retryable: true,
      message: expect.stringContaining('repeated output'),
    });
  });

  it('rejects incomplete streams without rejecting a completed non-streaming response', async () => {
    const incomplete = failedOutcome((await runGenerate(fakeProtocol({
      chunks: [{ text: 'incomplete text' }],
    }), { module: testModule() })).outcome);
    expect(incomplete.error).toMatchObject({
      kind: 'provider',
      retryable: true,
      message: expect.stringContaining('without a finish event'),
    });

    const nonStreaming = doneOutcome((await runGenerate(fakeProtocol({
      chunks: [{ text: 'completed text' }],
    }), { module: testModule(), stream: false })).outcome);
    expect(nonStreaming.message.content).toEqual([{ type: 'text', text: 'completed text' }]);
  });

  it('returns syntax and provider failures and preserves partial Message output on abort', async () => {
    const syntax = failedOutcome((await runGenerate(fakeProtocol({
      encode: () => {
        throw new SyntaxRequestFormatError('bad request');
      },
    }), { module: testModule() })).outcome);
    expect(syntax.error).toMatchObject({ kind: 'syntax', code: 'request_format' });

    const provider = failedOutcome((await runGenerate(fakeProtocol({
      sendStream: async () => {
        throw new Error('provider unavailable');
      },
    }), { module: testModule() })).outcome);
    expect(provider.error).toMatchObject({
      kind: 'provider',
      message: 'provider unavailable',
      retryable: false,
    });

    const controller = new AbortController();
    const aborted = await runGenerate(fakeProtocol({
      sendStream: async () => ({
        body: (async function* () {
          yield { text: 'partial' };
          controller.abort();
          throw new DOMException('The operation was aborted.', 'AbortError');
        })(),
      }),
    }), { module: testModule(), signal: controller.signal });
    expect(aborted.outcome).toMatchObject({
      type: 'aborted',
      message: {
        role: 'assistant',
        content: [{ type: 'text', text: 'partial' }],
        toolCalls: [],
        attributes: { source: 'salvaged' },
      },
      reason: { kind: 'abort' },
    });
    expect(aborted.events.at(-1)).toMatchObject({
      type: 'llm.ended',
      outcome: { type: 'aborted' },
    });
  });

  it('preserves block order across interleaved thinking and tool calls', () => {
    const message = accumulatedMessage([
      { type: 'think', think: 'first', encrypted: 'signature-1', blockIndex: 0 },
      { type: 'function', id: 'call_1', name: 'one', arguments: '{}', blockIndex: 1 },
      { type: 'think', think: 'second', encrypted: 'signature-2', blockIndex: 2 },
      { type: 'function', id: 'call_2', name: 'two', arguments: '{}', blockIndex: 3 },
    ]);

    expect(message.content).toEqual([
      { type: 'think', think: 'first', encrypted: 'signature-1', blockIndex: 0 },
      { type: 'think', think: 'second', encrypted: 'signature-2', blockIndex: 2 },
    ]);
    expect(message.toolCalls).toEqual([
      { type: 'function', id: 'call_1', name: 'one', arguments: '{}', blockIndex: 1 },
      { type: 'function', id: 'call_2', name: 'two', arguments: '{}', blockIndex: 3 },
    ]);
  });

  it('keeps adjacent content blocks separate when their block indexes differ', () => {
    const message = accumulatedMessage([
      { type: 'text', text: 'first', blockIndex: 0 },
      { type: 'text', text: 'second', blockIndex: 1 },
    ]);

    expect(message.content).toEqual([
      { type: 'text', text: 'first', blockIndex: 0 },
      { type: 'text', text: 'second', blockIndex: 1 },
    ]);
  });
});

describe('usage completion and provenance', () => {
  it('estimates non-empty usage on the outbound attempt when the provider omits usage', async () => {
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { part: { type: 'text', text: 'Hello world' } },
        { finish: { finishReason: 'completed', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({
        model: { spec: { provider: 'kimi', name: 'kimi-k3.1-pro' } },
        messages: [
          createUserMessage('Hi'),
          {
            role: 'user',
            content: [{
              type: 'image_url',
              imageUrl: { url: 'ms://img-1' },
              media: { width: 512, height: 512, byteLength: 1024 },
            }],
          },
        ],
      }),
    });

    const outcome = doneOutcome(generated.outcome);
    expect(outcome.usage.source).toBe('estimated');
    expect(outcome.usage.inputOther).toBeGreaterThan(363);
    expect(outcome.usage.output).toBeGreaterThan(0);
    expect(outcome.usage.inputCacheRead).toBeUndefined();
    expect(Number.isFinite(grandTotal(outcome.usage))).toBe(true);
    expect(outcome.message.attributes.usage).toEqual(outcome.usage);
  });

  it('keeps remote fields and estimates only the missing side for partial usage', async () => {
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { part: { type: 'text', text: 'Hello world' } },
        { usage: { output: 7 } },
        { finish: { finishReason: 'completed', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({ messages: [createUserMessage('Hi')] }),
    });

    const outcome = doneOutcome(generated.outcome);
    expect(outcome.usage.source).toBe('partial');
    expect(outcome.usage.output).toBe(7);
    expect(outcome.usage.inputOther).toBeGreaterThan(0);
  });

  it('marks complete remote usage without cache details as remote with numeric totals and preserved raw', async () => {
    const raw = { prompt_tokens: 120, completion_tokens: 11 };
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { part: { type: 'text', text: 'ok' } },
        { usage: { inputOther: 120, output: 11, inputCacheCreation: 0, raw } },
        { finish: { finishReason: 'completed', rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({ messages: [createUserMessage('Hi')] }),
    });

    const outcome = doneOutcome(generated.outcome);
    expect(usageSourceOf(outcome.usage)).toBe('remote');
    expect(outcome.usage.inputCacheRead).toBeUndefined();
    expect(outcome.usage.raw).toBeUndefined();
    expect(inputTotal(outcome.usage)).toBe(120);
    expect(grandTotal(outcome.usage)).toBe(131);

    const cached = mergeUsagePatch(undefined, {
      inputOther: 40,
      output: 5,
      inputCacheRead: 80,
      inputCacheCreation: 0,
      raw: { prompt_tokens: 120, completion_tokens: 5, cached_tokens: 80 },
    });
    expect(cached.cacheReported).toBe(true);
    const aggregated = addUsage(outcome.usage, cached);
    expect(inputTotal(aggregated)).toBe(240);
    expect(aggregated.inputCacheRead).toBe(80);
    expect(aggregated.source).toBeUndefined();
    expect(addUsage(cached, cached).source).toBeUndefined();
    expect(addUsage(cached, emptyUsage('estimated')).source).toBe('partial');
  });

  it('stamps non-empty estimated usage onto failed salvaged output', async () => {
    const generated = await runGenerate(fakeProtocol({
      sendStream: async () => ({
        headers: { 'x-request-id': 'req-failed' },
        body: (async function* (): AsyncGenerator<FakeChunk> {
          yield { part: { type: 'text', text: 'kept partial' } };
          throw new Error('stream exploded');
        })(),
      }),
    }), {
      module: testModule({ messages: [createUserMessage('Hi')] }),
      maxAttemptsPerStep: 1,
    });

    assert.ok(generated.outcome.type === 'failed');
    const usage = generated.outcome.message?.attributes?.usage;
    expect(usage?.source).toBe('estimated');
    expect(usage?.output).toBeGreaterThan(0);
    expect(grandTotal(usage!)).toBeGreaterThan(0);
  });

  it('stamps non-empty estimated usage onto aborted salvaged output', async () => {
    const controller = new AbortController();
    const generated = await runGenerate(fakeProtocol({
      chunks: [
        { part: { type: 'text', text: 'kept partial' } },
        { part: { type: 'text', text: ' never reached' } },
        { finish: { finishReason: 'completed' as const, rawFinishReason: 'stop' } },
      ],
    }), {
      module: testModule({ messages: [createUserMessage('Hi')] }),
      maxAttemptsPerStep: 1,
      signal: controller.signal,
      onEvent: (event) => {
        if (event.type === 'llm.delta.part') controller.abort();
      },
    });

    assert.ok(generated.outcome.type === 'aborted');
    const usage = generated.outcome.message?.attributes?.usage;
    expect(usage?.source).toBe('estimated');
    expect(usage?.output).toBeGreaterThan(0);
    expect(grandTotal(usage!)).toBeGreaterThan(0);
  });
});
