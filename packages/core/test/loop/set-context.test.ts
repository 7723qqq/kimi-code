import { describe, expect, it } from 'vitest';

import { createUserMessage } from '#/llm/message';
import { createLoop } from '#/loop/index';
import { ToolExecutor } from '#/tool/tool-executor';
import { done, fullRequester } from './helpers';

describe('setContext', () => {
  it('applies a context replacement while idle', async () => {
    const loop = createLoop({
      requester: fullRequester(() => done('unused')),
      executor: new ToolExecutor([]),
      input: { messages: [createUserMessage('old')], historyRevision: 3 },
    });
    const events: string[] = [];
    loop.subscribe((event) => {
      if (event.type === 'context.settled') events.push(event.reason ?? '');
    });
    const next = [createUserMessage('summary')];
    const ack = loop.setContext(next, 'compaction');
    expect(ack?.type).toBe('context.settled');
    expect(loop.state.messages).toEqual(next);
    expect(events).toEqual(['compaction']);
    await loop.close();
  });
});
