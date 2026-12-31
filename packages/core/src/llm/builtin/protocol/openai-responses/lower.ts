import type OpenAI from 'openai';
import { shake } from 'radashi';

import { extractText, type ContentPart, type Message, type ToolDescription } from '@moonshot-ai/core/llm/message';
import type { LlmRecovery } from '@moonshot-ai/core/llm/policy/recovery';
import {
  stripSystemPromptBoundary,
  type LlmRequest,
  type LlmSampling,
  type ResponseFormat,
  type ThinkingRequestOptions,
} from '@moonshot-ai/core/llm/request';
import type { LlmErrorMessage } from '@moonshot-ai/core/llm/response';
import { mediaUrlOf } from '@moonshot-ai/core/llm/protocol/kit/media';
import { withExtras } from '@moonshot-ai/core/llm/protocol/kit/params';
import type { NativeModule, PipelineSpec } from '@moonshot-ai/core/llm/protocol/pipeline';
import type { LlmModule } from '@moonshot-ai/core/llm/protocol/protocol';
import type { MediaSupport } from '@moonshot-ai/core/llm/protocol/rules/media';
import { resolveReasoningEffort } from '../openai/lower';

import { sanitizeOpenAIResponsesCallId } from '../tool-call-id';
import { convertToolResultToPlainText } from '../tool-result-text';
import {
  RESPONSES_REASONING_TEXT_KEY,
  type ResponsesInputContentItem,
  type ResponsesInputItem,
} from './contract';
import { asRawObject } from './decode';
import type { OpenAIResponsesOptions } from './index';
import { openAIResponsesModelLegality } from './legalize';
import { applyOpenAIResponsesBetaParams, type OpenAIResponsesBetaOptions } from './beta';

export type NativePart = ResponsesInputContentItem;

export type NativeMessage = ResponsesInputItem;

export type NativeTool = Readonly<Record<string, unknown>>;

export type OpenAIResponsesParams = {
  readonly prompt_cache_key?: string;
  readonly reasoning?: {
    readonly effort?: string;
    readonly summary?: string;
    readonly persistent?: boolean;
  };
  readonly include?: readonly string[];
  readonly text?: Record<string, unknown>;
  readonly max_output_tokens?: number;
  readonly temperature?: number;
  readonly top_p?: number;
} & Readonly<Record<string, unknown>>;

export interface Request {
  readonly compactBeforeSummary?: 'preferred' | 'required';
  readonly params: Omit<OpenAI.Responses.ResponseCreateParamsNonStreaming, 'stream'>;
}

const OMITTED_AUDIO_PLACEHOLDER = '(audio omitted: unsupported audio format)';
const OMITTED_VIDEO_PLACEHOLDER = '(video omitted: not supported by this provider)';

function mapAudioUrlToInputItem(url: string): NativePart | null {
  if (url.startsWith('data:audio/')) {
    try {
      const parts = url.split(',', 2);
      if (parts.length !== 2 || parts[0] === undefined || parts[1] === undefined) return null;
      const header = parts[0];
      const b64 = parts[1];
      const subtypePart = header.split('/')[1];
      if (subtypePart === undefined) return null;
      const [subtypeHead = ''] = subtypePart.split(';');
      const subtype = subtypeHead.toLowerCase();
      const ext =
        subtype === 'mp3' || subtype === 'mpeg' ? 'mp3' : subtype === 'wav' ? 'wav' : null;
      if (ext === null) return null;
      return { type: 'input_file', file_data: b64, filename: `inline.${ext}` };
    } catch {
      return null;
    }
  }
  if (url.startsWith('http://') || url.startsWith('https://')) {
    return { type: 'input_file', file_url: url };
  }
  return null;
}

function contentPartsToInputItems(
  parts: readonly ContentPart[],
  detail?: 'auto',
): NativePart[] {
  const items: NativePart[] = [];
  for (const part of parts) {
    switch (part.type) {
      case 'text':
        if (part.text) {
          items.push({ type: 'input_text', text: part.text });
        }
        break;
      case 'image_url':
        items.push(
          detail === undefined
            ? { type: 'input_image', image_url: mediaUrlOf(part) }
            : { type: 'input_image', detail, image_url: mediaUrlOf(part) },
        );
        break;
      case 'audio_url': {
        const mapped = mapAudioUrlToInputItem(mediaUrlOf(part));
        items.push(mapped ?? { type: 'input_text', text: OMITTED_AUDIO_PLACEHOLDER });
        break;
      }
      case 'video_url':
        items.push({ type: 'input_text', text: OMITTED_VIDEO_PLACEHOLDER });
        break;
      case 'think':
        break;
    }
  }
  return items;
}

function contentPartsToOutputItems(parts: readonly ContentPart[]): NativePart[] {
  const items: NativePart[] = [];
  for (const part of parts) {
    if (part.type === 'text' && part.text) {
      items.push({ type: 'output_text', text: part.text, annotations: [] });
    }
  }
  return items;
}

function toolOutputUsesParts(
  parts: readonly ContentPart[],
  conversion: OpenAIResponsesOptions['toolMessageConversion'],
): boolean {
  if (conversion === 'keep_parts') return true;
  if (conversion === 'extract_text') return false;
  return parts.some(
    (part) =>
      part.type === 'image_url' ||
      part.type === 'audio_url' ||
      part.type === 'video_url' ||
      part.type === 'document_url',
  );
}

const OPENAI_RESPONSES_DEVELOPER_ROLE_FAMILIES = [
  'gpt-4.1',
  'gpt-5',
  'gpt-6',
  'o1',
  'o3',
  'o4-mini',
] as const;

function usesOpenAIResponsesDeveloperRole(modelName: string): boolean {
  const normalized = modelName.toLowerCase().split('/').at(-1) ?? modelName.toLowerCase();
  return OPENAI_RESPONSES_DEVELOPER_ROLE_FAMILIES.some(
    (family) =>
      normalized === family ||
      normalized.startsWith(`${family}-`) ||
      normalized.startsWith(`${family}.`),
  );
}

type OpenAIResponsesModule = LlmModule<OpenAIResponsesOptions>;

function partMetaString(part: ContentPart, key: string): string | undefined {
  const value = (part as { readonly meta?: Record<string, unknown> }).meta?.[key];
  return typeof value === 'string' && value.length > 0 ? value : undefined;
}

function rejectsPendingCommentary(module: OpenAIResponsesModule): boolean {
  return (
    module.model.spec.provider === 'meta' || /(?:^|\/)muse-/i.test(module.model.spec.name)
  );
}

interface AssistantPartGroup {
  readonly itemId?: string;
  readonly phase?: string;
  readonly parts: ContentPart[];
}

function groupAssistantParts(
  parts: readonly ContentPart[],
  module: OpenAIResponsesModule,
  minToolBlock: number | undefined,
): AssistantPartGroup[] {
  const groups: AssistantPartGroup[] = [];
  const stripPhase = rejectsPendingCommentary(module);
  for (const part of parts) {
    let phase = partMetaString(part, 'phase');
    if (
      stripPhase &&
      phase === 'commentary' &&
      part.blockIndex !== undefined &&
      minToolBlock !== undefined &&
      part.blockIndex > minToolBlock
    ) {
      phase = undefined;
    }
    const itemId = partMetaString(part, 'itemId');
    const last = groups.at(-1);
    if (last !== undefined && last.itemId === itemId && last.phase === phase) {
      last.parts.push(part);
    } else {
      groups.push({ itemId, phase, parts: [part] });
    }
  }
  return groups;
}

export function lowerMessage(message: Message, module: OpenAIResponsesModule): NativeMessage[] {
  if (message.role === 'tool') {
    const conversion = module.options?.toolMessageConversion;
    const output =
      conversion === 'extract_text'
        ? convertToolResultToPlainText(message)
        : toolOutputUsesParts(message.content, conversion)
          ? contentPartsToInputItems(message.content)
          : extractText(message, '\n');
    return [
      {
        call_id: message.toolCallId,
        output: Array.isArray(output) && output.length === 0 ? '' : output,
        type: 'function_call_output',
      },
    ];
  }

  let role: string = message.role;
  if (usesOpenAIResponsesDeveloperRole(module.model.spec.name) && role === 'system') {
    role = 'developer';
  }
  const result: NativeMessage[] = [];

  if (message.content.length > 0) {
    const pendingParts: ContentPart[] = [];
    let minToolBlock: number | undefined;
    if (message.role === 'assistant') {
      for (const toolCall of message.toolCalls) {
        if (toolCall.blockIndex === undefined) continue;
        minToolBlock =
          minToolBlock === undefined ? toolCall.blockIndex : Math.min(minToolBlock, toolCall.blockIndex);
      }
    }

    const flushPendingParts = (): void => {
      if (pendingParts.length === 0) return;
      if (role === 'assistant') {
        for (const group of groupAssistantParts(pendingParts, module, minToolBlock)) {
          result.push({
            content: contentPartsToOutputItems(group.parts),
            role,
            type: 'message',
            status: 'completed',
            ...(group.itemId === undefined ? {} : { id: group.itemId }),
            ...(group.phase === undefined ? {} : { phase: group.phase }),
          });
        }
      } else {
        result.push({
          content: contentPartsToInputItems(pendingParts, 'auto'),
          role,
          type: 'message',
        });
      }
      pendingParts.length = 0;
    };

    let i = 0;
    const n = message.content.length;
    while (i < n) {
      const part = message.content[i];
      if (part === undefined) break;
      if (part.type === 'think') {
        flushPendingParts();
        const groupItemId = partMetaString(part, 'itemId');
        const plaintext = part.reasoningKey === RESPONSES_REASONING_TEXT_KEY;
        let encryptedValue = part.encrypted;
        const texts: string[] = [];
        if (part.think.length > 0) texts.push(part.think);
        i += 1;
        while (i < n) {
          const nextPart = message.content[i];
          if (nextPart === undefined) break;
          if (nextPart.type !== 'think') break;
          const nextItemId = partMetaString(nextPart, 'itemId');
          if (
            nextItemId === undefined &&
            nextPart.think.length === 0 &&
            nextPart.encrypted === undefined
          ) {
            i += 1;
            continue;
          }
          const sameGroup =
            groupItemId !== undefined
              ? nextItemId === groupItemId
              : nextItemId === undefined && nextPart.encrypted === encryptedValue;
          if (!sameGroup) break;
          if ((nextPart.reasoningKey === RESPONSES_REASONING_TEXT_KEY) !== plaintext) break;
          if (encryptedValue === undefined && nextPart.encrypted !== undefined) {
            encryptedValue = nextPart.encrypted;
          }
          if (nextPart.think.length > 0) {
            texts.push(nextPart.think);
          }
          i += 1;
        }
        if (texts.length === 0 && encryptedValue === undefined) continue;
        result.push({
          summary: plaintext ? [] : texts.map((text) => ({ type: 'summary_text' as const, text })),
          ...(plaintext
            ? { content: texts.map((text) => ({ type: 'reasoning_text' as const, text })) }
            : {}),
          type: 'reasoning',
          encrypted_content: encryptedValue,
          ...(groupItemId === undefined ? {} : { id: groupItemId }),
        });
      } else {
        pendingParts.push(part);
        i += 1;
      }
    }

    flushPendingParts();
  }

  if (message.role === 'assistant') {
    for (const toolCall of message.toolCalls) {
      const itemId =
        typeof toolCall.extras?.['itemId'] === 'string' ? toolCall.extras['itemId'] : undefined;
      result.push({
        arguments: toolCall.arguments ?? '{}',
        call_id: toolCall.id,
        name: toolCall.name,
        type: 'function_call',
        status: 'completed',
        ...(itemId === undefined ? {} : { id: itemId }),
      });
    }
  }

  return result;
}

function encodeThinking(
  thinking: ThinkingRequestOptions | undefined,
  module: OpenAIResponsesModule,
): Partial<OpenAIResponsesParams> | undefined {
  if (thinking === undefined) return undefined;
  const effort = resolveReasoningEffort(thinking, module.model.spec);
  if (effort === undefined && thinking.persistent !== true) return undefined;
  return {
    reasoning: {
      ...(effort === undefined ? {} : { effort, summary: 'auto' }),
      ...(thinking.persistent === true ? { persistent: true } : undefined),
    },
    ...(effort === undefined ? {} : { include: ['reasoning.encrypted_content'] }),
  };
}

function encodeResponseFormat(format: ResponseFormat): Record<string, unknown> {
  if (format.type === 'json_object') {
    return { type: 'json_object' };
  }
  return {
    type: 'json_schema',
    name: format.jsonSchema.name,
    schema: format.jsonSchema.schema,
    strict: format.jsonSchema.strict,
    description: format.jsonSchema.description,
  };
}

function encodeSampling(sampling: LlmSampling): Partial<OpenAIResponsesParams> {
  return shake({
    temperature: sampling.temperature,
    top_p: sampling.topP,
  });
}

function defaultTool(tool: ToolDescription): Record<string, unknown> {
  return {
    type: 'function',
    name: tool.name,
    description: tool.description,
    parameters: tool.parameters,
    strict: false,
  };
}

function dedupeItemIds(items: readonly NativeMessage[]): NativeMessage[] {
  const seen = new Set<string>();
  return items.map((item) => {
    const id = (item as unknown as { readonly id?: unknown }).id;
    if (typeof id !== 'string' || id.length === 0) return item;
    if (!seen.has(id)) {
      seen.add(id);
      return item;
    }
    const copy: Record<string, unknown> = {
      ...(item as unknown as Record<string, unknown>),
    };
    delete copy['id'];
    return copy as unknown as NativeMessage;
  });
}

const DEVELOPER_PREFIX_MODELS = new Set(['gpt-6.2-astra', 'gpt-6.2-sol', 'gpt-6.3-astra']);

function flatten(
  native: NativeModule<NativeMessage, NativeTool, OpenAIResponsesParams>,
  module: OpenAIResponsesModule,
): Request {
  const model = module.model.spec.name;
  let instructions = native.system ? stripSystemPromptBoundary(native.system) || undefined : undefined;
  let input = dedupeItemIds(native.messages);
  if (instructions && DEVELOPER_PREFIX_MODELS.has(model)) {
    input = [
      { type: 'message', role: 'developer', content: [{ type: 'input_text', text: instructions }] },
      ...input,
    ];
    instructions = undefined;
  }
  const baseParams = withExtras(
    {
      model,
      instructions,
      input,
      tools: native.tools.length === 0 ? undefined : native.tools,
      store: false,
      ...native.params,
    },
    module.options?.extras,
  );
  const beta: OpenAIResponsesBetaOptions | undefined = module.options?.beta;
  const params = applyOpenAIResponsesBetaParams(baseParams as Record<string, unknown>, beta);
  const request = { params: params as unknown as Request['params'] };
  const compactBeforeSummary = module.options?.compactBeforeSummary;
  return compactBeforeSummary ? { ...request, compactBeforeSummary } : request;
}

export const openAIResponsesMedia: MediaSupport = {
  kinds: {
    image: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
    audio: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
    video: { mimes: 'any', sources: ['url', 'inline', 'file'], inToolResult: 'native' },
  },
};

export const OPENAI_RESPONSES_TOOL_OUTPUT_RECOVERY_ID = 'openai_responses_tool_output';

const TOOL_OUTPUT_PATH = /\binput(?:\/(\d+)|\[(\d+)\]|\.(\d+))[/.]output\b/gi;
const NAMED_TOOL_OUTPUT_PATH = /\bfunction_call_output\b[\s\S]{0,80}\boutput\b/i;

export function isOpenAIResponsesToolOutputValidationError(
  error: LlmErrorMessage,
  message = error.message,
): boolean {
  if (error.kind !== 'status' && error.kind !== 'provider') return false;
  if (message.search(TOOL_OUTPUT_PATH) === -1 && !NAMED_TOOL_OUTPUT_PATH.test(message)) return false;
  if (error.kind === 'provider') return true;
  const status = error.statusCode;
  if (status === 400 || status === 422) return true;
  if (status !== undefined && (status < 500 || status >= 600)) return false;
  return (
    error.code === 'validation_error' ||
    /\[validation_error\]|\bvalidation failed:|\bmust be (?:a )?(?:string|array)\b/i.test(message)
  );
}

function isStructuredToolOutputItem(value: unknown): boolean {
  const item = asRawObject(value);
  return item?.['type'] === 'function_call_output' && Array.isArray(item['output']);
}

function rejectedToolOutputUsesParts(encodedRequest: unknown, message: string): boolean {
  const input = asRawObject(asRawObject(encodedRequest)?.['params'])?.['input'];
  if (!Array.isArray(input)) return false;

  let hasIndexedItem = false;
  for (const match of message.matchAll(TOOL_OUTPUT_PATH)) {
    const index = Number(match[1] ?? match[2] ?? match[3]);
    const item: unknown = input[index];
    if (item === undefined) continue;
    hasIndexedItem = true;
    if (isStructuredToolOutputItem(item)) return true;
  }
  return !hasIndexedItem && input.some(isStructuredToolOutputItem);
}

function usesStructuredToolOutput(request: LlmRequest): boolean {
  const options = request.protocol.options as OpenAIResponsesOptions | undefined;
  return request.content.messages.some(
    (message) => message.role === 'tool' && toolOutputUsesParts(message.content, options?.toolMessageConversion),
  );
}

export function extractTextToolOutput(request: LlmRequest): LlmRequest {
  if (!usesStructuredToolOutput(request)) return request;
  const options = (request.protocol.options ?? {}) as Record<string, unknown>;
  return {
    ...request,
    protocol: {
      ...request.protocol,
      options: {
        ...options,
        toolMessageConversion: 'extract_text',
      },
    },
  };
}

export const openAIResponsesToolOutputRecovery: LlmRecovery = {
  propose: ({ error, request, encodedRequest, appliedRecoveries, rawError }) => {
    if (
      appliedRecoveries.some(
        (entry) => entry.strategy === OPENAI_RESPONSES_TOOL_OUTPUT_RECOVERY_ID,
      )
    ) {
      return;
    }
    const message = error.message || (rawError instanceof Error ? rawError.message : '');
    if (!isOpenAIResponsesToolOutputValidationError(error, message)) return;
    if (!rejectedToolOutputUsesParts(encodedRequest, message)) return;
    if (extractTextToolOutput(request) === request) return;
    return {
      strategy: OPENAI_RESPONSES_TOOL_OUTPUT_RECOVERY_ID,
      action: 'extract_text',
      rewrite: extractTextToolOutput,
      reuse: { key: OPENAI_RESPONSES_TOOL_OUTPUT_RECOVERY_ID, when: 'success' },
    };
  },
};

export const openAIResponsesPipeline: PipelineSpec<
  OpenAIResponsesOptions,
  NativeMessage,
  NativeTool,
  OpenAIResponsesParams,
  Request
> = {
  media: openAIResponsesMedia,
  toolCallId: { normalize: (id) => sanitizeOpenAIResponsesCallId(id, 64), maxLength: 64 },
  legality: openAIResponsesModelLegality,
  cacheKey: (key) => ({ prompt_cache_key: key }),
  thinking: encodeThinking,
  responseFormat: (params, format) => ({
    ...params,
    text: { ...asRawObject(params.text), format: encodeResponseFormat(format) },
  }),
  maxOutputTokens: (cap) => ({ max_output_tokens: cap }),
  sampling: encodeSampling,
  tool: defaultTool,
  message: lowerMessage,
  flatten,
};
