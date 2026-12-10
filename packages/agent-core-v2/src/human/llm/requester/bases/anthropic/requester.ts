import Anthropic from '@anthropic-ai/sdk';
import { shake } from 'radashi';

import {
  anthropicProtocol,
  buildDefaultHeaders,
  type AnthropicNativeMessage,
  type AnthropicOptions,
  type AnthropicParams,
  type AnthropicRequest,
} from '@moonshot-ai/core/llm/builtin/protocol/anthropic/index';
import { resolveDefaultMaxTokens } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/legalize';
import type {
  Message as CoreMessage,
  ToolDescription as CoreToolDescription,
} from '@moonshot-ai/core/llm/message';
import { toLlmSyntaxErrorMessage as coreToLlmSyntaxErrorMessage } from '@moonshot-ai/core/llm/protocol/errors';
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
import { ThinkingConfigError, thinkingMetadataOf } from '#/llm/thinking';

import { normalizeToolCallIdsForProvider, sanitizeToolCallId } from '../tool-call-id';
import { getAnthropicModelCapability } from './capability';
import type { AnthropicWireMessage } from './contract';
import type { AnthropicRequestParams } from './format';
import { isAnthropicWireMessageEmpty } from './lower';
import type { AnthropicTrait } from './trait';

const ANTHROPIC_TOOL_CALL_ID_POLICY: ToolCallIdPolicy = {
  normalize: (id) => sanitizeToolCallId(id, 64),
  maxLength: 64,
};

export interface AnthropicRequesterOptions
  extends ProtocolRequesterOptions<AnthropicTrait>, LlmRequesterOptions<Anthropic> {
  readonly betaApi?: boolean;
}

export interface AnthropicRequestPreparationOptions {
  readonly trait?: AnthropicTrait;
  readonly betaApi?: boolean;
}

const MIN_ANTHROPIC_THINKING_BUDGET = 1024;

function clampThinkingBudget(
  kwargs: Record<string, unknown>,
  finalCap: number,
  model: string,
): void {
  const thinking = kwargs['thinking'];
  if (thinking === null || typeof thinking !== 'object') return;
  const budget = (thinking as Record<string, unknown>)['budget_tokens'];
  if (typeof budget !== 'number' || budget < finalCap) return;
  if (finalCap <= MIN_ANTHROPIC_THINKING_BUDGET) {
    throw new ThinkingConfigError(
      'budget-exceeds-cap',
      `Thinking budget for '${model}' needs at least ${MIN_ANTHROPIC_THINKING_BUDGET} tokens but max_tokens is ${finalCap}. Raise maxCompletionTokens or lower the thinking effort.`,
    );
  }
  const clamped = Math.max(MIN_ANTHROPIC_THINKING_BUDGET, finalCap - 1);
  (thinking as Record<string, unknown>)['budget_tokens'] = clamped;
}

interface AnthropicBuildOptions {
  readonly trait?: AnthropicTrait;
  readonly betaApi?: boolean;
  readonly dispatcher?: unknown;
}

interface BuiltAnthropicRequest {
  readonly protocol: typeof anthropicProtocol;
  readonly module: LlmModule<AnthropicOptions>;
  readonly request: AnthropicRequest;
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

function buildAnthropicRequest(
  input: FormatRequestInput,
  options: AnthropicBuildOptions,
): BuiltAnthropicRequest {
  const trait = options.trait;
  const model = input.model;
  const ctx: TraitContext = { model };

  const cap = resolveMaxCompletionCap(input);
  const finalCap = resolveDefaultMaxTokens(model.model, cap);

  const extras: Record<string, unknown> = { ...input.extraParams?.anthropic };

  const spec: LlmModelSpec = {
    provider: model.provider,
    name: model.model,
    capability: coreCapabilityOf(model),
    thinking: thinkingMetadataOf(model),
    maxContextSize: model.maxContextSize,
    maxInputSize: model.maxInputSize,
  };
  const moduleOptions: AnthropicOptions = {
    betaApi:
      options.betaApi === true || model.betaApi === true ? true : undefined,
    acceptedImageMimes: trait?.acceptedImageMimes?.(ctx),
  };
  const module: LlmModule<AnthropicOptions> = {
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
  const protocol = anthropicProtocol.with({
    thinking: (thinking, mod) => {
      if (thinking === undefined) return undefined;
      const applied = applyThinking({}, thinking, trait?.thinking, ctx, (t) =>
        (anthropicProtocol.thinking(t, mod) ?? {}) as Record<string, unknown>,
      );
      clampThinkingBudget(applied.kwargs, finalCap, model.model);
      return applied.kwargs as Partial<AnthropicParams>;
    },
    ...(trait?.encodeMaxCompletionTokens !== undefined
      ? {
          maxOutputTokens: (value: number, modelSpec: LlmModelSpec) =>
            (trait.encodeMaxCompletionTokens?.(finalCap, ctx) ??
              anthropicProtocol.maxOutputTokens(value, modelSpec)) as Partial<AnthropicParams>,
        }
      : {}),
    ...(trait?.convertTool !== undefined
      ? {
          tool: (tool: CoreToolDescription) =>
            trait.convertTool?.(tool as never, ctx) ?? anthropicProtocol.tool(tool),
        }
      : {}),
    ...(trait?.convertMessage !== undefined || trait?.mergeHistory !== undefined
      ? {
          message: (message: CoreMessage, mod: LlmModule<AnthropicOptions>) => {
            const converted = anthropicProtocol.message(message, mod);
            const out: AnthropicNativeMessage[] = [];
            for (const item of converted) {
              if (trait?.convertMessage === undefined) {
                out.push(item);
                continue;
              }
              const hooked = trait.convertMessage(
                message as never,
                item as unknown as AnthropicWireMessage,
                ctx,
              );
              if (hooked === null) continue;
              const msg = hooked as unknown as AnthropicNativeMessage;
              if (isAnthropicWireMessageEmpty(msg as unknown as AnthropicWireMessage)) continue;
              out.push(msg);
            }
            return out;
          },
          ...(trait.mergeHistory !== undefined
            ? {
                mergeTurns: [
                  {
                    name: 'traitMergeHistory',
                    rewrite: (items: readonly AnthropicNativeMessage[]) => {
                      const merged = trait.mergeHistory!(
                        items as unknown as AnthropicWireMessage[],
                        ctx,
                      );
                      return merged === undefined
                        ? null
                        : {
                            consumed: items.length,
                            replacement: merged as unknown as AnthropicNativeMessage[],
                          };
                    },
                  },
                ],
              }
            : {}),
        }
      : {}),
    ...(Object.keys(extras).length > 0 || trait?.buildParams !== undefined
      ? {
          finalize: (native: {
            readonly system: string | undefined;
            readonly messages: readonly AnthropicNativeMessage[];
            readonly tools: readonly Record<string, unknown>[];
            readonly params: AnthropicParams;
          }, mod: LlmModule<AnthropicOptions>) => {
            const kept =
              anthropicProtocol.finalize !== undefined
                ? anthropicProtocol.finalize(native as never, mod)
                : native;
            const merged = shake({
              ...(kept.params as Record<string, unknown>),
              ...extras,
            });
            const params = (trait?.buildParams?.(merged, ctx) ?? merged) as AnthropicParams;
            return { ...kept, params };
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
            new Anthropic({
              apiKey: endpoint.apiKey ?? 'unused',
              authToken: null,
              baseURL: endpoint.baseUrl ?? null,
              defaultHeaders: buildDefaultHeaders(endpoint.headers, endpoint.apiKey),
              maxRetries: 0,
              fetchOptions: { dispatcher } as never,
            }),
        }
      : {}),
  });

  const encoded = protocol.encode(module);
  const params = { ...(encoded.params as unknown as Record<string, unknown>) };
  const request: AnthropicRequest = encoded;
  return { protocol, module, request, params };
}

function syntaxErrorOf(error: unknown): ReturnType<typeof toLlmSyntaxErrorMessage> {
  if (error instanceof SyntaxRequestFormatError) {
    return toLlmSyntaxErrorMessage(error);
  }
  return coreToLlmSyntaxErrorMessage(error) as unknown as ReturnType<
    typeof toLlmSyntaxErrorMessage
  >;
}

export function prepareAnthropicRequest(
  input: FormatRequestInput,
  options?: AnthropicRequestPreparationOptions,
): AnthropicRequestParams {
  const built = buildAnthropicRequest(input, {
    trait: options?.trait,
    betaApi: options?.betaApi,
  });
  return {
    params: built.params as unknown as AnthropicRequestParams['params'],
    betas: built.request.betas,
    useBetaApi: built.request.useBetaApi,
  };
}

export function createAnthropicRequester(options?: AnthropicRequesterOptions): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const clientFactory = options?.clientFactory;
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
      const policy = trait?.toolCallIdPolicy ?? ANTHROPIC_TOOL_CALL_ID_POLICY;
      const messages = normalizeToolCallIdsForProvider(content.messages, policy);
      let built: BuiltAnthropicRequest;
      try {
        built = buildAnthropicRequest(
          {
            ...config,
            model,
            messages: messages as never,
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          { trait, betaApi: options?.betaApi, dispatcher: getLlmDispatcher() },
        );
      } catch (error) {
        onEvent?.({ type: 'llm.failed.syntax', error: syntaxErrorOf(error) });
        return;
      }

      const headers = mergeRequestHeaders(
        mergeRequestHeaders(connection?.defaultHeaders?.(ctx), model.defaultHeaders),
        undefined,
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
      const sink = {
        onDelta: (part: StreamedMessagePart) =>
          onEvent?.({ type: 'llm.streaming.part', part: part as never }),
        onFinish: (finish: never) => onEvent?.({ type: 'llm.streaming.finish', finish }),
        onMessageId: (id: string) =>
          onEvent?.({ type: 'llm.streaming.message_id', messageId: id }),
        onUsage: (usage: never) => onEvent?.({ type: 'llm.streaming.usage', usage }),
        onError: (message: LlmRemoteErrorMessage) => {
          failed = true;
          onEvent?.({ type: 'llm.failed.remote', error: message });
        },
        onToolCallEnd: () => undefined,
      };

      const streaming = config.stream !== false;
      let streamStarted = false;
      try {
        const decoder = built.protocol.decoder(built.module, sink);
        if (streaming) {
          const reply = await built.protocol.sendStream(client, built.request, signal);
          onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers ?? {} });
          streamStarted = true;
          for await (const chunk of reply.body) {
            decoder.push(chunk);
            if (failed) {
              return;
            }
          }
        } else {
          const reply = await built.protocol.send(client, built.request, signal);
          onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers ?? {} });
          for (const chunk of built.protocol.replay(reply.body)) {
            decoder.push(chunk);
            if (failed) {
              return;
            }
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

export function createAnthropicBase(
  options?: { readonly betaApi?: boolean } & LlmRequesterOptions<Anthropic>,
): ProtocolBase<AnthropicTrait> {
  return {
    capability: getAnthropicModelCapability,
    createRequester: (requesterOptions) =>
      createAnthropicRequester({ ...options, ...requesterOptions }),
  };
}

export const anthropicBase: ProtocolBase<AnthropicTrait> = createAnthropicBase();

export const anthropicBetaBase: ProtocolBase<AnthropicTrait> = createAnthropicBase({
  betaApi: true,
});
