import type { OpenAIResponsesDecodeFixture } from '../types';

const item = {
  type: 'function_call',
  id: 'item_1',
  call_id: 'call_1',
  name: 'weather',
  arguments: '{"city":"sf"}',
};

export default {
  name: 'done-only-function-call',
  chunks: [
    { type: 'response.output_item.done', output_index: 1, item },
    { type: 'response.completed', response: { id: 'resp-1', status: 'completed' } },
  ],
  expected: [
    {
      type: 'part',
      part: {
        type: 'function',
        id: 'call_1',
        name: 'weather',
        arguments: '',
        _streamIndex: 'item_1',
        extras: { itemId: 'item_1' },
      },
    },
    {
      type: 'part',
      part: { type: 'tool_call_part', argumentsPart: '{"city":"sf"}', index: 'item_1' },
    },
    { type: 'toolCallEnd', index: 'item_1' },
    { type: 'messageId', messageId: 'resp-1' },
    { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
  ],
  replay: {
    response: {
      id: 'resp-1',
      status: 'completed',
      output: [item],
    },
    expected: [
      {
        type: 'part',
        part: {
          type: 'function',
          id: 'call_1',
          name: 'weather',
          arguments: '{"city":"sf"}',
          _streamIndex: 'item_1',
          extras: { itemId: 'item_1' },
        },
      },
      { type: 'toolCallEnd', index: 'item_1' },
      { type: 'messageId', messageId: 'resp-1' },
      { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'completed' } },
    ],
  },
} satisfies OpenAIResponsesDecodeFixture;
