import {
  APIConnectionError as RawAnthropicSDKConnectionError,
  APIConnectionTimeoutError as RawAnthropicSDKConnectionTimeoutError,
  APIError as RawAnthropicSDKAPIError,
} from '@anthropic-ai/sdk';
import {
  type LlmRemoteErrorMessage,
  NO_FINISH,
  type FinishInfo,
  type FinishReason,
  type TokenUsage,
} from '@moonshot-ai/core/llm/response';
import { v4 as randomUUID } from 'uuid';

import { headersToRecord, parseRetryAfterMs } from '@moonshot-ai/core/llm/protocol/kit/http';
import type { DecodeSink, Decoder } from '@moonshot-ai/core/llm/protocol/protocol';
import {
  isTransientHttpStatus,
  toLlmStatusErrorMessage,
  toLlmStreamErrorMessage,
  isUnreachableConnection,
  sanitizeTransportErrorMessage,
  toLlmTransportErrorMessage,
  toLlmUnparsedStatusErrorMessage,
} from '@moonshot-ai/core/llm/protocol/rules/status';

export type RawUsage = {
  input_tokens?: number | null;
  output_tokens?: number | null;
  cache_read_input_tokens?: number | null;
  cache_creation_input_tokens?: number | null;
};

export type RawBlock = {
  type: string;
  text?: string;
  thinking?: string;
  signature?: string;
  data?: string;
  id?: string;
  name?: string;
  input?: unknown;
};

export type RawResponse = {
  id?: string;
  model?: string;
  stop_reason?: string | null;
  usage?: RawUsage;
  content?: RawBlock[];
};

export type RawChunk = {
  type: string;
  index?: number;
  content_block?: RawBlock;
  delta?: {
    type?: string;
    text?: string;
    thinking?: string;
    partial_json?: string;
    signature?: string;
    stop_reason?: string | null;
    stop_sequence?: string | null;
  };
  message?: { id?: string; model?: string; usage?: RawUsage };
  usage?: RawUsage;
  error?: { type?: unknown; message?: unknown; code?: unknown };
};

function normalizeStopReason(raw: string | null | undefined): FinishInfo {
  if (raw === null || raw === undefined) {
    return NO_FINISH;
  }
  const finishReason: FinishReason = (() => {
    switch (raw) {
      case 'end_turn':
      case 'stop_sequence':
        return 'completed';
      case 'max_tokens':
        return 'truncated';
      case 'tool_use':
        return 'tool_calls';
      case 'pause_turn':
        return 'paused';
      case 'refusal':
        return 'filtered';
      default:
        return 'other';
    }
  })();
  return { finishReason, rawFinishReason: raw };
}

function parseUsage(usage: RawUsage | undefined): Partial<TokenUsage> | undefined {
  if (usage === undefined) {
    return undefined;
  }
  const patch: Partial<TokenUsage> = { raw: usage as Record<string, unknown> };
  if (typeof usage.input_tokens === 'number') {
    patch.inputOther = usage.input_tokens;
  }
  if (typeof usage.output_tokens === 'number') {
    patch.output = usage.output_tokens;
  }
  if (typeof usage.cache_read_input_tokens === 'number') {
    patch.inputCacheRead = usage.cache_read_input_tokens;
  }
  if (typeof usage.cache_creation_input_tokens === 'number') {
    patch.inputCacheCreation = usage.cache_creation_input_tokens;
  }
  return patch;
}

function replayBlockDeltas(block: RawBlock, index: number): RawChunk[] {
  switch (block.type) {
    case 'thinking':
      return block.signature
        ? [
            {
              type: 'content_block_delta',
              index,
              delta: { type: 'signature_delta', signature: block.signature },
            },
          ]
        : [];
    case 'tool_use':
      return block.input === undefined
        ? []
        : [
            {
              type: 'content_block_delta',
              index,
              delta: { type: 'input_json_delta', partial_json: JSON.stringify(block.input) },
            },
          ];
    default:
      return [];
  }
}

export function replay(response: RawResponse): RawChunk[] {
  const blocks = (response.content ?? []).flatMap((block, index): RawChunk[] => [
    { type: 'content_block_start', index, content_block: block },
    ...replayBlockDeltas(block, index),
    { type: 'content_block_stop', index },
  ]);
  return [
    { type: 'message_start', message: { id: response.id, model: response.model } },
    ...blocks,
    { type: 'message_delta', usage: response.usage, delta: { stop_reason: response.stop_reason } },
  ];
}

export function createDecoder(sink: DecodeSink): Decoder<RawChunk> {
  const toolUseIndexes = new Set<number>();
  const push = (chunk: RawChunk): void => {
    if (chunk.type === 'error') {
      sink.onError(anthropicStreamErrorMessage(chunk.error));
      return;
    }
    if (chunk.type === 'content_block_stop') {
      const index = chunk.index ?? 0;
      if (toolUseIndexes.delete(index)) {
        sink.onToolCallEnd(index);
      }
      return;
    }
    if (chunk.type === 'message_start') {
      const model = chunk.message?.model;
      if (typeof model === 'string') sink.onResponseModel?.(model);
      const messageId = chunk.message?.id;
      if (typeof messageId === 'string' && messageId.length > 0) {
        sink.onMessageId(messageId);
      }
      const usage = parseUsage(chunk.message?.usage);
      if (usage !== undefined) {
        const inputUsage = { ...usage };
        delete inputUsage.output;
        sink.onUsage(inputUsage);
      }
      return;
    }
    if (chunk.type === 'message_delta') {
      const usage = parseUsage(chunk.usage);
      if (usage !== undefined) {
        sink.onUsage(usage);
      }
      const stopReason = chunk.delta?.stop_reason;
      if (stopReason !== undefined && stopReason !== null) {
        sink.onFinish(normalizeStopReason(stopReason));
      }
      return;
    }
    if (chunk.type === 'content_block_start' && chunk.content_block !== undefined) {
      const block = chunk.content_block;
      const index = chunk.index ?? 0;
      if (block.type === 'tool_use') {
        toolUseIndexes.add(index);
        sink.onDelta({
          type: 'function',
          id: block.id ?? randomUUID(),
          name: block.name ?? '',
          arguments: '',
          blockIndex: index,
          _streamIndex: index,
        });
        return;
      }
      if (block.type === 'thinking' && typeof block.thinking === 'string' && block.thinking) {
        sink.onDelta({ type: 'think', think: block.thinking, blockIndex: index });
        return;
      }
      if (block.type === 'redacted_thinking' && typeof block.data === 'string' && block.data) {
        sink.onDelta({
          type: 'think',
          think: '',
          encrypted: block.data,
          redacted: true,
          blockIndex: index,
        });
        return;
      }
      if (block.type === 'text' && typeof block.text === 'string' && block.text) {
        sink.onDelta({ type: 'text', text: block.text, blockIndex: index });
      }
      return;
    }
    if (chunk.type === 'content_block_delta' && chunk.delta !== undefined) {
      const delta = chunk.delta;
      const index = chunk.index ?? 0;
      if (delta.type === 'text_delta' && delta.text) {
        sink.onDelta({ type: 'text', text: delta.text, blockIndex: index });
        return;
      }
      if (delta.type === 'thinking_delta' && delta.thinking) {
        sink.onDelta({ type: 'think', think: delta.thinking, blockIndex: index });
        return;
      }
      if (delta.type === 'input_json_delta' && delta.partial_json) {
        sink.onDelta({
          type: 'tool_call_part',
          argumentsPart: delta.partial_json,
          index,
          blockIndex: index,
        });
        return;
      }
      if (delta.type === 'signature_delta' && delta.signature) {
        sink.onDelta({ type: 'think', think: '', encrypted: delta.signature, blockIndex: index });
      }
      return;
    }
  };
  return { push, end: () => {} };
}

function anthropicStreamErrorMessage(error: RawChunk['error']): LlmRemoteErrorMessage {
  const type = typeof error?.type === 'string' && error.type.length > 0 ? error.type : undefined;
  const message =
    typeof error?.message === 'string' && error.message.length > 0
      ? error.message
      : (type ?? 'Anthropic stream error');
  const statusInfo = { requestId: null, retryAfterMs: null, headers: null };
  if (type === undefined) {
    return toLlmStreamErrorMessage({ message, retryable: true });
  }
  switch (type) {
    case 'insufficient_quota':
    case 'exceeded_current_quota_error':
      return { kind: 'quota_exhausted', message, retryable: false, ...statusInfo };
    case 'overloaded_error':
    case 'engine_overloaded_error':
      return { kind: 'overloaded', message, retryable: true, ...statusInfo };
    case 'rate_limit_error':
    case 'rate_limit_reached_error':
    case 'rate_limit_exceeded':
      return { kind: 'rate_limit', message, retryable: true, ...statusInfo };
    case 'context_length_exceeded':
      return { kind: 'context_overflow', message, retryable: false, ...statusInfo };
    case 'authentication_error':
    case 'permission_error':
      return { kind: 'auth', message, retryable: false, ...statusInfo };
    case 'invalid_request_error':
    case 'not_found_error':
    case 'billing_error':
      return toLlmStreamErrorMessage({ message, retryable: false, code: type });
    default:
      return toLlmStreamErrorMessage({ message, retryable: true, code: type });
  }
}

export function decodeError(error: unknown, source?: 'stream'): LlmRemoteErrorMessage {
  if (error instanceof RawAnthropicSDKConnectionTimeoutError) {
    return { kind: 'timeout', message: error.message, retryable: true };
  }
  if (error instanceof RawAnthropicSDKConnectionError) {
    return {
      kind: 'connection',
      message: sanitizeTransportErrorMessage(error.message),
      retryable: !isUnreachableConnection(error),
    };
  }
  if (error instanceof RawAnthropicSDKAPIError) {
    const unparsed = source === 'stream' ? undefined : toLlmUnparsedStatusErrorMessage(error);
    if (unparsed !== undefined) return unparsed;
    const body = error.error as
      | { error?: { type?: unknown; message?: unknown; code?: unknown } }
      | undefined;
    const message = typeof body?.error?.message === 'string' ? body.error.message : '';
    const code =
      typeof body?.error?.code === 'string' && body.error.code.length > 0
        ? body.error.code
        : undefined;
    const type =
      (typeof body?.error?.type === 'string' ? body.error.type : undefined) ?? error.type;
    const statusCode = source === 'stream' ? undefined : error.status;
    const statusInfo = {
      requestId: error.requestID ?? null,
      retryAfterMs: parseRetryAfterMs(error.headers),
      headers: headersToRecord(error.headers),
    };
    if (type === 'insufficient_quota' || type === 'exceeded_current_quota_error') {
      return { kind: 'quota_exhausted', message, statusCode, retryable: false, ...statusInfo };
    }
    if (type === 'overloaded_error' || type === 'engine_overloaded_error') {
      return { kind: 'overloaded', message, statusCode, retryable: true, ...statusInfo };
    }
    if (
      type === 'rate_limit_error' ||
      type === 'rate_limit_reached_error' ||
      type === 'rate_limit_exceeded'
    ) {
      return { kind: 'rate_limit', message, statusCode, retryable: true, ...statusInfo };
    }
    if (type === 'context_length_exceeded') {
      return { kind: 'context_overflow', message, statusCode, retryable: false, ...statusInfo };
    }
    if (statusCode !== undefined) {
      return toLlmStatusErrorMessage({
        statusCode,
        message,
        retryable: isTransientHttpStatus(statusCode),
        code,
        ...statusInfo,
      });
    }
    if (body !== undefined || source === 'stream') {
      return toLlmStreamErrorMessage({
        businessCode: error.status,
        message,
        retryable: error.status === undefined || isTransientHttpStatus(error.status),
        code,
        ...statusInfo,
      });
    }
  }
  if (error instanceof Error) {
    return toLlmTransportErrorMessage(error.message);
  }
  return { kind: 'unknown', message: String(error), retryable: false };
}
