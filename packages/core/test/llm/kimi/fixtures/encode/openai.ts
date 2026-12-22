import { TEST_MODEL, testModule } from '../../../harness';
import type { KimiOpenAIEncodeFixture } from '../types';

export const kimiOpenAIEncodeFixtures = [{
  name: 'kimi-openai-thinking-and-tools',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: {
        ...TEST_MODEL.spec,
        provider: 'kimi',
        name: 'kimi-for-coding',
        maxContextSize: 1000,
      },
      thinking: { effort: 'high', keep: 'all' },
    },
    profile: {
      tools: [{ name: 'weather', description: 'Get weather', parameters: { type: 'object' } }],
    },
    messages: [
      {
        role: 'system',
        content: [],
        tools: [{ name: '$builtin', description: '', parameters: { type: 'object' } }],
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: ' ' }],
        toolCalls: [{
          type: 'function',
          id: 'call_1',
          name: 'weather',
          arguments: '{}',
          extras: { thought_signature_b64: 'signature-1' },
        }],
      },
    ],
    usedTokens: 300,
    options: {
      extras: {
        extra_body: { nested: { enabled: true }, custom: 'inside' },
        user: 'outside',
      },
    },
  }),
  expected: {
    params: {
      model: 'kimi-for-coding',
      messages: [
        {
          role: 'system',
          tools: [{ type: 'builtin_function', function: { name: '$builtin' } }],
        },
        {
          role: 'assistant',
          reasoning_content: '',
          tool_calls: [{
            id: 'call_1',
            type: 'function',
            function: { name: 'weather', arguments: '{}' },
            extras: { thought_signature_b64: 'signature-1' },
          }],
        },
      ],
      tools: [{
        type: 'function',
        function: { name: 'weather', description: 'Get weather', parameters: { type: 'object' } },
      }],
      thinking: { type: 'enabled', effort: 'high', keep: 'all' },
      max_completion_tokens: 1000,
      nested: { enabled: true },
      custom: 'inside',
      user: 'outside',
    },
  },
}, {
  name: 'kimi-openai-context-window-default-beyond-used-tokens',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, provider: 'kimi', name: 'kimi-for-coding', maxContextSize: 1000 },
    },
    usedTokens: 1200,
  }),
  expected: {
    params: {
      model: 'kimi-for-coding',
      messages: [{ role: 'user', content: 'hi' }],
      max_completion_tokens: 1000,
    },
  },
}, {
  name: 'kimi-openai-explicit-cap-beyond-remaining-window',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, provider: 'kimi', name: 'kimi-for-coding', maxContextSize: 1000 },
      maxOutputTokens: 400,
    },
    usedTokens: 900,
  }),
  expected: {
    params: {
      model: 'kimi-for-coding',
      messages: [{ role: 'user', content: 'hi' }],
      max_completion_tokens: 400,
    },
  },
}, {
  name: 'kimi-openai-explicit-none-omits-cap',
  module: testModule({
    model: {
      ...TEST_MODEL,
      spec: { ...TEST_MODEL.spec, provider: 'kimi', name: 'kimi-for-coding', maxContextSize: 1000 },
      maxOutputTokens: 'none',
    },
    usedTokens: 300,
  }),
  expected: {
    params: {
      model: 'kimi-for-coding',
      messages: [{ role: 'user', content: 'hi' }],
    },
  },
}] satisfies KimiOpenAIEncodeFixture[];
