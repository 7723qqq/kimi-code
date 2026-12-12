import { describe, expect, it } from 'bun:test';

import {
  createOpenAIResponsesBetaProtocol,
  openAIResponsesProtocol,
} from '#/llm/builtin/protocol/openai-responses/index';
import type { LlmModule } from '#/llm/protocol/protocol';
import type { OpenAIResponsesOptions } from '#/llm/builtin/protocol/openai-responses/index';

import {
  runDecodeFixtures,
  runEncodeFixtures,
  runTransportFixtures,
} from '../harness';
import { openAIResponsesDecodeFixtures } from './fixtures/decode';
import { openAIResponsesEncodeFixtures } from './fixtures/encode';
import { openAIResponsesTransportFixtures } from './fixtures/transport';

describe('OpenAI Responses encode fixtures', () => {
  runEncodeFixtures(openAIResponsesProtocol, openAIResponsesEncodeFixtures);
});

describe('OpenAI Responses decode fixtures', () => {
  runDecodeFixtures(openAIResponsesProtocol, openAIResponsesDecodeFixtures);
});

describe('OpenAI Responses transport fixtures', () => {
  runTransportFixtures(openAIResponsesProtocol, openAIResponsesTransportFixtures);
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

  it('encodes persistent deadline, clock tool, and strips effort/truncation only when beta is enabled', () => {
    const betaProtocol = createOpenAIResponsesBetaProtocol({
      enabled: true,
      persistent: { deadline: '24h' },
    });
    const encoded = betaProtocol.encode({
      ...gpt6Module,
      options: {
        extras: { truncation: 'auto' },
        beta: { enabled: true, persistent: { deadline: '24h' } },
      },
    });
    const raw = encoded.params as Record<string, unknown>;
    expect(raw['background']).toBe(true);
    expect(raw['truncation']).toBeUndefined();
    expect(raw['reasoning']).toEqual({
      summary: 'auto',
      experimental: { persistent: { deadline: '24h' } },
    });
    expect(raw['tools']).toEqual([
      expect.objectContaining({ type: 'function', name: 'Read' }),
      { type: 'clock' },
    ]);
  });

  it('promotes thinking.effort="persistent" to persistent mode when beta is enabled', () => {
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
    expect(raw['reasoning']).toEqual({
      summary: 'auto',
      experimental: { persistent: { deadline: '24h' } },
    });
    expect(raw['tools']).toEqual([
      expect.objectContaining({ type: 'function', name: 'Read' }),
      { type: 'clock' },
    ]);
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

  it('aborts background polling cleanly when AbortSignal triggers', async () => {
    const controller = new AbortController();
    const fakeClient = {
      responses: {
        create: () => ({
          withResponse: async () => ({
            data: { id: 'resp_abort', status: 'queued' },
            response: new Response(null, { status: 200 }),
          }),
        }),
        retrieve: async () => ({ id: 'resp_abort', status: 'in_progress' }),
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
    setTimeout(() => controller.abort(new Error('cancelled by user')), 5);
    let caught: unknown;
    try {
      for await (const _chunk of streamReply.body) {
      }
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toBe('cancelled by user');
  });
});
