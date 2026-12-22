import { expect, it } from 'bun:test';

import type { LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import { openTestAgent } from '../../harness';

it('sends an empty object for a no-argument tool when continuing an older plan', async () => {
  const agent = await openTestAgent();
  try {
    const input = [{ type: 'text', text: 'Plan a small checklist.' }];
    const step = { turnId: '0', step: 1 };
    const call = { stepUuid: 'plan', toolCallId: 'toolu_plan' };
    const loop = (event: LoopRecordedEvent) => ({ type: 'context.append_loop_event', agentId: 'main', event });
    await agent.restore([
      { type: 'metadata', protocol_version: '1.5', min_protocol_version: '1.5', created_at: 0 },
      { type: 'turn.prompt', agentId: 'main', turnId: 0, input },
      { type: 'context.append_message', agentId: 'main', message: { role: 'user', content: input } },
      loop({ type: 'step.begin', ...step, uuid: 'plan' }),
      loop({ type: 'tool.call', ...step, ...call, name: 'ExitPlanMode', args: '' }),
      loop({ type: 'tool.result', toolCallId: call.toolCallId, result: { output: 'Exited plan mode.' } }),
      loop({ type: 'step.end', ...step, uuid: 'plan', finishReason: 'tool_use' }),
      { type: 'turn.ended', agentId: 'main', turnId: 0, reason: 'completed' },
    ]);

    agent.mockNextResponse({ type: 'text', text: 'Ready.' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Continue with the checklist.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(
      expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );

    const request = agent.llmCalls[0];
    expect(request).toBeDefined();
    const calls = request?.history.flatMap((message) => (message.role === 'assistant' ? message.toolCalls : []));
    expect(calls).toMatchObject([{ name: 'ExitPlanMode', arguments: '{}' }]);
    expect(JSON.stringify(request?.history)).toContain('Exited plan mode.');
  } finally {
    await agent.close();
  }
});