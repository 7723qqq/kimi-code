import { v4 as randomUUID } from 'uuid';
import {
  NO_FINISH,
  type FinishInfo,
  type LlmRemoteErrorMessage,
  type TokenUsage,
} from '@moonshot-ai/core/llm/response';
import type { StreamedMessagePart } from '@moonshot-ai/core/llm/message';
import type { DecodeSink, Decoder } from '@moonshot-ai/core/llm/protocol/protocol';
import { isTransientHttpStatus, toLlmStreamErrorMessage } from '@moonshot-ai/core/llm/protocol/rules/status';
import { SESSION_TURN_LIMIT_EXCEEDED } from '@moonshot-ai/core/llm/policy/retry';

import {
  isContextOverflowErrorCode,
  isOpenAIInsufficientQuotaCode,
  isOpenAIOverloadedErrorCode,
  isOpenAIRateLimitErrorCode,
} from '../openai/decode';
import { RESPONSES_REASONING_TEXT_KEY } from './contract';

export type RawChunk = Record<string, unknown>;

export type RawResponse = Record<string, unknown>;

export type { OpenAIResponsesRawUsage as RawUsage } from './contract';

type RawObject = Record<string, unknown>;

type ResponseOutputItemView =
  | {
      type: 'message';
      content: RawObject[];
      itemId?: string;
      phase?: string;
    }
  | {
      type: 'function_call';
      itemId?: string;
      callId?: string;
      name?: string;
      arguments?: string | null;
      status?: string;
    }
  | {
      type: 'reasoning';
      itemId?: string;
      encryptedContent?: string;
      content: RawObject[];
      summary: RawObject[];
    }
  | {
      type: 'other';
    };

export function asRawObject(value: unknown): RawObject | null {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    return null;
  }
  return value as RawObject;
}

function readStringField(object: RawObject, key: string): string | undefined {
  const value = object[key];
  return typeof value === 'string' ? value : undefined;
}

function hasOwn(object: RawObject, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function readNullableStringField(object: RawObject, key: string): string | null | undefined {
  const value = object[key];
  if (value === null) return null;
  return typeof value === 'string' ? value : undefined;
}

function readNumberField(object: RawObject, key: string): number | undefined {
  const value = object[key];
  return typeof value === 'number' ? value : undefined;
}

function readObjectField(object: RawObject, key: string): RawObject | undefined {
  return asRawObject(object[key]) ?? undefined;
}

function readObjectArrayField(object: RawObject, key: string): RawObject[] | undefined {
  const value = object[key];
  if (!Array.isArray(value)) return undefined;
  return value.flatMap((item) => {
    const objectItem = asRawObject(item);
    return objectItem === null ? [] : [objectItem];
  });
}

function failResponsesDecode(context: string, detail: string): never {
  throw new Error(`OpenAI Responses decode error: ${context} ${detail}`);
}

function requireStringField(object: RawObject, key: string, context: string): string {
  const value = readStringField(object, key);
  if (value === undefined) {
    failResponsesDecode(`${context}.${key}`, 'must be a string.');
  }
  return value;
}

function requireObjectField(object: RawObject, key: string, context: string): RawObject {
  const value = readObjectField(object, key);
  if (value === undefined) {
    failResponsesDecode(`${context}.${key}`, 'must be an object.');
  }
  return value;
}

function readResponseOutputItem(value: unknown, context: string): ResponseOutputItemView {
  const item = asRawObject(value);
  if (item === null) {
    failResponsesDecode(context, 'must be an object.');
  }

  const type = requireStringField(item, 'type', context);

  if (type === 'message') {
    return {
      type,
      content: readObjectArrayField(item, 'content') ?? [],
      itemId: readStringField(item, 'id'),
      phase: readStringField(item, 'phase'),
    };
  }

  if (type === 'function_call') {
    return {
      type,
      itemId: readStringField(item, 'id'),
      callId: readStringField(item, 'call_id'),
      name: readStringField(item, 'name'),
      arguments: readNullableStringField(item, 'arguments'),
      status: readStringField(item, 'status'),
    };
  }

  if (type === 'reasoning') {
    return {
      type,
      itemId: readStringField(item, 'id'),
      encryptedContent: readStringField(item, 'encrypted_content'),
      content: readObjectArrayField(item, 'content') ?? [],
      summary: readObjectArrayField(item, 'summary') ?? [],
    };
  }

  return { type: 'other' };
}

function responseStreamIndex(
  itemId: string | undefined,
  outputIndex: number | undefined,
): string | number | undefined {
  return itemId ?? outputIndex;
}

function reasoningIndexKeys(itemId: string | undefined, outputIndex: number | undefined): string[] {
  return [
    ...(itemId === undefined ? [] : [`id:${itemId}`]),
    ...(outputIndex === undefined ? [] : [`index:${outputIndex}`]),
  ];
}

function reasoningItemTexts(item: { summary: RawObject[]; content: RawObject[] }): {
  kind: 'summary' | 'text';
  texts: string[];
} {
  const summaries = item.summary.flatMap((summary) => {
    const text = readStringField(summary, 'text');
    return text === undefined ? [] : [text];
  });
  if (summaries.some((text) => text.length > 0)) {
    return { kind: 'summary', texts: summaries };
  }
  const texts = item.content.flatMap((part) => {
    const text = readStringField(part, 'text');
    return readStringField(part, 'type') === RESPONSES_REASONING_TEXT_KEY && text !== undefined
      ? [text]
      : [];
  });
  return { kind: 'text', texts };
}

function formatResponseStreamIndex(streamIndex: string | number | undefined): string {
  return streamIndex === undefined ? '<unindexed>' : String(streamIndex);
}

function requireFunctionCallName(item: { name?: string }): string {
  if (item.name === undefined) {
    throw new Error('OpenAI Responses function_call item is missing a name.');
  }
  return item.name;
}

function functionCallId(callId: string | undefined): string {
  return callId === undefined || callId.length === 0 ? randomUUID() : callId;
}

const EMBEDDED_STATUS_CODE_RE = /\bstatus_code\s*[:=]\s*(\d{3})\b/;

function readEmbeddedStatusCode(message: string): number | undefined {
  const match = EMBEDDED_STATUS_CODE_RE.exec(message);
  return match === null ? undefined : Number(match[1]);
}

function errorFromOpenAIResponsesEvent(
  code: string | null,
  message: string,
): LlmRemoteErrorMessage {
  const statusInfo = {
    requestId: null,
    retryAfterMs: null,
    headers: null,
  };
  if (isContextOverflowErrorCode(code)) {
    return { kind: 'context_overflow', message, retryable: false, ...statusInfo };
  }
  if (isOpenAIInsufficientQuotaCode(code)) {
    return { kind: 'quota_exhausted', message, retryable: false, ...statusInfo };
  }
  if (isOpenAIOverloadedErrorCode(code)) {
    return { kind: 'overloaded', message, retryable: true, ...statusInfo };
  }
  const embeddedStatus = readEmbeddedStatusCode(message);
  if (code === SESSION_TURN_LIMIT_EXCEEDED && (embeddedStatus === undefined || embeddedStatus === 400)) {
    return { kind: 'status', code, message, retryable: false, ...statusInfo };
  }
  if (isOpenAIRateLimitErrorCode(code) || (code !== null && embeddedStatus === 429)) {
    return { kind: 'rate_limit', message, retryable: true, ...statusInfo };
  }
  if (code !== null && embeddedStatus !== undefined) {
    return toLlmStreamErrorMessage({
      businessCode: embeddedStatus,
      message,
      retryable: isTransientHttpStatus(embeddedStatus),
      ...statusInfo,
    });
  }
  if (code === 'invalid_api_key' || code === 'unauthorized' || code === 'authentication_error') {
    return { kind: 'auth', message, retryable: false, ...statusInfo };
  }
  if (
    code !== null &&
    (code.startsWith('invalid_request') ||
      code === 'invalid_prompt' ||
      code === 'content_policy_violation')
  ) {
    return { kind: 'provider', message, retryable: false };
  }
  return toLlmStreamErrorMessage({ message, retryable: true, ...statusInfo });
}

function parseNestedGatewayStreamError(message: string):
  | {
      code: string | null;
      message: string;
    }
  | undefined {
  const marker = 'received error while streaming:';
  const markerIndex = message.indexOf(marker);
  const jsonText = markerIndex === -1 ? message.trim() : message.slice(markerIndex + marker.length).trim();
  if (!jsonText.startsWith('{') || !jsonText.endsWith('}')) return undefined;

  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    return undefined;
  }

  const error = asRawObject(parsed);
  if (error === null) return undefined;

  const nestedMessage = readStringField(error, 'message');
  if (nestedMessage === undefined) return undefined;

  return {
    code: readNullableStringField(error, 'code') ?? null,
    message: nestedMessage,
  };
}

function malformedStreamErrorEvent(message: string): LlmRemoteErrorMessage {
  const nested = parseNestedGatewayStreamError(message);
  if (nested !== undefined) {
    return errorFromOpenAIResponsesEvent(nested.code, nested.message);
  }

  return errorFromOpenAIResponsesEvent(null, message);
}

function readResponsesFailedResponseError(response: RawObject):
  | {
      code: string | null;
      message: string;
    }
  | undefined {
  const error = readObjectField(response, 'error');
  if (error !== undefined) {
    const code = readNullableStringField(error, 'code') ?? null;
    const message = readStringField(error, 'message') ?? '';
    return { code, message };
  }
  return undefined;
}

function normalizeResponsesFinish(
  status: string | undefined,
  incompleteReason: string | undefined,
): FinishInfo {
  if (status === 'completed') {
    return { finishReason: 'completed', rawFinishReason: 'completed' };
  }
  if (status === 'incomplete') {
    if (incompleteReason === 'max_output_tokens') {
      return { finishReason: 'truncated', rawFinishReason: 'max_output_tokens' };
    }
    if (incompleteReason === 'content_filter') {
      return { finishReason: 'filtered', rawFinishReason: 'content_filter' };
    }
    return { finishReason: 'other', rawFinishReason: incompleteReason ?? 'incomplete' };
  }
  if (status === 'failed') {
    return { finishReason: 'other', rawFinishReason: 'failed' };
  }
  return NO_FINISH;
}

export function parseUsage(usage: RawObject | null | undefined): Partial<TokenUsage> | undefined {
  if (usage === null || usage === undefined) {
    return undefined;
  }
  const inputTokens = readNumberField(usage, 'input_tokens') ?? 0;
  const outputTokens = readNumberField(usage, 'output_tokens') ?? 0;
  const details = readObjectField(usage, 'input_tokens_details') ?? {};
  const inputCacheRead = readNumberField(details, 'cached_tokens');
  const inputCacheCreation = readNumberField(details, 'cache_write_tokens') ?? 0;
  return {
    inputOther: inputTokens - (inputCacheRead ?? 0) - inputCacheCreation,
    output: outputTokens,
    inputCacheRead,
    inputCacheCreation,
    raw: usage,
  };
}

function failedResponseError(response: RawObject): LlmRemoteErrorMessage {
  const error = readResponsesFailedResponseError(response);
  if (error !== undefined) {
    return errorFromOpenAIResponsesEvent(error.code, error.message);
  }
  return { kind: 'provider', message: '', retryable: true };
}

function replayOutputItem(value: RawObject, outputIndex: number): RawChunk[] {
  const item = readResponseOutputItem(value, `response.output[${outputIndex}]`);
  switch (item.type) {
    case 'message':
      return [
        { type: 'response.output_item.added', output_index: outputIndex, item: value },
        ...item.content.flatMap((content) => {
          const text = readStringField(content, 'text');
          return readStringField(content, 'type') === 'output_text' && text !== undefined
            ? [
                {
                  type: 'response.output_text.delta',
                  delta: text,
                  output_index: outputIndex,
                  ...(item.itemId === undefined ? {} : { item_id: item.itemId }),
                },
              ]
            : [];
        }),
      ];
    case 'function_call':
      return [
        { type: 'response.output_item.added', output_index: outputIndex, item: value },
        { type: 'response.output_item.done', output_index: outputIndex, item: value },
      ];
    case 'reasoning': {
      const reasoning = reasoningItemTexts(item);
      if (reasoning.kind === 'summary') {
        return [
          ...item.summary.flatMap((summary, summaryIndex) => {
            const text = readStringField(summary, 'text');
            return text === undefined
              ? []
              : [
                  {
                    type: 'response.reasoning_summary_text.delta',
                    delta: text,
                    output_index: outputIndex,
                    summary_index: summaryIndex,
                    ...(item.itemId === undefined ? {} : { item_id: item.itemId }),
                  },
                ];
          }),
          { type: 'response.output_item.done', output_index: outputIndex, item: value },
        ];
      }
      return [
        ...reasoning.texts.map((delta) => {
          const chunk: RawChunk = {
            type: 'response.reasoning_text.delta',
            delta,
            output_index: outputIndex,
          };
          if (item.itemId !== undefined) chunk['item_id'] = item.itemId;
          return chunk;
        }),
        { type: 'response.output_item.done', output_index: outputIndex, item: value },
      ];
    }
    case 'other':
      return [];
  }
}

function terminalEventType(status: string | undefined): string {
  if (status === undefined || status === 'completed') return 'response.completed';
  if (status === 'failed') return 'response.failed';
  if (status === 'incomplete') return 'response.incomplete';
  if (status === 'cancelled') return 'response.cancelled';
  failResponsesDecode('response.status', `has unsupported terminal status "${status ?? 'missing'}".`);
}

export function replay(response: RawResponse): RawChunk[] {
  const status = readStringField(response, 'status');
  const output =
    status === 'failed' || status === 'cancelled'
      ? []
      : (readObjectArrayField(response, 'output') ?? []).flatMap((value, index) => replayOutputItem(value, index));
  return [...output, { type: terminalEventType(status), response }];
}

export function createDecoder(sink: DecodeSink): Decoder<RawChunk> {
  const functionCallArgumentsByIndex = new Map<number | string, string>();
  const messageMetaByIndex = new Map<number | string, { itemId?: string; phase?: string }>();
  const textByChannel = new Map<string, string>();
  const channelAlias = new Map<string, string>();
  let unindexedFunctionCallArguments: string | undefined;
  const pendingFunctionParts = new Map<number | string, string[]>();
  const pendingFunctionFinals = new Map<number | string, string>();
  let pendingUnindexedParts: string[] = [];
  let pendingUnindexedFinal: string | undefined;
  const streamedReasoningKeys = new Map<string, string | undefined>();
  let unindexedReasoningStreamed = false;
  let unindexedReasoningKey: string | undefined;

  const streamedReasoningKey = (
    keys: readonly string[],
    fallback: 'summary' | 'text',
    hasTexts: boolean,
  ): string | undefined => {
    for (const key of keys) {
      if (streamedReasoningKeys.has(key)) return streamedReasoningKeys.get(key);
    }
    if (unindexedReasoningStreamed) return unindexedReasoningKey;
    return fallback === 'text' && hasTexts ? RESPONSES_REASONING_TEXT_KEY : undefined;
  };

  const markReasoningStreamed = (
    keys: readonly string[],
    reasoningKey?: string,
  ): void => {
    if (keys.length === 0) {
      unindexedReasoningStreamed = true;
      unindexedReasoningKey = reasoningKey;
      return;
    }
    for (const key of keys) streamedReasoningKeys.set(key, reasoningKey);
  };

  const channelKey = (
    itemId: string | undefined,
    outputIndex: number | undefined,
    channel: string,
  ): string => {
    const keys: string[] = [];
    if (itemId !== undefined) keys.push(`${itemId}:${channel}`);
    if (outputIndex !== undefined) keys.push(`idx:${outputIndex}:${channel}`);
    if (itemId !== undefined && outputIndex === undefined) {
      for (const [index, meta] of messageMetaByIndex) {
        if (meta.itemId === itemId) keys.push(`idx:${index}:${channel}`);
      }
    }
    if (outputIndex !== undefined && itemId === undefined) {
      const meta = messageMetaByIndex.get(outputIndex);
      if (meta?.itemId !== undefined) keys.push(`${meta.itemId}:${channel}`);
    }
    if (keys.length === 0) keys.push(`__default__:${channel}`);
    const firstKey = keys[0] ?? `__default__:${channel}`;
    const existing = keys
      .map((key) => channelAlias.get(key) ?? key)
      .find((key) => textByChannel.has(key));
    const canonical = existing ?? channelAlias.get(firstKey) ?? firstKey;
    for (const key of keys) channelAlias.set(key, canonical);
    return canonical;
  };
  const appendChannelText = (key: string, delta: string): void => {
    textByChannel.set(key, (textByChannel.get(key) ?? '') + delta);
  };
  const finalChannelSuffix = (key: string, finalText: string): string => {
    const accumulated = textByChannel.get(key) ?? '';
    if (!finalText.startsWith(accumulated)) return '';
    textByChannel.set(key, finalText);
    return finalText.slice(accumulated.length);
  };

  const hasFunctionCallArguments = (streamIndex: number | string | undefined): boolean =>
    streamIndex === undefined
      ? unindexedFunctionCallArguments !== undefined
      : functionCallArgumentsByIndex.has(streamIndex);

  const getFunctionCallArguments = (streamIndex: number | string | undefined): string =>
    streamIndex === undefined
      ? (unindexedFunctionCallArguments as string)
      : functionCallArgumentsByIndex.get(streamIndex)!;

  const setFunctionCallArguments = (
    streamIndex: number | string | undefined,
    argumentsValue: string,
  ): void => {
    if (streamIndex === undefined) {
      unindexedFunctionCallArguments = argumentsValue;
    } else {
      functionCallArgumentsByIndex.set(streamIndex, argumentsValue);
    }
  };

  const appendFunctionCallArguments = (
    streamIndex: number | string | undefined,
    argumentsPart: string,
    context: string,
  ): void => {
    if (!hasFunctionCallArguments(streamIndex)) {
      failResponsesDecode(
        context,
        `received function-call arguments for unknown stream index ${formatResponseStreamIndex(streamIndex)}.`,
      );
    }
    setFunctionCallArguments(streamIndex, getFunctionCallArguments(streamIndex) + argumentsPart);
  };

  const finalArgumentsSuffix = (
    streamIndex: number | string | undefined,
    finalArguments: string,
    context: string,
  ): StreamedMessagePart[] => {
    if (!hasFunctionCallArguments(streamIndex)) {
      failResponsesDecode(
        context,
        `received final function-call arguments for unknown stream index ${formatResponseStreamIndex(streamIndex)}.`,
      );
    }

    const accumulatedArguments = getFunctionCallArguments(streamIndex);
    if (finalArguments === accumulatedArguments) {
      return [];
    }

    if (!finalArguments.startsWith(accumulatedArguments)) {
      throw new Error(
        `OpenAI Responses final function-call arguments for stream index ${formatResponseStreamIndex(
          streamIndex,
        )} do not match the streamed argument deltas.`,
      );
    }

    const suffix = finalArguments.slice(accumulatedArguments.length);
    setFunctionCallArguments(streamIndex, finalArguments);
    if (suffix.length === 0) {
      return [];
    }

    return [{ type: 'tool_call_part', argumentsPart: suffix, index: streamIndex }];
  };

  const hasPendingFunctionArguments = (streamIndex: number | string | undefined): boolean =>
    streamIndex === undefined
      ? pendingUnindexedParts.length > 0 || pendingUnindexedFinal !== undefined
      : (pendingFunctionParts.get(streamIndex)?.length ?? 0) > 0 ||
        pendingFunctionFinals.has(streamIndex);

  const bufferFunctionArgumentsPart = (
    streamIndex: number | string | undefined,
    part: string,
  ): void => {
    if (streamIndex === undefined) {
      pendingUnindexedParts.push(part);
      return;
    }
    const parts = pendingFunctionParts.get(streamIndex) ?? [];
    parts.push(part);
    pendingFunctionParts.set(streamIndex, parts);
  };

  const bufferFinalFunctionArguments = (
    streamIndex: number | string | undefined,
    finalArguments: string,
  ): void => {
    if (streamIndex === undefined) {
      pendingUnindexedFinal = finalArguments;
      return;
    }
    pendingFunctionFinals.set(streamIndex, finalArguments);
  };

  const flushPendingFunctionArguments = (streamIndex: number | string | undefined): void => {
    if (!hasPendingFunctionArguments(streamIndex)) return;
    const parts =
      streamIndex === undefined ? pendingUnindexedParts : pendingFunctionParts.get(streamIndex) ?? [];
    const final =
      streamIndex === undefined ? pendingUnindexedFinal : pendingFunctionFinals.get(streamIndex);
    if (streamIndex === undefined) {
      pendingUnindexedParts = [];
      pendingUnindexedFinal = undefined;
    } else {
      pendingFunctionParts.delete(streamIndex);
      pendingFunctionFinals.delete(streamIndex);
    }
    for (const part of parts) {
      appendFunctionCallArguments(streamIndex, part, 'response.function_call_arguments.delta');
      sink.onDelta({ type: 'tool_call_part', argumentsPart: part, index: streamIndex });
    }
    if (final !== undefined) {
      for (const part of finalArgumentsSuffix(streamIndex, final, 'response.function_call_arguments.done')) {
        sink.onDelta(part);
      }
    }
  };

  const pushEvent = (chunk: RawChunk): void => {
    const event = asRawObject(chunk);
    if (event === null) {
      return;
    }
    const eventResponse = readObjectField(event, 'response');
    const model = eventResponse && readStringField(eventResponse, 'model');
    if (model) sink.onResponseModel?.(model);
    const messageId = eventResponse === undefined ? undefined : readStringField(eventResponse, 'id');
    if (messageId !== undefined) {
      sink.onMessageId(messageId);
    }
    const type = readStringField(event, 'type');
    const responseUsage =
      eventResponse === undefined ? undefined : readObjectField(eventResponse, 'usage');
    const usage = parseUsage(
      type === 'response.completed' || type === 'response.incomplete'
        ? responseUsage
        : (responseUsage ?? readObjectField(event, 'usage')),
    );
    if (usage !== undefined) {
      sink.onUsage(usage);
    }
    if (type === undefined) {
      if (!hasOwn(event, 'type')) {
        const message = readStringField(event, 'message');
        if (message !== undefined) {
          sink.onError(malformedStreamErrorEvent(message));
          return;
        }
      }
      failResponsesDecode('stream event.type', 'must be a string.');
    }

    switch (type) {
      case 'response.output_text.delta': {
        const meta = { itemId: readStringField(event, 'item_id'), phase: undefined as string | undefined };
        const outputIndex = readNumberField(event, 'output_index');
        const indexed = outputIndex === undefined ? undefined : messageMetaByIndex.get(outputIndex);
        meta.itemId ??= indexed?.itemId;
        meta.phase = indexed?.phase;
        const deltaText = requireStringField(event, 'delta', type);
        appendChannelText(
          channelKey(readStringField(event, 'item_id'), outputIndex, 'text'),
          deltaText,
        );
        sink.onDelta({
          type: 'text',
          text: deltaText,
          ...(meta.itemId === undefined && meta.phase === undefined
            ? {}
            : { meta: { itemId: meta.itemId, phase: meta.phase } }),
        });
        return;
      }
      case 'response.output_text.done': {
        const finalText = readStringField(event, 'text');
        if (finalText !== undefined) {
          const doneIndex = readNumberField(event, 'output_index');
          const suffix = finalChannelSuffix(
            channelKey(readStringField(event, 'item_id'), doneIndex, 'text'),
            finalText,
          );
          if (suffix.length > 0) {
            const indexed = doneIndex === undefined ? undefined : messageMetaByIndex.get(doneIndex);
            const itemId = readStringField(event, 'item_id') ?? indexed?.itemId;
            const phase = indexed?.phase;
            sink.onDelta({
              type: 'text',
              text: suffix,
              ...(itemId === undefined && phase === undefined
                ? {}
                : { meta: { itemId, phase } }),
            });
          }
        }
        return;
      }
      case 'response.content_part.added': {
        const part = readObjectField(event, 'part');
        if (part !== undefined && readStringField(part, 'type') === RESPONSES_REASONING_TEXT_KEY) {
          const itemId = readStringField(event, 'item_id');
          sink.onDelta({
            type: 'think',
            think: '',
            reasoningKey: RESPONSES_REASONING_TEXT_KEY,
            ...(itemId === undefined ? {} : { meta: { itemId } }),
          });
        }
        return;
      }
      case 'response.output_item.added': {
        const item = readResponseOutputItem(event['item'], `${type}.item`);
        const outputIndex = readNumberField(event, 'output_index');
        if (item.type === 'message') {
          if (outputIndex !== undefined) {
            messageMetaByIndex.set(outputIndex, { itemId: item.itemId, phase: item.phase });
          }
          return;
        }
        if (item.type === 'reasoning' && outputIndex !== undefined) {
          messageMetaByIndex.set(outputIndex, { itemId: item.itemId });
        }
        if (item.type !== 'function_call') {
          return;
        }
        const streamIndex = responseStreamIndex(item.itemId, outputIndex);
        setFunctionCallArguments(streamIndex, item.arguments ?? '');
        sink.onDelta({
          type: 'function',
          id: functionCallId(item.callId),
          name: requireFunctionCallName(item),
          arguments: item.arguments ?? null,
          _streamIndex: streamIndex,
          ...(item.itemId === undefined && item.status === undefined
            ? {}
            : { extras: { itemId: item.itemId, status: item.status } }),
        });
        flushPendingFunctionArguments(streamIndex);
        return;
      }
      case 'response.output_item.done': {
        const item = readResponseOutputItem(event['item'], `${type}.item`);
        const outputIndex = readNumberField(event, 'output_index');
        if (item.type === 'reasoning') {
          const keys = reasoningIndexKeys(item.itemId, outputIndex);
          const reasoning = reasoningItemTexts(item);
          const alreadyStreamed =
            unindexedReasoningStreamed || keys.some((key) => streamedReasoningKeys.has(key));
          const reasoningKey = streamedReasoningKey(
            keys,
            reasoning.kind,
            reasoning.texts.length > 0,
          );
          const provenance = reasoningKey === undefined ? {} : { reasoningKey };
          const itemMeta = item.itemId === undefined ? {} : { meta: { itemId: item.itemId } };
          if (reasoning.kind === 'summary') {
            for (const [summaryIndex, summaryPart] of item.summary.entries()) {
              const summaryText = readStringField(summaryPart, 'text');
              if (summaryText === undefined) continue;
              const suffix = finalChannelSuffix(
                channelKey(item.itemId, outputIndex, `summary:${summaryIndex}`),
                summaryText,
              );
              if (suffix.length > 0) {
                sink.onDelta({
                  type: 'think',
                  think: suffix,
                  ...itemMeta,
                });
              }
            }
          } else if (!alreadyStreamed) {
            for (const text of reasoning.texts) {
              sink.onDelta({ type: 'think', think: text, ...provenance, ...itemMeta });
            }
          }
          sink.onDelta({
            type: 'think',
            think: '',
            encrypted: item.encryptedContent,
            ...provenance,
            ...itemMeta,
          });
          return;
        }
        if (item.type === 'message') {
          const finalText = item.content
            .map((part) => readStringField(part, 'text') ?? '')
            .join('');
          const suffix = finalChannelSuffix(
            channelKey(item.itemId, outputIndex, 'text'),
            finalText,
          );
          if (suffix.length > 0) {
            const indexed =
              outputIndex === undefined ? undefined : messageMetaByIndex.get(outputIndex);
            const itemId = item.itemId ?? indexed?.itemId;
            const phase = item.phase ?? indexed?.phase;
            sink.onDelta({
              type: 'text',
              text: suffix,
              ...(itemId === undefined && phase === undefined
                ? {}
                : { meta: { itemId, phase } }),
            });
          }
          return;
        }
        if (item.type === 'function_call') {
          const streamIndex = responseStreamIndex(item.itemId, outputIndex);
          if (!hasFunctionCallArguments(streamIndex)) {
            setFunctionCallArguments(streamIndex, '');
            sink.onDelta({
              type: 'function',
              id: functionCallId(item.callId),
              name: requireFunctionCallName(item),
              arguments: '',
              _streamIndex: streamIndex,
              ...(item.itemId === undefined && item.status === undefined
                ? {}
                : { extras: { itemId: item.itemId, status: item.status } }),
            });
          }
          flushPendingFunctionArguments(streamIndex);
          if (typeof item.arguments === 'string') {
            for (const part of finalArgumentsSuffix(streamIndex, item.arguments, type)) {
              sink.onDelta(part);
            }
          }
          sink.onToolCallEnd(streamIndex);
        }
        return;
      }
      case 'response.function_call_arguments.delta': {
        const streamIndex = responseStreamIndex(
          readStringField(event, 'item_id'),
          readNumberField(event, 'output_index'),
        );
        const argumentsPart = requireStringField(event, 'delta', type);
        if (!hasFunctionCallArguments(streamIndex)) {
          bufferFunctionArgumentsPart(streamIndex, argumentsPart);
          return;
        }
        appendFunctionCallArguments(streamIndex, argumentsPart, type);
        sink.onDelta({ type: 'tool_call_part', argumentsPart, index: streamIndex });
        return;
      }
      case 'response.function_call_arguments.done': {
        const functionArguments = requireStringField(event, 'arguments', type);
        const streamIndex = responseStreamIndex(
          readStringField(event, 'item_id'),
          readNumberField(event, 'output_index'),
        );
        if (!hasFunctionCallArguments(streamIndex)) {
          bufferFinalFunctionArguments(streamIndex, functionArguments);
          return;
        }
        for (const part of finalArgumentsSuffix(streamIndex, functionArguments, type)) {
          sink.onDelta(part);
        }
        return;
      }
      case 'response.reasoning_summary_part.added': {
        const outputIndex = readNumberField(event, 'output_index');
        const indexed =
          outputIndex === undefined ? undefined : messageMetaByIndex.get(outputIndex);
        const itemId = readStringField(event, 'item_id') ?? indexed?.itemId;
        sink.onDelta({
          type: 'think',
          think: '',
          ...(itemId === undefined ? {} : { meta: { itemId } }),
        });
        return;
      }
      case 'response.reasoning_summary_text.delta': {
        const deltaText = requireStringField(event, 'delta', type);
        const summaryItemId = readStringField(event, 'item_id');
        const summaryKeys = reasoningIndexKeys(
          summaryItemId,
          readNumberField(event, 'output_index'),
        );
        markReasoningStreamed(summaryKeys);
        appendChannelText(
          channelKey(
            summaryItemId,
            readNumberField(event, 'output_index'),
            `summary:${readNumberField(event, 'summary_index') ?? 0}`,
          ),
          deltaText,
        );
        sink.onDelta({
          type: 'think',
          think: deltaText,
          ...(summaryItemId === undefined ? {} : { meta: { itemId: summaryItemId } }),
        });
        return;
      }
      case 'response.reasoning_summary_text.done': {
        const finalText = readStringField(event, 'text');
        if (finalText !== undefined) {
          const suffix = finalChannelSuffix(
            channelKey(
              readStringField(event, 'item_id'),
              readNumberField(event, 'output_index'),
              `summary:${readNumberField(event, 'summary_index') ?? 0}`,
            ),
            finalText,
          );
          if (suffix.length > 0) {
            const doneItemId = readStringField(event, 'item_id');
            sink.onDelta({
              type: 'think',
              think: suffix,
              ...(doneItemId === undefined ? {} : { meta: { itemId: doneItemId } }),
            });
          }
        }
        return;
      }
      case 'response.reasoning_text.delta': {
        const deltaText = requireStringField(event, 'delta', type);
        const reasoningItemId = readStringField(event, 'item_id');
        markReasoningStreamed(
          reasoningIndexKeys(reasoningItemId, readNumberField(event, 'output_index')),
          RESPONSES_REASONING_TEXT_KEY,
        );
        appendChannelText(
          channelKey(
            reasoningItemId,
            readNumberField(event, 'output_index'),
            'reasoning-text',
          ),
          deltaText,
        );
        sink.onDelta({
          type: 'think',
          think: deltaText,
          reasoningKey: RESPONSES_REASONING_TEXT_KEY,
          ...(reasoningItemId === undefined ? {} : { meta: { itemId: reasoningItemId } }),
        });
        return;
      }
      case 'response.reasoning_text.done': {
        const finalText = readStringField(event, 'text');
        if (finalText !== undefined) {
          const doneItemId = readStringField(event, 'item_id');
          const suffix = finalChannelSuffix(
            channelKey(
              doneItemId,
              readNumberField(event, 'output_index'),
              'reasoning-text',
            ),
            finalText,
          );
          if (suffix.length > 0) {
            markReasoningStreamed(
              reasoningIndexKeys(doneItemId, readNumberField(event, 'output_index')),
              RESPONSES_REASONING_TEXT_KEY,
            );
            sink.onDelta({
              type: 'think',
              think: suffix,
              reasoningKey: RESPONSES_REASONING_TEXT_KEY,
              ...(doneItemId === undefined ? {} : { meta: { itemId: doneItemId } }),
            });
          }
        }
        return;
      }
      case 'response.completed':
      case 'response.incomplete': {
        const status = eventResponse === undefined ? undefined : readStringField(eventResponse, 'status');
        const incompleteDetails =
          eventResponse === undefined ? undefined : readObjectField(eventResponse, 'incomplete_details');
        const reason =
          incompleteDetails === undefined
            ? undefined
            : readStringField(incompleteDetails, 'reason');
        sink.onFinish(
          normalizeResponsesFinish(status ?? type.slice('response.'.length), reason),
        );
        return;
      }
      case 'error': {
        const message = requireStringField(event, 'message', type);
        sink.onError(
          errorFromOpenAIResponsesEvent(readNullableStringField(event, 'code') ?? null, message),
        );
        return;
      }
      case 'response.cancelled':
        sink.onError({
          kind: 'provider',
          message: 'OpenAI Responses background response was cancelled.',
          retryable: false,
        });
        return;
      case 'response.failed':
        sink.onError(failedResponseError(requireObjectField(event, 'response', type)));
        return;
      default:
        return;
    }
  };

  const push = (chunk: RawChunk): void => {
    try {
      pushEvent(chunk);
    } catch (error) {
      sink.onError({
        kind: 'provider',
        message: error instanceof Error ? error.message : String(error),
        retryable: false,
      });
    }
  };

  return {
    push,
    end: () => {
      const pendingIndex =
        pendingUnindexedParts.length > 0 || pendingUnindexedFinal !== undefined
          ? undefined
          : (pendingFunctionParts.keys().next().value ?? pendingFunctionFinals.keys().next().value);
      if (
        pendingUnindexedParts.length > 0 ||
        pendingUnindexedFinal !== undefined ||
        pendingFunctionParts.size > 0 ||
        pendingFunctionFinals.size > 0
      ) {
        failResponsesDecode(
          'stream end',
          `received function-call arguments for unknown stream index ${formatResponseStreamIndex(pendingIndex)}.`,
        );
      }
    },
  };
}
