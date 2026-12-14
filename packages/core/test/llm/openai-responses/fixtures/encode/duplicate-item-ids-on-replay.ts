import { testModule } from '../../../harness';
import type { OpenAIResponsesEncodeFixture } from '../types';

export default {
  name: 'duplicate-item-ids-on-replay',
  module: testModule({
    messages: [
      {
        role: 'assistant',
        content: [
          { type: 'think', think: 'first summary', meta: { itemId: 'rs_2' } },
          { type: 'think', think: '' },
          {
            type: 'think',
            think: 'second summary',
            encrypted: 'enc-2',
            meta: { itemId: 'rs_2' },
          },
          { type: 'text', text: 'Done', meta: { itemId: 'msg_2' } },
        ],
        toolCalls: [],
      },
      {
        role: 'assistant',
        content: [
          { type: 'think', think: 'first summary', meta: { itemId: 'rs_2' } },
          { type: 'text', text: 'Done again', meta: { itemId: 'msg_2' } },
        ],
        toolCalls: [],
      },
    ],
  }),
  expected: {
    params: {
      model: 'test-model',
      input: [
        {
          type: 'reasoning',
          id: 'rs_2',
          summary: [
            { type: 'summary_text', text: 'first summary' },
            { type: 'summary_text', text: 'second summary' },
          ],
          encrypted_content: 'enc-2',
        },
        {
          type: 'message',
          role: 'assistant',
          id: 'msg_2',
          status: 'completed',
          content: [{ type: 'output_text', text: 'Done', annotations: [] }],
        },
        {
          type: 'reasoning',
          summary: [{ type: 'summary_text', text: 'first summary' }],
          encrypted_content: undefined,
        },
        {
          type: 'message',
          role: 'assistant',
          status: 'completed',
          content: [{ type: 'output_text', text: 'Done again', annotations: [] }],
        },
      ],
      store: false,
    },
  },
} satisfies OpenAIResponsesEncodeFixture;
