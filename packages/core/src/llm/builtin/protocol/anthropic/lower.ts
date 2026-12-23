import type Anthropic from '@anthropic-ai/sdk';
import { shake } from 'radashi';

import { BASELINE_IMAGE_MIMES, mediaUrlOf } from '@moonshot-ai/core/llm/protocol/kit/media';
import type {
  AssistantMessage,
  ContentPart,
  Message,
  TextPart,
  ToolCall,
  ToolDescription,
} from '@moonshot-ai/core/llm/message';
import {
  splitSystemPrompt,
  type LlmModelSpec,
  type LlmSampling,
  type ResponseFormat,
  type ThinkingEffort,
  type ThinkingRequestOptions,
} from '@moonshot-ai/core/llm/request';
import { SyntaxRequestFormatError, ThinkingConfigError } from '@moonshot-ai/core/llm/protocol/errors';
import { withExtras } from '@moonshot-ai/core/llm/protocol/kit/params';
import { mergeConsecutiveUsers } from '@moonshot-ai/core/llm/protocol/patterns';
import type { NativeModule, PipelineSpec } from '@moonshot-ai/core/llm/protocol/pipeline';
import type { LlmModule } from '@moonshot-ai/core/llm/protocol/protocol';
import type { Pattern } from '@moonshot-ai/core/llm/protocol/pattern';
import type { MediaSupport } from '@moonshot-ai/core/llm/protocol/rules/media';

import { sanitizeToolCallId } from '../tool-call-id';
import { CONTEXT_MANAGEMENT_BETA } from './contract';
import type { AnthropicWireContentBlock, AnthropicWireMessage } from './contract';
import {
  anthropicModelLegality,
  anthropicPatterns,
  anthropicThinkingHistoryPatterns,
  resolveDefaultMaxTokens,
  resolveThinkingProfile,
} from './legalize';
import type { AnthropicOptions } from './index';

const INTERLEAVED_THINKING_BETA = 'interleaved-thinking-2025-05-14';

export type NativePart = AnthropicWireContentBlock;

export type NativeMessage = AnthropicWireMessage;

export type NativeTool = Readonly<Record<string, unknown>>;

export type AnthropicParams = {
  readonly thinking?: Record<string, unknown>;
  readonly output_config?: Record<string, unknown>;
  readonly max_tokens?: number;
  readonly metadata?: { readonly user_id: string };
  readonly context_management?: {
    readonly edits?: readonly { readonly type: string; readonly keep?: string }[];
  };
  readonly betaFeatures?: readonly string[];
  readonly temperature?: number;
  readonly top_p?: number;
  readonly top_k?: number;
  readonly stop_sequences?: readonly string[];
} & Readonly<Record<string, unknown>>;

export interface Request {
  readonly params: Omit<Anthropic.MessageCreateParamsNonStreaming, 'stream'>;
  readonly betas: readonly string[];
  readonly useBetaApi: boolean;
}

type AnthropicNativeModule = NativeModule<NativeMessage, NativeTool, AnthropicParams>;
type AnthropicModule = LlmModule<AnthropicOptions>;

const SUPPORTED_B64_VIDEO_TYPES: ReadonlySet<string> = new Set([
  'video/mp4',
  'video/mpeg',
  'video/quicktime',
  'video/webm',
  'video/x-matroska',
  'video/x-msvideo',
  'video/x-flv',
  'video/3gpp',
]);

type AnthropicWireImageBlock = Extract<AnthropicWireContentBlock, { type: 'image' }>;

type AnthropicWireVideoBlock = Extract<AnthropicWireContentBlock, { type: 'video' }>;

function imageUrlPartToAnthropic(url: string, acceptedMimes: ReadonlySet<string>): AnthropicWireImageBlock {
  if (url.startsWith('data:')) {
    const withoutScheme = url.slice(5);
    const parts = withoutScheme.split(';base64,', 2);
    if (parts.length !== 2 || parts[0] === undefined || parts[1] === undefined) {
      throw new SyntaxRequestFormatError(`Invalid data URL for image: ${url}`);
    }
    const mediaType = parts[0];
    const data = parts[1];
    if (!acceptedMimes.has(mediaType)) {
      throw new SyntaxRequestFormatError(
        `Unsupported media type for base64 image: ${mediaType}, url: ${url}`,
      );
    }
    return {
      type: 'image',
      source: { type: 'base64', data, media_type: mediaType },
    };
  }
  return {
    type: 'image',
    source: { type: 'url', url },
  };
}

function videoUrlPartToAnthropic(url: string): AnthropicWireVideoBlock {
  if (url.startsWith('data:')) {
    const withoutScheme = url.slice(5);
    const parts = withoutScheme.split(';base64,', 2);
    if (parts.length !== 2 || parts[0] === undefined || parts[1] === undefined) {
      throw new SyntaxRequestFormatError(`Invalid data URL for video: ${url}`);
    }
    const mediaType = parts[0];
    const data = parts[1];
    if (!SUPPORTED_B64_VIDEO_TYPES.has(mediaType)) {
      throw new SyntaxRequestFormatError(
        `Unsupported media type for base64 video: ${mediaType}, url: ${url}`,
      );
    }
    return {
      type: 'video',
      source: { type: 'base64', media_type: mediaType, data },
    };
  }

  return {
    type: 'video',
    source: { type: 'url', url },
  };
}

function parseToolArguments(args: string | null, toolName: string): unknown {
  if (args === null || args.trim() === '') {
    return {};
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(args);
  } catch {
    throw new SyntaxRequestFormatError(`Invalid tool arguments for ${toolName}`);
  }
  if (parsed === null) {
    return {};
  }
  if (typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new SyntaxRequestFormatError(`Invalid tool arguments for ${toolName}`);
  }
  return parsed;
}

function messageContent(message: NativeMessage): NativePart[] {
  return Array.isArray(message.content) ? message.content : [];
}

function isEmpty(message: NativeMessage): boolean {
  return messageContent(message).length === 0;
}

function contentPartToAnthropic(
  part: ContentPart,
  acceptedMimes: ReadonlySet<string>,
): NativePart | undefined {
  if (part.type === 'think') {
    if (part.redacted === true && part.encrypted !== undefined) {
      return { type: 'redacted_thinking', data: part.encrypted };
    }
    if (part.encrypted !== undefined) {
      return { type: 'thinking', thinking: part.think, signature: part.encrypted };
    }
    return { type: 'thinking', thinking: part.think };
  }
  if (part.type === 'text') {
    return part.text.trim().length > 0 ? { type: 'text', text: part.text } : undefined;
  }
  if (part.type === 'image_url') {
    return imageUrlPartToAnthropic(mediaUrlOf(part), acceptedMimes);
  }
  if (part.type === 'video_url') {
    return videoUrlPartToAnthropic(mediaUrlOf(part));
  }
  return undefined;
}

function toolCallToAnthropic(toolCall: ToolCall): NativePart {
  return {
    type: 'tool_use',
    id: toolCall.id,
    name: toolCall.name,
    input: parseToolArguments(toolCall.arguments, toolCall.name),
  };
}

function orderedAssistantContent(
  message: AssistantMessage,
  acceptedMimes: ReadonlySet<string>,
): NativePart[] | undefined {
  if (message.toolCalls.length === 0) return undefined;
  if (
    !message.content.every((part) => typeof part.blockIndex === 'number') ||
    !message.toolCalls.every((call) => typeof call.blockIndex === 'number')
  ) {
    return undefined;
  }
  const blocks: { blockIndex: number; block: NativePart }[] = [];
  for (const part of message.content) {
    const block = contentPartToAnthropic(part, acceptedMimes);
    if (block !== undefined) blocks.push({ blockIndex: part.blockIndex!, block });
  }
  for (const toolCall of message.toolCalls) {
    blocks.push({ blockIndex: toolCall.blockIndex!, block: toolCallToAnthropic(toolCall) });
  }
  blocks.sort((left, right) => left.blockIndex - right.blockIndex);
  return blocks.map((entry) => entry.block);
}

export function lowerMessage(
  message: Message,
  acceptedMimes: ReadonlySet<string> = BASELINE_IMAGE_MIMES,
): NativeMessage[] {
  const content: NativePart[] = [];
  if (message.role === 'system') {
    const text = message.content
      .filter((part): part is TextPart => part.type === 'text')
      .map((part) => part.text)
      .join('\n');
    content.push({ type: 'text', text: `<system>${text}</system>` });
  } else if (message.role === 'tool') {
    const blocks: NativePart[] = [];
    for (const part of message.content) {
      if (part.type === 'text') {
        if (part.text) {
          blocks.push({ type: 'text', text: part.text });
        }
      } else if (part.type === 'image_url') {
        blocks.push(imageUrlPartToAnthropic(mediaUrlOf(part), acceptedMimes));
      } else if (part.type === 'video_url') {
        blocks.push(videoUrlPartToAnthropic(mediaUrlOf(part)));
      }
    }
    content.push({
      type: 'tool_result',
      tool_use_id: message.toolCallId,
      content: blocks,
      ...(message.attributes?.isError === true ? { is_error: true } : {}),
    });
  } else {
    const ordered =
      message.role === 'assistant' ? orderedAssistantContent(message, acceptedMimes) : undefined;
    if (ordered !== undefined) {
      content.push(...ordered);
    } else {
      for (const part of message.content) {
        const block = contentPartToAnthropic(part, acceptedMimes);
        if (block !== undefined) content.push(block);
      }
      if (message.role === 'assistant') {
        for (const toolCall of message.toolCalls) {
          content.push(toolCallToAnthropic(toolCall));
        }
      }
    }
  }
  const converted: NativeMessage = {
    role: message.role === 'assistant' ? 'assistant' : 'user',
    content,
  };
  if (message.attributes?.frozenCacheBoundary === true) {
    return [markMessageCacheBreakpoint(converted)];
  }
  return [converted];
}

const CLEAR_THINKING_EDIT = 'clear_thinking_20251015';

const CACHE_CONTROL = { type: 'ephemeral' as const };

const CACHEABLE_TYPES: ReadonlySet<string> = new Set([
  'text',
  'image',
  'document',
  'search_result',
  'tool_use',
  'tool_result',
  'server_tool_use',
  'web_search_tool_result',
]);

const HISTORY_CACHE_GAP = 2;

function hasCacheControl(content: readonly NativePart[]): boolean {
  return content.some((block) => block.cache_control !== undefined);
}

function markMessageCacheBreakpoint(
  message: NativeMessage,
  keepExisting = false,
): NativeMessage {
  const content = messageContent(message);
  if (keepExisting && hasCacheControl(content)) return message;
  for (let index = content.length - 1; index >= 0; index -= 1) {
    const block = content[index]!;
    if (!CACHEABLE_TYPES.has(block.type)) continue;
    return {
      ...message,
      content: [
        ...content.slice(0, index),
        { ...block, cache_control: CACHE_CONTROL },
        ...content.slice(index + 1),
      ],
    };
  }
  return message;
}

const MAX_CACHE_BREAKPOINTS = 4;

function countMessageCacheBreakpoints(content: readonly NativePart[]): number {
  return content.filter((block) => block.cache_control !== undefined).length;
}

function countCacheBreakpoints(
  messages: readonly NativeMessage[],
  tools: readonly { readonly cache_control?: unknown }[],
): number {
  let count = 0;
  for (const message of messages) {
    count += countMessageCacheBreakpoints(messageContent(message));
  }
  for (const tool of tools) {
    if (tool.cache_control !== undefined) count += 1;
  }
  return count;
}

function lowerSystemBlocks(
  system: string | undefined,
): Anthropic.TextBlockParam[] | undefined {
  if (!system) return undefined;
  const { staticPart, dynamicPart } = splitSystemPrompt(system);
  const blocks: Anthropic.TextBlockParam[] = [];
  if (staticPart.length > 0) {
    blocks.push({ type: 'text', text: staticPart, cache_control: CACHE_CONTROL });
  }
  if (dynamicPart.length > 0) {
    blocks.push({ type: 'text', text: dynamicPart });
  }
  return blocks.length > 0 ? blocks : undefined;
}

function annotateCache(module: AnthropicNativeModule): AnthropicNativeModule {
  const hasStaticSystem =
    module.system !== undefined &&
    module.system.length > 0 &&
    splitSystemPrompt(module.system).staticPart.length > 0;
  let budget =
    MAX_CACHE_BREAKPOINTS -
    (hasStaticSystem ? 1 : 0) -
    countCacheBreakpoints(module.messages, module.tools);
  const tools = module.tools.map((tool, index) => {
    if (index !== module.tools.length - 1 || tool['cache_control'] !== undefined || budget <= 0) {
      return tool;
    }
    budget -= 1;
    return { ...tool, cache_control: CACHE_CONTROL };
  });
  const messages = [...module.messages];
  const markWithinBudget = (index: number, keepExisting = false): void => {
    const message = messages[index];
    if (message === undefined || budget <= 0) return;
    const before = countMessageCacheBreakpoints(messageContent(message));
    const marked = markMessageCacheBreakpoint(message, keepExisting);
    if (marked === message) return;
    const added = countMessageCacheBreakpoints(messageContent(marked)) - before;
    if (added > budget) return;
    messages[index] = marked;
    budget -= added;
  };
  if (messages.length > 0) {
    markWithinBudget(messages.length - 1);
    if (messages.length >= HISTORY_CACHE_GAP + 2) {
      markWithinBudget(messages.length - HISTORY_CACHE_GAP - 1, true);
    }
  }
  return { ...module, messages, tools };
}

function isToolResultOnly(message: NativeMessage): boolean {
  if (message.role !== 'user') return false;
  const content = messageContent(message);
  if (content.length === 0) return false;
  return content.every((block) => block.type === 'tool_result');
}

function applyResponseFormat(params: AnthropicParams, format: ResponseFormat): AnthropicParams {
  if (format.type !== 'json_schema') return params;
  return {
    ...params,
    output_config: {
      ...params.output_config,
      format: { type: 'json_schema', schema: format.jsonSchema.schema },
    },
  };
}

function applyThinkingKeep(params: AnthropicParams, keep: string): AnthropicParams {
  const betaFeatures = params.betaFeatures ?? [];
  return {
    ...params,
    betaFeatures: betaFeatures.includes(CONTEXT_MANAGEMENT_BETA)
      ? betaFeatures
      : [...betaFeatures, CONTEXT_MANAGEMENT_BETA],
    context_management: {
      edits: [
        { type: CLEAR_THINKING_EDIT, keep },
        ...(params.context_management?.edits ?? []).filter(
          (edit) => edit.type !== CLEAR_THINKING_EDIT,
        ),
      ],
    },
  };
}

function defaultTool(tool: ToolDescription): Record<string, unknown> {
  return {
    name: tool.name,
    description: tool.description,
    input_schema: tool.parameters,
  };
}

const dropEmptyMessages: Pattern<NativeMessage> = {
  name: 'dropEmptyMessages',
  rewrite(items, index) {
    const message = items[index];
    return message !== undefined && isEmpty(message) ? { consumed: 1, replacement: [] } : null;
  },
};

const mergeTurnPatterns: readonly Pattern<NativeMessage>[] = [
  dropEmptyMessages,
  mergeConsecutiveUsers({
    isUser: (message) => message.role === 'user',
    isToolResultOnly,
    merge: (last, next) => ({
      ...last,
      content: [...messageContent(last), ...messageContent(next)],
    }),
  }),
];

function encodeSampling(sampling: LlmSampling): Partial<AnthropicParams> {
  return shake({
    temperature: sampling.temperature,
    top_p: sampling.topP,
    top_k: sampling.topK,
    stop_sequences: sampling.stop,
  });
}

function budgetTokensForEffort(effort: ThinkingEffort): number | undefined {
  if (effort === 'low') return 1024;
  if (effort === 'medium') return 4096;
  if (effort === 'on' || effort === 'high') return 32_000;
  return undefined;
}

export function encodeThinkingParams(
  thinking: ThinkingRequestOptions,
  spec: LlmModelSpec,
): Partial<AnthropicParams> | undefined {
  const profile = resolveThinkingProfile(spec);
  const effort = thinking.effort;
  if (effort === 'off') {
    if (!profile.canDisableThinking) {
      throw new ThinkingConfigError(
        'thinking-cannot-disable',
        `Model '${spec.name}' always reasons and thinking cannot be turned off. Choose a concrete thinking effort (${profile.efforts.join(', ')}) instead of 'off'.`,
      );
    }
    return {
      thinking: { type: 'disabled' },
      betaFeatures: profile.mode === 'adaptive' ? [] : undefined,
    };
  }
  if (profile.mode === 'adaptive') {
    return {
      thinking: { type: 'adaptive', display: 'summarized' },
      output_config: effort === 'on' ? undefined : { effort },
      betaFeatures: [],
    };
  }
  const budgetTokens = budgetTokensForEffort(effort);
  if (budgetTokens === undefined) {
    throw new ThinkingConfigError(
      'effort-unsupported',
      `Model '${spec.name}' does not support thinking effort '${effort}'. Supported efforts: ${profile.efforts.join(', ')}.`,
    );
  }
  const thinkingParam = { type: 'enabled' as const, budget_tokens: budgetTokens };
  return profile.supportsEffortParam && effort !== 'on'
    ? { thinking: thinkingParam, output_config: { effort } }
    : { thinking: thinkingParam };
}

function finalizeParams(
  module: AnthropicNativeModule,
  llm: AnthropicModule,
): AnthropicNativeModule {
  const params =
    module.params.betaFeatures === undefined
      ? { ...module.params, betaFeatures: [INTERLEAVED_THINKING_BETA] }
      : module.params;
  const keep = llm.model.thinking?.keep;
  return { ...module, params: keep === undefined ? params : applyThinkingKeep(params, keep) };
}

function flatten(native: AnthropicNativeModule, module: AnthropicModule): Request {
  const { betaFeatures, ...rest } = native.params;
  const betas: readonly string[] = Array.isArray(betaFeatures) ? betaFeatures : [];
  const useBetaApi =
    module.options?.betaApi === true || module.model.thinking?.keep !== undefined;
  const params = withExtras(
    {
      model: module.model.spec.name,
      max_tokens: resolveDefaultMaxTokens(module.model.spec.name),
      ...rest,
      system: lowerSystemBlocks(native.system),
      messages: native.messages,
      tools: native.tools.length === 0 ? undefined : native.tools,
      betas: useBetaApi && betas.length > 0 ? betas : undefined,
    },
    module.options?.extras,
  );
  return { params: params as unknown as Request['params'], betas, useBetaApi };
}

export const anthropicMedia: MediaSupport = {
  kinds: {
    image: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
    video: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
    audio: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
  },
};

export const anthropicPipeline: PipelineSpec<
  AnthropicOptions,
  NativeMessage,
  NativeTool,
  AnthropicParams,
  Request
> = {
  media: anthropicMedia,
  toolCallId: { normalize: (id) => sanitizeToolCallId(id, 64), maxLength: 64 },
  patterns: (module) => [
    ...anthropicThinkingHistoryPatterns(module.model.spec),
    ...anthropicPatterns(),
  ],
  legality: anthropicModelLegality,
  cacheKey: (key) => ({ metadata: { user_id: key } }),
  thinking: (thinking, module) =>
    thinking === undefined ? undefined : encodeThinkingParams(thinking, module.model.spec),
  responseFormat: applyResponseFormat,
  maxOutputTokens: (cap) => ({ max_tokens: cap }),
  sampling: encodeSampling,
  tool: defaultTool,
  message: (message, module) => lowerMessage(message, module.options?.acceptedImageMimes),
  mergeTurns: mergeTurnPatterns,
  annotate: annotateCache,
  finalize: finalizeParams,
  flatten,
};
