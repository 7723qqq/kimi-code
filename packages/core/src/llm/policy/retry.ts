import { llmStatusErrorMessage, type LlmErrorMessage } from '@moonshot-ai/core/llm/response';

export const DEFAULT_MAX_RETRY_ATTEMPTS = 10;

const BASE_DELAY_MS = 500;
const MAX_DELAY_MS = 32_000;
const RETRY_FACTOR = 2;
const JITTER_FACTOR = 0.25;

export const MAX_TIMER_DELAY_MS = 2 ** 31 - 1;

export function clampRetryDelayMs(ms: number): number {
  if (!Number.isFinite(ms)) return 0;
  return Math.min(Math.max(0, ms), MAX_TIMER_DELAY_MS);
}

export interface LlmRetryOptions {
  readonly maxAttemptsPerStep?: number;
  readonly infiniteRetry?: boolean;
  readonly backoffDelayMs?: (attemptIndex: number) => number;
}

export type LlmRetryable = (error: LlmErrorMessage) => boolean;

export function resolveMaxAttempts(options: LlmRetryOptions | undefined): number {
  return Math.max(options?.maxAttemptsPerStep ?? DEFAULT_MAX_RETRY_ATTEMPTS, 1);
}

export function retryBackoffDelay(attemptIndex: number): number {
  const base = Math.min(BASE_DELAY_MS * Math.pow(RETRY_FACTOR, attemptIndex), MAX_DELAY_MS);
  return base + Math.random() * JITTER_FACTOR * base;
}

export function readRetryAfterMs(error: LlmErrorMessage): number | undefined {
  const retryAfterMs = llmStatusErrorMessage(error)?.retryAfterMs;
  return retryAfterMs !== null && retryAfterMs !== undefined && retryAfterMs > 0
    ? clampRetryDelayMs(retryAfterMs)
    : undefined;
}

function isDefaultRetryable(error: LlmErrorMessage): boolean {
  if (error.kind === 'syntax') return false;
  return error.retryable;
}

export function isRetryableError(
  error: LlmErrorMessage,
  extras?: readonly LlmRetryable[],
): boolean {
  if (error.kind === 'syntax' || error.kind === 'abort') return false;
  if (isDefaultRetryable(error)) return true;
  return extras?.some((extra) => extra(error)) ?? false;
}

export const SESSION_TURN_LIMIT_EXCEEDED = 'session_turn_limit_exceeded';

export function isSessionTurnLimitError(error: unknown): boolean {
  let current = error;
  const seen = new Set<unknown>();
  while (current && typeof current === 'object' && !seen.has(current)) {
    seen.add(current);
    const details = 'details' in current && current.details && typeof current.details === 'object'
      ? current.details
      : undefined;
    const status = 'statusCode' in current ? current.statusCode : undefined;
    const httpStatus = 'status' in current ? current.status : undefined;
    const detailStatus = details && 'statusCode' in details ? details.statusCode : undefined;
    if ([status, httpStatus, detailStatus].some((value) => typeof value === 'number' && value !== 400)) return false;
    if ('kind' in current && (current.kind === 'auth' || current.kind === 'rate_limit')) return false;
    if (
      ('code' in current && current.code === SESSION_TURN_LIMIT_EXCEEDED) ||
      ('providerErrorCode' in current && current.providerErrorCode === SESSION_TURN_LIMIT_EXCEEDED) ||
      (details && 'providerErrorCode' in details && details.providerErrorCode === SESSION_TURN_LIMIT_EXCEEDED)
    ) return true;
    current = 'cause' in current ? current.cause : undefined;
  }
  return false;
}

export function shouldRetry(
  options: LlmRetryOptions | undefined,
  attempt: number,
  error: LlmErrorMessage,
  extras?: readonly LlmRetryable[],
): boolean {
  if (isSessionTurnLimitError(error)) return false;
  if (options?.infiniteRetry === true) return !isDeterministicFailure(error);
  return isRetryableError(error, extras) && attempt < resolveMaxAttempts(options);
}

function isDeterministicFailure(error: LlmErrorMessage): boolean {
  if (error.kind === 'syntax' || error.kind === 'abort' || error.kind === 'context_overflow') {
    return true;
  }
  return error.kind === 'empty_response' && error.finishReason === 'filtered';
}
