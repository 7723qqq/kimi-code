import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { describe, expect, it } from 'bun:test';

import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentLoopService } from '#/agent/loop/loop';
import { loopUserEntry } from '#/agent/loop/userEntry';
import { ISessionBtwService } from '#/features/btw/btw';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentToolSelectService } from '#/features/toolSelect/toolSelect';
import { IAgentToolSelectAnnouncementsService } from '#/features/toolSelect/toolSelectAnnouncements';
import { IAgentToolSelectSchemasService } from '#/features/toolSelect/toolSelectSchemas';
import { type ExecutableTool } from '#/tool/toolContract';

import { type ToolCall } from '#human/llm/message';
import '#/features/toolSelect/tools/select-tools/selectToolsTool';

import { createTestAgent, openTestAgent, permissionModeServices } from '../../harness/agent';
import { type GenerateCall } from '../../harness/snapshots';

function historyText(call: GenerateCall): string {
  return call.history
    .flatMap((message) => message.content)
    .map((part) => (part.type === 'text' ? part.text : ''))
    .join('\n');
}

function assertPrefixStable(calls: readonly GenerateCall[]): void {
  expect(calls.length).toBeGreaterThanOrEqual(2);
  for (let i = 1; i < calls.length; i += 1) {
    const prev = calls[i - 1]!.history;
    const curr = calls[i]!.history;
    expect(curr.length, `request ${i} must not shrink history`).toBeGreaterThanOrEqual(prev.length);
    expect(
      curr.slice(0, prev.length),
      `request ${i} must re-send the previous request's history unchanged`,
    ).toEqual(prev);
  }
  for (let i = 1; i < calls.length; i += 1) {
    expect(calls[i]!.systemPrompt, `request ${i} system prompt drift`).toBe(calls[0]!.systemPrompt);
    expect(calls[i]!.tools, `request ${i} tools drift`).toEqual(calls[0]!.tools);
  }
}

const lookupCall = (n: number): ToolCall => ({
  type: 'function',
  id: `call_lookup_${n}`,
  name: 'Lookup',
  arguments: `{"query":"moon-${n}"}`,
});

const lookupTool: ExecutableTool<{ query: string }> = legacyTool({
  name: 'Lookup',
  description: 'Look up a short test value.',
  parameters: {
    type: 'object',
    properties: {
      query: { type: 'string' },
    },
    required: ['query'],
    additionalProperties: false,
  },
  resolveExecution: () => ({
    approvalRule: 'Lookup',
    execute: () => Promise.resolve({ output: 'lookup-result' }),
  }),
});

describe('cache prefix stability', () => {
  it('keeps the prefix stable across plain multi-turn dialogue', async () => {
    const ctx = await openTestAgent(permissionModeServices('yolo'));
    const profile = ctx.get(IAgentProfileService);
    profile.update({ activeToolNames: [] });

    for (let turn = 1; turn <= 4; turn += 1) {
      ctx.mockNextResponse({ type: 'text', text: `answer-${turn}` });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: `question-${turn}` }] });
      await ctx.untilTurnEnd();
    }

    assertPrefixStable(ctx.llmCalls);
  });

  it('keeps the prefix stable across a multi-step tool loop', async () => {
    const ctx = await openTestAgent(permissionModeServices('yolo'));
    const profile = ctx.get(IAgentProfileService);
    ctx.get(IAgentToolRegistryService).register(lookupTool);
    profile.update({ activeToolNames: ['Lookup'] });

    ctx.mockNextResponse({ type: 'text', text: 'checking' }, lookupCall(1));
    ctx.mockNextResponse({ type: 'text', text: 'checking again' }, lookupCall(2));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'look up moon' }] });
    await ctx.untilTurnEnd();

    assertPrefixStable(ctx.llmCalls);
    for (const call of ctx.llmCalls) {
      for (const message of call.history) {
        expect(message.role, 'mid-history system injection is forbidden').not.toBe('system');
      }
    }
  });

  it('keeps the prefix stable after compaction (summary + kept tail)', async () => {
    const ctx = await openTestAgent(permissionModeServices('yolo'));
    const profile = ctx.get(IAgentProfileService);
    const memory = ctx.get(IAgentContextMemoryService);
    profile.update({ activeToolNames: [] });

    for (let turn = 1; turn <= 3; turn += 1) {
      ctx.mockNextResponse({ type: 'text', text: `answer-${turn}` });
      await ctx.rpc.prompt({
        input: [{ type: 'text', text: `question-${turn} ` + 'x'.repeat(300) }],
      });
      await ctx.untilTurnEnd();
    }
    const callsBefore = ctx.llmCalls.length;

    const historyLenBefore = memory.get().length;
    memory.applyCompaction({
      summary: 'summary of earlier turns',
      compactedCount: memory.get().length,
      tokensBefore: 10_000,
      summaryOutputTokens: 20,
    });
    expect(memory.get().length).toBeLessThan(historyLenBefore);

    for (let turn = 1; turn <= 2; turn += 1) {
      ctx.mockNextResponse({ type: 'text', text: `after compaction ${turn}` });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: `continue ${turn}` }] });
      await ctx.untilTurnEnd();
    }

    const calls = ctx.llmCalls;
    expect(calls.length).toBeGreaterThan(callsBefore);
    const postCompaction = calls.slice(callsBefore);
    expect(postCompaction.length).toBeGreaterThanOrEqual(2);
    assertPrefixStable(postCompaction);
  });

  it('keeps the prefix stable across turns in tool-retrieval mode when retrieved shortlists update', async () => {
    const ctx = createTestAgent(permissionModeServices('yolo'));
    await ctx.open();
    try {
      ctx.get(IAgentToolSelectService);
      ctx.get(IAgentToolSelectAnnouncementsService);
      ctx.get(IAgentToolSelectSchemasService);
      ctx.get(IAgentToolExecutorService);
      ctx.configure({
        modelCapabilities: {
          image_in: false,
          video_in: false,
          audio_in: false,
          thinking: false,
          tool_use: true,
          max_context_tokens: 128_000,
          dynamically_loaded_tools: true,
        },
      });
      await ctx.restorePersisted();
      const registry = ctx.get(IAgentToolRegistryService);
      for (let index = 0; index < 18; index += 1) {
        registry.register(
          legacyTool({
            name: `mcp__srv__utility_${index}`,
            description: `Utility ${index} for unrelated tasks`,
            parameters: { type: 'object', properties: {} },
            resolveExecution: () => ({
              approvalRule: `mcp__srv__utility_${index}`,
              execute: () => Promise.resolve({ output: 'ok' }),
            }),
          }),
          { source: 'mcp', disclosure: 'deferred' },
        );
      }
      registry.register(
        legacyTool({
          name: 'mcp__db__query',
          description: 'Run SQL queries against the analytics database',
          parameters: { type: 'object', properties: {} },
          resolveExecution: () => ({
            approvalRule: 'mcp__db__query',
            execute: () => Promise.resolve({ output: 'db-ok' }),
          }),
        }),
        { source: 'mcp', disclosure: 'deferred' },
      );
      registry.register(
        legacyTool({
          name: 'mcp__mail__send',
          description: 'Compose and send outgoing email notifications',
          parameters: { type: 'object', properties: {} },
          resolveExecution: () => ({
            approvalRule: 'mcp__mail__send',
            execute: () => Promise.resolve({ output: 'mail-ok' }),
          }),
        }),
        { source: 'mcp', disclosure: 'deferred' },
      );

      ctx.mockNextResponse({ type: 'text', text: 'queried database' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'query the analytics database' }] });
      await ctx.untilTurnEnd();

      ctx.mockNextResponse({ type: 'text', text: 'sent email' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'send outgoing email notification' }] });
      await ctx.untilTurnEnd();

      assertPrefixStable(ctx.llmCalls);
      const secondHistoryText = historyText(ctx.llmCalls[1]!);
      expect(secondHistoryText).toContain('mcp__db__query');
      expect(secondHistoryText).toContain('mcp__mail__send');
    } finally {
      await ctx.dispose();
    }
  });

  it('keeps parent prefix and tool ordering identical in a forked btw side channel after runtime tool additions', async () => {
    const ctx = createTestAgent(permissionModeServices('yolo'));
    await ctx.open();
    try {
      ctx.get(IAgentToolSelectService);
      ctx.get(IAgentToolSelectAnnouncementsService);
      ctx.get(IAgentToolSelectSchemasService);
      ctx.get(IAgentToolExecutorService);
      ctx.configure({
        modelCapabilities: {
          image_in: false,
          video_in: false,
          audio_in: false,
          thinking: false,
          tool_use: true,
          max_context_tokens: 128_000,
          dynamically_loaded_tools: true,
        },
      });
      await ctx.restorePersisted();

      const registerDeferredMcp = (
        targetRegistry: IAgentToolRegistryService,
        name: string,
        description: string,
      ) =>
        targetRegistry.register(
          legacyTool({
            name,
            description,
            parameters: { type: 'object', properties: {} },
            resolveExecution: () => ({
              approvalRule: name,
              execute: () => Promise.resolve({ output: name }),
            }),
          }),
          { source: 'mcp', disclosure: 'deferred' },
        );

      const registry = ctx.get(IAgentToolRegistryService);
      registerDeferredMcp(registry, 'mcp__init__zz_alpha', 'Initial deferred MCP tool');

      ctx.mockNextResponse({ type: 'text', text: 'turn 1 done' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
      await ctx.untilTurnEnd();

      const registerLateRuntimeTools = (targetRegistry: IAgentToolRegistryService): void => {
        targetRegistry.register(
          legacyTool({
            name: 'AaaRuntimeInline',
            description: 'Runtime inline tool added mid-session',
            parameters: { type: 'object', properties: {} },
            resolveExecution: () => ({
              approvalRule: 'AaaRuntimeInline',
              execute: () => Promise.resolve({ output: 'runtime' }),
            }),
          }),
          { source: 'builtin', disclosure: 'inline' },
        );
        registerDeferredMcp(targetRegistry, 'mcp__late__aaa_beta', 'Late deferred MCP tool');
      };

      registerLateRuntimeTools(registry);
      const sub = ctx.get(IAgentLifecycleService).onDidCreateScope(({ handle }) => {
        registerLateRuntimeTools(handle.accessor.get(IAgentToolRegistryService));
      });
      try {
        ctx.mockNextResponse({ type: 'text', text: 'turn 2 done' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'turn 2' }] });
        await ctx.untilTurnEnd();

        const mainCall = ctx.llmCalls.at(-1)!;
        const btwAgentId = await ctx.get(ISessionBtwService).start();
        const btwHandle = ctx.get(IAgentLifecycleService).handleOf(btwAgentId)!;
        const btwLoop = btwHandle.accessor.get(IAgentLoopService);
        ctx.mockNextResponse({ type: 'text', text: 'side answer' });
        const { id } = btwLoop.submit(loopUserEntry({
          message: { role: 'user', content: [{ type: 'text', text: 'quick side question?' }] },
          meta: { origin: { kind: 'user' }, tracked: true },
        }));
        await btwLoop.promptHandle(id)!.completion;
        await btwLoop.settled();

        const btwCall = ctx.llmCalls.at(-1)!;
        expect(btwCall.systemPrompt).toBe(mainCall.systemPrompt);
        expect(btwCall.tools.at(-1)?.name).toBe('AaaRuntimeInline');
        expect(mainCall.tools.at(-1)?.name).toBe('AaaRuntimeInline');
        expect(btwCall.tools).toEqual(mainCall.tools);
        expect(btwCall.history.slice(0, mainCall.history.length)).toEqual(mainCall.history);
      } finally {
        sub.dispose();
      }
    } finally {
      await ctx.dispose();
    }
  });
});
