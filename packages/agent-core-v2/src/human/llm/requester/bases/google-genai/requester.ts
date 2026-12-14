import type { GoogleGenAI } from '@google/genai';
import { assign, shake } from 'radashi';

import type { ToolDescription as CoreToolDescription } from '@moonshot-ai/core/llm/message';
import {
  googleGenAIProtocol,
  type GoogleGenAINativeMessage,
  type GoogleGenAIOptions,
  type GoogleGenAIParams,
  type GoogleGenAIRequest,
} from '@moonshot-ai/core/llm/builtin/protocol/google-genai/index';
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
} from '#/llm/requester/requester';
import { createThinkingTagEventHandler } from '#/llm/requester/thinking-tags';
import { SyntaxRequestFormatError, toLlmSyntaxErrorMessage } from '#/llm/syntax-errors';
import { thinkingMetadataOf } from '#/llm/thinking';

import { getGoogleGenAIModelCapability } from './capability';
import type { GoogleGenAITrait } from './trait';

export interface GoogleGenAIRequestParams {
  readonly params: GoogleGenAIRequest['params'];
}

export interface GoogleGenAIRequesterOptions
  extends ProtocolRequesterOptions<GoogleGenAITrait>,
    LlmRequesterOptions<GoogleGenAI> {
  readonly vertexai?: boolean;
}

export interface GoogleGenAIRequestPreparationOptions {
  readonly trait?: GoogleGenAITrait;
}

interface GoogleBuildOptions {
  readonly trait?: GoogleGenAITrait;
  readonly vertexai?: boolean;
}

interface BuiltGoogleRequest {
  readonly protocol: typeof googleGenAIProtocol;
  readonly module: LlmModule<GoogleGenAIOptions>;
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

function buildGoogleRequest(
  input: FormatRequestInput,
  options: GoogleBuildOptions,
): BuiltGoogleRequest {
  const trait = options.trait;
  const model = input.model;
  const ctx: TraitContext = { model };

  const cap = resolveMaxCompletionCap(input);

  const extras: Record<string, unknown> = { ...input.extraParams?.googleGenai };

  const spec: LlmModelSpec = {
    provider: model.provider,
    name: model.model,
    capability: coreCapabilityOf(model),
    thinking: thinkingMetadataOf(model),
    maxContextSize: model.maxContextSize,
    maxInputSize: model.maxInputSize,
  };
  const vertexai = options.vertexai === true || model.vertexai === true;
  const moduleOptions: GoogleGenAIOptions = {
    vertexai: vertexai ? true : undefined,
    project: model.vertexProject,
    location: model.vertexLocation,
  };
  const module: LlmModule<GoogleGenAIOptions> = {
    model: {
      spec,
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

  const thinkingTrait = trait?.thinking;
  const protocol = googleGenAIProtocol.with({
    ...(thinkingTrait !== undefined
      ? {
          thinking: (thinking: FormatRequestInput['thinking']) => {
            if (thinking === undefined) return;
            const applied = applyThinking({}, thinking, thinkingTrait, ctx);
            return applied.kwargs;
          },
        }
      : {}),
    ...(trait?.encodeMaxCompletionTokens !== undefined
      ? {
          maxOutputTokens: (value: number, modelSpec: LlmModelSpec) =>
            (trait.encodeMaxCompletionTokens?.(value, ctx) ??
              googleGenAIProtocol.maxOutputTokens(value, modelSpec)) as Partial<GoogleGenAIParams>,
        }
      : {}),
    ...(trait?.convertTool !== undefined
      ? {
          tool: (tool: CoreToolDescription) =>
            trait.convertTool?.(tool as never, ctx) ?? googleGenAIProtocol.tool(tool),
        }
      : {}),
    ...(Object.keys(extras).length > 0 || trait?.buildParams !== undefined
      ? {
          finalize: (native: {
            readonly system: string | undefined;
            readonly messages: readonly GoogleGenAINativeMessage[];
            readonly tools: readonly Record<string, unknown>[];
            readonly params: GoogleGenAIParams;
          }) => {
            const merged = shake(
              assign({ ...(native.params as Record<string, unknown>) }, extras),
            );
            const params = (trait?.buildParams?.(merged, ctx) ?? merged) as GoogleGenAIParams;
            return { ...native, params };
          },
        }
      : {}),
  });

  const encoded = protocol.encode(module);
  const params = { ...(encoded.params as unknown as Record<string, unknown>) };
  if (trait?.mergeHistory !== undefined) {
    params['contents'] =
      trait.mergeHistory(params['contents'] as never, ctx) ?? params['contents'];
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

export function prepareGoogleGenAIRequest(
  input: FormatRequestInput,
  options?: GoogleGenAIRequestPreparationOptions,
): GoogleGenAIRequestParams {
  const built = buildGoogleRequest(input, { trait: options?.trait });
  return { params: built.params as unknown as GoogleGenAIRequestParams['params'] };
}

export function createGoogleGenAIRequester(options?: GoogleGenAIRequesterOptions): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const clientFactory = options?.clientFactory;
  const vertexai = options?.vertexai === true;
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
      let built: BuiltGoogleRequest;
      try {
        built = buildGoogleRequest(
          {
            ...config,
            model,
            messages: content.messages,
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          { trait, vertexai },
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
      const sink = {
        onDelta: (part: StreamedMessagePart) =>
          onEvent?.({ type: 'llm.streaming.part', part: part as never }),
        onFinish: (finish: never) => onEvent?.({ type: 'llm.streaming.finish', finish }),
        onMessageId: (id: string) => {
          if (id === lastMessageId) return;
          lastMessageId = id;
          onEvent?.({ type: 'llm.streaming.message_id', messageId: id });
        },
        onUsage: (usage: { readonly inputCacheRead?: number }) =>
          onEvent?.({
            type: 'llm.streaming.usage',
            usage: { ...usage, inputCacheRead: usage.inputCacheRead ?? 0 } as never,
          }),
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
        if (streaming) {
          const reply = await built.protocol.sendStream(
            client,
            { params: built.params as never },
            signal,
          );
          if (reply.headers !== undefined) {
            onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers });
          }
          streamStarted = true;
          for await (const chunk of reply.body) {
            if (signal.aborted) {
              throw new DOMException('The operation was aborted.', 'AbortError');
            }
            decoder.push(chunk);
            if (failed) {
              return;
            }
          }
        } else {
          const reply = await built.protocol.send(
            client,
            { params: built.params as never },
            signal,
          );
          if (reply.headers !== undefined) {
            onEvent?.({ type: 'llm.streaming.headers', headers: reply.headers });
          }
          if (signal.aborted) {
            throw new DOMException('The operation was aborted.', 'AbortError');
          }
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
