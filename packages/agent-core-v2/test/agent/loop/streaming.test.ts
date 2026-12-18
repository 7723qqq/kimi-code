import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { IAgentLoopService } from '#/agent/loop/loop';

import { permissionModeServices, type TestAgentContext } from '../../harness';
import {
  coreLoopEnvelopes,
  createLoopTestAgent,
  makeEchoTool,
  nextTurnMessage,
  registerTool,
  submitTurn,
} from './helpers';

function deltaParts(ctx: TestAgentContext): Array<Record<string, unknown>> {
  return coreLoopEnvelopes(ctx)
    .map((envelope) => envelope.event as unknown as Record<string, unknown>)
    .filter((event) => event['type'] === 'llm.delta.part');
}

describe('Agent loop — streaming callbacks', () => {
  let ctx: TestAgentContext;

  beforeEach(async () => {
    ctx = createLoopTestAgent(permissionModeServices('yolo'));
    await ctx.open();
  });

  afterEach(async () => {
    await ctx.dispose();
  });

  it('routes text parts into assistant.delta events', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'hel' }, { type: 'text', text: 'lo' });

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    const deltas = deltaParts(ctx)
      .map((event) => event['part'] as Record<string, unknown>)
      .filter((part) => part['type'] === 'text')
      .map((part) => part['text']);
    expect(deltas).toEqual(['hel', 'lo']);
  });

  it('routes think parts into thinking.delta events', async () => {
    ctx.mockNextResponse({ type: 'think', think: 'ponder' }, { type: 'text', text: 'answer' });

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    const thinks = deltaParts(ctx)
      .map((event) => event['part'] as Record<string, unknown>)
      .filter((part) => part['type'] === 'think')
      .map((part) => part['think']);
    expect(thinks).toEqual(['ponder']);
  });

  it('routes function parts into tool.call.delta events', async () => {
    const echo = makeEchoTool();
    registerTool(ctx, echo);

    ctx.mockNextResponse({
      type: 'function',
      id: 'tc-1',
      name: 'echo',
      arguments: '{"text":"hi"}',
    });
    ctx.mockNextResponse({ type: 'text', text: 'done' });

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    const deltas = deltaParts(ctx)
      .map((event) => event['part'] as Record<string, unknown>)
      .filter((part) => part['type'] === 'function');
    expect(deltas).toHaveLength(1);
    expect(deltas[0]).toMatchObject({
      id: 'tc-1',
      name: 'echo',
      arguments: '{"text":"hi"}',
    });
  });

  it('persists streamed text parts into the context history in order', async () => {
    ctx.mockNextResponse(
      { type: 'think', think: 'pondering' },
      { type: 'text', text: 'first' },
      { type: 'text', text: ' second' },
    );

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    const history = ctx.contextData().history;
    const assistant = history.find((message) => message.role === 'assistant');
    expect(assistant?.content).toEqual([
      { type: 'think', think: 'pondering', reasoningKey: 'reasoning_content' },
      { type: 'text', text: 'first second' },
    ]);
  });
});
