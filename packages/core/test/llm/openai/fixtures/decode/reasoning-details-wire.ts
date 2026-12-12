import type { OpenAIDecodeFixture } from '../types';

const usage = {
  prompt_tokens: 10,
  completion_tokens: 3,
  prompt_tokens_details: { cached_tokens: 2 },
};

const reasoningDetails = [
  { type: 'reasoning.encrypted', data: 'cipher-wire', index: 0, format: 'openai-responses-v1' },
  {
    type: 'reasoning.summary',
    summary: [
      { type: 'summary_text', text: 'sum-' },
      { type: 'summary_text', text: 'mary' },
    ],
    index: 1,
  },
];

const usageIn = {
  inputOther: 8,
  output: 3,
  inputCacheRead: 2,
  inputCacheCreation: 0,
  raw: usage,
};

export default {
  name: 'reasoning-details-wire',
  chunks: [
    {
      id: 'chat-1',
      choices: [{
        delta: {
          reasoning_details: [
            { type: 'reasoning.encrypted', data: 'cipher-wire', index: 0, format: 'openai-responses-v1' },
          ],
        },
      }],
    },
    {
      choices: [{
        delta: {
          reasoning_details: [
            {
              type: 'reasoning.summary',
              summary: [
                { type: 'summary_text', text: 'sum-' },
                { type: 'summary_text', text: 'mary' },
              ],
              index: 1,
            },
          ],
        },
      }],
    },
    { choices: [{ delta: { content: 'Hello' } }] },
    { choices: [{ delta: {}, finish_reason: 'stop' }] },
    { choices: [], usage },
  ],
  expected: [
    { type: 'messageId', messageId: 'chat-1' },
    {
      type: 'part',
      part: {
        type: 'think',
        think: '',
        encrypted: 'cipher-wire',
        detailsIndex: 0,
        reasoningKey: 'reasoning_details',
      },
    },
    {
      type: 'part',
      part: {
        type: 'think',
        think: 'sum-mary',
        detailsIndex: 1,
        reasoningKey: 'reasoning_details',
      },
    },
    { type: 'part', part: { type: 'text', text: 'Hello' } },
    { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'stop' } },
    { type: 'usage', usage: usageIn },
  ],
  replay: {
    response: {
      id: 'chat-1',
      choices: [
        {
          message: { reasoning_details: reasoningDetails, content: 'Hello' },
          finish_reason: 'stop',
        },
      ],
      usage,
    },
    expected: [
      { type: 'messageId', messageId: 'chat-1' },
      { type: 'usage', usage: usageIn },
      {
        type: 'part',
        part: {
          type: 'think',
          think: '',
          encrypted: 'cipher-wire',
          detailsIndex: 0,
          reasoningKey: 'reasoning_details',
        },
      },
      {
        type: 'part',
        part: {
          type: 'think',
          think: 'sum-mary',
          detailsIndex: 1,
          reasoningKey: 'reasoning_details',
        },
      },
      { type: 'part', part: { type: 'text', text: 'Hello' } },
      { type: 'finish', finish: { finishReason: 'completed', rawFinishReason: 'stop' } },
    ],
  },
} satisfies OpenAIDecodeFixture;
