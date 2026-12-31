// Historical coverage: PR #2, #101, #1349, #1448 and #5017.
import { describe, expect, it } from 'bun:test';

import { anthropicProtocol } from '#/llm/builtin/protocol/anthropic/index';
import { googleAIPlanProtocol } from '#/llm/builtin/protocol/google-ai-plan/index';
import { googleGenAIProtocol } from '#/llm/builtin/protocol/google-genai/index';
import { openAIProtocol } from '#/llm/builtin/protocol/openai/index';
import { openAIResponsesProtocol } from '#/llm/builtin/protocol/openai-responses/index';
import { llmErrorName, llmErrorRequestId, llmOutcomeRequestId, type LlmOutcome } from '#/llm/response';

import { asyncChunks, doneOutcome, failedOutcome, openAIChunk, runGenerate, testModule } from '../harness';

describe('LLM response metadata', () => {
  it('reads the model from each provider response envelope', () => {
    const models: string[] = [];
    const ignore = () => undefined;
    const sink = {
      onResponseModel: (model: string) => models.push(model),
      onDelta: ignore, onMessageId: ignore, onUsage: ignore, onFinish: ignore,
      onError: ignore, onToolCallEnd: ignore,
    };
    const anthropic = anthropicProtocol.decoder(testModule(), sink);
    for (const event of anthropicProtocol.replay({ model: 'anthropic-version' })) {
      anthropic.push(event);
    }
    openAIResponsesProtocol.decoder(testModule(), sink).push({
      type: 'response.completed', response: { model: 'responses-version' },
    });
    googleGenAIProtocol.decoder(testModule(), sink).push({ modelVersion: 'gemini-version' });
    googleAIPlanProtocol.decoder(testModule(), sink).push({
      event_type: 'interaction.created', interaction: { model: 'plan-version' },
    });
    expect(models).toEqual(['anthropic-version', 'responses-version', 'gemini-version', 'plan-version']);
  });

  it('as an API consumer, I want response headers, provider ids, usage and timing preserved in the final outcome', async () => {
    const finish = { finishReason: 'completed', rawFinishReason: 'stop' } as const;
    const usage = {
      prompt_tokens: 8,
      completion_tokens: 2,
      total_tokens: 10,
      prompt_tokens_details: { cached_tokens: 0 },
    };
    const protocol = {
      ...openAIProtocol,
      sendStream: async () => ({
        body: asyncChunks([
          { ...openAIChunk({ content: 'hello' }, { id: 'msg-1' }), model: 'served-v2' },
          { ...openAIChunk({}, { finishReason: 'stop', usage }), model: undefined },
        ]),
        headers: { 'x-request-id': 'req-success' },
      }),
    };
    const result = await runGenerate(protocol, {
      module: testModule(),
    });
    const done = doneOutcome(result.outcome);

    expect(result.events.map((event) => event.type)).toEqual([
      'llm.started',
      'llm.requested',
      'llm.delta.response_header',
      'llm.delta.request_id',
      'llm.delta.message_id',
      'llm.delta.part',
      'llm.delta.usage',
      'llm.delta.finish',
      'llm.delta.timing',
      'llm.ended',
    ]);
    expect(result.events[2]).toMatchObject({
      type: 'llm.delta.response_header',
      headers: { 'x-request-id': 'req-success' },
    });
    expect(result.events[3]).toMatchObject({ type: 'llm.delta.request_id', requestId: 'req-success' });
    expect(result.events[4]).toMatchObject({ type: 'llm.delta.message_id', messageId: 'msg-1' });
    expect(result.events[6]).toMatchObject({
      type: 'llm.delta.usage',
      usage: {
        inputOther: 8,
        output: 2,
        inputCacheRead: 0,
        inputCacheCreation: 0,
        raw: usage,
      },
    });
    expect(result.events[7]).toMatchObject({ type: 'llm.delta.finish', finish });
    expect(result.events[8]).toMatchObject({
      type: 'llm.delta.timing',
      firstTokenLatencyMs: expect.any(Number),
      streamDurationMs: expect.any(Number),
    });
    expect(done).toMatchObject({
      requestId: 'req-success',
      usage: { inputOther: 8, output: 2 },
      message: { attributes: { messageId: 'msg-1', finish, responseModel: 'served-v2', model: { model: 'test-model' } } },
    });
  });

  it('as an API consumer, I want failed outcomes to carry the error request id without synthetic stream deltas', async () => {
    const protocol = {
      ...openAIResponsesProtocol,
      sendStream: async (): Promise<never> => {
        throw new Error('request failed');
      },
      decodeError: () => ({
        kind: 'status' as const,
        message: 'request failed',
        statusCode: 429,
        requestId: 'req-http-429',
        retryAfterMs: null,
        headers: { 'x-request-id': 'req-http-429', 'x-trace-id': 'trace-http-429' },
        retryable: false,
      }),
    };
    const result = await runGenerate(protocol, { module: testModule() });
    const failed = failedOutcome(result.outcome);
    expect(failed.requestId).toBe('req-http-429');
    expect(result.events.some((event) => event.type === 'llm.delta.request_id')).toBe(false);
    expect(result.events.some((event) => event.type === 'llm.delta.response_header')).toBe(false);
    expect(result.events.at(-1)).toMatchObject({
      type: 'llm.ended',
      outcome: { type: 'failed', requestId: 'req-http-429' },
    });
  });

  it('as an API consumer, I want a mid-stream failure to keep the streamed top-level request id over error ids', async () => {
    const protocol = {
      ...openAIResponsesProtocol,
      sendStream: async () => ({
        body: asyncChunks([
          { type: 'response.output_text.delta', delta: 'partial' },
          { type: 'error', code: 'server_error', message: 'stream failed' },
        ]),
        headers: { 'x-request-id': 'req-stream-top', 'x-trace-id': 'trace-stream-fallback' },
      }),
    };
    const result = await runGenerate(protocol, { module: testModule() });
    const failed = failedOutcome(result.outcome);
    expect(result.events.some((event) => event.type === 'llm.delta.request_id' && event.requestId === 'req-stream-top')).toBe(true);
    expect(failed.requestId).toBe('req-stream-top');
  });

  it('normalizes failed outcome request ids with top-level priority and blank filtering', () => {
    const status = {
      kind: 'status' as const,
      message: 'failure',
      statusCode: 503,
      requestId: 'req-err',
      retryAfterMs: null,
      headers: { 'x-trace-id': 'trace-err' },
      retryable: true,
    };
    expect(llmOutcomeRequestId({ type: 'failed', requestId: 'req-top', error: status })).toBe('req-top');
    expect(llmOutcomeRequestId({ type: 'failed', error: status })).toBe('req-err');
    expect(llmOutcomeRequestId({ type: 'failed', error: { ...status, requestId: null } })).toBe('trace-err');
    expect(llmOutcomeRequestId({ type: 'failed', error: { ...status, requestId: '   ' } })).toBeUndefined();
    expect(llmOutcomeRequestId({
      type: 'failed',
      error: { ...status, requestId: null, headers: { 'x-trace-id': '  ' } },
    })).toBeUndefined();
    const aborted: LlmOutcome = { type: 'aborted', message: null };
    expect(llmOutcomeRequestId(aborted)).toBeUndefined();
  });

  it('as an SDK consumer, I want stable error names for display and telemetry', () => {
    const status = {
      message: 'failure',
      statusCode: 500,
      requestId: null,
      retryAfterMs: null,
      headers: null,
      retryable: true,
    };
    expect(llmErrorName({ kind: 'abort', message: 'failure', retryable: false })).toBe('AbortError');
    expect(llmErrorName({ kind: 'connection', message: 'failure', retryable: true })).toBe('APIConnectionError');
    expect(llmErrorName({ kind: 'timeout', message: 'failure', retryable: true })).toBe('APITimeoutError');
    expect(llmErrorName({
      kind: 'empty_response',
      message: 'failure',
      finishReason: null,
      rawFinishReason: null,
      retryable: true,
    })).toBe('APIEmptyResponseError');
    expect(llmErrorName({ kind: 'context_overflow', ...status })).toBe('APIContextOverflowError');
    expect(llmErrorName({ kind: 'rate_limit', ...status })).toBe('APIProviderRateLimitError');
    expect(llmErrorName({ kind: 'quota_exhausted', ...status })).toBe('APIProviderQuotaExhaustedError');
    expect(llmErrorName({ kind: 'overloaded', ...status })).toBe('APIProviderOverloadedError');
    expect(llmErrorName({ kind: 'status', ...status })).toBe('APIStatusError');
    expect(llmErrorName({ kind: 'auth', ...status })).toBe('APIStatusError');
    expect(llmErrorName({ kind: 'provider', message: 'failure', retryable: false })).toBe('ChatProviderError');
    expect(llmErrorName({ kind: 'provider', message: 'failure', retryable: false, name: 'CustomError' })).toBe('CustomError');
  });

  it('as a support user, I want error request ids to fall back to trace ids when necessary', () => {
    const status = {
      message: 'failure',
      statusCode: 500,
      requestId: null,
      retryAfterMs: null,
      headers: null,
      retryable: true,
    };
    expect(llmErrorRequestId({ kind: 'provider', message: 'failure', retryable: false })).toBeUndefined();
    expect(llmErrorRequestId({
      kind: 'status',
      ...status,
      requestId: 'req-1',
      headers: { 'x-trace-id': 'trace-1' },
    })).toBe('req-1');
    expect(llmErrorRequestId({
      kind: 'status',
      ...status,
      headers: { 'X-Trace-Id': 'trace-1' },
    })).toBe('trace-1');
    expect(llmErrorRequestId({
      kind: 'status',
      ...status,
      headers: { 'x-trace-id': '' },
    })).toBeUndefined();
    expect(llmErrorRequestId({ kind: 'status', ...status })).toBeUndefined();
  });
});
