import type { OpenAIResponsesDecodeFixture } from '../types';

const usage = {
  input_tokens: 10,
  output_tokens: 3,
  input_tokens_details: { cached_tokens: 2 },
};

export default {
  name: 'reasoning-summary-parts',
  chunks: [
    {
      type: 'response.output_item.added',
      output_index: 0,
      item: { type: 'reasoning', id: 'rs_1', summary: [] },
    },
    {
      type: 'response.reasoning_summary_part.added',
      item_id: 'rs_1',
      output_index: 0,
      summary_index: 0,
      part: { type: 'summary_text', text: '' },
    },
    {
      type: 'response.reasoning_summary_text.delta',
      item_id: 'rs_1',
      output_index: 0,
      summary_index: 0,
      delta: 'abc',
    },
    {
      type: 'response.reasoning_summary_part.added',
      item_id: 'rs_1',
      output_index: 0,
      summary_index: 1,
      part: { type: 'summary_text', text: '' },
    },
    {
      type: 'response.reasoning_summary_text.delta',
      item_id: 'rs_1',
      output_index: 0,
      summary_index: 1,
      delta: 'def',
    },
    {
      type: 'response.output_item.done',
      output_index: 0,
      item: {
        type: 'reasoning',
        id: 'rs_1',
        summary: [
          { type: 'summary_text', text: 'abc' },
          { type: 'summary_text', text: 'def' },
        ],
        encrypted_content: 'enc-1',
      },
    },
    {
      type: 'response.completed',
      response: { id: 'resp-1', status: 'completed', usage },
    },
  ],
  expected: [
    { type: 'part', part: { type: 'think', think: '', meta: { itemId: 'rs_1' } } },
    { type: 'part', part: { type: 'think', think: 'abc', meta: { itemId: 'rs_1' } } },
    { type: 'part', part: { type: 'think', think: '', meta: { itemId: 'rs_1' } } },
    { type: 'part', part: { type: 'think', think: 'def', meta: { itemId: 'rs_1' } } },
    {
      type: 'part',
      part: { type: 'think', think: '', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
    },
    { type: 'messageId', messageId: 'resp-1' },
    {
      type: 'usage',
      usage: {
        inputOther: 8,
        output: 3,
        inputCacheRead: 2,
        inputCacheCreation: 0,
        raw: usage,
      },
    },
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
          summary: [
            { type: 'summary_text', text: 'abc' },
            { type: 'summary_text', text: 'def' },
          ],
          encrypted_content: 'enc-1',
        },
      ],
      usage,
    },
    expected: [
      { type: 'part', part: { type: 'think', think: 'abc', meta: { itemId: 'rs_1' } } },
      { type: 'part', part: { type: 'think', think: 'def', meta: { itemId: 'rs_1' } } },
      {
        type: 'part',
        part: { type: 'think', think: '', encrypted: 'enc-1', meta: { itemId: 'rs_1' } },
      },
      { type: 'messageId', messageId: 'resp-1' },
      {
        type: 'usage',
        usage: {
          inputOther: 8,
          output: 3,
          inputCacheRead: 2,
          inputCacheCreation: 0,
          raw: usage,
        },
      },
      { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
    ],
  },
} satisfies OpenAIResponsesDecodeFixture;
