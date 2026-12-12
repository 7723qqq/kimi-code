import { testModule } from '../../../harness';
import type { OpenAIResponsesEncodeFixture } from '../types';

export default {
  name: 'replay-item-identity',
  module: testModule({
    messages: [
      {
        role: 'assistant',
        content: [
          { type: 'think', think: 'plan', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
          { type: 'text', text: 'Checking', meta: { itemId: 'msg_1', phase: 'commentary' } },
        ],
        toolCalls: [
          {
            type: 'function',
            id: 'call_1',
            name: 'weather',
            arguments: '{"city":"sf"}',
            extras: { itemId: 'fc_1', status: 'completed' },
          },
        ],
      },
    ],
  }),
  expected: {
    params: {
      model: 'test-model',
      input: [
        {
          type: 'reasoning',
          id: 'rs_1',
          summary: [{ type: 'summary_text', text: 'plan' }],
          encrypted_content: 'enc-1',
        },
        {
          type: 'message',
          role: 'assistant',
          id: 'msg_1',
          status: 'completed',
          phase: 'commentary',
          content: [{ type: 'output_text', text: 'Checking', annotations: [] }],
        },
        {
          type: 'function_call',
          id: 'fc_1',
          status: 'completed',
          call_id: 'call_1',
          name: 'weather',
          arguments: '{"city":"sf"}',
        },
      ],
      store: false,
    },
  },
} satisfies OpenAIResponsesEncodeFixture;
