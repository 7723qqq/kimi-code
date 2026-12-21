import { afterEach, describe, expect, test } from 'bun:test';

import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage } from '#/agent/contextMemory/types';

import { openTestAgent, providerHttpError, type GenerateCall, type TestAgentContext } from '../../harness';

const agents: TestAgentContext[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
});

async function newAgent(): Promise<TestAgentContext> {
  const agent = await openTestAgent();
  agents.push(agent);
  return agent;
}

async function runTurn(agent: TestAgentContext, text: string): Promise<void> {
  agent.mockNextResponse({ type: 'text', text: `reply to ${text}` });
  await agent.rpc.prompt({ input: [{ type: 'text', text }] });
  await agent.untilTurnEnd();
}

function strip(value: unknown): unknown {
  if (typeof value === 'string') {
    return value.replaceAll(/Wall time: \d+\.\d{3} seconds/g, 'Wall time: <duration> seconds');
  }
  if (Array.isArray(value)) return value.map(strip);
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, strip(entry)]));
  }
  return value;
}

function assertWellFormed(call: GenerateCall): void {
  expect(call.history[0]?.role).toBe('user');
  for (let index = 1; index < call.history.length; index += 1) {
    const previous = call.history[index - 1]!;
    const current = call.history[index]!;
    expect(previous.role === 'assistant' && current.role === 'assistant').toBe(false);
  }
  const ids = call.history.flatMap((message) =>
    message.role === 'assistant' ? message.toolCalls.map((toolCall) => toolCall.id) : [],
  );
  expect(new Set(ids).size).toBe(ids.length);
}

describe('prompt cache catalog D10 strict repair', () => {
  test('D10: a strict retry repairs a malformed history and keeps the valid prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    const firstCall = agent.llmCalls[0]!;

    const memory = agent.get(IAgentContextMemoryService);
    const malformed: ContextMessage[] = [
      { role: 'assistant', content: [{ type: 'text', text: 'stray assistant' }], toolCalls: [] },
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'first duplicate call' }],
        toolCalls: [{ type: 'function', id: 'dup_call', name: 'Lookup', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: 'first duplicate result' }],
        toolCalls: [],
        toolCallId: 'dup_call',
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'second duplicate call' }],
        toolCalls: [{ type: 'function', id: 'dup_call', name: 'Lookup', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: 'second duplicate result' }],
        toolCalls: [],
        toolCallId: 'dup_call',
      },
    ];
    memory.append(...malformed);

    agent.mockNextProviderResponse(providerHttpError(400, 'roles must alternate between user and assistant'));
    agent.mockNextResponse({ type: 'text', text: 'repaired reply' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'second' }] });
    await agent.untilTurnEnd();

    const calls = agent.llmCalls;
    expect(calls.length).toBeGreaterThanOrEqual(3);
    const rejected = calls[1]!;
    const retried = calls[2]!;
    expect(retried.history.length).toBeLessThan(rejected.history.length);
    assertWellFormed(retried);
    expect(JSON.stringify(strip(retried.history.slice(0, firstCall.history.length)))).toBe(
      JSON.stringify(strip(firstCall.history)),
    );
    expect(JSON.stringify(retried.history)).not.toContain('second duplicate result');
  });
});
