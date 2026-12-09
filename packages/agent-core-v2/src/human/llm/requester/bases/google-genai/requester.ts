import { GoogleGenAI as GenAIClient, type GenerateContentParameters } from '@google/genai';
import { assign, shake } from 'radashi';

import type { LlmRemoteErrorMessage } from '#/llm/errors';
import type { LlmModel } from '#/llm/model';
import type { ProtocolBase, ProtocolRequesterOptions, TraitContext } from '#/llm/protocol/base';
import { resolveModelConnection } from '#/llm/protocol/connection';
import {
  resolveMaxCompletionCap,
  type FormatRequestInput,
  type StreamParseSink,
} from '#/llm/protocol/format';
import { applyThinking } from '#/llm/protocol/thinking';
import {
  mergeRequestHeaders,
  type LlmClientContext,
  type LlmRequestConfig,
  type LlmRequestContent,
  type LlmRequestControl,
  type LlmRequester,
  type LlmRequesterOptions,
  type LlmRequestEvent,
} from '#/llm/requester/requester';
import { createThinkingTagEventHandler } from '#/llm/requester/thinking-tags';
import { toLlmSyntaxErrorMessage } from '#/llm/syntax-errors';

import { getGoogleGenAIModelCapability } from './capability';
import {
  applyGoogleGenAIResponseFormat,
  assembleGoogleGenAIRequest,
  convertGoogleGenAIError,
  createGoogleGenAIFormat,
  encodeGoogleGenAIMaxOutputTokens,
  encodeGoogleGenAIRequest,
  encodeGoogleGenAIThinking,
  lowerGoogleGenAIMessages,
  defaultGoogleGenAITool,
  type GoogleGenAIRequestParams,
} from './format';
import type { GoogleGenAITrait } from './trait';

export interface GoogleGenAIRequesterOptions
  extends ProtocolRequesterOptions<GoogleGenAITrait>, LlmRequesterOptions<GenAIClient> {
  readonly vertexai?: boolean;
}

export interface GoogleGenAIRequestPreparationOptions {
  readonly trait?: GoogleGenAITrait;
}

export function prepareGoogleGenAIRequest(
  input: FormatRequestInput,
  options?: GoogleGenAIRequestPreparationOptions,
): GoogleGenAIRequestParams {
  const trait = options?.trait;
  const ctx: TraitContext = { model: input.model };
  let kwargs: Record<string, unknown> = {};
  if (input.thinking !== undefined) {
    kwargs = applyThinking(kwargs, input.thinking, trait?.thinking, ctx, (t, c) => ({
      thinkingConfig: encodeGoogleGenAIThinking(c.model.model, t.effort),
    })).kwargs;
  }
  const cap = resolveMaxCompletionCap(input);
  if (cap !== undefined) {
    kwargs = {
      ...kwargs,
      ...(trait?.encodeMaxCompletionTokens?.(cap, ctx) ?? encodeGoogleGenAIMaxOutputTokens(cap)),
    };
  }
  if (input.responseFormat !== undefined) {
    kwargs = applyGoogleGenAIResponseFormat(kwargs, input.responseFormat);
  }
  kwargs = shake(assign(kwargs, input.extraParams?.googleGenai ?? {}));

  const contents = lowerGoogleGenAIMessages(input.messages, input.model.model);
  const merged = trait?.mergeHistory?.(contents, ctx) ?? contents;
  const tools = input.tools.map(
    (tool) => trait?.convertTool?.(tool, ctx) ?? defaultGoogleGenAITool(tool),
  );
  const params = assembleGoogleGenAIRequest(input, { contents: merged, tools, kwargs });
  const finalParams = trait?.buildParams?.(params, ctx) ?? params;
  return encodeGoogleGenAIRequest(finalParams);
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

function createClient(
  model: LlmModel,
  headers: Record<string, string> | undefined,
  vertexai: boolean,
): GenAIClient {
  const httpOptions: { headers?: Record<string, string>; baseUrl?: string } = {};
  if (headers !== undefined) {
    httpOptions.headers = headers;
  }
  if (model.baseUrl !== undefined) {
    httpOptions.baseUrl = sdkHttpBase(model.baseUrl, vertexai);
  }
  return new GenAIClient({
    apiKey: model.apiKey,
    vertexai: vertexai ? true : undefined,
    project: vertexai ? model.vertexProject : undefined,
    location: vertexai ? model.vertexLocation : undefined,
    httpOptions: Object.keys(httpOptions).length > 0 ? httpOptions : undefined,
  });
}

function createAbortException(): DOMException {
  return new DOMException('The operation was aborted.', 'AbortError');
}

async function abortPromise(signal: AbortSignal): Promise<never> {
  if (signal.aborted) {
    throw createAbortException();
  }
  return new Promise((_, reject) => {
    signal.addEventListener(
      'abort',
      () => {
        reject(createAbortException());
      },
      { once: true },
    );
  });
}

interface GoogleGenAITransport {
  readonly connection: GoogleGenAIRequesterOptions['connection'];
  readonly ctx: TraitContext;
  readonly format: ReturnType<typeof createGoogleGenAIFormat>;
  readonly resolveClient: (request: LlmClientContext) => GenAIClient;
  readonly signal: AbortSignal;
  readonly classifyError?: (error: unknown) => LlmRemoteErrorMessage | undefined;
  readonly onEvent?: (event: LlmRequestEvent) => void;
  readonly stream: boolean;
}

async function executeGoogleGenAIRequest(
  request: GoogleGenAIRequestParams,
  transport: GoogleGenAITransport,
): Promise<void> {
  const { connection, ctx, format, resolveClient, signal, classifyError, onEvent, stream: streaming } =
    transport;
  const client = resolveClient({
    model: ctx.model,
    headers: mergeRequestHeaders(
      mergeRequestHeaders(connection?.defaultHeaders?.(ctx), ctx.model.defaultHeaders),
      request.headers,
    ),
  });
  onEvent?.({ type: 'llm.sent' });
  const models = client.models as unknown as {
    generateContentStream(
      params: GenerateContentParameters,
    ): Promise<AsyncIterable<Record<string, unknown>>>;
    generateContent(params: GenerateContentParameters): Promise<Record<string, unknown>>;
  };
  const streamParams: GenerateContentParameters = {
    ...request.params,
    config: { ...request.params.config, abortSignal: signal },
  };
  const stream = streaming
    ? await Promise.race([models.generateContentStream(streamParams), abortPromise(signal)])
    : undefined;
  const singleResponse = streaming
    ? undefined
    : await Promise.race([models.generateContent(streamParams), abortPromise(signal)]);
  const parse = format.createStreamParser();
  let messageId: string | undefined;
  let failed = false;
  const sink: StreamParseSink = {
    onDelta: (part) => onEvent?.({ type: 'llm.streaming.part', part }),
    onFinish: (finish) => onEvent?.({ type: 'llm.streaming.finish', finish }),
    onMessageId: (id) => {
      if (id === messageId) return;
      messageId = id;
      onEvent?.({ type: 'llm.streaming.message_id', messageId: id });
    },
    onUsage: (usage) => onEvent?.({ type: 'llm.streaming.usage', usage }),
    onError: (message) => {
      failed = true;
      onEvent?.({ type: 'llm.failed.remote', error: message });
    },
  };
  try {
    if (stream !== undefined) {
      for await (const chunk of stream) {
        if (signal.aborted) {
          throw createAbortException();
        }
        parse(chunk, sink);
        if (failed) {
          return;
        }
      }
    } else if (singleResponse !== undefined) {
      if (signal.aborted) {
        throw createAbortException();
      }
      parse(singleResponse, sink);
    }
  } catch (error) {
    onEvent?.({
      type: 'llm.failed.remote',
      error: convertGoogleGenAIError(error, (e) => classifyError?.(e), 'stream'),
    });
    return;
  }
  onEvent?.({ type: 'llm.done' });
}

export function createGoogleGenAIRequester(options?: GoogleGenAIRequesterOptions): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const format = createGoogleGenAIFormat();
  const vertexai = options?.vertexai === true;
  const resolveClient =
    options?.clientFactory ??
    ((request: LlmClientContext) =>
      createClient(request.model, request.headers, vertexai || request.model.vertexai === true));
  return {
    async generate(
      config: LlmRequestConfig,
      content: LlmRequestContent,
      control: LlmRequestControl,
    ): Promise<void> {
      const model = resolveModelConnection(config.model, connection);
      const { tools = [] } = config;
      const { messages } = content;
      const { signal } = control;
      const onEvent = createThinkingTagEventHandler(control, config.responseFormat);
      const ctx: TraitContext = { model };
      let request: GoogleGenAIRequestParams;
      try {
        request = prepareGoogleGenAIRequest(
          {
            ...config,
            model,
            messages,
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          { trait },
        );
      } catch (error) {
        onEvent?.({ type: 'llm.failed.syntax', error: toLlmSyntaxErrorMessage(error) });
        return;
      }
      try {
        await executeGoogleGenAIRequest(request, {
          connection,
          ctx,
          format,
          resolveClient,
          signal,
          classifyError,
          onEvent,
          stream: config.stream !== false,
        });
      } catch (error) {
        onEvent?.({
          type: 'llm.failed.remote',
          error: convertGoogleGenAIError(error, (e) => classifyError?.(e)),
        });
      }
    },
  };
}

export function createGoogleGenAIBase(
  options?: Pick<GoogleGenAIRequesterOptions, 'clientFactory' | 'vertexai'>,
): ProtocolBase<GoogleGenAITrait> {
  return {
    capability: getGoogleGenAIModelCapability,
    createRequester: (requesterOptions) =>
      createGoogleGenAIRequester({ ...options, ...requesterOptions }),
  };
}

export const googleGenAIBase: ProtocolBase<GoogleGenAITrait> = createGoogleGenAIBase();
