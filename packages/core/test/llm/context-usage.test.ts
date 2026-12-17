import { describe, expect, it } from 'bun:test';

import { estimateMessageTokens, estimateTextTokens, estimateUsedContextTokens } from '#/llm/context-usage';
import { createAssistantMessage, createToolMessage, createUserMessage, type Message } from '#/llm/message';

describe('anchored context estimation', () => {
  it('anchors fallback estimation on the latest assistant usage and estimates only the suffix', () => {
    const tail = createToolMessage('t1', 'ok');
    const history: Message[] = [
      createUserMessage('{"q":0}'.repeat(5_000)),
      createAssistantMessage(
        [{ type: 'text', text: '{"a":1}'.repeat(20_000) }],
        [],
        {
          usage: {
            inputOther: 30_000,
            inputCacheRead: 0,
            inputCacheCreation: 0,
            output: 20_000,
          },
        },
      ),
      tail,
    ];

    expect(estimateUsedContextTokens(history, { systemPrompt: 'system prompt', tools: [] })).toBe(
      50_000 + estimateMessageTokens(tail),
    );
  });

  it('falls back to the whole history and the prefix when no assistant usage is measurable', () => {
    const user = createUserMessage('Hi');
    const assistant = createAssistantMessage([{ type: 'text', text: 'Hello' }]);
    const history: Message[] = [user, assistant];

    expect(estimateUsedContextTokens(history)).toBe(
      estimateMessageTokens(user) + estimateMessageTokens(assistant),
    );
    expect(estimateUsedContextTokens([user], { systemPrompt: 'sys' })).toBe(
      estimateMessageTokens(user) + estimateTextTokens('sys'),
    );
  });

  it('uses the newest assistant usage anchor when several measured turns exist', () => {
    const first = createAssistantMessage([{ type: 'text', text: 'first' }], [], {
      usage: { inputOther: 10_000, inputCacheRead: 0, inputCacheCreation: 0, output: 1_000 },
    });
    const second = createAssistantMessage([{ type: 'text', text: 'second' }], [], {
      usage: { inputOther: 20_000, inputCacheRead: 0, inputCacheCreation: 0, output: 2_000 },
    });
    const tail = createUserMessage('tail');

    expect(estimateUsedContextTokens([first, second, tail])).toBe(
      22_000 + estimateMessageTokens(tail),
    );
  });
});
