import Anthropic from '@anthropic-ai/sdk';
import { assign, shake } from 'radashi';

import { headersToRecord, type LlmRemoteErrorMessage } from '#/llm/errors';
import { providerImagePolicy } from '#/llm/media/image-formats';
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
  type ToolCallIdPolicy,
} from '#/llm/requester/requester';
import { createThinkingTagEventHandler } from '#/llm/requester/thinking-tags';
import { getLlmDispatcher } from '#/llm/requester/timeout';
import { toLlmSyntaxErrorMessage } from '#/llm/syntax-errors';
import { ThinkingConfigError } from '#/llm/thinking';

import { normalizeToolCallIdsForProvider, sanitizeToolCallId } from '../tool-call-id';
import { getAnthropicModelCapability } from './capability';
import type { AnthropicFinalMessage } from './contract';
import {
  anthropicMessageToStreamEvents,
  applyAnthropicResponseFormat,
  applyAnthropicThinkingKeep,
  assembleAnthropicRequest,
  createAnthropicFormat,
  defaultAnthropicMergeHistory,
  defaultAnthropicTool,
  encodeAnthropicMaxTokens,
  encodeAnthropicRequest,
  lowerAnthropicMessages,
  type AnthropicFormatOptions,
  type AnthropicRequestParams,
  convertAnthropicError,
} from './format';
import { isAnthropicWireMessageEmpty } from './lower';
import { encodeThinking, INTERLEAVED_THINKING_BETA, resolveDefaultMaxTokens } from './profile';
import type { AnthropicTrait } from './trait';

const ANTHROPIC_TOOL_CALL_ID_POLICY: ToolCallIdPolicy = {
  normalize: (id) => sanitizeToolCallId(id, 64),
  maxLength: 64,
};

export interface AnthropicRequesterOptions
  extends
    ProtocolRequesterOptions<AnthropicTrait>,
    AnthropicFormatOptions,
    LlmRequesterOptions<Anthropic> {}

function anthropicCustomHeaderEnvNames(): string[] {
  const customHeaders = process.env['ANTHROPIC_CUSTOM_HEADERS'];
  if (customHeaders === undefined || customHeaders.length === 0) return [];

  const names: string[] = [];
  for (const line of customHeaders.split('\n')) {
    const colonIndex = line.indexOf(':');
    if (colonIndex < 0) continue;

    const name = line.slice(0, colonIndex).trim().toLowerCase();
    if (name.length > 0) names.push(name);
  }
  return names;
}

function isAnthropicOAuthApiKey(apiKey: string): boolean {
  return apiKey.startsWith('sk-ant-oat01-');
}

function buildDefaultHeaders(
  apiKey: string | undefined,
  headers: Record<string, string> | undefined,
): Record<string, string | null> {
  const defaultHeaders: Record<string, string | null> =
    apiKey !== undefined && isAnthropicOAuthApiKey(apiKey)
      ? { authorization: `Bearer ${apiKey}` }
      : { authorization: null };
  for (const name of anthropicCustomHeaderEnvNames()) {
    defaultHeaders[name] = null;
  }
  for (const [name, value] of Object.entries(headers ?? {})) {
    defaultHeaders[name.toLowerCase()] = value;
  }
  return defaultHeaders;
}

function createClient(model: LlmModel, headers: Record<string, string> | undefined): Anthropic {
  const dispatcher = getLlmDispatcher();
  return new Anthropic({
    apiKey: model.apiKey ?? 'unused',
    authToken: null,
    baseURL: model.baseUrl ?? null,
    defaultHeaders: buildDefaultHeaders(model.apiKey, headers),
    maxRetries: 0,
    fetchOptions: dispatcher === undefined ? undefined : { dispatcher },
  });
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

export function prepareAnthropicRequest(
  input: FormatRequestInput,
  options?: AnthropicRequestPreparationOptions,
): AnthropicRequestParams {
  const trait = options?.trait;
  const ctx: TraitContext = { model: input.model };
  let kwargs: Record<string, unknown> = { betaFeatures: [INTERLEAVED_THINKING_BETA] };
  if (input.thinking !== undefined) {
    kwargs = applyThinking(kwargs, input.thinking, trait?.thinking, ctx, (t, c) =>
      encodeThinking(t, c.model),
    ).kwargs;
  }
  if (input.responseFormat !== undefined) {
    kwargs = applyAnthropicResponseFormat(kwargs, input.responseFormat);
  }
  const cap = resolveMaxCompletionCap(input);
  const finalCap = resolveDefaultMaxTokens(ctx.model.model, cap);
  clampThinkingBudget(kwargs, finalCap, ctx.model.model);
  if (cap !== undefined) {
    kwargs = {
      ...kwargs,
      ...(trait?.encodeMaxCompletionTokens?.(finalCap, ctx) ?? encodeAnthropicMaxTokens(finalCap)),
    };
  }
  kwargs = assign(kwargs, input.extraParams?.anthropic ?? {});
  if (input.thinking?.keep !== undefined) {
    kwargs = applyAnthropicThinkingKeep(kwargs, input.thinking.keep);
  }
  kwargs = shake(kwargs);

  const acceptedMimes = trait?.acceptedImageMimes?.(ctx) ?? providerImagePolicy().acceptedMimes;
  const lowered = lowerAnthropicMessages(input, acceptedMimes);
  const converted = lowered
    .flatMap(({ source, message }) => {
      if (trait?.convertMessage === undefined) {
        return [message];
      }
      const hooked = trait.convertMessage(source, message, ctx);
      return hooked === null ? [] : [hooked];
    })
    .filter((message) => !isAnthropicWireMessageEmpty(message));
  const merged = trait?.mergeHistory?.(converted, ctx) ?? defaultAnthropicMergeHistory(converted);
  const tools = input.tools.map(
    (tool) => trait?.convertTool?.(tool, ctx) ?? defaultAnthropicTool(tool),
  );
  const assembly = assembleAnthropicRequest(input, {
    messages: merged,
    tools,
    kwargs,
    betaApi: options?.betaApi === true,
  });
  const finalParams = trait?.buildParams?.(assembly.params, ctx) ?? assembly.params;
  return encodeAnthropicRequest({ ...assembly, params: finalParams });
}

interface AnthropicTransport {
  readonly connection: AnthropicRequesterOptions['connection'];
  readonly ctx: TraitContext;
  readonly format: ReturnType<typeof createAnthropicFormat>;
  readonly resolveClient: (request: LlmClientContext) => Anthropic;
  readonly signal: AbortSignal;
  readonly classifyError?: (error: unknown) => LlmRemoteErrorMessage | undefined;
  readonly onEvent?: (event: LlmRequestEvent) => void;
  readonly stream: boolean;
}

async function executeAnthropicRequest(
  request: AnthropicRequestParams,
  transport: AnthropicTransport,
): Promise<void> {
  const { connection, ctx, format, resolveClient, signal, classifyError, onEvent, stream: streaming } =
    transport;
  const client = resolveClient({
    model: ctx.model,
    headers: mergeRequestHeaders(connection?.defaultHeaders?.(ctx), ctx.model.defaultHeaders),
  });
  onEvent?.({ type: 'llm.sent' });
  const betaHeaders =
    !request.useBetaApi && request.betas.length > 0
      ? { 'anthropic-beta': request.betas.join(',') }
      : undefined;
  const requestOptions = { signal, headers: betaHeaders };
  const createParams = (streaming
    ? request.params
    : { ...request.params, stream: false }) as typeof request.params;
  const { data, response } = request.useBetaApi
    ? await client.beta.messages.create(createParams, requestOptions).withResponse()
    : await client.messages.create(createParams, requestOptions).withResponse();
  onEvent?.({ type: 'llm.streaming.headers', headers: headersToRecord(response.headers) ?? {} });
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
    const events = streaming
      ? (data as AsyncIterable<never>)
      : anthropicMessageToStreamEvents(data as AnthropicFinalMessage);
    for await (const event of events) {
      parse(event, sink);
      if (failed) {
        return;
      }
    }
  } catch (error) {
    onEvent?.({
      type: 'llm.failed.remote',
      error: convertAnthropicError(error, (e) => classifyError?.(e), 'stream'),
    });
    return;
  }
  onEvent?.({ type: 'llm.done' });
}

export function createAnthropicRequester(options?: AnthropicRequesterOptions): LlmRequester {
  const connection = options?.connection;
  const trait = options?.trait;
  const classifyError = options?.classifyError;
  const format = createAnthropicFormat();
  const resolveClient =
    options?.clientFactory ??
    ((request: LlmClientContext) => createClient(request.model, request.headers));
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
      let request: AnthropicRequestParams;
      try {
        const policy = trait?.toolCallIdPolicy ?? ANTHROPIC_TOOL_CALL_ID_POLICY;
        request = prepareAnthropicRequest(
          {
            ...config,
            model,
            messages: normalizeToolCallIdsForProvider(messages, policy),
            tools,
            usedContextTokens: content.usedContextTokens,
          },
          { trait, betaApi: options?.betaApi },
        );
      } catch (error) {
        onEvent?.({ type: 'llm.failed.syntax', error: toLlmSyntaxErrorMessage(error) });
        return;
      }
      try {
        await executeAnthropicRequest(request, {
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
          error: convertAnthropicError(error, (e) => classifyError?.(e)),
        });
      }
    },
  };
}

export function createAnthropicBase(
  options?: AnthropicFormatOptions & LlmRequesterOptions<Anthropic>,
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
