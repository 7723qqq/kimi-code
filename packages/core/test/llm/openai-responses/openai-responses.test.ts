import { describe, expect, it } from 'bun:test';
import { acceptanceProblems } from '@moonshot-ai/testkit/model';
import { APIError } from 'openai';

import {
  createOpenAIResponsesBetaProtocol,
  openAIResponsesProtocol,
} from '#/llm/builtin/protocol/openai-responses/index';
import {
  isOpenAIResponsesToolOutputValidationError,
  lowerMessage,
} from '#/llm/builtin/protocol/openai-responses/lower';
import { kimiResponsesRequester } from '#/llm/builtin/provider/kimi/index';
import {
  openAIResponsesBetaRequester,
  openAIResponsesRequester,
} from '#/llm/builtin/provider/openai';
import { createLlmRequesterExecution } from '#/llm/policy/policy';
import { createRequester } from '#/llm/requester';
import { createLoop, type LoopToolContext } from '#/loop/create-loop';
import { ToolExecutor } from '#/tool/tool-executor';
import { createUserMessage } from '@moonshot-ai/core/llm/message';
import type { LlmModule } from '#/llm/protocol/protocol';
import { createDecoder, replay } from '#/llm/builtin/protocol/openai-responses/decode';
import {
  isOpenAIResponsesBackgroundUnsupportedError,
  pollOpenAIResponsesBackground,
} from '#/llm/builtin/protocol/openai-responses/beta';
import type { OpenAIResponsesOptions } from '#/llm/builtin/protocol/openai-responses/index';

import {
  doneOutcome,
  jsonResponse,
  requestJson,
  runDecodeFixtures,
  runEncodeFixtures,
  runGenerate,
  runTransportFixtures,
  sseResponse,
  testModule,
} from '../harness';
import { openAIResponsesDecodeFixtures } from './fixtures/decode';
import { openAIResponsesEncodeFixtures } from './fixtures/encode';
import { openAIResponsesTransportFixtures } from './fixtures/transport';

describe('OpenAI Responses encode fixtures', () => {
  runEncodeFixtures(openAIResponsesProtocol, openAIResponsesEncodeFixtures, (request) => acceptanceProblems('openai-responses', request.params));
});

describe('OpenAI Responses decode fixtures', () => {
  runDecodeFixtures(openAIResponsesProtocol, openAIResponsesDecodeFixtures);
});

describe('OpenAI Responses transport fixtures', () => {
  runTransportFixtures(openAIResponsesProtocol, openAIResponsesTransportFixtures);
});

describe('Responses native compaction', () => {
  function nextReply(replies: Response[]): Response {
    const reply = replies.shift();
    if (reply === undefined) throw new Error('Unexpected Responses request');
    return reply;
  }

  function summaryResponse(stream: boolean, response: Record<string, unknown>): Response {
    return stream ? sseResponse(replay(response)) : Response.json(response);
  }

  it.each([
    [openAIResponsesRequester, true],
    [openAIResponsesRequester, false],
    [openAIResponsesBetaRequester, true],
    [openAIResponsesBetaRequester, false],
  ] as const)(
    'uses the full compact window in order, followed by only the summary instruction',
    async (preset, stream) => {
      const requests: { path: string; body: unknown }[] = [];
      const output = [
        { type: 'message', role: 'user', content: 'question' },
        { type: 'compaction', encrypted_content: 'opaque' },
      ];
      const response = {
        id: 'resp_ok', status: 'completed', usage: { input_tokens: 25, output_tokens: 5 },
        output: [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'Portable summary' }] }],
      };
      const replies = [
        Response.json({
          object: 'response.compaction', output,
          usage: { input_tokens: 200, output_tokens: 20, input_tokens_details: { cached_tokens: 80 } },
        }),
        summaryResponse(stream, response),
      ];
      const requester = createRequester().with(preset).with({
        protocol: { name: 'openai_responses', stream, options: { compactBeforeSummary: 'preferred' } },
        model: testModule().model,
        endpoint: {
          baseUrl: 'https://gateway.example.test/v1',
          credentials: { resolve: () => ({ apiKey: 'test-key' }) },
          fetch: async (input, init) => {
            const { request, body } = await requestJson(input, init);
            requests.push({ path: new URL(request.url).pathname, body });
            return nextReply(replies);
          },
        },
        content: { messages: [createUserMessage('question'), createUserMessage('summarize')] },
        policy: { retry: { maxAttemptsPerStep: 1 } },
      });
      const outcome = await requester.generate({}, { signal: new AbortController().signal });
      expect(outcome.type).toBe('done');
      expect(outcome).toMatchObject({ usage: { inputOther: 145, inputCacheRead: 80, output: 25 } });
      expect(requests.map((call) => call.path)).toEqual(['/v1/responses/compact', '/v1/responses']);
      expect(requests[0]?.body).toEqual({
        model: testModule().model.spec.name,
        input: [{ type: 'message', role: 'user', content: [{ type: 'input_text', text: 'question' }] }],
      });
      expect(requests[1]?.body).toMatchObject({
        input: [...output, { role: 'user', content: [{ text: 'summarize' }] }],
      });
    },
  );
});

describe('OpenAI Responses Beta protocol & GPT-6 capability', () => {
  const gpt6Module: LlmModule<OpenAIResponsesOptions> = {
    model: {
      spec: { provider: 'openai', name: 'gpt-6.3-astra' },
      thinking: { effort: 'high' },
    },
    profile: {
      systemPrompt: 'Be thorough.',
      tools: [
        {
          name: 'Read',
          description: 'Read a file',
          parameters: { type: 'object', properties: {} },
        },
      ],
    },
    content: {
      messages: [
        { role: 'system', content: [{ type: 'text', text: 'System guidance' }] },
        { role: 'user', content: [{ type: 'text', text: 'Solve task' }] },
      ],
    },
    options: undefined,
  };

  it('recognizes gpt-6 family capability and developer role without enabling beta behavior', () => {
    expect(openAIResponsesProtocol.capability?.('gpt-6.3-astra')).toEqual({
      image_in: true,
      video_in: false,
      audio_in: false,
      thinking: true,
      tool_use: true,
      pdf_in: true,
    });
    const encoded = openAIResponsesProtocol.encode({
      ...gpt6Module,
      options: {
        extras: {
          truncation: 'auto',
          reasoning: { experimental: { persistent: { deadline: '24h' } } },
        },
      },
    });
    const input = encoded.params.input as readonly unknown[];
    expect(input[0]).toMatchObject({ role: 'developer' });
    expect(encoded.params.reasoning).toMatchObject({ effort: 'high', summary: 'auto' });
    expect((encoded.params as Record<string, unknown>)['background']).toBeUndefined();
    expect(encoded.params.tools).toHaveLength(1);
  });

  it('encodes a persistent background request and preserves effort and caller parameters', () => {
    const betaProtocol = createOpenAIResponsesBetaProtocol({ enabled: true });
    const encoded = betaProtocol.encode({
      ...gpt6Module,
      model: { ...gpt6Module.model, thinking: { effort: 'high', persistent: true } },
      options: {
        extras: {
          truncation: 'auto',
          reasoning: { experimental: { caller_extension: 'preserved' } },
        },
        beta: { enabled: true },
      },
    });
    const raw = encoded.params as Record<string, unknown>;
    expect(raw['background']).toBe(true);
    expect(raw['truncation']).toBe('auto');
    expect(raw['reasoning']).toEqual({
      effort: 'high',
      summary: 'auto',
      experimental: { caller_extension: 'preserved' },
    });
    expect(raw['tools']).toEqual([expect.objectContaining({ type: 'function', name: 'Read' })]);
  });

  it.each(['max', 'xhigh'] as const)(
    'starts persistent beta requests from the profile flag and preserves %s effort',
    (effort) => {
      const betaProtocol = createOpenAIResponsesBetaProtocol();
      const model = {
        ...gpt6Module.model,
        thinking: { effort, persistent: true },
      };
      const encoded = betaProtocol.encode({
        ...gpt6Module,
        model,
        options: {
          extras: { truncation: 'auto' },
          beta: { enabled: true },
        },
      });
      const raw = encoded.params as Record<string, unknown>;
      expect(raw['background']).toBe(true);
      expect(raw['truncation']).toBe('auto');
      expect(raw['reasoning']).toEqual({ effort, summary: 'auto' });
      expect(raw['tools']).toEqual([expect.objectContaining({ type: 'function', name: 'Read' })]);
    },
  );

  it('starts a persistent request when reasoning is disabled', () => {
    const betaProtocol = createOpenAIResponsesBetaProtocol();
    const encoded = betaProtocol.encode({
      ...gpt6Module,
      model: {
        ...gpt6Module.model,
        thinking: { effort: 'off', persistent: true },
      },
      options: { beta: { enabled: true } },
    });
    const raw = encoded.params as Record<string, unknown>;
    const reasoning = raw['reasoning'] as Record<string, unknown>;
    expect(raw['background']).toBe(true);
    expect(reasoning).toEqual({});
  });

  it('does not start a persistent request when the profile flag is disabled', () => {
    const betaProtocol = createOpenAIResponsesBetaProtocol();
    const encoded = betaProtocol.encode({
      ...gpt6Module,
      model: {
        ...gpt6Module.model,
        thinking: { effort: 'high', persistent: false },
      },
      options: { beta: { enabled: true } },
    });
    const raw = encoded.params as Record<string, unknown>;
    expect(raw['background']).toBeUndefined();
    expect(raw['reasoning']).toMatchObject({ effort: 'high', summary: 'auto' });
  });

  it('does not leak the internal persistent marker to the stable Responses protocol', () => {
    const encoded = openAIResponsesProtocol.encode({
      ...gpt6Module,
      model: {
        ...gpt6Module.model,
        thinking: { effort: 'max', persistent: true },
      },
    });
    const raw = encoded.params as Record<string, unknown>;
    expect(raw['background']).toBeUndefined();
    expect(raw['reasoning']).toEqual({ effort: 'max', summary: 'auto' });
  });

  it('promotes thinking.effort="persistent" to background mode when beta is enabled', () => {
    const betaProtocol = createOpenAIResponsesBetaProtocol({ enabled: true });
    const encoded = betaProtocol.encode({
      ...gpt6Module,
      model: {
        ...gpt6Module.model,
        thinking: { effort: 'persistent' },
      },
      options: {
        beta: { enabled: true },
      },
    });
    const raw = encoded.params as Record<string, unknown>;
    expect(raw['background']).toBe(true);
    expect(raw['reasoning']).toEqual({ summary: 'auto' });
    expect(raw['tools']).toEqual([expect.objectContaining({ type: 'function', name: 'Read' })]);
  });

  it('polls client.responses.retrieve for queued/in_progress background responses and replays stream', async () => {
    let pollCalls = 0;
    let createCount = 0;
    let retrieveCount = 0;
    const completedPayload = {
      id: 'resp_bg_1',
      status: 'completed',
      output: [
        {
          type: 'message',
          id: 'msg_1',
          role: 'assistant',
          status: 'completed',
          content: [{ type: 'output_text', text: 'Done after polling', annotations: [] }],
        },
      ],
      usage: { input_tokens: 10, output_tokens: 5 },
    };
    const fakeClient = {
      responses: {
        create: (params: Record<string, unknown>) => ({
          withResponse: async () => {
            createCount += 1;
            expect(params['stream']).toBe(false);
            expect(params['background']).toBe(true);
            return {
              data: { id: 'resp_bg_1', status: 'queued' },
              response: new Response(null, { status: 200, headers: { 'x-request-id': 'req_bg_1' } }),
            };
          },
        }),
        retrieve: async (id: string) => {
          retrieveCount += 1;
          expect(id).toBe('resp_bg_1');
          return retrieveCount === 1 ? { id: 'resp_bg_1', status: 'in_progress' } : completedPayload;
        },
      },
    };
    const betaProtocol = createOpenAIResponsesBetaProtocol({
      enabled: true,
      pollIntervalMs: 1,
      onPoll: () => {
        pollCalls += 1;
      },
    });

    const streamReply = await betaProtocol.sendStream(
      fakeClient as never,
      { params: { model: 'gpt-6.3-astra', background: true, input: [] } as never },
      new AbortController().signal,
    );
    expect(streamReply.headers?.['x-request-id']).toBe('req_bg_1');
    const chunks = [];
    for await (const chunk of streamReply.body) {
      chunks.push(chunk);
    }
    expect(createCount).toBe(1);
    expect(retrieveCount).toBe(2);
    expect(pollCalls).toBe(2);
    expect(chunks.some((chunk) => chunk['type'] === 'response.completed')).toBe(true);
    expect(chunks.some((chunk) => chunk['delta'] === 'Done after polling')).toBe(true);
  });

  it('cancels the remote background response when AbortSignal triggers', async () => {
    const controller = new AbortController();
    let cancelledId: string | undefined;
    let cancelTimeout: number | undefined;
    const fakeClient = {
      responses: {
        create: () => ({
          withResponse: async () => ({
            data: { id: 'resp_abort', status: 'queued' },
            response: new Response(null, { status: 200 }),
          }),
        }),
        retrieve: async () => ({ id: 'resp_abort', status: 'in_progress' }),
        cancel: async (id: string, options: { timeout?: number }) => {
          cancelledId = id;
          cancelTimeout = options.timeout;
          return { id, status: 'cancelled' };
        },
      },
    };
    const betaProtocol = createOpenAIResponsesBetaProtocol({
      enabled: true,
      pollIntervalMs: 5000,
    });
    const streamReply = await betaProtocol.sendStream(
      fakeClient as never,
      { params: { model: 'gpt-6.3-astra', background: true, input: [] } as never },
      controller.signal,
    );
    setTimeout(() =>{  controller.abort(new Error('cancelled by user')); }, 5);
    let caught: unknown;
    try {
      for await (const _chunk of streamReply.body) {
      }
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toBe('cancelled by user');
    expect(cancelledId).toBe('resp_abort');
    expect(cancelTimeout).toBe(5000);
  });

  it('keeps AbortError semantics when remote cancellation fails', async () => {
    const controller = new AbortController();
    const cancelError = new Error('remote cancellation unavailable');
    const fakeClient = {
      responses: {
        retrieve: async () => ({ id: 'resp_abort_failure', status: 'in_progress' }),
        cancel: async () => {
          throw cancelError;
        },
      },
    };
    setTimeout(() =>{  controller.abort(new Error('cancelled by user')); }, 5);
    let caught: unknown;
    try {
      await pollOpenAIResponsesBackground(
        fakeClient as never,
        { id: 'resp_abort_failure', status: 'queued' },
        controller.signal,
        { pollIntervalMs: 5000 },
      );
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).name).toBe('AbortError');
    expect((caught as Error).cause).toBeInstanceOf(AggregateError);
    expect(((caught as Error).cause as AggregateError).errors).toContain(cancelError);
  });

  it('rejects pending responses without an id instead of replaying them as completed', async () => {
    let caught: unknown;
    try {
      await pollOpenAIResponsesBackground(
        { responses: {} } as never,
        { status: 'queued' },
        new AbortController().signal,
      );
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toContain('pending without a response id');
  });

  it('treats cancelled Responses as a failed terminal outcome', () => {
    const response = { id: 'resp_cancelled', status: 'cancelled', output: [] };
    const chunks = replay(response);
    expect(chunks).toEqual([{ type: 'response.cancelled', response }]);
    expect(() => replay({ id: 'resp_pending', status: 'queued', output: [] })).toThrow(
      'unsupported terminal status',
    );

    const errors: unknown[] = [];
    const decoder = createDecoder({
      onDelta: () => {},
      onFinish: () => {},
      onMessageId: () => {},
      onUsage: () => {},
      onError: (error) => {
        errors.push(error);
      },
      onToolCallEnd: () => {},
    });
    for (const chunk of chunks) decoder.push(chunk);
    expect(errors).toMatchObject([
      {
        kind: 'provider',
        message: 'OpenAI Responses background response was cancelled.',
        retryable: false,
      },
    ]);
  });

  it('falls back to non-background streaming and caches recovery when background execution is rejected', async () => {
    const recordedParams: Record<string, unknown>[] = [];
    const streamReply = () =>
      Promise.resolve({
        data: [
          {
            type: 'response.output_text.delta',
            delta: 'Recovered OK',
          },
          {
            type: 'response.completed',
            response: {
              id: 'resp_ok',
              status: 'completed',
              output: [],
              usage: { input_tokens: 5, output_tokens: 2 },
            },
          },
        ],
        response: new Response(null, { status: 200 }),
      });
    const handlers: Array<() => Promise<{ data: unknown; response: Response }>> = [
      () =>
        Promise.reject(
          new APIError(
            400,
            {
              message:
                "background execution isn't available through OpenCode; omit `background` or set it to false",
            },
            "background execution isn't available through OpenCode; omit `background` or set it to false",
            new Headers(),
          ),
        ),
      streamReply,
      streamReply,
    ];
    const fakeClient = {
      responses: {
        create: (params: Record<string, unknown>) => ({
          withResponse: () => {
            recordedParams.push(params);
            const handler = handlers.shift();
            expect(handler).toBeDefined();
            return handler!();
          },
        }),
      },
    };

    const execution = createLlmRequesterExecution();
    const requester = createRequester(execution)
      .with(openAIResponsesBetaRequester)
      .with({
        protocol: {
          name: 'openai_responses',
          options: { beta: { enabled: true } },
          stream: true,
        },
        endpoint: {
          baseUrl: 'https://gateway.example.test/v1',
          credentials: { resolve: () => ({ apiKey: 'test-key' }) },
          clientFactory: () => fakeClient,
        },
        model: {
          spec: gpt6Module.model.spec,
          thinking: { effort: 'high', persistent: true },
        },
      });

    const first = await requester.generate(
      {
        profile: { systemPrompt: '', tools: [] },
        content: {
          messages: [{ role: 'user', content: [{ type: 'text', text: 'first turn' }] }],
        },
      },
      { signal: new AbortController().signal },
    );
    expect(first.type).toBe('done');
    expect(recordedParams).toHaveLength(2);
    expect(recordedParams[0]?.['background']).toBe(true);
    expect(recordedParams[0]?.['stream']).toBe(false);
    expect(recordedParams[1]).not.toHaveProperty('background');
    expect(recordedParams[1]?.['stream']).toBe(true);
    expect(recordedParams[1]?.['reasoning']).toEqual({ effort: 'high', summary: 'auto' });

    const second = await requester.generate(
      {
        profile: { systemPrompt: '', tools: [] },
        content: {
          messages: [{ role: 'user', content: [{ type: 'text', text: 'second turn' }] }],
        },
      },
      { signal: new AbortController().signal },
    );
    expect(second.type).toBe('done');
    expect(recordedParams).toHaveLength(3);
    expect(recordedParams[2]).not.toHaveProperty('background');
    expect(recordedParams[2]?.['stream']).toBe(true);
  });

  it('does not misclassify unrelated 400 errors as background-unsupported', () => {
    expect(
      isOpenAIResponsesBackgroundUnsupportedError({
        kind: 'status',
        statusCode: 400,
        message: 'Invalid model specified',
        retryable: false,
        requestId: null,
        retryAfterMs: null,
        headers: null,
      }),
    ).toBe(false);
    expect(
      isOpenAIResponsesBackgroundUnsupportedError({
        kind: 'status',
        statusCode: 400,
        message: "Unsupported parameter: 'background'",
        retryable: false,
        requestId: null,
        retryAfterMs: null,
        headers: null,
      }),
    ).toBe(true);
  });

  it('encodes empty tool outputs as an empty string instead of an empty array', () => {
    const items = lowerMessage(
      { role: 'tool', toolCallId: 'call_empty', content: [{ type: 'text', text: '' }] },
      gpt6Module,
    );
    expect(items).toEqual([
      {
        type: 'function_call_output',
        call_id: 'call_empty',
        output: '',
      },
    ]);
  });

  it('falls back to plain-string tool output and caches recovery when input/N/output validation fails', async () => {
    const recordedParams: Record<string, unknown>[] = [];
    const streamReply = () =>
      Promise.resolve({
        data: [
          { type: 'response.output_text.delta', delta: 'Tool output accepted' },
          {
            type: 'response.completed',
            response: {
              id: 'resp_tool_ok',
              status: 'completed',
              output: [],
              usage: { input_tokens: 5, output_tokens: 2 },
            },
          },
        ],
        response: new Response(null, { status: 200 }),
      });
    const handlers: Array<() => Promise<{ data: unknown; response: Response }>> = [
      () =>
        Promise.reject(
          new APIError(
            400,
            {
              message:
                'Upstream request failed: [validation_error] Validation failed: input/7/output: must be string; input/7/output: must be array; input/7/output: must match a schema in anyOf',
            },
            'Upstream request failed: [validation_error] Validation failed: input/7/output: must be string; input/7/output: must be array; input/7/output: must match a schema in anyOf',
            new Headers(),
          ),
        ),
      streamReply,
      streamReply,
    ];
    const fakeClient = {
      responses: {
        create: (params: Record<string, unknown>) => ({
          withResponse: () => {
            recordedParams.push(params);
            const handler = handlers.shift();
            expect(handler).toBeDefined();
            return handler!();
          },
        }),
      },
    };

    const execution = createLlmRequesterExecution();
    const requester = createRequester(execution)
      .with(openAIResponsesRequester)
      .with({
        protocol: {
          name: 'openai_responses',
          stream: true,
          options: { toolMessageConversion: 'keep_parts' },
        },
        endpoint: {
          baseUrl: 'https://gateway.example.test/v1',
          credentials: { resolve: () => ({ apiKey: 'test-key' }) },
          clientFactory: () => fakeClient,
        },
        model: {
          spec: gpt6Module.model.spec,
        },
      });

    const messages = [
      { role: 'user' as const, content: [{ type: 'text' as const, text: 'run tool' }] },
      {
        role: 'assistant' as const,
        content: [],
        toolCalls: [{ type: 'function' as const, id: 'call_1', name: 'Bash', arguments: '{}' }],
      },
      { role: 'tool' as const, toolCallId: 'call_1', content: [{ type: 'text' as const, text: 'ok' }] },
    ];

    const first = await requester.generate(
      { profile: { systemPrompt: '', tools: [] }, content: { messages } },
      { signal: new AbortController().signal },
    );
    expect(first.type).toBe('done');
    expect(recordedParams).toHaveLength(2);
    expect((recordedParams[0]?.['input'] as Record<string, unknown>[])[2]).toEqual({
      type: 'function_call_output',
      call_id: 'call_1',
      output: [{ type: 'input_text', text: 'ok' }],
    });
    expect((recordedParams[1]?.['input'] as Record<string, unknown>[])[2]).toEqual({
      type: 'function_call_output',
      call_id: 'call_1',
      output: 'ok',
    });

    const second = await requester.generate(
      { profile: { systemPrompt: '', tools: [] }, content: { messages } },
      { signal: new AbortController().signal },
    );
    expect(second.type).toBe('done');
    expect(recordedParams).toHaveLength(3);
    expect((recordedParams[2]?.['input'] as Record<string, unknown>[])[2]).toEqual({
      type: 'function_call_output',
      call_id: 'call_1',
      output: 'ok',
    });

    expect(
      isOpenAIResponsesToolOutputValidationError({
        kind: 'status',
        statusCode: 400,
        message: 'Validation failed: input/0/content: must be string',
        retryable: false,
        requestId: null,
        retryAfterMs: null,
        headers: null,
      }),
    ).toBe(false);
  });
});

describe('OpenAI Responses tool output validation at the SDK boundary', () => {
  const message =
    'Upstream request failed: [validation_error] Validation failed: input/13/output: must be string; input/13/output: must be array; input/13/output: must match a schema in anyOf';
  const error = { code: 'validation_error', message };
  const imageUrl = 'data:image/png;base64,BBBB';
  const { model, profile, content } = testModule({
    messages: [
      ...Array.from({ length: 11 }, () => ({
        role: 'user' as const,
        content: [{ type: 'text' as const, text: 'Earlier context' }],
      })),
      { role: 'user', content: [{ type: 'text', text: 'Inspect the image' }] },
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'call_1', name: 'Read', arguments: '{}' }],
      },
      {
        role: 'tool',
        toolCallId: 'call_1',
        content: [
          { type: 'text', text: 'ok' },
          { type: 'image_url', imageUrl: { url: imageUrl } },
        ],
      },
    ],
  });

  const streamedCall = {
    type: 'response.output_item.done',
    output_index: 1,
    item: {
      type: 'function_call',
      id: 'item_partial',
      call_id: 'call_partial',
      name: 'Read',
      arguments: '{}',
    },
  };
  const finish = { type: 'response.completed', response: { id: 'resp_ok', status: 'completed' } };

  function gateway(replies: readonly (() => Response)[], preset = openAIResponsesRequester) {
    const inputs: (readonly unknown[])[] = [];
    const fetch = async (input: string | URL | Request, init?: RequestInit) => {
      const { body } = await requestJson(input, init);
      const { input: items } = body as { input: readonly unknown[] };
      const reply = replies[inputs.length];
      inputs.push(items);
      return reply === undefined
        ? sseResponse([{ type: 'response.output_text.delta', delta: 'Tool output accepted' }, finish])
        : reply();
    };
    const requester = createRequester()
      .with(preset)
      .with({
        protocol: { name: 'openai_responses' },
        endpoint: {
          baseUrl: 'https://gateway.example.test/v1',
          credentials: { resolve: () => ({ apiKey: 'test-key' }) },
          fetch,
        },
        model,
        policy: { retry: { maxAttemptsPerStep: 1 } },
      });
    return { inputs, requester };
  }

  it.each([
    {
      name: 'HTTP 400 with a top-level message',
      preset: openAIResponsesRequester,
      rejection: () => jsonResponse(error, { status: 400 }),
    },
    {
      name: 'HTTP 422 with a plain-text body',
      preset: openAIResponsesRequester,
      rejection: () => new Response(message, { status: 422 }),
    },
    {
      name: 'HTTP 502 wrapping a validation error',
      preset: openAIResponsesRequester,
      rejection: () => jsonResponse({ error: { message } }, { status: 502 }),
    },
    {
      name: 'SSE error event after a partial reply',
      preset: openAIResponsesRequester,
      rejection: () =>
        sseResponse([
          { type: 'response.output_text.delta', delta: 'Discarded partial reply' },
          streamedCall,
          { type: 'error', ...error },
        ]),
    },
    {
      name: 'SSE error envelope thrown by the SDK',
      preset: openAIResponsesRequester,
      rejection: () => sseResponse([{ error }]),
    },
    {
      name: 'SSE response.failed',
      preset: openAIResponsesBetaRequester,
      rejection: () =>
        sseResponse([{ type: 'response.failed', response: { status: 'failed', error } }]),
    },
    {
      name: 'Kimi Responses HTTP 400',
      preset: kimiResponsesRequester,
      rejection: () => jsonResponse({ error }, { status: 400 }),
    },
  ])('retries $name with plain tool output and remembers the conversion', async ({ preset, rejection }) => {
    const { inputs, requester } = gateway([rejection], preset);
    const control = { signal: new AbortController().signal };
    const toolOutput = { type: 'function_call_output', call_id: 'call_1' };
    const extractedOutput = {
      ...toolOutput,
      output: 'ok\n(image omitted: tool result converted to plain text)',
    };

    const first = doneOutcome(await requester.generate({ profile, content }, control));
    expect(first.message.content).toEqual([{ type: 'text', text: 'Tool output accepted' }]);
    expect(first.message.toolCalls).toEqual([]);
    expect(inputs.map((items) => items[13])).toEqual([
      {
        ...toolOutput,
        output: [
          { type: 'input_text', text: 'ok' },
          { type: 'input_image', image_url: imageUrl },
        ],
      },
      extractedOutput,
    ]);

    expect((await requester.generate({ profile, content }, control)).type).toBe('done');
    expect(inputs).toHaveLength(3);
    expect(inputs[2]?.[13]).toEqual(extractedOutput);
  });

  it('leaves media alone when the reported index points to a string tool result', async () => {
    const { inputs, requester } = gateway([() => jsonResponse({ error }, { status: 400 })]);
    const mixed = {
      messages: [
        ...content.messages.slice(0, -1),
        { role: 'tool' as const, toolCallId: 'call_1', content: [{ type: 'text' as const, text: 'ok' }] },
        {
          role: 'assistant' as const,
          content: [],
          toolCalls: [{ type: 'function' as const, id: 'call_2', name: 'Read', arguments: '{}' }],
        },
        {
          role: 'tool' as const,
          toolCallId: 'call_2',
          content: [{ type: 'image_url' as const, imageUrl: { url: imageUrl } }],
        },
      ],
    };
    const result = await requester.generate(
      { profile, content: mixed },
      { signal: new AbortController().signal },
    );
    expect(result.type).toBe('failed');
    expect(inputs).toHaveLength(1);
    expect(inputs[0]?.[13]).toEqual({ type: 'function_call_output', call_id: 'call_1', output: 'ok' });
    expect(inputs[0]?.[15]).toEqual({
      type: 'function_call_output',
      call_id: 'call_2',
      output: [{ type: 'input_image', image_url: imageUrl }],
    });
  });

  it('does not remember plain tool output if the retry fails', async () => {
    const { inputs, requester } = gateway([
      () => jsonResponse({ error }, { status: 400 }),
      () => jsonResponse({ message: 'Gateway unavailable' }, { status: 502 }),
    ]);
    const control = { signal: new AbortController().signal };
    expect((await requester.generate({ profile, content }, control)).type).toBe('failed');
    expect((await requester.generate({ profile, content }, control)).type).toBe('done');
    expect(inputs).toHaveLength(3);
    expect(inputs[1]?.[13]).toMatchObject({ output: expect.any(String) });
    expect(inputs[2]?.[13]).toEqual(inputs[0]?.[13]);
  });

  it('executes a tool call only once when it is replayed after a failed SSE attempt', async () => {
    const { inputs, requester } = gateway([
      () => sseResponse([streamedCall, { type: 'error', ...error }]),
      () => sseResponse([streamedCall, finish]),
    ]);
    const tool = { name: 'Read', description: 'Read a fixture', parameters: { type: 'object' } };
    let executions = 0;
    const executor = new ToolExecutor<LoopToolContext>([{
      ...tool,
      execute: () => {
        executions += 1;
        return Promise.resolve({ content: [{ type: 'text', text: 'fixture' }] });
      },
    }]);
    const loop = createLoop({
      requester,
      executor,
      input: { messages: [...content.messages], profile: { tools: [tool] } },
    });
    expect((await loop.runTurn(createUserMessage('Continue'))).type).toBe('done');
    expect(inputs).toHaveLength(3);
    expect(inputs[1]?.[13]).toMatchObject({ output: expect.any(String) });
    expect(executions).toBe(1);
  });

  it('does not retry when extract_text already sent plain tool output', async () => {
    const { inputs, requester } = gateway([() => jsonResponse({ error }, { status: 400 })]);
    const outcome = await requester.generate(
      { profile, content, protocol: { options: { toolMessageConversion: 'extract_text' } } },
      { signal: new AbortController().signal },
    );
    expect(outcome.type).toBe('failed');
    expect(inputs).toHaveLength(1);
    expect(inputs[0]?.[13]).toMatchObject({ output: expect.any(String) });
  });

  it.each([
    [401, 'auth'],
    [429, 'rate_limit'],
  ] as const)('does not convert tool outputs for HTTP %i (%s)', async (statusCode, kind) => {
    const { inputs, requester } = gateway([() => jsonResponse(error, { status: statusCode })]);
    const outcome = await requester.generate({ profile, content }, { signal: new AbortController().signal });
    expect(outcome).toMatchObject({ type: 'failed', error: { kind, statusCode } });
    expect(inputs).toHaveLength(1);
  });

  it.each([502, undefined])('does not convert tool outputs for an unrelated status error (%s)', (statusCode) => {
    expect(
      isOpenAIResponsesToolOutputValidationError({
        kind: 'status',
        statusCode,
        message: 'Gateway unavailable while handling input/13/output',
        retryable: true,
        requestId: null,
        retryAfterMs: null,
        headers: null,
      }),
    ).toBe(false);
  });
});

describe('OpenAI Responses plaintext reasoning roundtrip', () => {
  it('merges streamed plaintext reasoning into one part and replays it as reasoning_text content', async () => {
    const events = [
      {
        type: 'response.output_item.added',
        output_index: 0,
        item: { type: 'reasoning', id: 'rs-1', summary: [], content: [] },
      },
      {
        type: 'response.content_part.added',
        output_index: 0,
        item_id: 'rs-1',
        content_index: 0,
        part: { type: 'reasoning_text', text: '' },
      },
      {
        type: 'response.reasoning_text.delta',
        output_index: 0,
        item_id: 'rs-1',
        content_index: 0,
        delta: 'plain ',
      },
      {
        type: 'response.reasoning_text.delta',
        output_index: 0,
        item_id: 'rs-1',
        content_index: 0,
        delta: 'reasoning',
      },
      {
        type: 'response.reasoning_text.done',
        output_index: 0,
        item_id: 'rs-1',
        content_index: 0,
        text: 'plain reasoning',
      },
      {
        type: 'response.output_item.done',
        output_index: 0,
        item: {
          type: 'reasoning',
          id: 'rs-1',
          summary: [],
          content: [{ type: 'reasoning_text', text: 'plain reasoning' }],
        },
      },
      {
        type: 'response.output_text.delta',
        output_index: 1,
        item_id: 'msg-1',
        content_index: 0,
        delta: 'Hello',
      },
      {
        type: 'response.completed',
        response: { id: 'resp-1', status: 'completed', usage: { input_tokens: 5, output_tokens: 4 } },
      },
    ];
    const first = await runGenerate(openAIResponsesProtocol, {
      module: testModule(),
      endpoint: { baseUrl: 'https://example.test/v1', fetch: () => Promise.resolve(sseResponse(events)) },
      stream: true,
    });
    const settled = doneOutcome(first.outcome).message;
    expect(settled.content).toHaveLength(2);
    expect(settled.content).toMatchObject([
      { type: 'think', think: 'plain reasoning', reasoningKey: 'reasoning_text' },
      { type: 'text', text: 'Hello' },
    ]);

    const next = openAIResponsesProtocol.encode(testModule({
      messages: [
        ...testModule().content.messages,
        { role: 'assistant', content: settled.content, toolCalls: [] },
        { role: 'user', content: [{ type: 'text', text: 'Next' }] },
      ],
    }));
    expect(next.params.input).toEqual([
      { type: 'message', role: 'user', content: [{ type: 'input_text', text: 'hi' }] },
      {
        type: 'reasoning',
        id: 'rs-1',
        content: [{ type: 'reasoning_text', text: 'plain reasoning' }],
        summary: [],
        encrypted_content: undefined,
      },
      {
        type: 'message',
        role: 'assistant',
        id: 'msg-1',
        status: 'completed',
        content: [{ type: 'output_text', text: 'Hello', annotations: [] }],
      },
      { type: 'message', role: 'user', content: [{ type: 'input_text', text: 'Next' }] },
    ]);
  });
});
