import type { GoogleGenAIDecodeFixture } from '../types';

export default {
  name: 'prompt-feedback-blocked',
  chunks: [
    {
      promptFeedback: { blockReason: 'SAFETY', blockReasonMessage: 'blocked by safety' },
    },
  ],
  expected: [
    {
      type: 'error',
      error: {
        kind: 'provider',
        message: 'Google GenAI blocked the prompt: SAFETY (blocked by safety)',
        retryable: false,
      },
    },
  ],
} satisfies GoogleGenAIDecodeFixture;
