import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { describe, expect, it } from 'bun:test';

import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { ISessionMcpHandle } from '#/session/mcp/sessionMcpHandle';
import { toolSelectKey } from '#/features/toolSelect/toolSelectOps';
import { IFlagService } from '#/app/flag/flag';
import { IAgentTowerService, TOWER_FLAG_ID } from '#/features/tower/tower';
import {
  _setTowerFeatureAssembledForTests,
  TOWER_TOOL_CONTRIBUTIONS,
} from '#/features/tower/towerFeature';
import { TOWER_MODE_TOOLS } from '#/features/tower/towerService';
import '#/features/toolSelect/tools/select-tools/selectToolsTool';

import { appService, createTestAgent, sessionService, type TestAgentContext } from '../../harness';
import { stubFlag } from '../../app/flag/stubs';

_setTowerFeatureAssembledForTests(true);

const DYNAMIC_CAPABILITIES = {
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  dynamically_loaded_tools: true,
  max_context_tokens: 128_000,
} as const;
const STATIC_CAPABILITIES = { ...DYNAMIC_CAPABILITIES, dynamically_loaded_tools: false } as const;

const SORTED_TOWER_MODE_TOOLS: readonly string[] = [...TOWER_MODE_TOOLS].toSorted();

interface LlmCall {
  readonly tools: readonly { readonly name: string }[];
  readonly history: readonly ContextMessage[];
}

interface TowerAgent {
  readonly ctx: TestAgentContext;
  readonly cwd: string;
}

function towerNamesIn(tools: readonly { readonly name: string }[]): string[] {
  return tools
    .map((tool) => tool.name)
    .filter((name) => TOWER_MODE_TOOLS.includes(name))
    .toSorted();
}

function toolNames(call: LlmCall): string[] {
  return call.tools.map((tool) => tool.name);
}

function historyText(call: LlmCall): string {
  return call.history
    .flatMap((message) => message.content)
    .map((part) => (part.type === 'text' ? part.text : ''))
    .join('\n');
}

function toolResultText(call: LlmCall, callId: string): string {
  const message = call.history.find(
    (entry) => entry.toolCallId === callId && entry.content.some((part) => part.type === 'text'),
  );
  expect(message, `tool result for ${callId}`).toBeDefined();
  return message!.content.map((part) => (part.type === 'text' ? part.text : '')).join('\n');
}

function execCall(id: string, code: string) {
  return {
    type: 'function' as const,
    id,
    name: 'TowerExec',
    arguments: JSON.stringify({ code }),
  };
}

async function withTowerAgent(
  options: {
    readonly capabilities: typeof DYNAMIC_CAPABILITIES | typeof STATIC_CAPABILITIES;
    readonly enterBeforeLoopStart?: boolean;
  },
  body: (agent: TowerAgent) => Promise<void>,
): Promise<void> {
  const cwd = await mkdtemp(join(tmpdir(), 'tower-static-e2e-'));
  let ctx: TestAgentContext | undefined;
  try {
    ctx = createTestAgent(
      { cwd },
      sessionService(ISessionMcpHandle, {
        _serviceBrand: undefined,
        ready: Promise.resolve(),
        connectionManager: new McpConnectionManager(),
        isBaselineServer: () => true,
      }),
      appService(
        IFlagService,
        stubFlag((id) => id === TOWER_FLAG_ID),
      ),
    );
    ctx.configure({ modelCapabilities: options.capabilities });
    await ctx.open();
    if (options.enterBeforeLoopStart === true) await ctx.get(IAgentTowerService).enter();
    await ctx.restorePersisted();
    await ctx.rpc.setPermission({ mode: 'yolo' });
    await body({ ctx, cwd });
  } finally {
    try {
      await ctx?.dispose();
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  }
}

describe('tower static tools end-to-end', () => {
  it('session-start enter: a dynamically-loaded-tools model gets TowerExec inline without select_tools', async () => {
    await withTowerAgent(
      { capabilities: DYNAMIC_CAPABILITIES, enterBeforeLoopStart: true },
      async ({ ctx }) => {
        ctx.mockNextResponse(execCall('call_status_1', "console.log('tower-online');"));
        ctx.mockNextResponse({ type: 'text', text: 'done' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'check the tower' }] });
        await ctx.untilTurnEnd();

        const initial = ctx.get(IAgentStateService).get(toolSelectKey).initial ?? [];
        expect(
          initial
            .filter((tool) => TOWER_MODE_TOOLS.includes(tool.name))
            .every((tool) => tool.disclosure === undefined),
        ).toBe(true);

        const calls = ctx.llmCalls as unknown as LlmCall[];
        expect(calls).toHaveLength(2);
        const [first, second] = calls;
        expect(towerNamesIn(first!.tools)).toEqual(['TowerExec']);
        expect(historyText(first!)).not.toContain('<tools_added>');
        expect(toolResultText(second!, 'call_status_1')).toContain('tower-online');
      },
    );
  });

  it('session-start enter: a model without dynamic loading gets TowerExec inline and callable', async () => {
    await withTowerAgent(
      { capabilities: STATIC_CAPABILITIES, enterBeforeLoopStart: true },
      async ({ ctx }) => {
        ctx.mockNextResponse(execCall('call_status_1', 'return await tower.status();'));
        ctx.mockNextResponse({ type: 'text', text: 'done' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'check the tower' }] });
        await ctx.untilTurnEnd();

        const calls = ctx.llmCalls as unknown as LlmCall[];
        expect(calls).toHaveLength(2);
        const [first, second] = calls;
        expect(towerNamesIn(first!.tools)).toEqual([...SORTED_TOWER_MODE_TOOLS]);
        expect(toolNames(first!)).not.toContain('select_tools');
        expect(toolResultText(second!, 'call_status_1')).toContain('"initialized": false');
      },
    );
  });

  it('mid-session toggle: keeps TowerExec inline in request tools without <tools_added> or <tools_removed>', async () => {
    await withTowerAgent({ capabilities: DYNAMIC_CAPABILITIES }, async ({ ctx }) => {
      const tower = ctx.get(IAgentTowerService);

      ctx.mockNextResponse({ type: 'text', text: 'plain turn' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
      await ctx.untilTurnEnd();
      const before = (ctx.llmCalls as unknown as LlmCall[])[0]!;
      expect(toolNames(before)).toContain('TowerExec');

      await tower.enter();

      ctx.mockNextResponse(execCall('call_status_1', 'return await tower.status();'));
      ctx.mockNextResponse({ type: 'text', text: 'status reported' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'start tower work' }] });
      await ctx.untilTurnEnd();

      const [addedWire, calledWire] = (ctx.llmCalls as unknown as LlmCall[]).slice(1);
      expect(toolNames(addedWire!)).toEqual(toolNames(before));
      expect(historyText(addedWire!)).not.toContain('<tools_added>');
      expect(toolResultText(calledWire!, 'call_status_1')).toContain('"initialized": false');

      await tower.exit();
      ctx.mockNextResponse(execCall('call_status_2', 'return await tower.status();'));
      ctx.mockNextResponse({ type: 'text', text: 'understood' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'status again' }] });
      await ctx.untilTurnEnd();

      const [removedWire, refusedWire] = (ctx.llmCalls as unknown as LlmCall[]).slice(3);
      expect(toolNames(removedWire!)).toEqual(toolNames(before));
      expect(historyText(removedWire!)).not.toContain('<tools_removed>');
      expect(toolResultText(refusedWire!, 'call_status_2')).toContain('tower mode is not active');
    });
  });

  it('model switch mid-tower: transitioning from static to dynamic keeps TowerExec inline and callable', async () => {
    await withTowerAgent(
      { capabilities: STATIC_CAPABILITIES, enterBeforeLoopStart: true },
      async ({ ctx }) => {
        const tower = ctx.get(IAgentTowerService);

        ctx.mockNextResponse(execCall('call_1', "console.log('inline-before-toggle');"));
        ctx.mockNextResponse({ type: 'text', text: 'ok' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'check tower' }] });
        await ctx.untilTurnEnd();
        const beforeNames = toolNames((ctx.llmCalls as unknown as LlmCall[])[0]!);
        expect(beforeNames).toContain('TowerExec');
        expect(beforeNames).not.toContain('select_tools');

        await tower.exit();
        await tower.enter();
        ctx.configure({
          provider: { type: 'kimi', model: 'dynamic-after-switch' },
          modelCapabilities: DYNAMIC_CAPABILITIES,
        });

        ctx.mockNextResponse(execCall('call_2', "console.log('inline-after-switch');"));
        ctx.mockNextResponse({ type: 'text', text: 'ok' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue tower work' }] });
        await ctx.untilTurnEnd();

        const [, resumedResult, afterSwitch, afterSwitchResult] =
          ctx.llmCalls as unknown as LlmCall[];
        for (const call of [resumedResult!, afterSwitch!, afterSwitchResult!]) {
          expect(toolNames(call)).toContain('TowerExec');
        }
        expect(toolResultText(resumedResult!, 'call_1')).toContain('inline-before-toggle');
        expect(toolResultText(afterSwitchResult!, 'call_2')).toContain('inline-after-switch');
        expect(towerNamesIn(ctx.get(IAgentToolRegistryService).list())).toEqual([
          ...SORTED_TOWER_MODE_TOOLS,
        ]);
      },
    );
  });

  it('mid-session toggle without enter-on-start keeps request tools unchanged and sees no runtime-change blocks', async () => {
    await withTowerAgent({ capabilities: STATIC_CAPABILITIES }, async ({ ctx }) => {
      const tower = ctx.get(IAgentTowerService);

      ctx.mockNextResponse({ type: 'text', text: 'plain turn' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
      await ctx.untilTurnEnd();
      const before = (ctx.llmCalls as unknown as LlmCall[])[0]!;
      expect(toolNames(before)).toContain('TowerExec');

      await tower.enter();
      ctx.mockNextResponse({ type: 'text', text: 'noted' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'start tower work' }] });
      await ctx.untilTurnEnd();

      const addedWire = (ctx.llmCalls as unknown as LlmCall[])[1]!;
      expect(toolNames(addedWire)).toEqual(toolNames(before));
      expect(historyText(addedWire)).not.toContain('<tools_added>');

      await tower.exit();
      ctx.mockNextResponse({ type: 'text', text: 'back to normal' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'stop tower work' }] });
      await ctx.untilTurnEnd();

      const calls = ctx.llmCalls as unknown as LlmCall[];
      expect(calls).toHaveLength(3);
      const removedWire = calls[2]!;
      expect(toolNames(removedWire)).toEqual(toolNames(before));
      expect(historyText(removedWire)).not.toContain('<tools_removed>');

      for (const call of calls) {
        expect(toolNames(call)).toContain('TowerExec');
      }
    });
  });

  it('registers TowerExec through the shared contribution list', () => {
    expect(TOWER_TOOL_CONTRIBUTIONS.map((tool) => tool.name)).toEqual(
      expect.arrayContaining([...TOWER_MODE_TOOLS]),
    );
  });
});
