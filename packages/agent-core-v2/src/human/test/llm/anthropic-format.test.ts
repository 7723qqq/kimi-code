import { describe, expect, it } from 'bun:test';

import { UNKNOWN_CAPABILITY } from '#/llm/capability';
import type { LlmRemoteErrorMessage } from '#/llm/errors';
import type { LlmModel } from '#/llm/model';
import { createAnthropicFormat } from '#/llm/requester/bases/anthropic/format';
import { encodeThinking } from '#/llm/requester/bases/anthropic/profile';

function parseErrorEvent(error: { type?: string; message?: string }): LlmRemoteErrorMessage {
  const errors: LlmRemoteErrorMessage[] = [];
  const parse = createAnthropicFormat().createStreamParser();
  parse({ type: 'error', error } as never, {
    onDelta: () => {},
    onFinish: () => {},
    onError: (message) => errors.push(message),
  });
  const [first] = errors;
  if (first === undefined) throw new Error('expected an error event');
  return first;
}

describe('anthropic stream error events', () => {
  it('maps overloaded_error to a retryable overloaded failure', () => {
    expect(parseErrorEvent({ type: 'overloaded_error', message: 'busy' })).toMatchObject({
      kind: 'overloaded',
      message: 'busy',
      retryable: true,
    });
  });

  it('maps rate_limit_error to a retryable rate_limit failure', () => {
    expect(parseErrorEvent({ type: 'rate_limit_error', message: 'slow down' })).toMatchObject({
      kind: 'rate_limit',
      retryable: true,
    });
  });

  it('maps quota errors to a non-retryable quota_exhausted failure', () => {
    expect(parseErrorEvent({ type: 'insufficient_quota', message: 'no credits' })).toMatchObject({
      kind: 'quota_exhausted',
      retryable: false,
    });
  });

  it('maps invalid_request_error to a non-retryable failure instead of retrying', () => {
    const error = parseErrorEvent({ type: 'invalid_request_error', message: 'bad request' });
    expect(error.retryable).toBe(false);
    expect(error.message).toBe('bad request');
  });

  it('maps authentication_error to a non-retryable auth failure', () => {
    expect(parseErrorEvent({ type: 'authentication_error', message: 'bad key' })).toMatchObject({
      kind: 'auth',
      retryable: false,
    });
  });
});

describe('anthropic budget thinking encoding', () => {
  const model: LlmModel = {
    provider: 'anthropic',
    model: 'claude-sonnet-4-5',
    capability: UNKNOWN_CAPABILITY,
  };

  it('encodes a budget for a supported effort', () => {
    expect(encodeThinking({ effort: 'low' }, model)).toEqual({
      thinking: { type: 'enabled', budget_tokens: 1024 },
    });
  });

  it('rejects an effort with no budget mapping instead of sending budget-less enabled thinking', () => {
    expect(() => encodeThinking({ effort: 'max' }, model)).toThrow(
      'does not support thinking effort',
    );
  });
});
