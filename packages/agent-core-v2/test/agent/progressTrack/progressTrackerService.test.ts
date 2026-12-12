import { describe, expect, it } from 'bun:test';

import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentProfileService } from '#/agent/profile/profile';
import { EBM_REMINDER_VARIANT } from '#/agent/progressTrack/progressTrackerService';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import type { ExecutableTool } from '#/tool/toolContract';
import { ToolAccesses } from '#/tool/toolContract';

import { openTestAgent, permissionModeServices } from '../../harness';

const mutateTool: ExecutableTool<{ path: string }> = {
  name: 'Mutate',
  description: 'Write a short value to a file.',
  parameters: {
    type: 'object',
    properties: {
      path: { type: 'string' },
    },
    required: ['path'],
    additionalProperties: false,
  },
  resolveExecution: (input) => ({
    approvalRule: 'Mutate',
    accesses: ToolAccesses.writeFile(input.path),
    execute: async () => ({ output: 'mutated' }),
  }),
};

const verifyTool: ExecutableTool<{ command: string }> = {
  name: 'Verify',
  description: 'Run a verification command.',
  parameters: {
    type: 'object',
    properties: {
      command: { type: 'string' },
    },
    required: ['command'],
    additionalProperties: false,
  },
  resolveExecution: (input) => ({
    approvalRule: 'Verify',
    execute: async () => ({ output: 'verified' }),
  }),
};

function verifyCall(command: string) {
  return {
    type: 'function' as const,
    id: 'call_verify_1',
    name: 'Verify',
    arguments: JSON.stringify({ command }),
  };
}

function mutateCall(n: number) {
  return {
    type: 'function' as const,
    id: `call_mutate_${n}`,
    name: 'Mutate',
    arguments: JSON.stringify({ path: `/tmp/mutate-${n}.txt` }),
  };
}

function contextText(ctx: Awaited<ReturnType<typeof openTestAgent>>): string {
  return ctx.context
    .get()
    .map((m) => m.content.map((p) => (p.type === 'text' ? p.text : '')).join(''))
    .join('\n');
}

describe('progress-track EBM reminder', () => {
  it('injects the reminder after three unverified mutations in one turn', async () => {
    const ctx = await openTestAgent(permissionModeServices('yolo'));
    ctx.get(IAgentToolRegistryService).register(mutateTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['Mutate'] });

    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(1));
    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(2));
    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(3));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'mutate three files' }] });
    await ctx.untilTurnEnd();

    const text = contextText(ctx);
    expect(text).toContain('Run a verification command');
    const memory = ctx.get(IAgentContextMemoryService);
    const reminders = memory
      .get()
      .filter((m) => m.origin?.kind === 'injection' && m.origin.variant === EBM_REMINDER_VARIANT);
    expect(reminders.length).toBe(1);
  });

  it('does not inject the reminder when a verification command clears the debt', async () => {
    const ctx = await openTestAgent(permissionModeServices('yolo'));
    ctx.get(IAgentToolRegistryService).register(mutateTool);
    ctx.get(IAgentToolRegistryService).register(verifyTool);
    ctx.get(IAgentProfileService).update({ activeToolNames: ['Mutate', 'Verify'] });

    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(1));
    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(2));
    ctx.mockNextResponse({ type: 'text', text: 'verifying' }, verifyCall('npm test'));
    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(3));
    ctx.mockNextResponse({ type: 'text', text: 'mutating' }, mutateCall(4));
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'mutate, verify, mutate' }] });
    await ctx.untilTurnEnd();

    expect(contextText(ctx)).not.toContain('Run a verification command');
  });
});
