import { describe, expect, it } from 'bun:test';

import { openAIResponsesProtocol } from '#/llm/builtin/protocol/openai-responses/index';
import { createSystemMessage, createUserMessage } from '#/llm/message';

import { testModule } from '../harness';

function encode(name: string, systemPrompt?: string) {
  return openAIResponsesProtocol.encode(testModule({
    model: { spec: { provider: 'openai', name } },
    profile: { systemPrompt },
    messages: [createUserMessage('First'), createSystemMessage('Inline')],
  })).params;
}

function historyFor(name: string) {
  const inlineRole = name.startsWith('gpt-6') ? 'developer' : 'system';
  return [
    { type: 'message', role: 'user', content: [{ type: 'input_text', text: 'First' }] },
    { type: 'message', role: inlineRole, content: [{ type: 'input_text', text: 'Inline' }] },
  ];
}

describe('OpenAI Responses system prompt placement', () => {
  for (const name of ['gpt-6.2-astra', 'gpt-6.2-sol', 'gpt-6.3-astra']) {
    it(`prefixes developer instructions for ${name}`, () => {
      const params = encode(name, 'Be helpful') as Record<string, unknown>;
      expect(params).not.toHaveProperty('instructions');
      expect(params['input']).toEqual([
        { type: 'message', role: 'developer', content: [{ type: 'input_text', text: 'Be helpful' }] },
        ...historyFor(name),
      ]);
    });
  }

  for (const name of ['gpt-6.1-sol', 'gpt-6.3-sol', 'gpt-6.2-sol-2026-11-01', 'custom']) {
    it(`keeps instructions for ${name}`, () => {
      expect(encode(name, 'Be helpful')).toMatchObject({
        instructions: 'Be helpful',
        input: historyFor(name),
      });
    });
  }

  for (const prompt of ['', undefined]) {
    it(`omits an empty system prompt (${String(prompt)})`, () => {
      const params = encode('gpt-6.2-sol', prompt) as Record<string, unknown>;
      expect(params).not.toHaveProperty('instructions');
      expect(params['input']).toEqual(historyFor('gpt-6.2-sol'));
    });
  }
});
