import { afterEach, describe, expect, test } from 'bun:test';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { providerHttpError } from '../../harness/scripted-generate';
import { IConfigService } from '#/app/config/config';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentUserToolService } from '#/agent/userTool/userTool';
import { IAgentPlanService } from '#/features/plan/plan';
import { IAgentSwarmService } from '#/features/swarm/agent/swarm';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';

import {
  MOCK_PROVIDER,
  openTestAgent,
  type GenerateCall,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';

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
    return value.replaceAll(/Wall time: \d+\.\d{3} seconds/g, 'Wall time: <duration> seconds');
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

function addedText(previous: GenerateCall, next: GenerateCall): string {
  return next.history
    .slice(previous.history.length)
    .flatMap((message) => message.content)
    .flatMap((part) => (part.type === 'text' ? [part.text] : []))
    .join('\n');
}

function toolNames(call: GenerateCall): string[] {
  return call.tools.map((tool) => tool.name);
}

function liveToolDescription(agent: TestAgentContext, name: string): string | undefined {
  return agent.toolsData().find((tool) => tool.name === name)?.description;
}

function requestToolDescription(call: GenerateCall, name: string): string | undefined {
  return call.tools.find((tool) => tool.name === name)?.description;
}

describe('prompt cache catalog core', () => {
  test('A2: starting another session leaves an earlier session prefix intact', async () => {
    const first = await newAgent();
    await runTurn(first, 'first session question');

    const second = await newAgent();
    await runTurn(second, 'second session question');

    await runTurn(first, 'first session follow-up');
    expect(prefixBreak(first.llmCalls[0]!, first.llmCalls[1]!)).toBeUndefined();
  });

  test('A5: undo breaks only the history', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first prompt');
    await runTurn(agent, 'second prompt');
    const before = agent.llmCalls[1]!;

    await agent.rpc.undoHistory({ count: 1 });
    await runTurn(agent, 'replacement prompt');
    const after = agent.llmCalls[2]!;

    const broken = prefixBreak(before, after);
    expect(broken).toEqual({ at: 'history', index: expect.any(Number) as unknown as number });
    expect(after.systemPrompt).toBe(before.systemPrompt);
    expect(after.tools).toEqual(before.tools);
  });

  test('A12: clearContext restarts history and keeps the header', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first prompt');
    const before = agent.llmCalls[0]!;

    const accepted = agent.get(IAgentLoopService).replaceHistory([], 'clear');
    expect(accepted).toBe(true);
    await runTurn(agent, 'after clear');
    const after = agent.llmCalls[1]!;

    expect(after.systemPrompt).toBe(before.systemPrompt);
    expect(after.tools).toEqual(before.tools);
    expect(prefixBreak(before, after)).toEqual({ at: 'history', index: 0 });
    expect(after.history).toHaveLength(1);
    expect(addedText({ ...before, history: [] }, after)).toContain('after clear');
  });

  test('B1: switching permission mode between turns keeps the prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await agent.rpc.setPermission({ mode: 'auto' });
    await runTurn(agent, 'second');
    expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
  });

  test('B2: entering and leaving plan mode between turns keeps the prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await agent.rpc.enterPlan({});
    await runTurn(agent, 'second');
    expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
    await agent.get(IAgentPlanService).exit();
    await runTurn(agent, 'third');
    expect(prefixBreak(agent.llmCalls[1]!, agent.llmCalls[2]!)).toBeUndefined();
  });

  test('B4: changing thinking effort changes only the model settings', async () => {
    const agent = await newAgent();
    const config = agent.get(IConfigService);
    const models = config.get<Record<string, unknown>>('models');
    const existing = models[MOCK_PROVIDER.model] as Record<string, unknown>;
    await config.replace('models', {
      ...models,
      [MOCK_PROVIDER.model]: {
        ...existing,
        capabilities: ['thinking', 'tool_use'],
        supportEfforts: ['low', 'high', 'max'],
      },
    });
    agent.get(IProviderCatalogService).resync();
    await runTurn(agent, 'first');
    const profile = agent.get(IAgentProfileService);
    const levelBefore = profile.data().thinkingLevel;
    await agent.rpc.setThinking({ level: 'high' });
    const levelAfter = profile.data().thinkingLevel;
    await runTurn(agent, 'second');
    expect(levelAfter).not.toBe(levelBefore);
    expect(levelAfter).toBe('high');
    expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
  });

  test('B6: turning swarm mode on and off between turns keeps the prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    const swarm = agent.get(IAgentSwarmService);
    swarm.enter('manual');
    expect(swarm.isActive).toBe(true);
    await runTurn(agent, 'second');
    expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
    swarm.exit();
    await runTurn(agent, 'third');
    expect(prefixBreak(agent.llmCalls[1]!, agent.llmCalls[2]!)).toBeUndefined();
  });

  test('B6: creating a goal between turns keeps the prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await agent.rpc.createGoal({ objective: 'Verify the goal reminder keeps the prompt prefix intact.' });
    await runTurn(agent, 'second');
    const [first, second] = agent.llmCalls;
    expect(prefixBreak(first!, second!)).toBeUndefined();
    expect(second!.history.length).toBeGreaterThan(first!.history.length);
    await agent.rpc.cancelGoal({});
  });

  test('B10: changing the subagent model pool keeps the tool list and sends a model reminder', async () => {
    const agent = await newAgent();
    const config = agent.get(IConfigService);
    const models = config.get<Record<string, unknown>>('models');
    await config.replace('models', {
      ...models,
      'provider/vision': {
        provider: 'test-provider',
        model: 'vision-model',
        maxContextSize: 262_144,
        capabilities: ['image_in', 'tool_use'],
      },
    });
    await agent.get(IAgentLoopService).bindProfile({ profile: 'agent', model: MOCK_PROVIDER.model });

    await runTurn(agent, 'first');
    await config.replace('secondaryModel', {
      models: { 'provider/vision': 'reads images' },
    });
    await runTurn(agent, 'second');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(prefixBreak(first!, second!)).toBeUndefined();
    expect(addedText(first!, second!)).toContain('provider/vision');
    expect(addedText(first!, second!)).toContain('reads images');
  });

  test('B11: changing Read limits keeps the tool list and sends the new description in a reminder', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await agent.get(IConfigService).set('read', { maxChars: 12_345, defaultMaxChars: 6_789 });
    await runTurn(agent, 'second');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    const liveRead = liveToolDescription(agent, 'Read');
    expect(liveRead).toBeDefined();
    expect(liveRead).not.toBe(requestToolDescription(first!, 'Read'));
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(addedText(first!, second!)).toContain(liveRead!);
  });

  test('B11: disabling and re-enabling a tool keeps the tool list', async () => {
    const agent = await newAgent();
    const config = agent.get(IConfigService);
    await runTurn(agent, 'first');
    await config.set('tools', { disabled: ['Glob'] });
    await runTurn(agent, 'second');
    const globActiveWhileDisabled = agent.toolsData().find((tool) => tool.name === 'Glob')?.active;
    await config.set('tools', { disabled: [] });
    await runTurn(agent, 'third');
    const globActiveAgain = agent.toolsData().find((tool) => tool.name === 'Glob')?.active;

    const [first, second, third] = agent.llmCalls;
    expect(globActiveWhileDisabled).toBe(false);
    expect(globActiveAgain).toBe(true);
    expect(toolNames(first!)).toContain('Glob');
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
  });

  test('C9: registering and removing a user tool keeps the tool list and tells the model', async () => {
    const agent = await newAgent();
    const userTools = agent.get(IAgentUserToolService);
    const parameters = { type: 'object', properties: {} };

    await runTurn(agent, 'first');
    userTools.register({ name: 'UserMid', description: 'UserMid tool.', parameters });
    userTools.register({ name: 'UserKept', description: 'UserKept tool.', parameters });
    await runTurn(agent, 'second');
    userTools.unregister('UserMid');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    expect(toolNames(first!)).not.toContain('UserMid');
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(addedText(first!, second!)).toContain('UserMid');
    expect(addedText(first!, second!)).toContain('UserKept');
    expect(addedText(second!, third!)).toContain('UserMid');
  });

  test('E2: changing workspace files outside the product keeps the prefix', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-cache-catalog-e2-'));
    try {
      const agent = await newAgent({ cwd: dir });
      await runTurn(agent, 'first');
      writeFileSync(join(dir, 'notes.txt'), 'changed outside the product', 'utf8');
      await runTurn(agent, 'second');
      expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('E3: switching the git branch between turns keeps the prefix', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-cache-catalog-e3-'));
    try {
      const git = (args: readonly string[]) =>
        execFileSync('git', [...args], { cwd: dir, stdio: 'pipe' }).toString().trim();
      git(['init', '-q']);
      git(['config', 'user.email', 'cache-catalog@example.test']);
      git(['config', 'user.name', 'Cache Catalog']);
      writeFileSync(join(dir, 'file.txt'), 'base', 'utf8');
      git(['add', '.']);
      git(['commit', '-q', '-m', 'base']);
      const baseBranch = git(['rev-parse', '--abbrev-ref', 'HEAD']);
      git(['checkout', '-q', '-b', 'feature']);
      writeFileSync(join(dir, 'file.txt'), 'feature branch', 'utf8');
      git(['commit', '-q', '-am', 'feature']);

      const agent = await newAgent({ cwd: dir });
      await runTurn(agent, 'first');
      git(['checkout', '-q', baseBranch]);
      await runTurn(agent, 'second');
      expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('B8: reloading the configuration without changes keeps the prefix', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    await agent.get(IConfigService).reload();
    await runTurn(agent, 'second');
    expect(prefixBreak(agent.llmCalls[0]!, agent.llmCalls[1]!)).toBeUndefined();
  });

  test('D6: a failed request after a finished turn retries and the conversation goes on', async () => {
    const agent = await newAgent();
    await runTurn(agent, 'first');
    agent.mockNextProviderResponse(providerHttpError(500, 'temporary provider failure'));
    agent.mockNextResponse({ type: 'text', text: 'retried reply' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'second' }] });
    await agent.untilTurnEnd();
    const calls = agent.llmCalls;
    expect(calls.length).toBeGreaterThanOrEqual(3);
    expect(prefixBreak(calls[0]!, calls[1]!)).toBeUndefined();
    const last = calls.at(-1)!;
    expect(prefixBreak(calls[0]!, last)).toBeUndefined();
  });
});
