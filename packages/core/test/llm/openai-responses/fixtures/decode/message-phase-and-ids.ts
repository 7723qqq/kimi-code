import type { OpenAIResponsesDecodeFixture } from '../types';

export default {
  name: 'message-phase-and-ids',
  chunks: [
    {
      type: 'response.output_item.done',
      output_index: 0,
      item: { type: 'reasoning', id: 'rs_1', encrypted_content: 'enc-1', summary: [] },
    },
    {
      type: 'response.output_item.added',
      output_index: 1,
      item: { type: 'message', id: 'msg_1', phase: 'commentary', role: 'assistant', content: [] },
    },
    {
      type: 'response.output_text.delta',
      item_id: 'msg_1',
      output_index: 1,
      delta: 'Checking',
    },
    { type: 'response.completed', response: { id: 'resp-1', status: 'completed' } },
  ],
  expected: [
    {
      type: 'part',
      part: { type: 'think', think: '', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
    },
    {
      type: 'part',
      part: { type: 'text', text: 'Checking', meta: { itemId: 'msg_1', phase: 'commentary' } },
    },
    { type: 'messageId', messageId: 'resp-1' },
    { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
  ],
  replay: {
    response: {
      id: 'resp-1',
      status: 'completed',
      output: [
        { type: 'reasoning', id: 'rs_1', encrypted_content: 'enc-1', summary: [] },
        {
          type: 'message',
          id: 'msg_1',
          phase: 'commentary',
          role: 'assistant',
          content: [{ type: 'output_text', text: 'Checking' }],
        },
      ],
    },
    expected: [
      {
        type: 'part',
        part: { type: 'think', think: '', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
      },
      {
        type: 'part',
        part: { type: 'text', text: 'Checking', meta: { itemId: 'msg_1', phase: 'commentary' } },
      },
      { type: 'messageId', messageId: 'resp-1' },
      { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
    ],
  },
} satisfies OpenAIResponsesDecodeFixture;
