import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, describe, expect, test } from 'bun:test';

import { say, type FakeModel } from '@moonshot-ai/testkit/model';
import { createUserMessage } from '@moonshot-ai/core/llm/message';
import { IConfigService } from '#/app/config/config';
import { contextFromHistoryEntry, historyFromContext } from '#/agent/loop/history';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentUserToolService } from '#/agent/userTool/userTool';
import type { ExecutableTool } from '#/tool/toolContract';


import {
  createTestAgent,
  MOCK_PROVIDER,
  openTestAgent,
  useTestkitModel,
  type GenerateCall,
  type TestAgentContext,
} from '../../harness';

const agents: TestAgentContext[] = [];

async function newAgent(): Promise<TestAgentContext> {
  const agent = createTestAgent();
  agents.push(agent);
  await agent.open();
  return agent;
}

afterEach(async () => {
  for (const agent of agents.splice(0)) {
    await agent.dispose();
  }
});

function executableTool(name: string): ExecutableTool<Record<string, unknown>> {
  return legacyTool({
    name,
    description: `${name} verification tool.`,
    parameters: { type: 'object', properties: {} },
    resolveExecution: () => ({
      description: `${name} verification tool.`,
      approvalRule: name,
      execute: async () => ({ output: 'ok' }),
    }),
  });
}

function toolNames(request: GenerateCall): string[] {
  return request.tools.map((tool) => tool.name);
}

function stripWallTime(value: unknown): unknown {
  if (typeof value === 'string') {
    return value.startsWith('Wall time: ') ? value.slice(value.indexOf('\n') + 1) : value;
  }
  if (Array.isArray(value)) return value.map(stripWallTime);
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, stripWallTime(entry)]));
  }
  return value;
}

describe('dynamic active tools', () => {
  test('keeps turn and operation request tools frozen at the loop-start baseline', async () => {
    const agent = await newAgent();
    const loop = agent.get(IAgentLoopService);
    const registry = agent.get(IAgentToolRegistryService);
    const userTools = agent.get(IAgentUserToolService);

    agent.mockNextResponse({ type: 'text', text: 'turn one' });
    agent.mockNextResponse({ type: 'text', text: 'turn two' });
    agent.mockNextResponse({ type: 'text', text: 'turn three' });
    agent.mockNextResponse({ type: 'text', text: 'operation done' });

    await agent.rpc.prompt({ input: [{ type: 'text', text: 'first' }] });
    await agent.untilTurnEnd();
    const first = toolNames(agent.llmCalls[0]!);
    expect(first).toContain('Read');

    loop.update({ activeToolNames: [...first] });
    registry.register(executableTool('TowerMid'));
    loop.addActiveTool('TowerMid');
    userTools.register({
      name: 'UserMid',
      description: 'UserMid tool.',
      parameters: { type: 'object', properties: {} },
    });
    expect(loop.getActiveToolNames()).toContain('TowerMid');
    expect(userTools.list().map((tool) => tool.name)).toContain('UserMid');

    await agent.rpc.prompt({ input: [{ type: 'text', text: 'second' }] });
    await agent.untilTurnEnd();
    expect(toolNames(agent.llmCalls[1]!)).toEqual(first);

    loop.removeActiveTool('Read');
    expect(loop.getActiveToolNames()).not.toContain('Read');

    await agent.rpc.prompt({ input: [{ type: 'text', text: 'third' }] });
    await agent.untilTurnEnd();
    expect(toolNames(agent.llmCalls[2]!)).toEqual(first);

    userTools.unregister('UserMid');
    const signal = new AbortController().signal;
    const requester = loop.requester;
    await requester.with({ attributes: { kind: 'verify_active_tools' } }).generate(
      { content: { messages: [{ role: 'user', content: [{ type: 'text', text: 'summarize' }] }] }, profile: {} },
      { signal },
    );
    expect(agent.llmCalls).toHaveLength(4);
    expect(toolNames(agent.llmCalls[3]!)).toEqual(first);
  });

  test('keeps the compaction-style operation request prefix-aligned with the turn request', async () => {
    const agent = await newAgent();
    const loop = agent.get(IAgentLoopService);
    const lookupTool: ExecutableTool<{ query: string }> = legacyTool({
      name: 'Lookup',
      description: 'Look up a short test value.',
      parameters: {
        type: 'object',
        properties: { query: { type: 'string' } },
        required: ['query'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'Lookup',
        execute: async () => ({ output: 'lookup-result' }),
      }),
    });
    agent.get(IAgentToolRegistryService).register(lookupTool);

    agent.mockNextResponse(
      { type: 'text', text: 'I will look it up.' },
      { type: 'function', id: 'call_1', name: 'Lookup', arguments: '{"query":"moon"}' },
    );
    agent.mockNextResponse({ type: 'text', text: 'The lookup result is lookup-result.' });
    agent.mockNextResponse({ type: 'text', text: 'summary' });

    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Look up moon' }] });
    await agent.untilApproval(true);
    await agent.untilTurnEnd();
    expect(agent.llmCalls).toHaveLength(2);
    const turn = agent.llmCalls[1]!;

    loop.update({ activeToolNames: [...toolNames(turn), 'Lookup'] });
    loop.removeActiveTool('Read');
    expect(loop.getActiveToolNames()).not.toContain('Read');

    const instruction = createUserMessage('Compact the conversation.');
    const messages = historyFromContext([...loop.history(), contextFromHistoryEntry(instruction)]);
    const signal = new AbortController().signal;
    const requester = loop.requester;
    await requester.with({ attributes: { kind: 'compaction' } }).generate({ content: { messages }, profile: {} }, { signal });

    expect(agent.llmCalls).toHaveLength(3);
    const operation = agent.llmCalls[2]!;
    expect(operation.systemPrompt).toBe(turn.systemPrompt);
    expect(operation.tools).toEqual(turn.tools);
    expect(operation.history.length).toBe(turn.history.length + 2);
    expect(stripWallTime(operation.history.slice(0, turn.history.length))).toEqual(stripWallTime(turn.history));
  });
});

const createTestkitModel = useTestkitModel();

const TEXT_ONLY_MODEL = {
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  dynamically_loaded_tools: false,
};

const TEST_TURN_CONFIG = { loopControl: { reservedContextSize: 0 } };

async function newTestkitAgent(): Promise<{ readonly agent: TestAgentContext; readonly model: FakeModel }> {
  const model = createTestkitModel();
  const agent = await openTestAgent({ model, initialConfig: TEST_TURN_CONFIG });
  agents.push(agent);
  return { agent, model };
}

async function runModelTurn(agent: TestAgentContext, text: string): Promise<void> {
  await agent.rpc.prompt({ input: [{ type: 'text', text }] });
  await agent.untilTurnEnd();
}

function modelToolNames(request: { readonly view: { readonly tools: readonly { readonly name: string }[] } }): string[] {
  return request.view.tools.map((tool) => tool.name);
}

function modelTextAddedSince(
  earlier: { readonly view: { readonly messages: readonly { readonly text: string }[] } },
  later: { readonly view: { readonly messages: readonly { readonly text: string }[] } },
): string {
  return later.view.messages
    .slice(earlier.view.messages.length)
    .map((message) => message.text)
    .join('\n');
}

function liveModelToolDescription(agent: TestAgentContext, name: string): string | undefined {
  return agent.toolsData().find((tool) => tool.name === name)?.description;
}

function requestModelToolDescription(
  request: { readonly view: { readonly tools: readonly { readonly name: string; readonly description?: string }[] } },
  name: string,
): string | undefined {
  return request.view.tools.find((tool) => tool.name === name)?.description;
}

function liveModelToolActive(agent: TestAgentContext, name: string): boolean | undefined {
  return agent.toolsData().find((tool) => tool.name === name)?.active;
}

function maxOutputTokens(request: { readonly body: unknown }): number | undefined {
  const body = request.body as { max_tokens?: number; max_completion_tokens?: number };
  return body.max_completion_tokens ?? body.max_tokens;
}

async function refreshSessionModel(
  agent: TestAgentContext,
  change: (record: Record<string, unknown>) => Record<string, unknown>,
): Promise<void> {
  const config = agent.get(IConfigService);
  const models = config.get<Record<string, unknown>>('models');
  const record = models[MOCK_PROVIDER.model] as Record<string, unknown> | undefined;
  if (record === undefined) throw new Error(`the models section has no ${MOCK_PROVIDER.model} entry to refresh`);
  await config.replace('models', { ...models, [MOCK_PROVIDER.model]: change(record) });
}

function expectRefreshConversation(model: FakeModel): void {
  const requests = model.requests('main');
  const cache = model.promptCache().filter((entry) => entry.role === 'main');
  expect(requests).toHaveLength(3);
  const [first, second, third] = requests;
  expect(cache[0]?.cacheKey).toBeTruthy();
  expect(cache.map((entry) => entry.baseline)).toEqual([undefined, first!.index, second!.index]);
  expect(requests.map((request) => request.userTextsSinceReply)).toEqual([['first'], ['second'], ['third']]);
  expect(second!.texts('assistant')).toEqual(['turn one']);
  expect(third!.texts('assistant')).toEqual(['turn one', 'turn two']);
  expect(third!.view.messages.slice(0, second!.view.messages.length)).toEqual([...second!.view.messages]);
}

test('keeps the tool list when a user tool is registered or removed between turns, and tells the model each time', async () => {
  const { agent, model } = await newTestkitAgent();
  const userTools = agent.get(IAgentUserToolService);
  const parameters = { type: 'object', properties: {} };
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  userTools.register({ name: 'UserMid', description: 'UserMid tool.', parameters });
  userTools.register({ name: 'UserKept', description: 'UserKept tool.', parameters });
  await runModelTurn(agent, 'second');
  userTools.unregister('UserMid');
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  expect(modelToolNames(first!)).not.toContain('UserMid');
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
  expect(modelTextAddedSince(first!, second!)).toContain('UserMid');
  expect(modelTextAddedSince(first!, second!)).toContain('UserKept');
  expect(modelTextAddedSince(second!, third!)).toContain('UserMid');
});

test('keeps the tool list when the subagent model pool changes between turns, and announces the new pool without resending the Agent description', async () => {
  const { agent, model } = await newTestkitAgent();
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
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  await config.replace('secondaryModel', {
    defaultModel: 'provider/vision',
    models: { 'provider/vision': 'reads images' },
  });
  await runModelTurn(agent, 'second');
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  const liveAgent = liveModelToolDescription(agent, 'Agent');
  expect(liveAgent).toBeDefined();
  expect(liveAgent).toBe(requestModelToolDescription(first!, 'Agent'));
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
  expect(modelTextAddedSince(first!, second!)).toContain('provider/vision');
  expect(modelTextAddedSince(first!, second!)).not.toContain(liveAgent);
});

test('keeps the Read tool description when the Read limits change between turns, without a description reminder', async () => {
  const { agent, model } = await newTestkitAgent();
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  await agent.get(IConfigService).set('read', { maxChars: 12_345, defaultMaxChars: 6_789 });
  await runModelTurn(agent, 'second');
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  const liveRead = liveModelToolDescription(agent, 'Read');
  expect(liveRead).toBeDefined();
  expect(liveRead).not.toBe(requestModelToolDescription(first!, 'Read'));
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
  expect(modelTextAddedSince(first!, second!)).not.toContain(liveRead);
});

test('keeps the tool list when a tool is disabled and enabled again in the configuration', async () => {
  const { agent, model } = await newTestkitAgent();
  const config = agent.get(IConfigService);
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  await config.set('tools', { disabled: ['Glob'] });
  await runModelTurn(agent, 'second');
  const globActiveWhileDisabled = liveModelToolActive(agent, 'Glob');
  await config.set('tools', { disabled: [] });
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  expect(globActiveWhileDisabled).toBe(false);
  expect(liveModelToolActive(agent, 'Glob')).toBe(true);
  expect(modelToolNames(first!)).toContain('Glob');
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
});

test('keeps the prefix when a model catalog refresh changes the thinking support or the context window of the session model', async () => {
  const { agent, model } = await newTestkitAgent();
  agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  await refreshSessionModel(agent, (record) => ({
    ...record,
    maxContextSize: 64_000,
    capabilities: [...((record['capabilities'] as readonly string[] | undefined) ?? []), 'thinking'],
  }));
  await runModelTurn(agent, 'second');
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  expectRefreshConversation(model);
  expect(maxOutputTokens(first!)).toBeGreaterThan(64_000);
  expect(maxOutputTokens(third!)).toBe(64_000);
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
});

for (const capability of ['image_in', 'video_in'] as const) {
  test(`keeps the prefix and the folded Read tool when a catalog refresh adds ${capability}`, async () => {
    const { agent, model } = await newTestkitAgent();
    agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
    model.script(say('turn one'), say('turn two'), say('turn three'));

    await runModelTurn(agent, 'first');
    await refreshSessionModel(agent, (record) => ({
      ...record,
      capabilities: [...((record['capabilities'] as readonly string[] | undefined) ?? []), capability],
    }));
    await runModelTurn(agent, 'second');
    await runModelTurn(agent, 'third');

    const [first, second, third] = model.requests('main');
    expect(modelToolNames(first!)).toContain('Read');
    expect(modelToolNames(first!)).not.toContain('ReadMediaFile');
    expect(second!.view.tools).toEqual(first!.view.tools);
    expect(third!.view.tools).toEqual(first!.view.tools);
    expect(modelToolNames(third!)).not.toContain('ReadMediaFile');
    expectRefreshConversation(model);
  });
}

test('keeps the pinned tool-select disclosure across a catalog refresh that adds dynamically_loaded_tools', async () => {
  const { agent, model } = await newTestkitAgent();
  agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
  model.script(say('turn one'), say('turn two'), say('turn three'));

  await runModelTurn(agent, 'first');
  await refreshSessionModel(agent, (record) => ({
    ...record,
    capabilities: [...((record['capabilities'] as readonly string[] | undefined) ?? []), 'dynamically_loaded_tools'],
  }));
  await runModelTurn(agent, 'second');
  await runModelTurn(agent, 'third');

  const [first, second, third] = model.requests('main');
  expect(modelToolNames(first!)).not.toContain('select_tools');
  expect(second!.view.tools).toEqual(first!.view.tools);
  expect(third!.view.tools).toEqual(first!.view.tools);
  expect(modelToolNames(third!)).not.toContain('select_tools');
  expectRefreshConversation(model);
  agent.expectResumeBreak(
    'fork pins tool-select disclosure per model key in the live session while a resumed session recomputes it from refreshed capabilities',
  );
});
