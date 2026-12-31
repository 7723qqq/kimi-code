import OpenAI from 'openai';

import type { ResolvedEndpoint } from '@moonshot-ai/core/llm/endpoint';
import { headersToRecord, requestIdFromHeader } from '@moonshot-ai/core/llm/protocol/kit/http';
import { defineProtocol, type ToolMessageConversion } from '@moonshot-ai/core/llm/protocol/protocol';

import { decodeError } from '../openai/decode';
import {
  openAIResponsesBackgroundRecovery,
  sendOpenAIResponsesBeta,
  sendStreamOpenAIResponsesBeta,
  type OpenAIResponsesBetaOptions,
} from './beta';
import { getOpenAIResponsesModelCapability } from './capability';
import { ResponsesCompactionUnavailableError, sendWithCompaction } from './compact';
import { asRawObject, createDecoder, replay, type RawChunk, type RawResponse } from './decode';
import type { OpenAIResponsesExtraParams } from './extra-params';
import {
  openAIResponsesPipeline,
  openAIResponsesToolOutputRecovery,
  type NativeMessage,
  type NativeTool,
  type OpenAIResponsesParams,
  type Request,
} from './lower';

export {
  openAIResponsesBackgroundRecovery,
  type OpenAIResponsesBetaOptions,
} from './beta';
export { openAIResponsesToolOutputRecovery };

export type {
  RawChunk as OpenAIResponsesRawChunk,
  RawResponse as OpenAIResponsesRawResponse,
  RawUsage as OpenAIResponsesRawUsage,
} from './decode';
export { openAIResponsesModelLegality } from './legalize';
export {
  openAIResponsesPipeline,
  type Request as OpenAIResponsesRequest,
  type NativeMessage as OpenAIResponsesNativeMessage,
  type NativePart as OpenAIResponsesNativePart,
  type OpenAIResponsesParams,
} from './lower';

export interface OpenAIResponsesOptions {
  readonly compactBeforeSummary?: Request['compactBeforeSummary'];
  readonly extras?: OpenAIResponsesExtraParams;
  readonly toolMessageConversion?: ToolMessageConversion;
  readonly beta?: OpenAIResponsesBetaOptions;
}

class OpenAIResponsesClient extends OpenAI {
  protected override makeStatusError(
    status: number,
    error: object,
    message: string | undefined,
    headers: Headers,
  ) {
    const body = asRawObject(error);
    if (body !== null && !Object.hasOwn(body, 'error') && typeof body['message'] === 'string') {
      const code = body['code'];
      const type = body['type'];
      return super.makeStatusError(
        status,
        {
          error: {
            message: body['message'],
            code: typeof code === 'string' ? code : undefined,
            type: typeof type === 'string' ? type : undefined,
          },
        },
        message,
        headers,
      );
    }
    return super.makeStatusError(status, error, message, headers);
  }
}

function createClient(endpoint: ResolvedEndpoint): OpenAI {
  return new OpenAIResponsesClient({
    apiKey: endpoint.apiKey ?? 'unused',
    baseURL: endpoint.baseUrl,
    defaultHeaders: endpoint.headers,
    maxRetries: 0,
    fetch: endpoint.fetch,
  });
}

export const openAIResponsesProtocol = defineProtocol<
  OpenAIResponsesOptions,
  NativeMessage,
  NativeTool,
  OpenAIResponsesParams,
  Request,
  RawResponse,
  RawChunk,
  OpenAI
>({
  ...openAIResponsesPipeline,
  capability: getOpenAIResponsesModelCapability,
  client: createClient,
  send: (client, request, signal) =>
    sendWithCompaction(client, request, signal, async (params) => {
      const { data, response } = await client.responses.create({ ...params, stream: false }, { signal }).withResponse();
      return { body: data as unknown as RawResponse, headers: headersToRecord(response.headers) ?? {} };
    }),
  sendStream: (client, request, signal) =>
    sendWithCompaction(client, request, signal, async (params) => {
      const { data, response } = await client.responses.create({ ...params, stream: true }, { signal }).withResponse();
      return { body: data as AsyncIterable<RawChunk>, headers: headersToRecord(response.headers) ?? {} };
    }),
  decoder: (_module, sink) => createDecoder(sink),
  replay: (response: RawResponse) => replay(response),
  requestId: requestIdFromHeader('x-request-id'),
  decodeError: (error, source) => error instanceof ResponsesCompactionUnavailableError
    ? { kind: 'provider', message: error.message, retryable: false }
    : decodeError(error, source),
});

export function createOpenAIResponsesBetaProtocol(
  beta: OpenAIResponsesBetaOptions = { enabled: true },
) {
  const effectiveBeta: OpenAIResponsesBetaOptions = { enabled: true, ...beta };
  if (effectiveBeta.enabled !== true) {
    return openAIResponsesProtocol;
  }
  return openAIResponsesProtocol.with({
    send: (client, request, signal) =>
      sendWithCompaction(client, request, signal, (params) =>
        sendOpenAIResponsesBeta(client, params, signal, effectiveBeta)),
    sendStream: (client, request, signal) =>
      sendWithCompaction(client, request, signal, (params) =>
        sendStreamOpenAIResponsesBeta(client, params, signal, effectiveBeta)),
  });
}
