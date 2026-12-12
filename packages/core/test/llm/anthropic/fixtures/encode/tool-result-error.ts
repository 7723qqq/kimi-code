import { TEST_MODEL, testModule } from '../../../harness';
import type { AnthropicEncodeFixture } from '../types';

const tool = {
  name: 'weather',
  description: 'Get weather',
  parameters: { type: 'object', properties: { city: { type: 'string' } } },
};

export default {
  name: 'tool-result-error',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, provider: 'anthropic', name: 'claude-sonnet-4-5' },
    },
    profile: { tools: [tool] },
    messages: [
      { role: 'user', content: [{ type: 'text', text: 'Weather?' }] },
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'call_1', name: 'weather', arguments: '{"city":"sf"}' }],
      },
      {
        role: 'tool',
        toolCallId: 'call_1',
        content: [{ type: 'text', text: 'boom' }],
        attributes: { isError: true },
      },
    ],
  }),
  expected: {
    betas: ['interleaved-thinking-2025-05-14'],
    useBetaApi: false,
    params: {
      model: 'claude-sonnet-4-5',
      max_tokens: 64000,
      messages: [
        { role: 'user', content: [{ type: 'text', text: 'Weather?' }] },
        {
          role: 'assistant',
          content: [
            { type: 'tool_use', id: 'call_1', name: 'weather', input: { city: 'sf' } },
          ],
        },
        {
          role: 'user',
          content: [
            {
              type: 'tool_result',
              tool_use_id: 'call_1',
              content: [
                { type: 'text', text: '<system>ERROR: Tool execution failed.</system>\nboom' },
              ],
              is_error: true,
              cache_control: { type: 'ephemeral' },
            },
          ],
        },
      ],
      tools: [
        {
          name: 'weather',
          description: 'Get weather',
          input_schema: { type: 'object', properties: { city: { type: 'string' } } },
          cache_control: { type: 'ephemeral' },
        },
      ],
    },
  },
} satisfies AnthropicEncodeFixture;
