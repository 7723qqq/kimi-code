import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';
import { describe, expect, it } from 'bun:test';

import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentGoalService } from '#/features/goal/goalService';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { waitForAssertion } from '#test/helpers/waitFor';

import { agentService, createTestAgent } from '../../harness';

function subagentUnavailable() {
  const unavailable = async (): Promise<never> => {
    throw new Error('subagent unavailable in wiring test');
  };
  return agentService(ISessionSubagentService, {
    _serviceBrand: undefined,
    planSpawn: unavailable,
    spawn: unavailable,
    run: unavailable,
  } as unknown as ISessionSubagentService);
}

describe('goal judge wiring (real judge, no stub)', () => {
  it('verifies completion through the real goal-verifier subagent by default', async () => {
    const ctx = createTestAgent();
    try {
      ctx.configure();
      await ctx.restorePersisted();
      const goals = ctx.get(IAgentGoalService);
      await goals.createGoal({
        objective: 'ship it',
        completionCriterion: 'the test suite reports 12 passing tests',
      });

      ctx.mockNextResponse({
        type: 'text',
        text: '{"ok": true, "reason": "verified the test output in the workspace"}',
      });
      const tool = ctx.get(IAgentToolRegistryService).resolve('UpdateGoal');
      if (tool === undefined) throw new Error('UpdateGoal should be registered');
      const execution = await resolveExecutionForTest(tool, { status: 'complete' });
      if (execution.isError === true) throw new Error('execution should not be an error');
      const result = await execution.execute({
        turnId: 7,
        toolCallId: 'call_complete_subagent',
        signal: new AbortController().signal,
      });

      expect(result.output).toContain('Goal completed successfully');
      expect(result.output).toContain('verified the test output in the workspace');
      expect(goals.getGoal().goal).toBeNull();
    } finally {
      await ctx.dispose();
    }
  });

  it('judges a goal without a completion criterion after each turn and completes when accepted', async () => {
    const ctx = createTestAgent(subagentUnavailable());
    try {
      ctx.configure();
      await ctx.restorePersisted();
      const goals = ctx.get(IAgentGoalService);
      await ctx.rpc.createGoal({ objective: 'ship the parser fix' });

      ctx.mockNextResponse({ type: 'text', text: 'First pass finished.' });
      ctx.mockNextResponse({
        type: 'text',
        text: '{"ok": false, "reason": "No test output proves the objective yet."}',
      });
      ctx.mockNextResponse({ type: 'text', text: 'Second pass finished.' });
      ctx.mockNextResponse({
        type: 'text',
        text: '{"ok": true, "reason": "The transcript shows the test suite passing."}',
      });

      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'start' }] });

      await waitForAssertion(() => {
        expect(goals.getGoal().goal).toBeNull();
      });
      const histories = ctx.llmCalls.map((call) => JSON.stringify(call.history));
      expect(histories.some((history) => history.includes('No test output proves the objective yet.'))).toBe(true);
      expect(histories.some((history) => history.includes('<untrusted_goal_condition>'))).toBe(true);
      expect(histories.some((history) => history.includes('ship the parser fix'))).toBe(true);
    } finally {
      await ctx.dispose();
    }
  });

  it('routes UpdateGoal complete through the real judge and keeps the goal active on rejection', async () => {
    const ctx = createTestAgent(subagentUnavailable());
    try {
      ctx.configure();
      await ctx.restorePersisted();
      const goals = ctx.get(IAgentGoalService);
      await goals.createGoal({ objective: 'ship it' });

      ctx.mockNextResponse({
        type: 'text',
        text: '{"ok": false, "reason": "the test suite was never run"}',
      });
      const tool = ctx.get(IAgentToolRegistryService).resolve('UpdateGoal');
      if (tool === undefined) throw new Error('UpdateGoal should be registered');
      const execution = await resolveExecutionForTest(tool, { status: 'complete' });
      if (execution.isError === true) throw new Error('execution should not be an error');
      const result = await execution.execute({
        turnId: 7,
        toolCallId: 'call_complete',
        signal: new AbortController().signal,
      });

      expect(result.output).toContain('Goal completion rejected by the independent judge');
      expect(result.output).toContain('the test suite was never run');
      expect(goals.getGoal().goal?.status).toBe('active');
      await goals.cancelGoal();
    } finally {
      await ctx.dispose();
    }
  });

  it('routes UpdateGoal blocked through the real judge and blocks only on an impossible verdict', async () => {
    const ctx = createTestAgent(subagentUnavailable());
    try {
      ctx.configure();
      await ctx.restorePersisted();
      const goals = ctx.get(IAgentGoalService);
      await goals.createGoal({ objective: 'ship it' });

      ctx.mockNextResponse({
        type: 'text',
        text: '{"ok": false, "impossible": true, "reason": "credentials are unavailable"}',
      });
      const tool = ctx.get(IAgentToolRegistryService).resolve('UpdateGoal');
      if (tool === undefined) throw new Error('UpdateGoal should be registered');
      const execution = await resolveExecutionForTest(tool, { status: 'blocked' });
      if (execution.isError === true) throw new Error('execution should not be an error');
      const result = await execution.execute({
        turnId: 7,
        toolCallId: 'call_blocked',
        signal: new AbortController().signal,
      });

      expect(result.output).toContain('Goal blocked.');
      expect(goals.getGoal().goal?.status).toBe('blocked');
      expect(goals.getGoal().goal?.terminalReason).toContain('credentials are unavailable');
      await goals.cancelGoal();
    } finally {
      await ctx.dispose();
    }
  });
});
