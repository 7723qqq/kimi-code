import { expect, it } from 'bun:test';

import type { LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import { openTestAgent } from '../../harness';

it('reopening after compaction keeps the instruction accepted after an interrupted tool', async () => {
  const agent = await openTestAgent();
  try {
    const instruction = 'Keep the report local. Do not upload it.';
    const input = (text: string) => [{ type: 'text', text }];
    const loop = (event: LoopRecordedEvent) => ({ type: 'context.append_loop_event', agentId: 'main', event });
    const prompt = (text: string) => ({
      type: 'context.append_message', agentId: 'main', message: { role: 'user', content: input(text) },
    });

    await agent.restore([
      { type: 'metadata', protocol_version: '1.5', min_protocol_version: '1.5', created_at: 0 },
      { type: 'turn.prompt', agentId: 'main', turnId: 0, input: input('Prepare a report.') },
      prompt('Prepare a report.'),
      loop({ type: 'step.begin', uuid: 'ask', turnId: '0', step: 1 }),
      loop({ type: 'tool.call', stepUuid: 'ask', toolCallId: 'question', name: 'AskUserQuestion', args: {} }),
      prompt(instruction),
      { type: 'turn.prompt', agentId: 'main', turnId: 1, input: input(instruction) },
      {
        type: 'context.apply_compaction', agentId: 'main', compactedCount: 3, protectedTailStart: 3,
        summary: 'The user needs a report.', keptUserMessageCount: 1, tokensBefore: 120000, tokensAfter: 500,
      },
      loop({ type: 'step.begin', uuid: 'ack', turnId: '1', step: 1 }),
      loop({ type: 'content.part', stepUuid: 'ack', part: { type: 'text', text: 'Understood.' } }),
      loop({ type: 'step.end', uuid: 'ack', turnId: '1', step: 1, finishReason: 'stop' }),
      { type: 'turn.ended', agentId: 'main', turnId: 1, reason: 'completed' },
    ]);

    agent.mockNextResponse({ type: 'text', text: 'Ready.' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Continue.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(
      expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );
    const request = agent.llmCalls[0];
    expect(request).toBeDefined();
    const history = request!.history;
    const texts = (message: (typeof history)[number]) =>
      message.content.flatMap((part) => (part.type === 'text' ? [part.text] : []));
    expect(history.filter((message) => message.role === 'assistant').flatMap(texts)).toContain('Understood.');
    const userTexts = history.filter((message) => message.role === 'user').flatMap(texts);
    expect(userTexts).toContain('Continue.');
    expect(userTexts.filter((text) => text === instruction)).toEqual([instruction]);
  } finally {
    await agent.close();
  }
});