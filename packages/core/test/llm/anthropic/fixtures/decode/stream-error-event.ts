import type { AnthropicDecodeFixture } from '../types';

export default {
  name: 'stream-error-event',
  chunks: [{ type: 'error', error: { type: 'overloaded_error', message: 'busy' } }],
  expected: [
    {
      type: 'error',
      error: {
        kind: 'overloaded',
        message: 'busy',
        retryable: true,
        requestId: null,
        retryAfterMs: null,
        headers: null,
      },
    },
  ],
} satisfies AnthropicDecodeFixture;
