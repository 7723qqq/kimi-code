import { TEST_MODEL, testModule } from '../../../harness';
import type { OpenAIResponsesEncodeFixture } from '../types';

export default {
  name: 'developer-role-families',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, provider: 'openai', name: 'gpt-5.1-codex' },
    },
    messages: [
      { role: 'system', content: [{ type: 'text', text: 'Be terse' }] },
      { role: 'user', content: [{ type: 'text', text: 'Hi' }] },
    ],
  }),
  expected: {
    params: {
      model: 'gpt-5.1-codex',
      store: false,
      input: [
        {
          type: 'message',
          role: 'developer',
          content: [{ type: 'input_text', text: 'Be terse' }],
        },
        {
          type: 'message',
          role: 'user',
          content: [{ type: 'input_text', text: 'Hi' }],
        },
      ],
    },
  },
} satisfies OpenAIResponsesEncodeFixture;
