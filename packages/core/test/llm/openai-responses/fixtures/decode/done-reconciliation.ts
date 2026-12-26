import type { OpenAIResponsesDecodeFixture } from '../types';

export default {
  name: 'done-reconciliation',
  chunks: [
    {
      type: 'response.output_item.added',
      output_index: 0,
      item: { type: 'message', id: 'msg_1', phase: 'commentary', role: 'assistant', content: [] },
    },
    { type: 'response.output_text.delta', item_id: 'msg_1', output_index: 0, delta: 'Hello ' },
    { type: 'response.output_text.done', item_id: 'msg_1', output_index: 0, text: 'Hello world' },
    { type: 'response.output_text.delta', output_index: 0, delta: ' again' },
    {
      type: 'response.output_item.done',
      output_index: 0,
      item: {
        type: 'message',
        id: 'msg_1',
        phase: 'commentary',
        role: 'assistant',
        content: [{ type: 'output_text', text: 'Hello world again' }],
      },
    },
    {
      type: 'response.reasoning_summary_text.delta',
      item_id: 'rs_1',
      output_index: 1,
      summary_index: 0,
      delta: 'Think',
    },
    {
      type: 'response.reasoning_summary_text.done',
      item_id: 'rs_1',
      output_index: 1,
      summary_index: 0,
      text: 'Thinking',
    },
    { type: 'response.reasoning_text.delta', item_id: 'rs_1', output_index: 1, delta: 'raw ' },
    { type: 'response.reasoning_text.done', item_id: 'rs_1', output_index: 1, text: 'raw thought' },
    {
      type: 'response.output_item.done',
      output_index: 1,
      item: {
        type: 'reasoning',
        id: 'rs_1',
        encrypted_content: 'enc-1',
        summary: [{ type: 'summary_text', text: 'Thinking' }],
      },
    },
    { type: 'response.completed', response: { id: 'resp-1', status: 'completed' } },
  ],
  expected: [
    {
      type: 'part',
      part: { type: 'text', text: 'Hello ', meta: { itemId: 'msg_1', phase: 'commentary' } },
    },
    {
      type: 'part',
      part: { type: 'text', text: 'world', meta: { itemId: 'msg_1', phase: 'commentary' } },
    },
    {
      type: 'part',
      part: { type: 'text', text: ' again', meta: { itemId: 'msg_1', phase: 'commentary' } },
    },
    { type: 'part', part: { type: 'think', think: 'Think', meta: { itemId: 'rs_1' } } },
    { type: 'part', part: { type: 'think', think: 'ing', meta: { itemId: 'rs_1' } } },
    {
      type: 'part',
      part: { type: 'think', think: 'raw ', reasoningKey: 'reasoning_text', meta: { itemId: 'rs_1' } },
    },
    {
      type: 'part',
      part: { type: 'think', think: 'thought', reasoningKey: 'reasoning_text', meta: { itemId: 'rs_1' } },
    },
    {
      type: 'part',
      part: {
        type: 'think',
        think: '',
        encrypted: 'enc-1',
        reasoningKey: 'reasoning_text',
        meta: { itemId: 'rs_1' },
      },
    },
    { type: 'messageId', messageId: 'resp-1' },
    { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
  ],
  replay: {
    response: {
      id: 'resp-1',
      status: 'completed',
      output: [
        {
          type: 'reasoning',
          id: 'rs_1',
          encrypted_content: 'enc-1',
          summary: [{ type: 'summary_text', text: 'Thinking' }],
        },
        {
          type: 'message',
          id: 'msg_1',
          phase: 'commentary',
          role: 'assistant',
          content: [{ type: 'output_text', text: 'Hello world again' }],
        },
      ],
    },
    expected: [
      { type: 'part', part: { type: 'think', think: 'Thinking', meta: { itemId: 'rs_1' } } },
      {
        type: 'part',
        part: { type: 'think', think: '', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
      },
      {
        type: 'part',
        part: {
          type: 'text',
          text: 'Hello world again',
          meta: { itemId: 'msg_1', phase: 'commentary' },
        },
      },
      { type: 'messageId', messageId: 'resp-1' },
      { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
    ],
  },
} satisfies OpenAIResponsesDecodeFixture;
