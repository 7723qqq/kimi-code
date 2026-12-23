import { describe, expect, it } from 'bun:test';
import { acceptanceProblems } from '@moonshot-ai/testkit/model';

import { openAIProtocol } from '#/llm/builtin/protocol/openai/index';
import { SYSTEM_PROMPT_DYNAMIC_BOUNDARY } from '#/llm/request';

import {
  runDecodeFixtures,
  runEncodeFixtures,
  runTransportFixtures,
  testModule,
} from '../harness';
import { openAIDecodeFixtures } from './fixtures/decode';
import { openAIEncodeFixtures } from './fixtures/encode';
import { openAITransportFixtures } from './fixtures/transport';

describe('OpenAI encode fixtures', () => {
  runEncodeFixtures(openAIProtocol, openAIEncodeFixtures, (request) => acceptanceProblems('openai', request.params));
});

describe('OpenAI decode fixtures', () => {
  runDecodeFixtures(openAIProtocol, openAIDecodeFixtures);
});

describe('OpenAI transport fixtures', () => {
  runTransportFixtures(openAIProtocol, openAITransportFixtures);
});

describe('OpenAI system prompt boundary stripping', () => {
  it('strips SYSTEM_PROMPT_DYNAMIC_BOUNDARY before emitting the system message', () => {
    const encoded = openAIProtocol.encode(
      testModule({
        profile: {
          systemPrompt: `static rules\n\n${SYSTEM_PROMPT_DYNAMIC_BOUNDARY}\n\n# Environment\ncwd=/repo`,
        },
        messages: [{ role: 'user', content: [{ type: 'text', text: 'hello' }] }],
      }),
    );
    const messages = encoded.params.messages as Array<{ role: string; content: string }>;
    expect(messages[0]).toEqual({
      role: 'system',
      content: 'static rules\n\n# Environment\ncwd=/repo',
    });
  });
});
