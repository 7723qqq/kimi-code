import OpenAI from 'openai';
import { assign, shake } from 'radashi';

import {
  createOpenAIResponsesBetaProtocol,
  openAIResponsesProtocol,
  type OpenAIResponsesBetaOptions,
  type OpenAIResponsesNativeMessage,
  type OpenAIResponsesOptions,
  type OpenAIResponsesParams,
  type OpenAIResponsesRawChunk,
  type OpenAIResponsesRequest,
} from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/index';
import { toLlmSyntaxErrorMessage as coreToLlmSyntaxErrorMessage } from '@moonshot-ai/core/llm/protocol/errors';
import type { ToolDescription as CoreToolDescription } from '@moonshot-ai/core/llm/message';
import type { LlmModule } from '@moonshot-ai/core/llm/protocol/protocol';
import type { LlmModelSpec } from '@moonshot-ai/core/llm/request';

import { isUnknownCapability } from '#/llm/capability';
import { isAbortError, toLlmErrorMessage, type LlmRemoteErrorMessage } from '#/llm/errors';
import type { LlmModel } from '#/llm/model';
import type { StreamedMessagePart } from '#/llm/message';
import type { ProtocolBase, ProtocolRequesterOptions, TraitContext } from '#/llm/protocol/base';
import { resolveModelConnection } from '#/llm/protocol/connection';
import { resolveMaxCompletionCap, type FormatRequestInput } from '#/llm/protocol/format';
import { applyThinking } from '#/llm/protocol/thinking';
import {
  mergeRequestHeaders,
  type LlmRequestConfig,
  type LlmRequestContent,
  type LlmRequestControl,
  type LlmRequester,
  type LlmRequesterOptions,
  type ToolCallIdPolicy,
} from '#/llm/requester/requester';
import { createThinkingTagEventHandler } from '#/llm/requester/thinking-tags';
import { getLlmDispatcher } from '#/llm/requester/timeout';
import { SyntaxRequestFormatError, toLlmSyntaxErrorMessage } from '#/llm/syntax-errors';
import { encodeReasoningEffortFallback, thinkingMetadataOf } from '#/llm/thinking';
import type { LlmLogger } from '#/log/log';

import { normalizeToolCallIdsForProvider, sanitizeOpenAIResponsesCallId } from '../tool-call-id';
import { getOpenAIResponsesModelCapability } from './capability';
import type { OpenAIResponsesTrait } from './trait';
import type { OpenAIResponsesRawUsage } from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/contract';
import { parseUsage as parseOpenAIResponsesUsage } from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/decode';
export interface OpenAIResponsesRequestParams {
  readonly params: OpenAIResponsesRequest['params'];
}

const OPENAI_RESPONSES_TOOL_CALL_ID_POLICY: ToolCallIdPolicy = {
  normalize: (id) => sanitizeOpenAIResponsesCallId(id, 64),
  maxLength: 64,
};

export interface OpenAIResponsesRequesterOptions
  extends ProtocolRequesterOptions<OpenAIResponsesTrait>, LlmRequesterOptions<OpenAI> {
  readonly log?: LlmLogger;
  readonly beta?: OpenAIResponsesBetaOptions;
}

export interface OpenAIResponsesRequestPreparationOptions {
  readonly trait?: OpenAIResponsesTrait;
  readonly beta?: OpenAIResponsesBetaOptions;
}

interface OpenAIResponsesBuildOptions {
  readonly trait?: OpenAIResponsesTrait;
  readonly dispatcher?: unknown;
  readonly beta?: OpenAIResponsesBetaOptions;
}

interface BuiltResponsesRequest {
  readonly protocol: typeof openAIResponsesProtocol;
  readonly module: LlmModule<OpenAIResponsesOptions>;
  readonly params: Record<string, unknown>;
}

function coreCapabilityOf(model: LlmModel): LlmModelSpec['capability'] {
  if (isUnknownCapability(model.capability)) return { thinking: undefined };
  return {
    image_in: model.capability.image_in,
    video_in: model.capability.video_in,
    audio_in: model.capability.audio_in,
    thinking: model.capability.thinking,
    tool_use: model.capability.tool_use,
    pdf_in: model.capability.pdf_in,
    dynamically_loaded_tools: model.capability.dynamically_loaded_tools,
  };
}

function buildOpenAIResponsesRequest(
  input: FormatRequestInput,
  options: OpenAIResponsesBuildOptions,
): BuiltResponsesRequest {
  const trait = options.trait;
  const model = input.model;
  const ctx: TraitContext = { model };
  const strict = trait?.strictThinkingValidation === true;

  if (input.thinking !== undefined && trait?.thinking === undefined && strict) {
    encodeReasoningEffortFallback(input.thinking, model, true);
  }

  const requested = input.maxCompletionTokens;
  const cap =
    requested !== undefined && requested <= 0
      ? undefined
      : (resolveMaxCompletionCap(input) ?? trait?.completionTokensWhenUnset?.(input));

  const extras: Record<string, unknown> = { ...input.extraParams?.responses };

  const spec: LlmModelSpec = {
    provider: model.provider,
    name: model.model,
    capability: coreCapabilityOf(model),
    thinking: thinkingMetadataOf(model),
    maxContextSize: model.maxContextSize,
    maxInputSize: model.maxInputSize,
  };
  const moduleOptions: OpenAIResponsesOptions = {
    toolMessageConversion: input.toolMessageConversion ?? trait?.toolMessageConversion,
    beta: options.beta,
  };
  const module: LlmModule<OpenAIResponsesOptions> = {
    model: {
      spec,
      cacheKey: input.cacheKey,
      thinking: input.thinking,
      responseFormat: input.responseFormat,
      maxOutputTokens: cap,
      sampling: undefined,
    },
    profile: {
      systemPrompt: input.systemPrompt,
      tools: input.tools,
    },
    content: {
      messages: input.messages,
      usedTokens: input.usedContextTokens,
    },
    options: moduleOptions,
  };

  const dispatcher = options.dispatcher;
  const thinkingTrait = trait?.thinking;
  const baseProtocol =
    options.beta?.enabled === true
      ? createOpenAIResponsesBetaProtocol(options.beta)
      : openAIResponsesProtocol;
  const protocol = baseProtocol.with({
    ...(thinkingTrait !== undefined
      ? {
          thinking: (thinking: FormatRequestInput['thinking']) => {
            if (thinking === undefined) return;
            const applied = applyThinking({}, thinking, thinkingTrait, ctx);
            return applied.kwargs;
          },
        }
      : {}),
    ...(trait?.encodeCacheKey !== undefined
      ? {
          cacheKey: (key: string) =>
            (trait.encodeCacheKey?.(key, ctx) ?? { prompt_cache_key: key }) as Partial<OpenAIResponsesParams>,
        }
      : {}),
    ...(trait?.encodeMaxCompletionTokens !== undefined
      ? {
          maxOutputTokens: (value: number, modelSpec: LlmModelSpec) =>
            (trait.encodeMaxCompletionTokens?.(value, ctx) ??
              openAIResponsesProtocol.maxOutputTokens(value, modelSpec)) as Partial<OpenAIResponsesParams>,
        }
      : {}),
    ...(trait?.convertTool !== undefined
      ? {
          tool: (tool: CoreToolDescription) =>
            trait.convertTool?.(tool as never, ctx) ?? openAIResponsesProtocol.tool(tool),
        }
      : {}),
    ...(Object.keys(extras).length > 0 || trait?.buildParams !== undefined
      ? {
          finalize: (native: {
            readonly system: string | undefined;
            readonly messages: readonly OpenAIResponsesNativeMessage[];
            readonly tools: readonly Record<string, unknown>[];
            readonly params: OpenAIResponsesParams;
          }) => {
            const merged = shake(
              assign({ ...(native.params as Record<string, unknown>) }, extras),
            );
            const params = (trait?.buildParams?.(merged, ctx) ?? merged) as OpenAIResponsesParams;
            return { ...native, params };
          },
        }
      : {}),
    ...(dispatcher !== undefined
      ? {
          client: (endpoint: {
            readonly baseUrl?: string;
            readonly apiKey?: string;
            readonly headers?: Record<string, string>;
          }) =>
            new OpenAI({
              apiKey: endpoint.apiKey ?? 'unused',
              baseURL: endpoint.baseUrl,
              defaultHeaders: endpoint.headers,
              maxRetries: 0,
              fetchOptions: { dispatcher } as never,
            }),
        }
      : {}),
  });

  const encoded = protocol.encode(module);
  const params = { ...(encoded.params as Record<string, unknown>) };
  if (trait?.mergeHistory !== undefined) {
    params['input'] =
      trait.mergeHistory(params['input'] as never, ctx) ?? params['input'];
  }
  return { protocol, module, params };
}

function syntaxErrorOf(error: unknown): ReturnType<typeof toLlmSyntaxErrorMessage> {
  if (error instanceof SyntaxRequestFormatError) {
    return toLlmSyntaxErrorMessage(error);
  }
  return coreToLlmSyntaxErrorMessage(error) as unknown as ReturnType<
    typeof toLlmSyntaxErrorMessage
  >;
}

export function prepareOpenAIResponsesRequest(
  input: FormatRequestInput,
  options?: OpenAIResponsesRequestPreparationOptions,
): OpenAIResponsesRequestParams {
  const built = buildOpenAIResponsesRequest(input, { trait: options?.trait, beta: options?.beta });
  return { params: built.params as unknown as OpenAIResponsesRequestParams['params'] };
}

export function createOpenAIResponsesRequester(
  options?: OpenAIResponsesRequesterOptions,
): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const clientFactory = options?.clientFactory;
  const betaOption = options?.beta;
  return {
    async generate(
      config: LlmRequestConfig,
      content: LlmRequestContent,
      control: LlmRequestControl,
    ): Promise<void> {
      const model = resolveModelConnection(config.model, connection);
      const tools = config.tools ?? [];
      const { signal } = control;
      const onEvent = createThinkingTagEventHandler(control, config.responseFormat);
      const ctx: TraitContext = { model };
      const policy = trait?.toolCallIdPolicy ?? OPENAI_RESPONSES_TOOL_CALL_ID_POLICY;
      const messages = normalizeToolCallIdsForProvider(content.messages, policy);
      const effectiveBeta: OpenAIResponsesBetaOptions | undefined =
        betaOption?.enabled === true
          ? {
              ...betaOption,
              onPoll: () => {
                control.onBufferedPart?.();
                betaOption.onPoll?.();
              },
            }
          : betaOption;
      let built: BuiltResponsesRequest;
      try {
        built = buildOpenAIResponsesRequest(
          {
            ...config,
            model,
            messages: messages as never,
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          { trait, dispatcher: getLlmDispatcher(), beta: effectiveBeta },
        );
      } catch (error) {
        onEvent?.({ type: 'llm.failed.syntax', error: syntaxErrorOf(error) });
        return;
      }

      const headers = mergeRequestHeaders(
        connection?.defaultHeaders?.(ctx),
        model.defaultHeaders,
      );
      const client =
        clientFactory !== undefined
          ? clientFactory({ model, headers })
          : built.protocol.client(
              { baseUrl: model.baseUrl, apiKey: model.apiKey, headers },
              built.module.options,
            );
      onEvent?.({ type: 'llm.sent' });

      let failed = false;
      let lastMessageId: string | undefined;
      let hookedUsage: OpenAIResponsesRawUsage | null = null;
      let hookedConsumed = false;
      const sink = {
        onDelta: (part: StreamedMessagePart) =>
          onEvent?.({ type: 'llm.streaming.part', part: part as never }),
        onFinish: (finish: never) => onEvent?.({ type: 'llm.streaming.finish', finish }),
        onMessageId: (id: string) => {
          if (id === lastMessageId) return;
          lastMessageId = id;
          onEvent?.({ type: 'llm.streaming.message_id', messageId: id });
        },
        onUsage: (usage: { readonly inputCacheRead?: number }) => {
          if (trait?.extractUsage !== undefined && !hookedConsumed && hookedUsage !== null) {
            hookedConsumed = true;
            const resolved = parseOpenAIResponsesUsage(hookedUsage);
            onEvent?.({
              type: 'llm.streaming.usage',
              usage: { ...resolved, inputCacheRead: resolved?.inputCacheRead ?? 0 } as never,
            });
            return;
          }
          onEvent?.({
            type: 'llm.streaming.usage',
            usage: { ...usage, inputCacheRead: usage.inputCacheRead ?? 0 } as never,
          });
        },
        onError: (message: LlmRemoteErrorMessage) => {
          failed = true;
          onEvent?.({ type: 'llm.failed.remote', error: message });
        },
        onToolCallEnd: () => {
          return;
        },
      };

      const streaming = config.stream !== false;
      let streamStarted = false;
      try {
        const decoder = built.protocol.decoder(built.module, sink);
        let chunks: AsyncIterable<OpenAIResponsesRawChunk>;
        if (streaming) {
          const reply = await built.protocol.sendStream(
            client,
            { params: built.params as never },
            signal,
          );
          onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers ?? {} });
          streamStarted = true;
          chunks = reply.body;
        } else {
          const reply = await built.protocol.send(
            client,
            { params: built.params as never },
            signal,
          );
          onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers ?? {} });
          chunks = built.protocol.replay(
            reply.body,
          ) as unknown as AsyncIterable<OpenAIResponsesRawChunk>;
        }
        for await (const chunk of chunks) {
          if (trait?.extractUsage !== undefined) {
            hookedUsage = trait.extractUsage(chunk) ?? null;
            hookedConsumed = false;
          }
          decoder.push(chunk);
          if (failed) {
            return;
          }
        }
        decoder.end();
      } catch (error) {
        onEvent?.({
          type: 'llm.failed.remote',
          error: remoteErrorOf(error, streamStarted, classifyError, built.protocol.decodeError),
        });
        return;
      }
      onEvent?.({ type: 'llm.done' });
    },
  };
}

function remoteErrorOf(
  error: unknown,
  streamStarted: boolean,
  classifyError:
    | ((error: unknown) => LlmRemoteErrorMessage | undefined)
    | undefined,
  decodeError: (error: unknown, source?: 'stream') => LlmRemoteErrorMessage,
): LlmRemoteErrorMessage {
  if (isAbortError(error)) {
    return toLlmErrorMessage(error);
  }
  const classified = classifyError?.(error);
  if (classified !== undefined) return classified;
  return decodeError(
    error,
    streamStarted ? 'stream' : undefined,
  ) as unknown as LlmRemoteErrorMessage;
}

export function createOpenAIResponsesBetaBase(
  beta?: OpenAIResponsesBetaOptions,
): ProtocolBase<OpenAIResponsesTrait> {
  const effectiveBeta: OpenAIResponsesBetaOptions = { enabled: true, ...beta };
  return {
    capability: getOpenAIResponsesModelCapability,
    createRequester: (options) =>
      createOpenAIResponsesRequester({ ...options, beta: effectiveBeta }),
  };
}

export const openAIResponsesBase: ProtocolBase<OpenAIResponsesTrait> = {
  capability: getOpenAIResponsesModelCapability,
  createRequester: createOpenAIResponsesRequester,
};

export const openAIResponsesBetaBase: ProtocolBase<OpenAIResponsesTrait> =
  createOpenAIResponsesBetaBase();
