import OpenAI from 'openai';
import { assign, shake } from 'radashi';

import {
  lowerMessage as coreLowerMessage,
  OPENAI_REASONING_KEYS,
  openAIProtocol,
  resolveOpenAIReasoningKey,
  type OpenAINativeMessage,
  type OpenAIOptions,
  type OpenAIParams,
  type OpenAIRawChunk as CoreRawChunk,
} from '@moonshot-ai/core/llm/builtin/protocol/openai/index';
import {
  fullReasoningEchoRequired,
  ignoredSamplingParamsForModel,
  resolveModelFamily,
} from '@moonshot-ai/core/llm/modelFamily';
import { toLlmSyntaxErrorMessage as coreToLlmSyntaxErrorMessage } from '@moonshot-ai/core/llm/protocol/errors';
import type {
  Message as CoreMessage,
  ToolDescription as CoreToolDescription,
} from '@moonshot-ai/core/llm/message';
import type { LlmModule } from '@moonshot-ai/core/llm/protocol/protocol';
import type { LlmModelSpec } from '@moonshot-ai/core/llm/request';

import { isUnknownCapability } from '#/llm/capability';
import { isAbortError, toLlmErrorMessage, type LlmRemoteErrorMessage } from '#/llm/errors';
import { modelKey, type LlmModel } from '#/llm/model';
import type { StreamedMessagePart, ToolDescription } from '#/llm/message';
import type { ProtocolBase, ProtocolRequesterOptions, TraitContext } from '#/llm/protocol/base';
import { resolveModelConnection } from '#/llm/protocol/connection';
import {
  remainingContextTokens,
  resolveMaxCompletionCap,
  type FormatRequestInput,
} from '#/llm/protocol/format';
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
import {
  encodeReasoningEffortFallback,
  resolveThinkingEffortForModel,
  thinkingMetadataOf,
  type ThinkingEffort,
} from '#/llm/thinking';
import type { LlmLogger } from '#/log/log';
import { maxOutputDefaultsForModel, type FamilyMaxOutputDefaults } from '#/llm/modelFamily';

import { normalizeToolCallIdsForProvider, sanitizeToolCallId } from '../tool-call-id';
import { getOpenAILegacyModelCapability } from './capability';
import type {
  OpenAIRawChunk,
  OpenAIWireMessage,
} from '@moonshot-ai/core/llm/builtin/protocol/openai/contract';

import { parseOpenAIUsage } from '@moonshot-ai/core/llm/builtin/protocol/openai/usage';

import type { OpenAITrait } from './trait';

const DEFAULT_REASONING_KEY = OPENAI_REASONING_KEYS[0] ?? 'reasoning_content';

const OPENAI_CHAT_TOOL_CALL_ID_POLICY: ToolCallIdPolicy = {
  normalize: (id) => sanitizeToolCallId(id, 64),
  maxLength: 64,
};

const SAMPLING_WIRE_NAMES = {
  temperature: 'temperature',
  topP: 'top_p',
  topK: 'top_k',
  stop: 'stop',
  seed: 'seed',
  presencePenalty: 'presence_penalty',
  frequencyPenalty: 'frequency_penalty',
} as const;

export interface OpenAIRequesterOptions
  extends ProtocolRequesterOptions<OpenAITrait>, LlmRequesterOptions<OpenAI> {
  readonly log?: LlmLogger;
}

export interface OpenAIRequestPreparationOptions {
  readonly trait?: OpenAITrait;
  readonly reasoningKey?: string;
}

export interface OpenAIRequestParams {
  readonly params: OpenAI.Chat.ChatCompletionCreateParamsStreaming;
  readonly headers?: Record<string, string>;
}

function outputTierForEffort(defaults: FamilyMaxOutputDefaults, effort: ThinkingEffort): number {
  if (effort === 'off') return defaults.nonThinking;
  if (effort === 'max') return defaults.thinkingMaxEffort;
  return defaults.thinking;
}

function familyDefaultCap(input: FormatRequestInput, strict: boolean): number | undefined {
  const defaults = maxOutputDefaultsForModel(input.model.model);
  if (defaults === undefined) return undefined;
  const effort = resolveThinkingEffortForModel(
    input.thinking?.effort,
    undefined,
    input.model,
    strict,
  );
  const tier = outputTierForEffort(defaults, effort);
  const remaining = remainingContextTokens(input);
  if (remaining === undefined) return tier;
  return remaining > 0 ? Math.min(tier, remaining) : undefined;
}

function firstUserText(messages: FormatRequestInput['messages']): string {
  for (const message of messages) {
    if (message.role !== 'user') continue;
    const text = message.content.map((part) => (part.type === 'text' ? part.text : '')).join('');
    if (text.length > 0) return text;
  }
  return '';
}

function deriveDeterminismSeed(model: string, messages: FormatRequestInput['messages']): number {
  const source = `${model}${firstUserText(messages)}`;
  let hash = 2166136261;
  for (let index = 0; index < source.length; index += 1) {
    hash ^= source.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

interface OpenAIBuildOptions {
  readonly trait?: OpenAITrait;
  readonly explicitReasoningKey?: string;
  readonly detectedReasoningKey?: () => string | undefined;
  readonly onReasoningKey?: (key: string) => void;
  readonly dispatcher?: unknown;
  readonly log?: LlmLogger;
}

interface BuiltOpenAIRequest {
  readonly protocol: typeof openAIProtocol;
  readonly module: LlmModule<OpenAIOptions>;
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

function buildOpenAIRequest(
  input: FormatRequestInput,
  options: OpenAIBuildOptions,
): BuiltOpenAIRequest {
  const trait = options.trait;
  const model = input.model;
  const ctx: TraitContext = { model };
  const strict = trait?.strictThinkingValidation === true;

  const thinkingContribution: { preserveThinking?: boolean } = {};
  if (input.thinking !== undefined && trait?.thinking === undefined && strict) {
    encodeReasoningEffortFallback(input.thinking, model, true);
  }

  if (
    input.tools.length > 0 &&
    resolveModelFamily(model.model)?.id === 'deepseek' &&
    input.responseFormat !== undefined
  ) {
    throw new SyntaxRequestFormatError(
      `Model '${model.model}' does not support response_format together with tools`,
    );
  }

  const requested = input.maxCompletionTokens;
  const cap =
    requested !== undefined && requested <= 0
      ? undefined
      : (resolveMaxCompletionCap(input) ??
        trait?.completionTokensWhenUnset?.(input) ??
        familyDefaultCap(input, strict));

  const extras: Record<string, unknown> = { ...input.extraParams?.openai };
  if (input.determinism !== undefined && extras['seed'] === undefined) {
    extras['seed'] =
      input.determinism.seed ?? deriveDeterminismSeed(model.model, input.messages);
  }
  const effectiveThinkingEffort = resolveThinkingEffortForModel(
    input.thinking?.effort,
    undefined,
    model,
    strict,
  );
  if (effectiveThinkingEffort !== 'off' || input.thinking?.effort === undefined) {
    for (const wireName of [
      SAMPLING_WIRE_NAMES.temperature,
      SAMPLING_WIRE_NAMES.topP,
      SAMPLING_WIRE_NAMES.topK,
      SAMPLING_WIRE_NAMES.stop,
      SAMPLING_WIRE_NAMES.seed,
      SAMPLING_WIRE_NAMES.presencePenalty,
      SAMPLING_WIRE_NAMES.frequencyPenalty,
    ]) {
      if (wireName in extras && ignoredSamplingParamsForModel(model.model).includes(wireName)) {
        delete extras[wireName];
      }
    }
  }

  const spec: LlmModelSpec = {
    provider: model.provider,
    name: model.model,
    capability: coreCapabilityOf(model),
    thinking: thinkingMetadataOf(model),
    maxContextSize: model.maxContextSize,
    maxInputSize: model.maxInputSize,
  };
  const moduleOptions: OpenAIOptions = {
    echoFullReasoning: true,
    preserveThinking: false,
    reasoningKey: options.explicitReasoningKey ?? trait?.reasoningKey,
    detectedReasoningKey: options.detectedReasoningKey,
    onReasoningKey: options.onReasoningKey,
    toolMessageConversion: input.toolMessageConversion ?? trait?.toolMessageConversion,
  };
  const module: LlmModule<OpenAIOptions> = {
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
      tools: input.tools as unknown as CoreToolDescription[],
    },
    content: {
      messages: input.messages as unknown as CoreMessage[],
      usedTokens: input.usedContextTokens,
    },
    options: moduleOptions,
  };

  const dispatcher = options.dispatcher;
  const thinkingTrait = trait?.thinking;
  const protocol = openAIProtocol.with({
    ...(thinkingTrait !== undefined
      ? {
          thinking: (thinking: FormatRequestInput['thinking']) => {
            if (thinking === undefined) return;
            const applied = applyThinking({}, thinking, thinkingTrait, ctx);
            thinkingContribution.preserveThinking = applied.preserveThinking;
            return applied.kwargs;
          },
        }
      : {}),
    ...(trait?.encodeCacheKey !== undefined
      ? {
          cacheKey: (key: string) =>
            (trait.encodeCacheKey?.(key, ctx) ?? { prompt_cache_key: key }) as Partial<OpenAIParams>,
        }
      : {}),
    ...(trait?.encodeMaxCompletionTokens !== undefined
      ? {
          maxOutputTokens: (value: number, modelSpec: LlmModelSpec) =>
            (trait.encodeMaxCompletionTokens?.(value, ctx) ??
              openAIProtocol.maxOutputTokens(value, modelSpec)) as Partial<OpenAIParams>,
        }
      : {}),
    ...(trait?.convertTool !== undefined
      ? {
          tool: (tool: ToolDescription) =>
            trait.convertTool?.(tool as never, ctx) ?? openAIProtocol.tool(tool as never),
        }
      : {}),
    ...(trait?.convertMessage !== undefined || trait?.thinking !== undefined
      ? {
          message: (message: CoreMessage, mod: LlmModule<OpenAIOptions>) => {
            const converted = coreLowerMessage(message as never, {
              reasoningKey: resolveOpenAIReasoningKey(
                mod.content.messages,
                mod.options?.reasoningKey,
                mod.options?.detectedReasoningKey,
              ),
              preserveThinking:
                thinkingContribution.preserveThinking ?? mod.options?.preserveThinking ?? false,
              echoFullReasoning:
                mod.options?.echoFullReasoning === true &&
                fullReasoningEchoRequired(
                  mod.model.spec.name,
                  (mod.profile.tools?.length ?? 0) > 0,
                ),
              toolMessageConversion: mod.options?.toolMessageConversion,
              passthroughKey: mod.passthroughKey,
            });
            const first = converted[0];
            if (first === undefined) return converted;
            const hooked = trait.convertMessage?.(
              message as never,
              first as unknown as OpenAIWireMessage,
              ctx,
            );
            if (hooked === null) return [];
            const out = (hooked ?? first) as OpenAINativeMessage;
            if (
              message.role === 'system' &&
              message.content.length === 0 &&
              (message as { readonly tools?: readonly ToolDescription[] }).tools !== undefined &&
              ((message as { readonly tools?: readonly ToolDescription[] }).tools?.length ?? 0) > 0 &&
              out.role === 'system' &&
              out.content === '' &&
              !('tools' in out)
            ) {
              return [];
            }
            return [out];
          },
        }
      : {}),
    ...(Object.keys(extras).length > 0 || trait?.buildParams !== undefined
      ? {
          finalize: (native: {
            readonly system: string | undefined;
            readonly messages: readonly OpenAINativeMessage[];
            readonly tools: readonly Record<string, unknown>[];
            readonly params: OpenAIParams;
          }) => {
            const merged = shake(
              assign({ ...(native.params as Record<string, unknown>) }, extras),
            );
            const params = (trait?.buildParams?.(merged, ctx) ?? merged) as OpenAIParams;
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
    params['messages'] =
      trait.mergeHistory(params['messages'] as OpenAIWireMessage[], ctx) ?? params['messages'];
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

export function prepareOpenAIRequest(
  input: FormatRequestInput,
  options?: OpenAIRequestPreparationOptions,
): OpenAIRequestParams {
  const built = buildOpenAIRequest(input, {
    trait: options?.trait,
    explicitReasoningKey: options?.reasoningKey ?? DEFAULT_REASONING_KEY,
  });
  return {
    params: built.params as unknown as OpenAI.Chat.ChatCompletionCreateParamsStreaming,
  };
}

export function createOpenAIRequester(options?: OpenAIRequesterOptions): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const log = options?.log;
  const clientFactory = options?.clientFactory;
  const detectedByModel = new Map<string, string>();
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
      const policy = trait?.toolCallIdPolicy ?? OPENAI_CHAT_TOOL_CALL_ID_POLICY;
      const messages = normalizeToolCallIdsForProvider(content.messages, policy);
      const key = modelKey(model);
      let built: BuiltOpenAIRequest;
      try {
        built = buildOpenAIRequest(
          {
            ...config,
            model,
            messages,
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          {
            trait,
            detectedReasoningKey: () => detectedByModel.get(key),
            onReasoningKey: (detected) => {
              if (!detectedByModel.has(key)) detectedByModel.set(key, detected);
            },
            dispatcher: getLlmDispatcher(),
            log,
          },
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
      let hookedUsage: ReturnType<NonNullable<OpenAITrait['extractUsage']>> | undefined;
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
          if (trait?.extractUsage !== undefined && !hookedConsumed && hookedUsage !== undefined) {
            hookedConsumed = true;
            const resolved = parseOpenAIUsage(hookedUsage);
            onEvent?.({
              type: 'llm.streaming.usage',
              usage: {
                ...resolved,
                inputCacheRead: resolved?.inputCacheRead ?? 0,
              } as never,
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
        let chunks: AsyncIterable<CoreRawChunk>;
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
          chunks = built.protocol.replay(reply.body) as unknown as AsyncIterable<CoreRawChunk>;
        }
        for await (const chunk of chunks) {
          if (trait?.extractUsage !== undefined) {
            hookedUsage = trait.extractUsage(chunk as unknown as OpenAIRawChunk);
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

export const openAIBase: ProtocolBase<OpenAITrait> = {
  capability: getOpenAILegacyModelCapability,
  createRequester: createOpenAIRequester,
};

