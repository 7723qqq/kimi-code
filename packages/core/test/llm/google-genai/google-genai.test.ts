import { ApiError } from '@google/genai';
import { describe, expect, it } from 'bun:test';
import { acceptanceProblems } from '@moonshot-ai/testkit/model';

import { googleGenAIProtocol } from '#/llm/builtin/protocol/google-genai/index';
import type { LlmFetch } from '#/llm/endpoint';

import {
  failedOutcome,
  runDecodeFixtures,
  runEncodeFixtures,
  runGenerate,
  runTransportFixtures,
  testModule,
} from '../harness';
import { googleGenAIDecodeFixtures } from './fixtures/decode';
import { googleGenAIEncodeFixtures } from './fixtures/encode';
import { googleGenAITransportFixtures } from './fixtures/transport';

describe('Google GenAI encode fixtures', () => {
  runEncodeFixtures(googleGenAIProtocol, googleGenAIEncodeFixtures, (request) => acceptanceProblems('google', {
    contents: request.params.contents,
    tools: request.params.config?.tools,
    systemInstruction: request.params.config?.systemInstruction,
  }));
});

describe('Google GenAI decode fixtures', () => {
  runDecodeFixtures(googleGenAIProtocol, googleGenAIDecodeFixtures);
});

describe('Google GenAI transport fixtures', () => {
  runTransportFixtures(googleGenAIProtocol, googleGenAITransportFixtures);
});

function testEndpoint(fetchImpl: LlmFetch) {
  return {
    baseUrl: 'https://example.test/v1beta',
    credentials: { resolve: () => ({ apiKey: 'test-key' }) },
    fetch: fetchImpl,
  };
}

function jsonMockResponse(body: unknown, headers: Record<string, string> = {}): LlmFetch {
  return async () =>
    new Response(JSON.stringify(body), {
      status: 200,
      headers: { 'content-type': 'application/json', ...headers },
    });
}

function sseMockResponse(events: readonly unknown[], headers: Record<string, string> = {}): LlmFetch {
  const payload = events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join('');
  return async () =>
    new Response(payload, {
      status: 200,
      headers: { 'content-type': 'text/event-stream', ...headers },
    });
}

describe('Google GenAI response headers and request ids', () => {
  it.each([true, false])('keeps responseId only as messageId when the response has no x-request-id header (stream=%s)', async (stream) => {
    const responseId = stream ? 'resp-stream-official' : 'resp-unary-official';
    const body = {
      responseId,
      candidates: [{
        content: { role: 'model', parts: [{ text: 'hello' }] },
        finishReason: 'STOP',
      }],
    };
    const fetchImpl = stream
      ? sseMockResponse([body, body], { 'x-gemini-service-tier': 'standard' })
      : jsonMockResponse(body, { 'x-gemini-service-tier': 'standard' });

    const { outcome, events } = await runGenerate(googleGenAIProtocol, {
      module: testModule(),
      endpoint: testEndpoint(fetchImpl),
      stream,
    });

    expect(outcome).toMatchObject({
      type: 'done',
      messageId: responseId,
      headers: { 'x-gemini-service-tier': 'standard' },
    });
    expect(outcome.type === 'done' ? outcome.requestId : undefined).toBeUndefined();
    expect(outcome.headers?.['x-request-id']).toBeUndefined();
    expect(events.filter((event) => event.type === 'llm.delta.request_id')).toEqual([]);
    const headerEvent = events.find((event) => event.type === 'llm.delta.response_header');
    expect(headerEvent).toMatchObject({
      type: 'llm.delta.response_header',
      headers: { 'x-gemini-service-tier': 'standard' },
    });
  });

  it('reads requestId from the x-request-id header and keeps responseId as messageId', async () => {
    const fetchImpl = sseMockResponse([{
      responseId: 'resp-stream-body',
      candidates: [{
        content: { role: 'model', parts: [{ text: 'hello' }] },
        finishReason: 'STOP',
      }],
    }], { 'x-request-id': 'req-stream-header' });

    const { outcome, events } = await runGenerate(googleGenAIProtocol, {
      module: testModule(),
      endpoint: testEndpoint(fetchImpl),
    });

    expect(outcome).toMatchObject({
      type: 'done',
      requestId: 'req-stream-header',
      messageId: 'resp-stream-body',
      headers: { 'x-request-id': 'req-stream-header' },
    });
    expect(events.filter((event) => event.type === 'llm.delta.request_id')).toEqual([
      { type: 'llm.delta.request_id', requestId: 'req-stream-header' },
    ]);
  });

  it('reads requestId and retry-after from HTTP error headers when the body has no RetryInfo', async () => {
    const fetchImpl: LlmFetch = async () =>
      new Response(JSON.stringify({
        error: {
          code: 429,
          status: 'RESOURCE_EXHAUSTED',
          message: 'quota exceeded',
        },
      }), {
        status: 429,
        headers: {
          'content-type': 'application/json',
          'x-request-id': 'req-rate-limit-header',
          'retry-after': '2',
        },
      });

    const { outcome } = await runGenerate(googleGenAIProtocol, {
      module: testModule(),
      endpoint: testEndpoint(fetchImpl),
      stream: false,
    });

    const failed = failedOutcome(outcome);
    expect(failed.error).toMatchObject({
      kind: 'rate_limit',
      statusCode: 429,
      message: 'quota exceeded',
      requestId: 'req-rate-limit-header',
      retryAfterMs: 2000,
      headers: { 'x-request-id': 'req-rate-limit-header', 'retry-after': '2' },
    });
  });

  it('attaches response headers to errors raised while reading a stream', async () => {
    const fetchImpl: LlmFetch = async () =>
      new Response(
        new ReadableStream({
          start(controller) {
            controller.error(new ApiError({ message: 'stream reset', status: 429 }));
          },
        }),
        {
          status: 200,
          headers: {
            'content-type': 'text/event-stream',
            'x-request-id': 'req-stream-error',
            'retry-after': '3',
          },
        },
      );

    const { outcome } = await runGenerate(googleGenAIProtocol, {
      module: testModule(),
      endpoint: testEndpoint(fetchImpl),
      stream: true,
    });

    const failed = failedOutcome(outcome);
    expect(failed.error).toMatchObject({
      kind: 'rate_limit',
      requestId: 'req-stream-error',
      retryAfterMs: 3000,
      headers: { 'x-request-id': 'req-stream-error', 'retry-after': '3' },
    });
  });
});
