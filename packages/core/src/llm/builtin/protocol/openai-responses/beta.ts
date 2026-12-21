import type OpenAI from 'openai';

import type { LlmRecovery } from '@moonshot-ai/core/llm/policy/recovery';
import { headersToRecord } from '@moonshot-ai/core/llm/protocol/kit/http';
import type { ProtocolReply } from '@moonshot-ai/core/llm/protocol/protocol';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import type { LlmErrorMessage } from '@moonshot-ai/core/llm/response';

import { asRawObject, replay, type RawChunk, type RawResponse } from './decode';

export interface OpenAIResponsesBetaOptions {
  readonly enabled?: boolean;
  readonly pollIntervalMs?: number;
  readonly onPoll?: () => void;
}

const DEFAULT_POLL_INTERVAL_MS = 2000;
const CANCEL_TIMEOUT_MS = 5000;
const PENDING_RESPONSES_STATUSES = new Set(['queued', 'in_progress']);
const TERMINAL_RESPONSES_STATUSES = new Set(['completed', 'failed', 'incomplete', 'cancelled']);

export const OPENAI_RESPONSES_BACKGROUND_RECOVERY_ID = 'openai_responses_background';

const BACKGROUND_UNSUPPORTED_PATTERNS = [
  /\bbackground\b[\s\S]{0,80}\b(?:not\s+available|isn'?t\s+available|unavailable|not\s+supported|isn'?t\s+supported|unsupported|not\s+allowed|disallowed|forbidden|prohibited|must\s+be\s+false|disabled)\b/i,
  /\b(?:unsupported|unknown|invalid|unrecognized|unexpected|disallowed)\b[\s\S]{0,60}\bbackground\b/i,
  /\b(?:omit|remove|drop|disable)\s+[`'"]?background[`'"]?/i,
] as const;

interface BackgroundRequestOptions {
  readonly beta?: OpenAIResponsesBetaOptions;
  readonly extras?: {
    readonly background?: unknown;
    readonly [key: string]: unknown;
  };
}

function isBackgroundParamError(rawError: unknown): boolean {
  if (typeof rawError !== 'object' || rawError === null) return false;
  const record = rawError as { readonly param?: unknown; readonly error?: unknown };
  if (record.param === 'background') return true;
  if (typeof record.error === 'object' && record.error !== null) {
    return (record.error as { readonly param?: unknown }).param === 'background';
  }
  return false;
}

export function isOpenAIResponsesBackgroundUnsupportedError(
  error: LlmErrorMessage,
  rawError?: unknown,
): boolean {
  if (error.kind === 'status') {
    if (error.statusCode !== 400 && error.statusCode !== 422) return false;
    return (
      BACKGROUND_UNSUPPORTED_PATTERNS.some((pattern) => pattern.test(error.message)) ||
      isBackgroundParamError(rawError)
    );
  }
  if (error.kind === 'provider') {
    return BACKGROUND_UNSUPPORTED_PATTERNS.some((pattern) => pattern.test(error.message));
  }
  return false;
}

function sendsOpenAIResponsesBackground(request: LlmRequest): boolean {
  const options = request.protocol.options as BackgroundRequestOptions | undefined;
  if (options?.extras?.background === true) return true;
  if (options?.extras?.background === false) return false;
  if (options?.beta?.enabled !== true) return false;
  return (
    request.model.thinking?.persistent === true ||
    request.model.thinking?.effort === 'persistent'
  );
}

export function disableOpenAIResponsesBackground(request: LlmRequest): LlmRequest {
  if (!sendsOpenAIResponsesBackground(request)) return request;
  const options = (request.protocol.options ?? {}) as BackgroundRequestOptions;
  let nextExtras = options.extras;
  if (options.extras?.background === true) {
    const { background: _omitted, ...restExtras } = options.extras;
    nextExtras = restExtras;
  }
  const nextBeta =
    options.beta?.enabled === true ? { ...options.beta, enabled: false } : options.beta;
  return {
    ...request,
    protocol: {
      ...request.protocol,
      options: {
        ...options,
        ...(nextBeta !== undefined ? { beta: nextBeta } : {}),
        ...(nextExtras !== undefined ? { extras: nextExtras } : {}),
      },
    },
  };
}

export const openAIResponsesBackgroundRecovery: LlmRecovery = {
  propose: ({ error, request, resolvedRequest, appliedRecoveries, rawError }) => {
    if (
      appliedRecoveries.some(
        (entry) => entry.strategy === OPENAI_RESPONSES_BACKGROUND_RECOVERY_ID,
      )
    ) {
      return;
    }
    const target = resolvedRequest ?? request;
    if (!sendsOpenAIResponsesBackground(target)) return;
    if (!isOpenAIResponsesBackgroundUnsupportedError(error, rawError)) return;
    if (disableOpenAIResponsesBackground(request) === request) return;
    return {
      strategy: OPENAI_RESPONSES_BACKGROUND_RECOVERY_ID,
      action: 'disable_background',
      rewrite: disableOpenAIResponsesBackground,
      reuse: { key: OPENAI_RESPONSES_BACKGROUND_RECOVERY_ID },
    };
  },
};

export function applyOpenAIResponsesBetaParams(
  params: Record<string, unknown>,
  beta: OpenAIResponsesBetaOptions | undefined,
): Record<string, unknown> {
  const existingReasoning = asRawObject(params['reasoning']);
  const effortIsPersistent = existingReasoning?.['effort'] === 'persistent';
  const thinkingPersistent = existingReasoning?.['persistent'] === true;
  if (beta?.enabled !== true) {
    if (existingReasoning === null || (!effortIsPersistent && !thinkingPersistent)) return params;
    const nextReasoning: Record<string, unknown> = { ...existingReasoning };
    delete nextReasoning['persistent'];
    if (effortIsPersistent) delete nextReasoning['effort'];
    const nextParams: Record<string, unknown> = { ...params };
    if (Object.keys(nextReasoning).length === 0) delete nextParams['reasoning'];
    else nextParams['reasoning'] = nextReasoning;
    return nextParams;
  }

  const isPersistent = effortIsPersistent || thinkingPersistent;
  if (!isPersistent) return params;

  const nextReasoning: Record<string, unknown> = existingReasoning ? { ...existingReasoning } : {};
  delete nextReasoning['persistent'];
  if (nextReasoning['effort'] === 'persistent') delete nextReasoning['effort'];

  return {
    ...params,
    background: params['background'] === false ? false : true,
    reasoning: nextReasoning,
  };
}

export function isPendingResponsesStatus(status: unknown): boolean {
  return typeof status === 'string' && PENDING_RESPONSES_STATUSES.has(status);
}

async function waitWithAbort(ms: number, signal: AbortSignal): Promise<void> {
  if (ms <= 0) return;
  if (signal.aborted) {
    throw signal.reason ?? new DOMException('The operation was aborted.', 'AbortError');
  }
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    timer.unref?.();
    const onAbort = (): void => {
      clearTimeout(timer);
      reject(signal.reason ?? new DOMException('The operation was aborted.', 'AbortError'));
    };
    signal.addEventListener('abort', onAbort, { once: true });
  });
}

function abortAfterCancellationFailure(reason: unknown, cancellationError: unknown): Error {
  const cause =
    reason === undefined
      ? cancellationError
      : new AggregateError([reason, cancellationError], 'Abort and remote cancellation both failed.');
  const error = new Error(
    'The OpenAI Responses background request was aborted, but its remote response could not be cancelled.',
    { cause },
  );
  error.name = 'AbortError';
  return error;
}

async function cancelOpenAIResponsesAndAbort(
  client: OpenAI,
  responseId: string,
  signal: AbortSignal,
): Promise<never> {
  try {
    await client.responses.cancel(responseId, { timeout: CANCEL_TIMEOUT_MS });
  } catch (error) {
    throw abortAfterCancellationFailure(signal.reason, error);
  }
  throw signal.reason ?? new DOMException('The operation was aborted.', 'AbortError');
}

export async function pollOpenAIResponsesBackground(
  client: OpenAI,
  initial: RawResponse,
  signal: AbortSignal,
  options?: { readonly pollIntervalMs?: number; readonly onPoll?: () => void },
): Promise<RawResponse> {
  let current = initial;
  const pollIntervalMs = options?.pollIntervalMs ?? DEFAULT_POLL_INTERVAL_MS;
  while (true) {
    const status = current['status'];
    if (typeof status !== 'string') {
      throw new TypeError('OpenAI Responses background response is missing its status.');
    }
    if (!isPendingResponsesStatus(status)) {
      if (!TERMINAL_RESPONSES_STATUSES.has(status)) {
        throw new Error(`OpenAI Responses background response has unsupported status "${status}".`);
      }
      return current;
    }

    const id = current['id'];
    if (typeof id !== 'string' || id.length === 0) {
      throw new Error('OpenAI Responses background response is pending without a response id.');
    }
    options?.onPoll?.();
    try {
      await waitWithAbort(pollIntervalMs, signal);
      current = (await client.responses.retrieve(id, undefined, {
        signal,
      })) as unknown as RawResponse;
    } catch (error) {
      if (!signal.aborted) throw error;
      return await cancelOpenAIResponsesAndAbort(client, id, signal);
    }
  }
}

export async function sendOpenAIResponsesBeta(
  client: OpenAI,
  params: Record<string, unknown>,
  signal: AbortSignal,
  beta?: OpenAIResponsesBetaOptions,
): Promise<ProtocolReply<RawResponse>> {
  const { data, response } = await client.responses
    .create({ ...params, stream: false } as never, { signal })
    .withResponse();
  const headers = headersToRecord(response.headers) ?? {};
  const initial = data as unknown as RawResponse;
  const finalBody =
    params['background'] === true
      ? await pollOpenAIResponsesBackground(client, initial, signal, {
          pollIntervalMs: beta?.pollIntervalMs,
          onPoll: beta?.onPoll,
        })
      : initial;
  return { body: finalBody, headers };
}

export async function sendStreamOpenAIResponsesBeta(
  client: OpenAI,
  params: Record<string, unknown>,
  signal: AbortSignal,
  beta?: OpenAIResponsesBetaOptions,
): Promise<ProtocolReply<AsyncIterable<RawChunk>>> {
  if (params['background'] !== true) {
    const { data, response } = await client.responses
      .create({ ...params, stream: true } as never, { signal })
      .withResponse();
    return {
      body: data as unknown as AsyncIterable<RawChunk>,
      headers: headersToRecord(response.headers) ?? {},
    };
  }

  const { data, response } = await client.responses
    .create({ ...params, stream: false } as never, { signal })
    .withResponse();
  const headers = headersToRecord(response.headers) ?? {};
  const initial = data as unknown as RawResponse;

  async function* pollAndReplay(): AsyncGenerator<RawChunk> {
    const finalBody = await pollOpenAIResponsesBackground(client, initial, signal, {
      pollIntervalMs: beta?.pollIntervalMs,
      onPoll: beta?.onPoll,
    });
    for (const chunk of replay(finalBody)) {
      yield chunk;
    }
  }

  return { body: pollAndReplay(), headers };
}
