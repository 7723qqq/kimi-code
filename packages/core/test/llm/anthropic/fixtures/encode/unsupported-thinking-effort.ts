import { TEST_MODEL, testModule } from '../../../harness';
import type { AnthropicEncodeFixture } from '../types';

export default {
  name: 'unsupported-thinking-effort',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: {
        ...TEST_MODEL.spec,
        provider: 'anthropic',
        name: 'claude-sonnet-4-5',
        thinking: { supportEfforts: ['low', 'medium', 'high'], adaptiveThinking: false },
      },
      thinking: { effort: 'xhigh' },
    },
    messages: [],
  }),
  expectedError: /does not support thinking effort 'xhigh'/,
} satisfies AnthropicEncodeFixture;
