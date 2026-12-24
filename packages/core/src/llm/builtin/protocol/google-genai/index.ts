import { GoogleGenAI as GenAIClient, type GenerateContentParameters } from '@google/genai';

import type { LlmFetch, ResolvedEndpoint } from '@moonshot-ai/core/llm/endpoint';
import { headersToRecord, requestIdFromHeader } from '@moonshot-ai/core/llm/protocol/kit/http';
import { defineProtocol } from '@moonshot-ai/core/llm/protocol/protocol';
import { onAbort } from '@moonshot-ai/core/utils/abort';

import { getGoogleGenAIModelCapability } from './capability';
import { attachResponseHeaders, createDecoder, decodeError, replay } from './decode';
import type { GoogleGenAIExtraParams } from './extra-params';
import { googleGenAIPipeline, type Request } from './lower';

export type {
  GoogleGenAIParams,
  Request as GoogleGenAIRequest,
  NativeMessage as GoogleGenAINativeMessage,
  NativePart as GoogleGenAINativePart,
} from './lower';

export interface GoogleGenAIOptions {
  readonly vertexai?: boolean;
  readonly project?: string;
  readonly location?: string;
  readonly extras?: GoogleGenAIExtraParams;
}

const GEMINI_API_VERSION = 'v1beta';
const VERTEX_API_VERSION = 'v1beta1';

function sdkHttpBase(baseUrl: string, vertexai: boolean): string {
  const version = vertexai ? VERTEX_API_VERSION : GEMINI_API_VERSION;
  let url: URL;
  try {
    url = new URL(baseUrl);
  } catch {
    return baseUrl;
  }
  const segments = url.pathname.split('/').filter((segment) => segment.length > 0);
  if (segments.at(-1) !== version) return baseUrl;
  segments.pop();
  url.pathname = segments.length > 0 ? `/${segments.join('/')}` : '/';
  return url.toString();
}

function sdkHttpHeadersOf(response: unknown): Record<string, string> | undefined {
  if (typeof response !== 'object' || response === null) return undefined;
  const sdkHttpResponse = (response as Record<string, unknown>)['sdkHttpResponse'];
  if (typeof sdkHttpResponse !== 'object' || sdkHttpResponse === null) return undefined;
  const headers = (sdkHttpResponse as Record<string, unknown>)['headers'];
  if (typeof headers !== 'object' || headers === null || Array.isArray(headers)) return undefined;
  return headers as Record<string, string>;
}

const clientHeaders = new WeakMap<GenAIClient, { headers?: Record<string, string> }>();

function createClient(
  endpoint: ResolvedEndpoint,
  options: GoogleGenAIOptions | undefined,
): GenAIClient {
  const vertexai = options?.vertexai === true;
  const httpOptions: { headers?: Record<string, string>; baseUrl?: string } = {};
  if (endpoint.headers !== undefined) {
    httpOptions.headers = endpoint.headers;
  }
  if (endpoint.baseUrl !== undefined) {
    httpOptions.baseUrl = sdkHttpBase(endpoint.baseUrl, vertexai);
  }
  const client = new GenAIClient({
    apiKey: endpoint.apiKey,
    vertexai: vertexai ? true : undefined,
    project: endpoint.apiKey === undefined ? options?.project : undefined,
    location: endpoint.apiKey === undefined ? options?.location : undefined,
    httpOptions: Object.keys(httpOptions).length > 0 ? httpOptions : undefined,
  });
  const apiClient = (client as unknown as { apiClient?: { apiCall: LlmFetch } }).apiClient;
  if (apiClient === undefined) return client;
  if (endpoint.fetch !== undefined) {
    apiClient.apiCall = endpoint.fetch;
  }
  const state: { headers?: Record<string, string> } = {};
  clientHeaders.set(client, state);
  const apiCall = apiClient.apiCall.bind(apiClient);
  apiClient.apiCall = async (input, init) => {
    const response = await apiCall(input, init);
    state.headers = headersToRecord(response.headers) ?? {};
    return response;
  };
  return client;
}

function createAbortException(): DOMException {
  return new DOMException('The operation was aborted.', 'AbortError');
}

async function raceAbort<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) {
    void work.catch(() => undefined);
    throw createAbortException();
  }
  let rejectAbort!: (reason: unknown) => void;
  const aborted = new Promise<never>((_, reject) => {
    rejectAbort = reject;
  });
  const abortListener = onAbort(signal, () => rejectAbort(createAbortException()));
  try {
    return await Promise.race([work, aborted]);
  } catch (error) {
    void work.catch(() => undefined);
    throw error;
  } finally {
    abortListener[Symbol.dispose]();
  }
}

interface GenAIModels {
  generateContent(params: GenerateContentParameters): Promise<Record<string, unknown>>;
  generateContentStream(
    params: GenerateContentParameters,
  ): Promise<AsyncIterable<Record<string, unknown>>>;
}

function modelsOf(client: GenAIClient): GenAIModels {
  return client.models as unknown as GenAIModels;
}

async function* abortableStream<T>(
  stream: AsyncIterable<T>,
  signal: AbortSignal,
): AsyncGenerator<T> {
  for await (const chunk of stream) {
    if (signal.aborted) {
      throw createAbortException();
    }
    yield chunk;
  }
}

async function* attachHeadersOnStreamError<T>(
  stream: AsyncIterable<T>,
  headers: () => Record<string, string> | undefined,
): AsyncGenerator<T> {
  try {
    yield* stream;
  } catch (error) {
    const captured = headers();
    if (captured !== undefined) attachResponseHeaders(error, captured);
    throw error;
  }
}

export const googleGenAIProtocol = defineProtocol({
  ...googleGenAIPipeline,
  capability: getGoogleGenAIModelCapability,
  client: createClient,
  send: async (client: GenAIClient, request: Request, signal) => {
    try {
      if (signal.aborted) throw createAbortException();
      const response = await raceAbort(
        modelsOf(client).generateContent({
          ...request.params,
          config: { ...request.params.config, abortSignal: signal },
        }),
        signal,
      );
      return {
        body: response as unknown,
        headers: clientHeaders.get(client)?.headers ?? sdkHttpHeadersOf(response),
      };
    } catch (error) {
      const headers = clientHeaders.get(client)?.headers;
      if (headers !== undefined) attachResponseHeaders(error, headers);
      throw error;
    }
  },
  sendStream: async (client: GenAIClient, request: Request, signal) => {
    try {
      if (signal.aborted) throw createAbortException();
      const stream = await raceAbort(
        modelsOf(client).generateContentStream({
          ...request.params,
          config: { ...request.params.config, abortSignal: signal },
        }),
        signal,
      );
      return {
        body: attachHeadersOnStreamError(
          abortableStream(stream, signal),
          () => clientHeaders.get(client)?.headers,
        ) as AsyncIterable<unknown>,
        headers: clientHeaders.get(client)?.headers,
      };
    } catch (error) {
      const headers = clientHeaders.get(client)?.headers;
      if (headers !== undefined) attachResponseHeaders(error, headers);
      throw error;
    }
  },
  decoder: (_module, sink) => createDecoder(sink),
  replay: (response: unknown) => replay(response),
  requestId: requestIdFromHeader('x-request-id'),
  decodeError,
});
