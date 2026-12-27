import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, describe, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { createFakeModel, say } from '@moonshot-ai/testkit/model';

import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { InMemorySkillCatalog } from '#/features/skill/catalog/registry';
import type { ExecutableTool } from '#/tool/toolContract';


import {
  openTestAgent,
  skillServices,
  type GenerateCall,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';
import { InMemoryWireRecordPersistence } from '../../harness/agent';
import { stubSkill } from '../../features/skill/catalog/stubs';

const agents: TestAgentContext[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) {
    await agent.dispose();
  }
});

async function newAgent(...inputs: readonly TestAgentInput[]): Promise<TestAgentContext> {
  const agent = await openTestAgent(...inputs);
  agents.push(agent);
  return agent;
}

async function runTurn(agent: TestAgentContext, text: string, reply = `reply to ${text}`): Promise<void> {
  agent.mockNextResponse({ type: 'text', text: reply });
  await agent.rpc.prompt({ input: [{ type: 'text', text }] });
  await agent.untilTurnEnd();
}

function strip(value: unknown): unknown {
  if (typeof value === 'string') {
    return value.replaceAll(/Wall time: [^\n]+/g, 'Wall time: <duration> seconds');
  }
  if (Array.isArray(value)) return value.map(strip);
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, strip(entry)]));
  }
  return value;
}

type PrefixBreak = { readonly at: 'systemPrompt' | 'tools' | 'history'; readonly index?: number };

function prefixBreak(previous: GenerateCall, next: GenerateCall): PrefixBreak | undefined {
  if (strip(previous.systemPrompt) !== strip(next.systemPrompt)) return { at: 'systemPrompt' };
  if (JSON.stringify(strip(previous.tools)) !== JSON.stringify(strip(next.tools))) return { at: 'tools' };
  const before = strip(previous.history) as unknown[];
  const after = strip(next.history) as unknown[];
  const shared = Math.min(before.length, after.length);
  for (let index = 0; index < shared; index += 1) {
    if (JSON.stringify(before[index]) !== JSON.stringify(after[index])) {
      return { at: 'history', index };
    }
  }
  if (before.length > after.length) return { at: 'history', index: shared };
  return undefined;
}

function toolName(call: GenerateCall): string[] {
  return call.tools.map((tool) => tool.name);
}

function echoTool(): ExecutableTool<{ value?: string }> {
  return legacyTool({
    name: 'Echo',
    description: 'Echo the supplied value back.',
    parameters: {
      type: 'object',
      properties: { value: { type: 'string' } },
      additionalProperties: false,
    },
    resolveExecution: () => ({
      approvalRule: 'Echo',
      execute: async () => ({ output: 'echo:ok' }),
    }),
  });
}

async function toolTurn(
  agent: TestAgentContext,
  options: { readonly callId?: string; readonly approve: boolean | undefined; readonly prompt?: string },
): Promise<void> {
  agent.mockNextResponse(
    { type: 'text', text: 'calling Echo' },
    {
      type: 'function',
      id: options.callId ?? 'call_echo',
      name: 'Echo',
      arguments: '{"value":"hi"}',
    },
  );
  agent.mockNextResponse({ type: 'text', text: 'after Echo' });
  await agent.rpc.prompt({ input: [{ type: 'text', text: options.prompt ?? 'run echo' }] });
  if (options.approve !== undefined) await agent.untilApproval(options.approve);
  await agent.untilTurnEnd();
}

describe('prompt cache catalog tools and resumes', () => {
  test('A1: restarting after the workspace changed keeps the prefix', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-cache-catalog-a1-'));
    try {
      const persistence = new InMemoryWireRecordPersistence();
      const agent = await newAgent({ cwd: dir, persistence });
      await runTurn(agent, 'first');
      const live = agent.llmCalls[0]!;

      writeFileSync(join(dir, 'new-file.txt'), 'added while the session was closed', 'utf8');
      const restarted = await newAgent({ cwd: dir, persistence });
      await restarted.restorePersisted();
      await runTurn(restarted, 'second');
      expect(prefixBreak(live, restarted.llmCalls[0]!)).toBeUndefined();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('A8: a denied tool result keeps the prefix across a restart', async () => {
    const persistence = new InMemoryWireRecordPersistence();
    const agent = await newAgent({ persistence });
    agent.get(IAgentToolRegistryService).register(echoTool());
    await toolTurn(agent, { approve: false, callId: 'call_denied' });
    const live = agent.llmCalls.at(-1)!;
    await agent.expectResumeSendsTheSameHistory();

    const restarted = await newAgent({ persistence });
    await restarted.restorePersisted();
    restarted.get(IAgentToolRegistryService).register(echoTool());
    await runTurn(restarted, 'continue after restart');
    expect(prefixBreak(live, restarted.llmCalls[0]!)).toBeUndefined();
  });

  test('A9: approved tool results keep the prefix across a restart', async () => {
    const persistence = new InMemoryWireRecordPersistence();
    const agent = await newAgent({ persistence });
    agent.get(IAgentToolRegistryService).register(echoTool());
    await toolTurn(agent, { approve: true, callId: 'call_ok' });
    const live = agent.llmCalls.at(-1)!;
    await agent.expectResumeSendsTheSameHistory();

    const restarted = await newAgent({ persistence });
    await restarted.restorePersisted();
    restarted.get(IAgentToolRegistryService).register(echoTool());
    await runTurn(restarted, 'continue after restart');
    expect(prefixBreak(live, restarted.llmCalls[0]!)).toBeUndefined();
  });

  test('A10: forking a session leaves the source session prefix intact', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    const sourceFirst = agent.llmCalls[0]!;

    const forkModel = createFakeModel();
    forkModel.script(say('fork reply'));
    const fork = await agent.forkFromWire({ model: forkModel });
    agents.push(fork);
    await fork.rpc.prompt({ input: [{ type: 'text', text: 'fork question' }] });
    await fork.untilTurnEnd();
    expect(fork.snapshots.entries.some((entry) => entry.type === '[wire]' && entry.event === 'turn.ended')).toBe(true);

    await runTurn(agent, 'source continues');
    expect(prefixBreak(sourceFirst, agent.llmCalls[1]!)).toBeUndefined();
    await forkModel.close();
  });

  test('A3: manual compaction request keeps the turn prefix and the next turn builds on the summary', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await runTurn(agent, 'second');
    const beforeCompaction = agent.llmCalls.at(-1)!;

    agent.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    const compacted = new Promise<void>((resolve) => {
      agent.emitter.once('full_compaction.complete', () => resolve());
    });
    await agent.rpc.beginCompaction({ instruction: 'Keep the important test facts.' });
    await compacted;
    const compactionCall = agent.llmCalls.at(-1)!;
    expect(prefixBreak(beforeCompaction, compactionCall)).toBeUndefined();

    await runTurn(agent, 'after compaction');
    const nextCall = agent.llmCalls.at(-1)!;
    expect(nextCall.systemPrompt).toBe(beforeCompaction.systemPrompt);
    expect(nextCall.tools).toEqual(beforeCompaction.tools);
    expect(nextCall.history.length).toBeGreaterThan(2);
    expect(JSON.stringify(nextCall.history)).toContain('Compacted summary.');
  });

  test('C4: activating a skill between turns keeps the prefix', async () => {
    const catalog = new InMemorySkillCatalog();
    catalog.register(stubSkill('commit', { content: '# Commit body' }));
    const agent = await newAgent(skillServices(catalog));
    await runTurn(agent, 'first');

    agent.mockNextResponse({ type: 'text', text: 'committed' });
    await agent.rpc.activateSkill({ name: 'commit', args: '-m fix' });
    await agent.untilTurnEnd();
    const skillCall = agent.llmCalls.at(-1)!;
    expect(prefixBreak(agent.llmCalls[0]!, skillCall)).toBeUndefined();
    expect(JSON.stringify(skillCall.history)).toContain('# Commit body');

    await runTurn(agent, 'third');
    expect(prefixBreak(skillCall, agent.llmCalls.at(-1)!)).toBeUndefined();
  });

  test('D1: approving a tool call keeps the prefix through the next turn', async () => {
    const agent = await newAgent();
    agent.get(IAgentToolRegistryService).register(echoTool());
    await toolTurn(agent, { approve: true });
    const calls = agent.llmCalls;
    expect(calls).toHaveLength(2);
    expect(JSON.stringify(calls[1]!.history)).toContain('echo:ok');

    await runTurn(agent, 'next');
    expect(prefixBreak(calls[1]!, agent.llmCalls[2]!)).toBeUndefined();
  });

  test('D1: rejecting a tool call keeps the prefix through the next turn', async () => {
    const agent = await newAgent();
    agent.get(IAgentToolRegistryService).register(echoTool());
    await toolTurn(agent, { approve: false });
    const calls = agent.llmCalls;
    expect(calls).toHaveLength(2);
    expect(JSON.stringify(calls[1]!.history)).not.toContain('echo:ok');

    await runTurn(agent, 'next');
    expect(prefixBreak(calls[1]!, agent.llmCalls[2]!)).toBeUndefined();
  });

  test('D5: cancelling a running turn and sending the next message keeps the prefix', async () => {
    const agent = await newAgent();
    agent.get(IAgentToolRegistryService).register(echoTool());
    agent.mockNextResponse(
      { type: 'text', text: 'working' },
      { type: 'function', id: 'call_cancel', name: 'Echo', arguments: '{"value":"slow"}' },
    );
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await agent.untilApprovalRequest();
    void agent.rpc.cancel({});
    await agent.untilTurnEnd();
    const afterCancel = agent.llmCalls.at(-1)!;

    await runTurn(agent, 'next after cancel');
    expect(prefixBreak(afterCancel, agent.llmCalls.at(-1)!)).toBeUndefined();
    expect(toolName(afterCancel)).toContain('Echo');
  });

  test('D3: queueing a message while a turn runs keeps the prefix', async () => {
    const agent = await newAgent();
    agent.get(IAgentToolRegistryService).register(echoTool());
    agent.mockNextResponse(
      { type: 'text', text: 'working' },
      { type: 'function', id: 'call_queue', name: 'Echo', arguments: '{"value":"queued"}' },
    );
    agent.mockNextResponse({ type: 'text', text: 'after tool' });
    agent.mockNextResponse({ type: 'text', text: 'queued reply' });
    const approvalSeen = new Promise<void>((resolve) => {
      agent.emitter.once('requestApproval', () => resolve());
    });
    const first = agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await approvalSeen;
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'queued while running' }] });
    await agent.untilApproval(true);
    await first;
    const loop = agent.get(IAgentLoopService);
    for (let attempt = 0; attempt < 100; attempt += 1) {
      const snapshot = loop.snapshot();
      if (snapshot.state === 'idle' && snapshot.queue.length === 0 && agent.llmCalls.length >= 3) break;
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    const calls = agent.llmCalls;
    expect(calls.length).toBeGreaterThanOrEqual(3);
    expect(JSON.stringify(calls.at(-1)!.history)).toContain('queued while running');
    for (let index = 1; index < calls.length; index += 1) {
      expect(prefixBreak(calls[index - 1]!, calls[index]!)).toBeUndefined();
    }
  });

  test('D4: steering a running turn keeps the prefix', async () => {
    const agent = await newAgent();
    agent.get(IAgentToolRegistryService).register(echoTool());
    agent.mockNextResponse(
      { type: 'text', text: 'working' },
      { type: 'function', id: 'call_steer', name: 'Echo', arguments: '{"value":"steer"}' },
    );
    agent.mockNextResponse({ type: 'text', text: 'after tool' });
    agent.mockNextResponse({ type: 'text', text: 'steered reply' });
    const approvalSeen = new Promise<void>((resolve) => {
      agent.emitter.once('requestApproval', () => resolve());
    });
    const first = agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await approvalSeen;
    const steered = await agent.rpc.steer({ input: [{ type: 'text', text: 'steered while running' }] });
    expect(steered.prompt_id).toBeTruthy();
    expect(steered.state).toBe('running');
    expect(steered.steered).toBe(true);
    await agent.untilApproval(true);
    await first;
    const loop = agent.get(IAgentLoopService);
    for (let attempt = 0; attempt < 100; attempt += 1) {
      const snapshot = loop.snapshot();
      if (snapshot.state === 'idle' && snapshot.queue.length === 0 && agent.llmCalls.length >= 3) break;
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    const calls = agent.llmCalls;
    expect(calls.length).toBeGreaterThanOrEqual(2);
    expect(JSON.stringify(calls.at(-1)!.history)).toContain('steered while running');
    for (let index = 1; index < calls.length; index += 1) {
      expect(prefixBreak(calls[index - 1]!, calls[index]!)).toBeUndefined();
    }
  });

  test('D2: answering an AskUserQuestion keeps the prefix through the next turn', async () => {
    const agent = await newAgent();
    agent.mockNextResponse(
      { type: 'text', text: 'asking' },
      {
        type: 'function',
        id: 'call_question',
        name: 'AskUserQuestion',
        arguments: JSON.stringify({
          questions: [
            {
              question: 'Pick one?',
              header: 'Pick',
              options: [
                { label: 'A', description: 'first' },
                { label: 'B', description: 'second' },
              ],
            },
          ],
        }),
      },
    );
    agent.mockNextResponse({ type: 'text', text: 'after answer' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await agent.untilQuestion({ answers: { 'Pick one?': 'A' } });
    await agent.untilTurnEnd();
    const calls = agent.llmCalls;
    expect(calls.length).toBeGreaterThanOrEqual(2);
    expect(JSON.stringify(calls.at(-1)!.history)).toContain('A');

    await runTurn(agent, 'next after question');
    expect(prefixBreak(calls.at(-1)!, agent.llmCalls.at(-1)!)).toBeUndefined();
    expect(toolName(calls[1]!)).toContain('AskUserQuestion');
  });
});
