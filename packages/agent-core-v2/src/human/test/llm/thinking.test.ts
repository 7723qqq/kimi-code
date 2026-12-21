import { describe, expect, it } from 'bun:test';

import { classifyKimiQuotaError } from '#/llm-kimi/errors';
import { kimiConnection, kimiOpenAITrait } from '#/llm-kimi/trait';
import { UNKNOWN_CAPABILITY, type ModelCapability } from '#/llm/capability';
import {
  createAssistantMessage,
  createMessageAccumulator,
  createUserMessage,
  type Message,
} from '#/llm/message';
import type { LlmModel } from '#/llm/model';
import {
  fullReasoningEchoRequired,
  ignoredSamplingParamsForModel,
  thinkingHistoryForModel,
} from '#/llm/modelFamily';
import type { TraitContext } from '#/llm/protocol/base';
import { createOpenAIRequester } from '#/llm/requester/bases/openai/requester';
import type { LlmClientContext, LlmRequestEvent } from '#/llm/requester/requester';
import {
  defaultThinkingEffortForModel,
  modelSupportsThinking,
  resolveThinkingEffortForModel,
  resolveThinkingKeep,
  type ModelThinkingMetadata,
} from '#/llm/thinking';

const model: LlmModel = {
  provider: 'test',
  model: 'test-model',
  capability: UNKNOWN_CAPABILITY,
  baseUrl: 'https://example.test/v1',
};
const ctx: TraitContext = { model };
const messages: readonly Message[] = [createUserMessage('hi')];

const kimiOpenAI = {
  connection: kimiConnection,
  trait: kimiOpenAITrait,
  classifyError: classifyKimiQuotaError,
} as const;

function modelWith(meta: ModelThinkingMetadata): LlmModel {
  return { ...model, ...meta };
}

function chatCompletionChunks(
  deltas: readonly Record<string, unknown>[] = [{ role: 'assistant', content: 'hi' }],
): Record<string, unknown>[] {
  return deltas.map((delta) => ({
    id: 'chatcmpl-1',
    object: 'chat.completion.chunk',
    created: 0,
    model: 'test-model',
    choices: [{ index: 0, delta, finish_reason: null }],
  }));
}

function createAsyncStream<T>(chunks: readonly T[]): AsyncIterable<T> {
  return {
    async *[Symbol.asyncIterator]() {
      for (const chunk of chunks) {
        yield chunk;
      }
    },
  };
}

function openAIClient(
  chunks: readonly Record<string, unknown>[],
  captured?: Record<string, unknown>[],
): unknown {
  return {
    chat: {
      completions: {
        create: (params: Record<string, unknown>) => {
          captured?.push(params);
          return {
            withResponse: async () => ({
              data: createAsyncStream(chunks),
              response: new Response(null),
            }),
          };
        },
      },
    },
  };
}

function stubOpenAIClient(chunks: readonly Record<string, unknown>[]): {
  clientFactory: (request: LlmClientContext) => never;
  body: () => Record<string, unknown>;
} {
  const captured: Record<string, unknown>[] = [];
  return {
    clientFactory: () => openAIClient(chunks, captured) as never,
    body: () => {
      const last = captured.at(-1);
      if (last === undefined) throw new Error('expected client to be called');
      return last;
    },
  };
}

function bodyMessages(body: Record<string, unknown>): Record<string, unknown>[] {
  return body['messages'] as Record<string, unknown>[];
}

describe('kimiOpenAITrait thinking', () => {
  it('encodes thinking configs and resolves thinking defaults and keep', () => {
    expect(kimiOpenAITrait.strictThinkingValidation).toBe(true);
    expect(kimiOpenAITrait.thinking?.({ effort: 'off' }, ctx)).toEqual({
      kwargs: { thinking: { type: 'disabled' } },
    });
    expect(kimiOpenAITrait.thinking?.({ effort: 'on' }, ctx)).toEqual({
      kwargs: { thinking: { type: 'enabled' } },
    });
    expect(kimiOpenAITrait.thinking?.({ effort: 'high', keep: 'all' }, ctx)).toEqual({
      kwargs: { thinking: { type: 'enabled', effort: 'high', keep: 'all' } },
      preserveThinking: true,
    });

    const thinkingCapability: ModelCapability = {
      image_in: false,
      video_in: false,
      audio_in: false,
      thinking: true,
      tool_use: true,
    };
    const thinkingModel = (meta: ModelThinkingMetadata): LlmModel => ({
      ...modelWith(meta),
      capability: thinkingCapability,
    });
    const declared = thinkingModel({
      supportEfforts: ['low', 'medium', 'high'],
      defaultEffort: 'high',
    });
    expect(modelSupportsThinking(declared)).toBe(true);
    expect(modelSupportsThinking(model)).toBe(false);
    expect(defaultThinkingEffortForModel(declared)).toBe('high');
    expect(
      defaultThinkingEffortForModel(thinkingModel({ supportEfforts: ['low', 'medium', 'high'] })),
    ).toBe('medium');
    expect(defaultThinkingEffortForModel(model)).toBe('off');

    expect(resolveThinkingEffortForModel(' Max ', undefined, declared)).toBe('max');
    expect(resolveThinkingEffortForModel(undefined, { enabled: false }, declared)).toBe('off');
    expect(resolveThinkingEffortForModel(undefined, { effort: 'low' }, declared)).toBe('low');
    expect(resolveThinkingEffortForModel('high', { enabled: false }, declared)).toBe('high');
    expect(resolveThinkingEffortForModel(undefined, undefined, declared)).toBe('high');
    expect(
      resolveThinkingEffortForModel(
        undefined,
        undefined,
        thinkingModel({ supportEfforts: ['low', 'medium', 'high'] }),
      ),
    ).toBe('medium');
    expect(resolveThinkingEffortForModel('max', undefined, declared, true)).toBe('high');
    expect(resolveThinkingEffortForModel('on', undefined, declared, true)).toBe('high');
    expect(resolveThinkingEffortForModel('off', undefined, declared, true)).toBe('off');

    const always = thinkingModel({ supportEfforts: ['low', 'high'], alwaysThinking: true });
    expect(resolveThinkingEffortForModel('off', undefined, always)).toBe('high');
    expect(
      resolveThinkingEffortForModel(undefined, { enabled: false, effort: 'low' }, always),
    ).toBe('low');

    expect(resolveThinkingKeep(undefined, undefined, 'high')).toBe('all');
    expect(resolveThinkingKeep(undefined, undefined, 'off')).toBeUndefined();
    expect(resolveThinkingKeep('0', 'all', 'high')).toBeUndefined();
    expect(resolveThinkingKeep(undefined, 'none', 'high')).toBeUndefined();
    expect(resolveThinkingKeep('2', 'all', 'high')).toBe('2');
    expect(resolveThinkingKeep(undefined, '1', 'high')).toBe('1');
  });

  it('preserves thinking only when keep is all and thinking is not disabled', () => {
    expect(kimiOpenAITrait.thinking?.({ effort: 'on', keep: 'all' }, ctx)?.preserveThinking).toBe(
      true,
    );
    expect(
      kimiOpenAITrait.thinking?.({ effort: 'off', keep: 'all' }, ctx)?.preserveThinking,
    ).toBeUndefined();
    expect(kimiOpenAITrait.thinking?.({ effort: 'on' }, ctx)?.preserveThinking).toBeUndefined();
    expect(
      kimiOpenAITrait.thinking?.({ effort: 'on', keep: '1' }, ctx)?.preserveThinking,
    ).toBeUndefined();
  });

  it('is not affected by the deepseek full-echo rule, which keys off the request shape', () => {
    expect(fullReasoningEchoRequired(model.model, true)).toBe(false);
    expect(fullReasoningEchoRequired('kimi-k3-1', true)).toBe(false);
    expect(thinkingHistoryForModel('kimi-k3-1')).toBeUndefined();
    expect(ignoredSamplingParamsForModel('kimi-k3-1')).toEqual([]);
  });

  it('keeps the kimi trait thinking kwargs while a deepseek-shaped request adds nothing', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: client.clientFactory,
    });

    await requester.generate(
      {
        model: { ...model, model: 'kimi-k3-1' },
        tools: [{ name: 'noop', description: 'noop', parameters: { type: 'object' } }],
        thinking: { effort: 'high', keep: 'all' },
        extraParams: { openai: { temperature: 0.3 } },
      },
      { messages },
      { signal: new AbortController().signal },
    );

    expect(client.body()['thinking']).toEqual({ type: 'enabled', effort: 'high', keep: 'all' });
    expect(client.body()['temperature']).toBe(0.3);
    expect(client.body()['reasoning_effort']).toBeUndefined();
  });
});

describe('openai requester thinking', () => {
  it('sends kimi thinking params at the top level and flattens extra_body', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: client.clientFactory,
    });
    await requester.generate(
      {
        model,
        thinking: { effort: 'high', keep: 'all' },
        extraParams: { openai: { extra_body: { trace_id: 't1' } } },
      },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['thinking']).toEqual({ type: 'enabled', effort: 'high', keep: 'all' });
    expect(client.body()['trace_id']).toBe('t1');
    expect(client.body()['reasoning_effort']).toBeUndefined();
  });

  it('sends disabled thinking for off', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: client.clientFactory,
    });
    await requester.generate(
      { model, thinking: { effort: 'off' } },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['thinking']).toEqual({ type: 'disabled' });
  });

  it('falls back to reasoning_effort when no trait handles thinking', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    await requester.generate(
      { model, thinking: { effort: 'high' } },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['reasoning_effort']).toBe('high');
    expect(client.body()['thinking']).toBeUndefined();

    await requester.generate(
      { model: modelWith({ supportEfforts: ['low', 'high'] }), thinking: { effort: 'max' } },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['reasoning_effort']).toBe('max');
  });

  it('sends nothing for on without a trait', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    await requester.generate(
      { model, thinking: { effort: 'on' } },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['reasoning_effort']).toBeUndefined();
    expect(client.body()['thinking']).toBeUndefined();
  });

  it('keeps explicit on request params stable when the history gains think parts', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    const signal = new AbortController().signal;
    await requester.generate(
      { model, thinking: { effort: 'on' } },
      { messages },
      { signal },
    );
    expect(client.body()['reasoning_effort']).toBeUndefined();
    await requester.generate(
      { model, thinking: { effort: 'on' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([
            { type: 'think', think: 'abc' },
            { type: 'text', text: 'hello' },
          ]),
        ],
      },
      { signal },
    );
    expect(client.body()['reasoning_effort']).toBeUndefined();
  });

  function syntaxErrorMessage(events: LlmRequestEvent[]): string {
    const failed = events.find((event) => event.type === 'llm.failed.syntax');
    if (failed?.type !== 'llm.failed.syntax') throw new Error('expected llm.failed.syntax');
    expect(failed.error.code).toBe('thinking_config');
    return failed.error.message;
  }

  it('sends the configured offEffort when thinking is off', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    await requester.generate(
      {
        model: modelWith({ supportEfforts: ['low', 'high'], offEffort: 'none' }),
        thinking: { effort: 'off' },
      },
      { messages },
      { signal: new AbortController().signal },
    );
    expect(client.body()['reasoning_effort']).toBe('none');
  });

  it('rejects unsatisfiable off requests with guidance', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    const failing = async (target: LlmModel): Promise<LlmRequestEvent[]> => {
      const events: LlmRequestEvent[] = [];
      await requester.generate(
        { model: target, thinking: { effort: 'off' } },
        { messages },
        { signal: new AbortController().signal, onEvent: (event) => events.push(event) },
      );
      expect(events.some((event) => event.type === 'llm.sent')).toBe(false);
      return events;
    };
    const alwaysThinking = await failing(
      modelWith({ supportEfforts: ['low', 'high'], alwaysThinking: true }),
    );
    expect(syntaxErrorMessage(alwaysThinking)).toContain('always reasons');

    const noOffEffort = await failing(modelWith({ supportEfforts: ['low', 'high'] }));
    expect(syntaxErrorMessage(noOffEffort)).toContain('offEffort');
  });

  it('rejects an effort outside the supported list under strict validation', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({
      trait: { strictThinkingValidation: true },
      clientFactory: client.clientFactory,
    });
    const events: LlmRequestEvent[] = [];
    await requester.generate(
      { model: modelWith({ supportEfforts: ['low', 'high'] }), thinking: { effort: 'max' } },
      { messages },
      { signal: new AbortController().signal, onEvent: (event) => events.push(event) },
    );
    const message = syntaxErrorMessage(events);
    expect(message).toContain("'max'");
    expect(message).toContain('low, high');
    expect(events.some((event) => event.type === 'llm.sent')).toBe(false);
  });

  it('rejects thinking efforts for a model known not to think', async () => {
    const capability: ModelCapability = {
      image_in: false,
      video_in: false,
      audio_in: false,
      thinking: false,
      tool_use: true,
    };
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    const events: LlmRequestEvent[] = [];
    await requester.generate(
      { model: { ...model, capability }, thinking: { effort: 'high' } },
      { messages },
      { signal: new AbortController().signal, onEvent: (event) => events.push(event) },
    );
    const failed = events.find((event) => event.type === 'llm.failed.syntax');
    if (failed?.type !== 'llm.failed.syntax') throw new Error('expected llm.failed.syntax');
    expect(failed.error.code).toBe('thinking_config');
    expect(failed.error.message).toContain('does not support thinking');
    expect(events.some((event) => event.type === 'llm.sent')).toBe(false);
  });

  it('keeps reasoning alive with medium effort when history has think parts', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    await requester.generate(
      { model },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([
            { type: 'think', think: 'abc' },
            { type: 'text', text: 'hello' },
          ]),
        ],
      },
      { signal: new AbortController().signal },
    );
    expect(client.body()['reasoning_effort']).toBe('medium');
  });

  it('keeps the first detected reasoning key when later responses use another field', async () => {
    let call = 0;
    const captured: Record<string, unknown>[] = [];
    const clientFactory = () => {
      call += 1;
      const chunks =
        call === 1
          ? chatCompletionChunks([{ role: 'assistant', content: 'hi', reasoning: 'first' }])
          : call === 2
            ? chatCompletionChunks([
                { role: 'assistant', content: 'hi', reasoning_content: 'second' },
              ])
            : chatCompletionChunks();
      return openAIClient(chunks, captured) as never;
    };
    const requester = createOpenAIRequester({ clientFactory });
    const signal = new AbortController().signal;
    await requester.generate({ model }, { messages }, { signal });
    const history: readonly Message[] = [
      createUserMessage('hi'),
      createAssistantMessage([{ type: 'think', think: 'unmarked' }]),
    ];
    await requester.generate({ model, thinking: { effort: 'off' } }, { messages: history }, { signal });
    await requester.generate({ model, thinking: { effort: 'off' } }, { messages: history }, { signal });
    const second = bodyMessages(captured[1])[1]!;
    const third = bodyMessages(captured[2])[1]!;
    expect(second['reasoning']).toBe('unmarked');
    expect(third['reasoning']).toBe('unmarked');
    expect('reasoning_content' in third).toBe(false);
  });

  it('echoes think parts under reasoning_content by default and restores marked reasoning_details', async () => {
    const client = stubOpenAIClient(chatCompletionChunks());
    const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
    await requester.generate(
      { model, thinking: { effort: 'off' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([
            { type: 'think', think: 'abc' },
            { type: 'text', text: 'hello' },
          ]),
        ],
      },
      { signal: new AbortController().signal },
    );
    const assistant = bodyMessages(client.body())[1]!;
    expect(assistant['reasoning_content']).toBe('abc');
    expect(assistant['content']).toBe('hello');

    const marked = stubOpenAIClient(chatCompletionChunks());
    const markedRequester = createOpenAIRequester({
      clientFactory: marked.clientFactory,
    });
    await markedRequester.generate(
      { model, thinking: { effort: 'off' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([
            { type: 'think', think: '第一段续', detailsIndex: 0 },
            { type: 'think', think: '第二段', detailsIndex: 1 },
            { type: 'think', think: '', encrypted: 'cipher', detailsIndex: 2 },
            { type: 'text', text: 'ok' },
          ]),
        ],
      },
      { signal: new AbortController().signal },
    );
    const markedAssistant = bodyMessages(marked.body())[1]!;
    expect(markedAssistant['reasoning_content']).toBe('第一段续第二段');
    expect('reasoning_details' in markedAssistant).toBe(false);

    const inbound = stubOpenAIClient(
      chatCompletionChunks([
        { reasoning_content: '原文一' },
        { reasoning_content: '原文二' },
        {
          reasoning_details: [
            { index: 0, type: 'summary', summary: '摘' },
            { index: 1, type: 'encrypted', encrypted: 'cipher' },
          ],
        },
        { content: 'ok' },
      ]),
    );
    const inboundRequester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: inbound.clientFactory,
    });
    const accumulator = createMessageAccumulator();
    await inboundRequester.generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') {
            accumulator.push(event.part);
          }
        },
      },
    );
    const finished = accumulator.finish();
    expect(finished.content).toEqual([
      { type: 'think', think: '原文一原文二', reasoningKey: 'reasoning_content' },
      {
        type: 'think',
        think: '摘',
        detailsIndex: 0,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);

    const outbound = stubOpenAIClient(chatCompletionChunks());
    const outboundRequester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: outbound.clientFactory,
    });
    await outboundRequester.generate(
      { model, thinking: { effort: 'off' } },
      { messages: [createUserMessage('hi'), finished] },
      { signal: new AbortController().signal },
    );
    const continued = bodyMessages(outbound.body())[1]!;
    expect(continued['reasoning_content']).toBe('原文一原文二');
    expect('reasoning_details' in continued).toBe(false);
    expect(continued['content']).toBe('ok');

    const dual = stubOpenAIClient(
      chatCompletionChunks([
        {
          reasoning_content: 'A',
          reasoning: 'B',
          reasoning_details: [
            { index: 0, type: 'summary', summary: '摘' },
            { index: 1, type: 'encrypted', encrypted: 'cipher' },
          ],
        },
        { content: 'ok' },
      ]),
    );
    const dualAccumulator = createMessageAccumulator();
    await createOpenAIRequester({
      clientFactory: dual.clientFactory,
    }).generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') {
            dualAccumulator.push(event.part);
          }
        },
      },
    );
    const dualFinished = dualAccumulator.finish();
    expect(dualFinished.content).toEqual([
      { type: 'think', think: 'A', reasoningKey: 'reasoning_content' },
      { type: 'think', think: 'B', reasoningKey: 'reasoning' },
      {
        type: 'think',
        think: '摘',
        detailsIndex: 0,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);
    const dualOutbound = stubOpenAIClient(chatCompletionChunks());
    await createOpenAIRequester({
      clientFactory: dualOutbound.clientFactory,
    }).generate(
      { model, thinking: { effort: 'off' } },
      { messages: [createUserMessage('hi'), dualFinished] },
      { signal: new AbortController().signal },
    );
    const dualReplayed = bodyMessages(dualOutbound.body())[1]!;
    expect(dualReplayed['reasoning_content']).toBe('A');
    expect(dualReplayed['reasoning']).toBe('B');
    expect('reasoning_details' in dualReplayed).toBe(false);

    const openrouter = stubOpenAIClient(
      chatCompletionChunks([
        {
          reasoning: 'We',
          reasoning_details: [
            {
              index: 0,
              type: 'reasoning.text',
              text: 'We',
              format: 'unknown',
            },
          ],
        },
        { content: 'ok' },
      ]),
    );
    const openrouterAccumulator = createMessageAccumulator();
    await createOpenAIRequester({
      clientFactory: openrouter.clientFactory,
    }).generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') {
            openrouterAccumulator.push(event.part);
          }
        },
      },
    );
    const openrouterFinished = openrouterAccumulator.finish();
    expect(openrouterFinished.content).toEqual([
      { type: 'think', think: 'We', reasoningKey: 'reasoning' },
      { type: 'text', text: 'ok' },
    ]);
    const openrouterOutbound = stubOpenAIClient(chatCompletionChunks());
    await createOpenAIRequester({
      clientFactory: openrouterOutbound.clientFactory,
    }).generate(
      { model, thinking: { effort: 'off' } },
      { messages: [createUserMessage('hi'), openrouterFinished] },
      { signal: new AbortController().signal },
    );
    const openrouterReplayed = bodyMessages(openrouterOutbound.body())[1]!;
    expect(openrouterReplayed['reasoning']).toBe('We');
    expect('reasoning_content' in openrouterReplayed).toBe(false);
    expect('reasoning_details' in openrouterReplayed).toBe(false);

    const wireShape = stubOpenAIClient(
      chatCompletionChunks([
        {
          reasoning_details: [
            { index: 0, type: 'reasoning.encrypted', data: 'cipher-wire' },
            {
              index: 1,
              type: 'reasoning.summary',
              summary: [
                { type: 'summary_text', text: '摘' },
                { type: 'summary_text', text: '要' },
              ],
            },
          ],
        },
        { content: 'ok' },
      ]),
    );
    const wireAccumulator = createMessageAccumulator();
    await createOpenAIRequester({
      clientFactory: wireShape.clientFactory,
    }).generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') {
            wireAccumulator.push(event.part);
          }
        },
      },
    );
    const wireFinished = wireAccumulator.finish();
    expect(wireFinished.content).toEqual([
      {
        type: 'think',
        think: '',
        encrypted: 'cipher-wire',
        detailsIndex: 0,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '摘要',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);

    const wireOutbound = stubOpenAIClient(chatCompletionChunks());
    await createOpenAIRequester({
      clientFactory: wireOutbound.clientFactory,
    }).generate(
      { model, thinking: { effort: 'off' } },
      { messages: [createUserMessage('hi'), wireFinished] },
      { signal: new AbortController().signal },
    );
    const wireReplayed = bodyMessages(wireOutbound.body())[1]!;
    expect(wireReplayed['reasoning_content']).toBe('摘要');
    expect('reasoning_details' in wireReplayed).toBe(false);
  });

  it('echoes an empty reasoning_content on think-less assistant messages only when keeping all', async () => {
    const preserving = stubOpenAIClient(chatCompletionChunks());
    const preservingRequester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: preserving.clientFactory,
    });
    await preservingRequester.generate(
      { model, thinking: { effort: 'on', keep: 'all' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([{ type: 'text', text: 'hello' }]),
        ],
      },
      { signal: new AbortController().signal },
    );
    expect(bodyMessages(preserving.body())[1]!['reasoning_content']).toBe('');

    const plain = stubOpenAIClient(chatCompletionChunks());
    const plainRequester = createOpenAIRequester({
      ...kimiOpenAI,
      clientFactory: plain.clientFactory,
    });
    await plainRequester.generate(
      { model, thinking: { effort: 'on' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([{ type: 'text', text: 'hello' }]),
        ],
      },
      { signal: new AbortController().signal },
    );
    expect('reasoning_content' in bodyMessages(plain.body())[1]!).toBe(false);
  });

  it('selects the outbound reasoning key from the trait declaration or inbound detection', async () => {
    const declared = stubOpenAIClient(chatCompletionChunks());
    const declaredRequester = createOpenAIRequester({
      trait: { reasoningKey: 'reasoning' },
      clientFactory: declared.clientFactory,
    });
    await declaredRequester.generate(
      { model, thinking: { effort: 'off' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([{ type: 'think', think: 'abc' }]),
        ],
      },
      { signal: new AbortController().signal },
    );
    const declaredAssistant = bodyMessages(declared.body())[1]!;
    expect(declaredAssistant['reasoning']).toBe('abc');
    expect('reasoning_content' in declaredAssistant).toBe(false);

    let call = 0;
    const captured: Record<string, unknown>[] = [];
    const clientFactory = () => {
      call += 1;
      const chunks =
        call === 1
          ? chatCompletionChunks([{ role: 'assistant', content: 'hi', reasoning: 'detected' }])
          : chatCompletionChunks();
      return openAIClient(chunks, captured) as never;
    };
    const detectedRequester = createOpenAIRequester({ clientFactory });
    await detectedRequester.generate(
      { model },
      { messages },
      { signal: new AbortController().signal },
    );
    await detectedRequester.generate(
      { model, thinking: { effort: 'off' } },
      {
        messages: [
          createUserMessage('hi'),
          createAssistantMessage([{ type: 'think', think: 'abc' }]),
        ],
      },
      { signal: new AbortController().signal },
    );
    const detectedAssistant = bodyMessages(captured[1])[1];
    expect(detectedAssistant['reasoning']).toBe('abc');
    expect('reasoning_content' in detectedAssistant).toBe(false);

    const switchedHistory = [
      createUserMessage('hi'),
      createAssistantMessage([
        { type: 'think', think: 'from-b', reasoningKey: 'reasoning_content' },
        { type: 'think', think: 'unmarked' },
      ]),
    ];
    await detectedRequester.generate(
      { model, thinking: { effort: 'off' } },
      { messages: switchedHistory },
      { signal: new AbortController().signal },
    );
    const switchedAssistant = bodyMessages(captured[2])[1];
    expect(switchedAssistant['reasoning_content']).toBe('from-b');
    expect(switchedAssistant['reasoning']).toBe('unmarked');

    const explicit = stubOpenAIClient(
      chatCompletionChunks([
        {
          reasoning_details: [
            { index: 0, type: 'summary', summary: 'ignored' },
            { index: 1, type: 'encrypted', encrypted: 'cipher' },
          ],
        },
        { content: 'ok' },
      ]),
    );
    const explicitRequester = createOpenAIRequester({
      trait: { reasoningKey: 'reasoning' },
      clientFactory: explicit.clientFactory,
    });
    const explicitParts: unknown[] = [];
    await explicitRequester.generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') explicitParts.push(event.part);
        },
      },
    );
    expect(explicitParts).toEqual([{ type: 'text', text: 'ok' }]);
  });

  it('decodes a custom reasoning key alongside the standard fields', async () => {
    const client = stubOpenAIClient(
      chatCompletionChunks([
        { analysis_text: 'custom reasoning' },
        { reasoning_content: 'standard reasoning', content: 'answer' },
      ]),
    );
    const parts: unknown[] = [];
    await createOpenAIRequester({
      trait: { reasoningKey: 'analysis_text' },
      clientFactory: client.clientFactory,
    }).generate(
      { model },
      { messages },
      {
        signal: new AbortController().signal,
        onEvent: (event) => {
          if (event.type === 'llm.streaming.part') parts.push(event.part);
        },
      },
    );
    expect(parts).toEqual([
      { type: 'think', think: 'custom reasoning', reasoningKey: 'analysis_text' },
      { type: 'think', think: 'standard reasoning', reasoningKey: 'reasoning_content' },
      { type: 'text', text: 'answer' },
    ]);
  });

  it('parses reasoning from stream deltas', async () => {
    const collect = async (chunks: Record<string, unknown>[]) => {
      const client = stubOpenAIClient(chunks);
      const requester = createOpenAIRequester({ clientFactory: client.clientFactory });
      const accumulator = createMessageAccumulator();
      await requester.generate(
        { model },
        { messages },
        {
          signal: new AbortController().signal,
          onEvent: (event) => {
            if (event.type === 'llm.streaming.part') {
              accumulator.push(event.part);
            }
          },
        },
      );
      return accumulator.finish().content;
    };
    await expect(
      collect(chatCompletionChunks([{ reasoning: 'stream-think' }, { content: 'hi' }])),
    ).resolves.toContainEqual({
      type: 'think',
      think: 'stream-think',
      reasoningKey: 'reasoning',
    });
    await expect(
      collect(chatCompletionChunks([{ reasoning: '' }, { content: 'hi' }])),
    ).resolves.toContainEqual({ type: 'think', think: '', reasoningKey: 'reasoning' });
    await expect(
      collect(
        chatCompletionChunks([
          { reasoning: '', content: 'hel' },
          { reasoning: '', content: 'lo' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: '', reasoningKey: 'reasoning' },
      { type: 'text', text: 'hello' },
    ]);
    await expect(
      collect(chatCompletionChunks([{ content: 'hi' }, { reasoning: '' }])),
    ).resolves.toEqual([
      { type: 'text', text: 'hi' },
      { type: 'think', think: '', reasoningKey: 'reasoning' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          {
            reasoning_content: '第一段',
            reasoning_details: [{ index: 0, type: 'summary', summary: '第一段' }],
          },
          {
            reasoning_details: [
              { index: 0, summary: '续' },
              { index: 1, type: 'summary', summary: '第二段' },
            ],
          },
          { reasoning_details: [{ index: 2, type: 'encrypted', encrypted: 'cipher' }] },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: '第一段', reasoningKey: 'reasoning_content' },
      {
        type: 'think',
        think: '第一段续',
        detailsIndex: 0,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '第二段',
        detailsIndex: 1,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 2,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          {
            reasoning_details: [
              { index: 0, type: 'reasoning.text', text: 'foreign', format: 'unknown' },
              { index: 1, type: 'summary', summary: 'kept' },
            ],
          },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: 'kept', detailsIndex: 1, reasoningKey: 'reasoning_details' },
      { type: 'text', text: 'ok' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          {
            reasoning_content: '原文',
            reasoning_details: [
              { index: 0, type: 'summary', summary: '摘' },
              { index: 1, type: 'encrypted', encrypted: 'cipher' },
            ],
          },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: '原文', reasoningKey: 'reasoning_content' },
      {
        type: 'think',
        think: '摘',
        detailsIndex: 0,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          { reasoning_content: '原文一' },
          { reasoning_content: '原文二' },
          { reasoning_details: [{ index: 0, type: 'summary', summary: '摘一' }] },
          {
            reasoning_details: [
              { index: 0, type: 'summary', summary: '摘二' },
              { index: 1, type: 'encrypted', encrypted: 'cipher' },
            ],
          },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: '原文一原文二', reasoningKey: 'reasoning_content' },
      {
        type: 'think',
        think: '摘一摘二',
        detailsIndex: 0,
        hidden: true,
        reasoningKey: 'reasoning_details',
      },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          {
            reasoning_details: [
              { index: 0, type: 'summary', summary: '摘' },
              { index: 1, type: 'encrypted', encrypted: 'cipher' },
            ],
          },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: '摘', detailsIndex: 0, reasoningKey: 'reasoning_details' },
      {
        type: 'think',
        think: '',
        encrypted: 'cipher',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
      { type: 'text', text: 'ok' },
    ]);
    await expect(
      collect(
        chatCompletionChunks([
          {
            reasoning: 'We',
            reasoning_details: [
              { index: 0, type: 'reasoning.text', text: 'We', format: 'unknown' },
            ],
          },
          { content: 'ok' },
        ]),
      ),
    ).resolves.toEqual([
      { type: 'think', think: 'We', reasoningKey: 'reasoning' },
      { type: 'text', text: 'ok' },
    ]);
  });
});
