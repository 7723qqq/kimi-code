import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, describe, expect, test } from 'bun:test';

import { IConfigService } from '#/app/config/config';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { buildMediaPathTag } from '#/agent/media/mediaRef';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import type { ExecutableTool } from '#/tool/toolContract';


import {
  MOCK_PROVIDER,
  openTestAgent,
  permissionModeServices,
  type GenerateCall,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';

const agents: TestAgentContext[] = [];

const TEXT_ONLY_MODEL = {
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  dynamically_loaded_tools: false,
};

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
});

async function newAgent(...inputs: readonly TestAgentInput[]): Promise<TestAgentContext> {
  const agent = await openTestAgent(...inputs);
  agents.push(agent);
  return agent;
}

function deferredEchoTool(name: string, output: string): ExecutableTool<Record<string, unknown>> {
  return legacyTool({
    name,
    description: `${name} deferred tool for cache catalog verification.`,
    parameters: { type: 'object', properties: {} },
    resolveExecution: () => ({
      approvalRule: name,
      execute: async () => ({ output }),
    }),
  });
}

async function runTurn(agent: TestAgentContext, text: string): Promise<void> {
  agent.mockNextResponse({ type: 'text', text: `reply to ${text}` });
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

function prefixChanged(previous: GenerateCall, next: GenerateCall): string | undefined {
  if (strip(previous.systemPrompt) !== strip(next.systemPrompt)) return 'systemPrompt';
  if (JSON.stringify(strip(previous.tools)) !== JSON.stringify(strip(next.tools))) return 'tools';
  const before = strip(previous.history) as unknown[];
  const after = strip(next.history) as unknown[];
  for (let index = 0; index < Math.min(before.length, after.length); index += 1) {
    if (JSON.stringify(before[index]) !== JSON.stringify(after[index])) return `history@${String(index)}`;
  }
  if (before.length > after.length) return 'history-shrunk';
  return undefined;
}

function toolNames(call: GenerateCall): string[] {
  return call.tools.map((tool) => tool.name);
}

async function refreshSessionModel(
  agent: TestAgentContext,
  change: (record: Record<string, unknown>) => Record<string, unknown>,
): Promise<void> {
  const config = agent.get(IConfigService);
  const models = config.get<Record<string, unknown>>('models');
  const record = models[MOCK_PROVIDER.model] as Record<string, unknown> | undefined;
  if (record === undefined) throw new Error(`models has no ${MOCK_PROVIDER.model}`);
  await config.replace('models', { ...models, [MOCK_PROVIDER.model]: change(record) });
  agent.get(IProviderCatalogService).resync();
}

describe('prompt cache catalog B12 catalog refresh', () => {
  test('B12: a catalog refresh changing thinking support and context window keeps the tools and prefix', async () => {
    const agent = await newAgent();
    agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
    await runTurn(agent, 'first');
    await refreshSessionModel(agent, (record) => ({
      ...record,
      maxContextSize: 64_000,
      capabilities: ['thinking', 'tool_use'],
    }));
    await runTurn(agent, 'second');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(prefixChanged(first!, second!)).toBeUndefined();
    expect(prefixChanged(second!, third!)).toBeUndefined();
  });

  test('B12 issue 125: giving the model dynamically_loaded_tools keeps tools, prefix and deferred tool execution', async () => {
    const agent = await newAgent(permissionModeServices('yolo'));
    agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
    agent
      .get(IAgentToolRegistryService)
      .register(deferredEchoTool('DeferredEcho', 'deferred-ok'), {
        source: 'mcp',
        disclosure: 'deferred',
      });
    await runTurn(agent, 'first');
    await refreshSessionModel(agent, (record) => ({
      ...record,
      capabilities: ['tool_use', 'dynamically_loaded_tools'],
    }));
    await runTurn(agent, 'second');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    expect(toolNames(first!)).not.toContain('select_tools');
    expect(toolNames(first!)).toContain('DeferredEcho');
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(prefixChanged(first!, second!)).toBeUndefined();
    expect(prefixChanged(second!, third!)).toBeUndefined();

    agent.mockNextResponse(
      { type: 'text', text: 'calling deferred' },
      { type: 'function', id: 'call_deferred', name: 'DeferredEcho', arguments: '{}' },
    );
    agent.mockNextResponse({ type: 'text', text: 'after deferred' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'call deferred now' }] });
    await agent.untilTurnEnd();
    const afterCall = agent.llmCalls.at(-1)!;
    const callText = JSON.stringify(afterCall.history);
    expect(callText).toContain('deferred-ok');
    expect(callText).not.toContain('Call select_tools');
  });

  test('B12: a fresh agent whose model supports dynamically_loaded_tools starts with select_tools', async () => {
    const agent = await newAgent();
    agent.configure({
      provider: MOCK_PROVIDER,
      modelCapabilities: { ...TEXT_ONLY_MODEL, dynamically_loaded_tools: true },
    });
    await runTurn(agent, 'first');
    expect(toolNames(agent.llmCalls[0]!)).toContain('select_tools');
  });

  test('B12 issue 125: removing dynamically_loaded_tools mid-loop keeps tools and select_tools executable', async () => {
    const agent = await newAgent(permissionModeServices('yolo'));
    agent.configure({
      provider: MOCK_PROVIDER,
      modelCapabilities: { ...TEXT_ONLY_MODEL, dynamically_loaded_tools: true },
    });
    agent
      .get(IAgentToolRegistryService)
      .register(deferredEchoTool('DeferredEcho', 'deferred-ok'), {
        source: 'mcp',
        disclosure: 'deferred',
      });
    await runTurn(agent, 'first');
    await refreshSessionModel(agent, (record) => ({
      ...record,
      capabilities: ['tool_use'],
    }));
    await runTurn(agent, 'second');

    const [first, second] = agent.llmCalls;
    expect(toolNames(first!)).toContain('select_tools');
    expect(second!.tools).toEqual(first!.tools);
    expect(prefixChanged(first!, second!)).toBeUndefined();

    agent.mockNextResponse(
      { type: 'text', text: 'searching deferred tools' },
      { type: 'function', id: 'call_select', name: 'select_tools', arguments: JSON.stringify({ query: 'DeferredEcho' }) },
    );
    agent.mockNextResponse({ type: 'text', text: 'after search' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'search tools' }] });
    await agent.untilTurnEnd();
    const after = agent.llmCalls.at(-1)!;
    const text = JSON.stringify(after.history);
    expect(text).not.toContain('select_tools is not available for the current model');
    expect(text).toContain('Search results for');
  });

  test('B12 issue 125: giving the model image_in keeps tools unless media history exists', async () => {
    const agent = await newAgent();
    agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
    await runTurn(agent, 'first');
    await refreshSessionModel(agent, (record) => ({
      ...record,
      capabilities: ['tool_use', 'image_in'],
    }));
    await runTurn(agent, 'second');
    await runTurn(agent, 'third');

    const [first, second, third] = agent.llmCalls;
    expect(second!.tools).toEqual(first!.tools);
    expect(third!.tools).toEqual(first!.tools);
    expect(prefixChanged(first!, second!)).toBeUndefined();
    expect(prefixChanged(second!, third!)).toBeUndefined();
  });

  test('B12 issue 125: giving the model image_in keeps hidden Read media results hidden and keeps the prefix', async () => {
    const agent = await newAgent();
    agent.configure({ provider: MOCK_PROVIDER, modelCapabilities: TEXT_ONLY_MODEL });
    const memory = agent.get(IAgentContextMemoryService);
    memory.append(
      { role: 'user', content: [{ type: 'text', text: 'look at the picture' }], toolCalls: [] },
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'read_1', name: 'Read', arguments: '{"path":"pic.png"}' }],
      },
      {
        role: 'tool',
        toolCallId: 'read_1',
        toolCalls: [],
        content: [
          { type: 'text', text: `Read the image\n${buildMediaPathTag('image', 'pic.png')}` },
          {
            type: 'image_url',
            imageUrl: { url: 'data:image/png;base64,AAAA', id: 'img1' },
          },
        ],
      },
    );
    await runTurn(agent, 'first');
    const first = agent.llmCalls[0]!;
    const firstText = JSON.stringify(first.history);
    expect(firstText).toContain('tool result was hidden');
    expect(firstText).not.toContain('data:image/png;base64,AAAA');

    await refreshSessionModel(agent, (record) => ({
      ...record,
      capabilities: ['tool_use', 'image_in'],
    }));
    await runTurn(agent, 'second');
    const second = agent.llmCalls[1]!;
    const secondText = JSON.stringify(second.history);
    expect(secondText).toContain('tool result was hidden');
    expect(secondText).not.toContain('data:image/png;base64,AAAA');
    expect(prefixChanged(first, second)).toBeUndefined();

    memory.append(
      { role: 'user', content: [{ type: 'text', text: 'look at the second picture' }], toolCalls: [] },
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'read_2', name: 'Read', arguments: '{"path":"pic2.png"}' }],
      },
      {
        role: 'tool',
        toolCallId: 'read_2',
        toolCalls: [],
        content: [
          { type: 'text', text: `Read the image\n${buildMediaPathTag('image', 'pic2.png')}` },
          {
            type: 'image_url',
            imageUrl: { url: 'data:image/png;base64,BBBB', id: 'img2' },
          },
        ],
      },
    );
    await runTurn(agent, 'third');
    const third = agent.llmCalls[2]!;
    const thirdText = JSON.stringify(third.history);
    expect(thirdText).toContain('data:image/png;base64,BBBB');
    expect(thirdText).toContain('tool result was hidden');
    expect(thirdText).not.toContain('data:image/png;base64,AAAA');
  });
});
