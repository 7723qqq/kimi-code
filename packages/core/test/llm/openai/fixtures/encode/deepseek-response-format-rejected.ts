import { TEST_MODEL, testModule } from '../../../harness';
import type { OpenAIEncodeFixture } from '../types';

const tool = {
  name: 'weather',
  description: 'Get weather',
  parameters: { type: 'object', properties: { city: { type: 'string' } } },
};

export default {
  name: 'deepseek-response-format-rejected',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, name: 'deepseek-chat' },
      thinking: { effort: 'high' },
      responseFormat: {
        type: 'json_schema',
        jsonSchema: { name: 'answer', schema: { type: 'object' } },
      },
    },
    profile: { tools: [tool] },
    messages: [{ role: 'user', content: [{ type: 'text', text: 'Weather?' }] }],
  }),
  expectedError: /does not support response_format together with tools/,
} satisfies OpenAIEncodeFixture;
