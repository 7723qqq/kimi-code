import { TEST_MODEL, testModule } from '../../../harness';
import type { OpenAIEncodeFixture } from '../types';

const tool = {
  name: 'weather',
  description: 'Get weather',
  parameters: { type: 'object', properties: { city: { type: 'string' } } },
};

export default {
  name: 'deepseek-sampling-stripped',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, name: 'deepseek-chat' },
      thinking: { effort: 'high' },
      sampling: { temperature: 0.7, topP: 0.9, presencePenalty: 0.1 },
    },
    profile: { tools: [tool] },
    messages: [{ role: 'user', content: [{ type: 'text', text: 'Weather?' }] }],
  }),
  expected: {
    params: {
      model: 'deepseek-chat',
      reasoning_effort: 'high',
      top_p: 0.9,
      messages: [{ role: 'user', content: 'Weather?' }],
      tools: [
        {
          type: 'function',
          function: {
            name: 'weather',
            description: 'Get weather',
            parameters: { type: 'object', properties: { city: { type: 'string' } } },
          },
        },
      ],
    },
  },
} satisfies OpenAIEncodeFixture;
