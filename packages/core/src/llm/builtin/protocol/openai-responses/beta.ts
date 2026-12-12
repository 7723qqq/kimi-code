import type OpenAI from 'openai';

import { headersToRecord } from '#/llm/protocol/kit/http';
import type { ProtocolReply } from '#/llm/protocol/protocol';

import { asRawObject, replay, type RawChunk, type RawResponse } from './decode';

export interface OpenAIResponsesPersistentOptions {
  readonly deadline?: string;
  readonly clockTool?: boolean;
}

export interface OpenAIResponsesBetaOptions {
  readonly enabled?: boolean;
  readonly persistent?: OpenAIResponsesPersistentOptions;
  readonly pollIntervalMs?: number;
  readonly onPoll?: () => void;
}

const DEFAULT_PERSISTENT_DEADLINE = '24h';
const DEFAULT_POLL_INTERVAL_MS = 2000;
const PENDING_RESPONSES_STATUSES = new Set(['queued', 'in_progress']);

function hasClockTool(tools: readonly Record<string, unknown>[]): boolean {
  return tools.some((tool) => tool['type'] === 'clock');
}

function mergeClockTool(
  rawTools: unknown,
  fallbackTools: readonly Record<string, unknown>[],
): readonly Record<string, unknown>[] {
  const base = Array.isArray(rawTools)
    ? rawTools.filter((item): item is Record<string, unknown> => asRawObject(item) !== null)
    : [...fallbackTools];
  if (hasClockTool(base)) return base;
  return [...base, { type: 'clock' }];
}

export function applyOpenAIResponsesBetaParams(
  params: Record<string, unknown>,
  fallbackTools: readonly Record<string, unknown>[],
  beta: OpenAIResponsesBetaOptions | undefined,
): Record<string, unknown> {
  if (beta?.enabled !== true) return params;

  const existingReasoning = asRawObject(params['reasoning']);
  const existingExperimental =
    existingReasoning === null ? null : asRawObject(existingReasoning['experimental']);
  const existingPersistent =
    existingExperimental === null ? null : asRawObject(existingExperimental['persistent']);
  const effortIsPersistent = existingReasoning?.['effort'] === 'persistent';
  const optionPersistent = beta.persistent;
  const isPersistent =
    optionPersistent !== undefined || existingPersistent !== null || effortIsPersistent;

  if (!isPersistent) {
    return params;
  }

  const deadline =
    optionPersistent?.deadline ??
    (typeof existingPersistent?.['deadline'] === 'string' &&
    existingPersistent['deadline'].length > 0
      ? existingPersistent['deadline']
      : DEFAULT_PERSISTENT_DEADLINE);

  const nextReasoning: Record<string, unknown> = existingReasoning ? { ...existingReasoning } : {};
  delete nextReasoning['effort'];
  nextReasoning['experimental'] = {
    ...existingExperimental,
    persistent: {
      ...existingPersistent,
      deadline,
    },
  };

  const nextParams: Record<string, unknown> = {
    ...params,
    background: params['background'] === false ? false : true,
    reasoning: nextReasoning,
  };
  delete nextParams['truncation'];

  if (optionPersistent?.clockTool !== false) {
    nextParams['tools'] = mergeClockTool(nextParams['tools'], fallbackTools);
  }

  return nextParams;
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

export async function pollOpenAIResponsesBackground(
  client: OpenAI,
  initial: RawResponse,
  signal: AbortSignal,
  options?: { readonly pollIntervalMs?: number; readonly onPoll?: () => void },
): Promise<RawResponse> {
  let current = initial;
  const pollIntervalMs = options?.pollIntervalMs ?? DEFAULT_POLL_INTERVAL_MS;
  while (isPendingResponsesStatus(current['status'])) {
    const id = current['id'];
    if (typeof id !== 'string' || id.length === 0) {
      break;
    }
    options?.onPoll?.();
    await waitWithAbort(pollIntervalMs, signal);
    current = (await client.responses.retrieve(id, undefined, {
      signal,
    })) as unknown as RawResponse;
  }
  return current;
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
