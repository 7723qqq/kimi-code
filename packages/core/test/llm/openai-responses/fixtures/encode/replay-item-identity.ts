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
