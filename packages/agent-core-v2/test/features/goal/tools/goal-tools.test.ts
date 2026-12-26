import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { USER_PROMPT_ORIGIN } from '#/agent/contextMemory/types';
import { IAgentGoalJudgeService, type JudgeVerdict } from '#/agent/goal/judge/goalJudgeService';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import {
  IAgentToolExecutorService,
  type ToolExecutionResult,
} from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IEventBus } from '#/app/event/eventBus';
import { IAgentGoalService } from '#/features/goal/goalService';
import { SetGoalBudgetTool } from '#/features/goal/tools/set-goal-budget/setGoalBudgetTool';
import { UpdateGoalToolInputSchema } from '#/features/goal/tools/update-goal/update-goal';
import { UpdateGoalTool } from '#/features/goal/tools/update-goal/updateGoalTool';
import { IAgentSwarmService } from '#/features/swarm/agent/swarm';
import { compileToolArgsValidator, validateToolArgs } from '#/tool/args-validator';
import { type ToolCall } from '#human/llm/message';

import { stubLoopWithHooks } from '../../../agent/loop/stubs';
import {
  agentService,
  createTestAgent,
  permissionModeServices,
  type TestAgentContext,
} from '../../../harness';
import { stubAgentSwarm } from '../stubs';

const signal = new AbortController().signal;

function publishCoreTurnStarted(eventBus: IEventBus, turnId: number): void {
  eventBus.publish(
    new CoreLoopEvent({
      agentId: 'main',
      event: {
        type: 'turn.started',
        turnId,
        trigger: 'normal',
        message: {
          role: 'user',
          content: [{ type: 'text', text: 'goal tool turn' }],
          attributes: { origin: USER_PROMPT_ORIGIN },
        }, promptIds: [],
      },
    }),
  );
  eventBus.publish(
    new CoreLoopEvent({
      agentId: 'main',
      event: { type: 'step.started', turnId, step: 1, stepId: `step-${String(turnId)}` },
    }),
  );
}

describe('goal tools', () => {
  let ctx: TestAgentContext;
  let goals: IAgentGoalService;
  let loopService: IAgentLoopService;
  let eventBus: IEventBus;
  let toolExecutor: IAgentToolExecutorService;
  let setGoalBudgetTool: SetGoalBudgetTool;
  let updateGoalTool: UpdateGoalTool;
  let judgeVerdict: JudgeVerdict;

  const judgeStub: IAgentGoalJudgeService = {
    _serviceBrand: undefined,
    evaluate: async () => judgeVerdict,
  };

  beforeEach(async () => {
    judgeVerdict = { ok: true, reason: '' };
    loopService = stubLoopWithHooks({ hasActiveTurn: true });
    ctx = createTestAgent(
      agentService(IAgentLoopService, loopService),
      agentService(IAgentSwarmService, stubAgentSwarm()),
      agentService(IAgentGoalJudgeService, judgeStub),
      permissionModeServices('auto'),
    );
    await ctx.open();
    goals = ctx.get(IAgentGoalService);
    await ctx.restorePersisted();
    eventBus = ctx.get(IEventBus);
    toolExecutor = ctx.get(IAgentToolExecutorService);
    const scope = ctx.get(IAgentScopeContext);
    setGoalBudgetTool = new SetGoalBudgetTool(goals, scope);
    updateGoalTool = new UpdateGoalTool(goals, judgeStub, scope);
  });

  afterEach(async () => {
    await ctx.dispose();
  });

  it('CreateGoal does not apply a delayed execution to a replacement goal', async () => {
    await goals.createGoal({ objective: 'old task' });
    publishCoreTurnStarted(eventBus, 6);
    const tool = ctx.get(IAgentToolRegistryService).resolve('CreateGoal');
    if (tool === undefined) throw new Error('CreateGoal should be registered');
    const execution = await resolveExecutionForTest(tool, { objective: 'stale task', replace: true });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const replacement = await goals.createGoal({ objective: 'new task', replace: true });

    const result = await execution.execute({
      turnId: 6,
      toolCallId: 'call_old_create',
      signal,
    });

    expect(result.output).toBe('Goal not created: the current goal changed.');
    expect(goals.getGoal().goal).toMatchObject({
      goalId: replacement.goalId,
      objective: 'new task',
    });
  });

  it('CreateGoal does not apply a no-goal execution to an externally created goal', async () => {
    publishCoreTurnStarted(eventBus, 7);
    const tool = ctx.get(IAgentToolRegistryService).resolve('CreateGoal');
    if (tool === undefined) throw new Error('CreateGoal should be registered');
    const execution = await resolveExecutionForTest(tool, { objective: 'stale task', replace: true });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const created = await goals.createGoal({ objective: 'external task' });

    const result = await execution.execute({
      turnId: 7,
      toolCallId: 'call_old_create',
      signal,
    });

    expect(result.output).toBe('Goal not created: the current goal changed.');
    expect(goals.getGoal().goal).toMatchObject({
      goalId: created.goalId,
      objective: 'external task',
    });
  });

  it('SetGoalBudget reports no current goal without failing', async () => {
    const execution = resolveExecutionForTest(setGoalBudgetTool, { value: 20, unit: 'turns' });
    if (execution.isError === true) throw new Error('execution should not be an error');

    const result = await execution.execute({ turnId: 0, toolCallId: 'call_1', signal });

    expect(result.isError).toBeFalsy();
    expect(result.stopTurn).toBeFalsy();
    expect(result.output).toBe('Goal budget not set: no current goal.');
  });

  it('SetGoalBudget returns stop signals when the requested limit is already exhausted', async () => {
    await goals.createGoal({ objective: 'work' });
    await countGoalTurn(1);

    const execution = resolveExecutionForTest(setGoalBudgetTool, { value: 1, unit: 'turns' });
    if (execution.isError === true) throw new Error('execution should not be an error');

    expect(execution.stopBatchAfterThis).toBe(true);
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_1', signal });

    expect(result.stopTurn).toBe(true);
    expect(result.output).toContain('will stop now');
    expect(goals.getGoal().goal).toMatchObject({
      status: 'blocked',
      budget: { overBudget: true },
    });
  });

  it('SetGoalBudget leaves the turn running when the requested limit has room', async () => {
    await goals.createGoal({ objective: 'work' });
    await countGoalTurn(2);

    const execution = resolveExecutionForTest(setGoalBudgetTool, { value: 5, unit: 'turns' });
    if (execution.isError === true) throw new Error('execution should not be an error');

    expect(execution.stopBatchAfterThis).toBeFalsy();
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_1', signal });

    expect(result.stopTurn).toBeFalsy();
    expect(result.output).toBe('Goal budget set: 5 turns.');
    expect(goals.getGoal().goal).toMatchObject({
      status: 'active',
      budget: { turnBudget: 5, overBudget: false },
    });
  });

  it('SetGoalBudget does not apply a delayed execution to a replacement goal', async () => {
    await goals.createGoal({ objective: 'old task' });
    const execution = resolveExecutionForTest(setGoalBudgetTool, { value: 5, unit: 'turns' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const replacement = await goals.createGoal({ objective: 'new task', replace: true });

    const result = await execution.execute({ turnId: 0, toolCallId: 'call_old_budget', signal });

    expect(result.output).toBe('Goal budget not set: the current goal changed.');
    expect(goals.getGoal().goal).toMatchObject({
      goalId: replacement.goalId,
      budget: { turnBudget: null },
    });
  });

  it('SetGoalBudget does not apply a no-goal execution to an externally created goal', async () => {
    const execution = resolveExecutionForTest(setGoalBudgetTool, { value: 5, unit: 'turns' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const created = await goals.createGoal({ objective: 'external task' });

    const result = await execution.execute({ turnId: 0, toolCallId: 'call_old_budget', signal });

    expect(result.output).toBe('Goal budget not set: the current goal changed.');
    expect(goals.getGoal().goal).toMatchObject({
      goalId: created.goalId,
      budget: { turnBudget: null },
    });
  });

  it('SetGoalBudget ignores a stale call from a replaced goal turn', async () => {
    await goals.createGoal({ objective: 'old task' });
    publishCoreTurnStarted(eventBus, 1);
    const replacement = await goals.createGoal({ objective: 'new task', replace: true });

    const results = await executeGoalCalls(
      [goalToolCall('call_old_budget', 'SetGoalBudget', { value: 5, unit: 'turns' })],
      1,
    );

    expect(results[0]?.result.output).toBe(
      'Goal changed since this turn started; ignored stale goal tool call.',
    );
    expect(goals.getGoal().goal).toMatchObject({
      goalId: replacement.goalId,
      budget: { turnBudget: null },
    });
  });

  it('SetGoalBudget applies a delayed execution to a goal created earlier in the same batch', async () => {
    publishCoreTurnStarted(eventBus, 2);

    const results = await executeGoalCalls(
      [
        goalToolCall('call_create', 'CreateGoal', { objective: 'new task' }),
        goalToolCall('call_budget', 'SetGoalBudget', { value: 5, unit: 'turns' }),
      ],
      2,
    );

    expect(results.find((result) => result.toolName === 'SetGoalBudget')?.result.output).toBe(
      'Goal budget set: 5 turns.',
    );
    expect(goals.getGoal().goal).toMatchObject({
      objective: 'new task',
      budget: { turnBudget: 5 },
    });
  });

  it('SetGoalBudget applies a same-batch budget to the replacement goal', async () => {
    await goals.createGoal({ objective: 'old task' });
    publishCoreTurnStarted(eventBus, 3);

    const results = await executeGoalCalls(
      [
        goalToolCall('call_replace', 'CreateGoal', { objective: 'new task', replace: true }),
        goalToolCall('call_budget', 'SetGoalBudget', { value: 5, unit: 'turns' }),
      ],
      3,
    );

    expect(results.find((result) => result.toolName === 'SetGoalBudget')?.result.output).toBe(
      'Goal budget set: 5 turns.',
    );
    expect(goals.getGoal().goal).toMatchObject({
      objective: 'new task',
      budget: { turnBudget: 5 },
    });
  });

  it('UpdateGoal accepts only active / complete / blocked statuses', () => {
    for (const status of ['active', 'complete', 'blocked']) {
      expect(UpdateGoalToolInputSchema.safeParse({ status }).success).toBe(true);
    }
    expect(UpdateGoalToolInputSchema.safeParse({ status: 'blocked', reason: 'x' }).success).toBe(
      false,
    );
    for (const status of ['paused', 'impossible', 'cancelled', '']) {
      expect(UpdateGoalToolInputSchema.safeParse({ status }).success).toBe(false);
    }
  });

  it('UpdateGoal forbids model-driven goal pauses', async () => {
    await goals.createGoal({ objective: 'work' });
    const validator = compileToolArgsValidator(updateGoalTool.parameters);

    expect(validateToolArgs(validator, { status: 'paused' })).not.toBeNull();

    const execution = resolveExecutionForTest(updateGoalTool, { status: 'paused' } as never);
    expect(execution).toMatchObject({
      isError: true,
      output: 'Invalid goal status. Use `active`, `complete`, or `blocked`.',
    });
    expect(goals.getGoal().goal?.status).toBe('active');
  });

  it('UpdateGoal complete returns the completion summary prompt and stops the turn', async () => {
    await goals.createGoal({ objective: 'ship it' });
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_c', signal });

    expect(result.stopTurn).toBe(true);
    expect(result.output).toContain('Goal completed successfully');
    expect(result.output).toContain('Worked');
    expect(result.output).toContain('Write a concise final message for the user');
  });

  it('UpdateGoal streams judge phase progress while verification runs', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeStub.evaluate = async (_goal, options) => {
      const opts =
        options instanceof AbortSignal ? undefined : (options as { onPhase?: unknown } | undefined);
      const onPhase = opts?.onPhase as
        | ((update: {
            phase: string;
            mode: string;
            path?: string;
            ok?: boolean;
            reason?: string;
          }) => void)
        | undefined;
      onPhase?.({ phase: 'started', mode: 'completion', path: 'transcript' });
      onPhase?.({
        phase: 'completed',
        mode: 'completion',
        path: 'transcript',
        ok: judgeVerdict.ok,
        reason: judgeVerdict.reason,
      });
      return judgeVerdict;
    };
    const updates: unknown[] = [];
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({
      turnId: 0,
      toolCallId: 'call_c',
      signal,
      onUpdate: (update: unknown) => updates.push(update),
    });

    expect(result.stopTurn).toBe(true);
    expect(updates).toEqual([
      {
        kind: 'status',
        customKind: 'goal.judge',
        customData: {
          phase: 'started',
          mode: 'completion',
          path: 'transcript',
          agentId: undefined,
        },
        replace: true,
      },
    ]);
  });

  it('UpdateGoal blocked returns the blocked-reason prompt and stops the turn', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeVerdict = { ok: false, impossible: true, reason: 'missing credentials block the work' };
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'blocked' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_b', signal });

    expect(result.stopTurn).toBe(true);
    expect(result.output).toContain('Goal blocked.');
    expect(result.output).toContain('Worked');
    expect(result.output).toContain('concrete blocker');
  });

  it('UpdateGoal keeps the goal active when the judge rejects completion', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeVerdict = { ok: false, reason: 'the tests were never run' };
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_c', signal });

    expect(result.stopTurn).toBeUndefined();
    expect(result.output).toContain(
      'Goal completion rejected by the independent judge (turn 0): the tests were never run',
    );
    expect(result.output).toContain('Goal condition: ship it');
    expect(result.output).toContain('Do not ask the user whether to continue.');
    expect(result.output).toContain('make a concrete change that addresses the judge reason');
    expect(result.output).toContain(
      'Do not resubmit a status update that only summarizes progress',
    );
    expect(goals.getGoal().goal?.status).toBe('active');
  });

  it('UpdateGoal marks the goal blocked when the judge calls it impossible', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeVerdict = { ok: false, impossible: true, reason: 'the objective contradicts itself' };
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_c', signal });

    expect(result.stopTurn).toBe(true);
    expect(result.output).toContain('Goal blocked.');
    expect(goals.getGoal().goal?.status).toBe('blocked');
  });

  it('UpdateGoal keeps the goal active when the judge rejects blocked', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeVerdict = { ok: false, reason: 'no evidence of a concrete external blocker' };
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'blocked' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_b', signal });

    expect(result.stopTurn).toBeUndefined();
    expect(result.output).toContain(
      'Goal blocked rejected by the independent judge (turn 0): no evidence of a concrete external blocker',
    );
    expect(result.output).toContain('Goal condition: ship it');
    expect(result.output).toContain('make a concrete change that addresses the judge reason');
    expect(result.output).toContain(
      'Use blocked again only after new evidence shows a concrete external blocker.',
    );
    expect(goals.getGoal().goal?.status).toBe('active');
  });

  it('UpdateGoal blocked completes the goal when the judge accepts the condition', async () => {
    await goals.createGoal({ objective: 'ship it' });
    judgeVerdict = { ok: true, reason: 'the transcript shows the work finished' };
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'blocked' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const result = await execution.execute({ turnId: 0, toolCallId: 'call_b', signal });

    expect(result.stopTurn).toBe(true);
    expect(result.output).toContain('Goal completed successfully');
    expect(goals.getGoal().goal).toBeNull();
  });

  it('UpdateGoal does not apply a delayed outcome to a replacement goal', async () => {
    await goals.createGoal({ objective: 'old task' });
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const replacement = await goals.createGoal({ objective: 'new task', replace: true });

    const result = await execution.execute({ turnId: 0, toolCallId: 'call_old_outcome', signal });

    expect(result.output).toBe('Goal not completed: the current goal changed.');
    expect(result.stopTurn).toBeFalsy();
    expect(goals.getGoal().goal).toMatchObject({
      goalId: replacement.goalId,
      status: 'active',
    });
  });

  it('UpdateGoal does not apply a no-goal outcome to an externally created goal', async () => {
    const execution = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (execution.isError === true) throw new Error('execution should not be an error');
    const created = await goals.createGoal({ objective: 'external task' });

    const result = await execution.execute({
      turnId: 0,
      toolCallId: 'call_old_outcome',
      signal,
    });

    expect(result.output).toBe('Goal not completed: the current goal changed.');
    expect(result.stopTurn).toBeFalsy();
    expect(goals.getGoal().goal).toMatchObject({
      goalId: created.goalId,
      status: 'active',
    });
  });

  it.each([
    ['complete', null, 'Goal completed successfully', { ok: true, reason: 'done' }],
    [
      'blocked',
      'blocked',
      'Goal blocked.',
      { ok: false, impossible: true, reason: 'blocked by an external dependency' },
    ],
  ] as const)(
    'UpdateGoal applies %s to a goal replaced earlier in the same batch',
    async (updateStatus, expectedCurrentStatus, expectedOutput, verdict) => {
      judgeVerdict = verdict;
      await goals.createGoal({ objective: 'old task' });
      publishCoreTurnStarted(eventBus, 4);

      const results = await executeGoalCalls(
        [
          goalToolCall('call_replace', 'CreateGoal', { objective: 'new task', replace: true }),
          goalToolCall('call_outcome', 'UpdateGoal', { status: updateStatus }),
        ],
        4,
      );

      const outcome = results.find((result) => result.toolName === 'UpdateGoal')?.result;
      expect(outcome?.output).toContain(expectedOutput);
      expect(outcome?.stopTurn).toBe(true);
      expect(goals.getGoal().goal?.status ?? null).toBe(expectedCurrentStatus);
    },
  );

  it.each([
    ['complete', null, 'Goal completed successfully', { ok: true, reason: 'done' }],
    [
      'blocked',
      'blocked',
      'Goal blocked.',
      { ok: false, impossible: true, reason: 'blocked by an external dependency' },
    ],
  ] as const)(
    'UpdateGoal applies %s when the goal was created earlier in the same batch',
    async (updateStatus, expectedCurrentStatus, expectedOutput, verdict) => {
      judgeVerdict = verdict;
      publishCoreTurnStarted(eventBus, 5);

      const results = await executeGoalCalls(
        [
          goalToolCall('call_create', 'CreateGoal', { objective: 'new task', replace: true }),
          goalToolCall('call_outcome', 'UpdateGoal', { status: updateStatus }),
        ],
        5,
      );

      const outcome = results.find((result) => result.toolName === 'UpdateGoal')?.result;
      expect(outcome?.output).toContain(expectedOutput);
      expect(outcome?.stopTurn).toBe(true);
      expect(goals.getGoal().goal?.status ?? null).toBe(expectedCurrentStatus);
    },
  );

  it('UpdateGoal reports no active goal when completing/blocking/resuming without one', async () => {
    const done = resolveExecutionForTest(updateGoalTool, { status: 'complete' });
    if (done.isError === true) throw new Error('execution should not be an error');
    const doneResult = await done.execute({ turnId: 0, toolCallId: 'call_n1', signal });
    expect(doneResult.output).toBe('Goal not completed: no active goal.');

    const blocked = resolveExecutionForTest(updateGoalTool, { status: 'blocked' });
    if (blocked.isError === true) throw new Error('execution should not be an error');
    const blockedResult = await blocked.execute({ turnId: 0, toolCallId: 'call_n2', signal });
    expect(blockedResult.output).toBe('Goal not blocked: no active goal.');

    const resumed = resolveExecutionForTest(updateGoalTool, { status: 'active' });
    if (resumed.isError === true) throw new Error('execution should not be an error');
    const resumedResult = await resumed.execute({ turnId: 0, toolCallId: 'call_n3', signal });
    expect(resumedResult.output).toBe('Goal not resumed: no current goal.');
  });

  async function countGoalTurn(turnId: number): Promise<void> {
    const abortController = new AbortController();
    publishCoreTurnStarted(eventBus, turnId);
    await loopService.hooks.onWillBeginStep.run({
      turnId,
      step: 1,
      firstStepOfTurn: true,
      signal: abortController.signal,
    });
  }

  async function executeGoalCalls(
    calls: ToolCall[],
    turnId: number,
  ): Promise<ToolExecutionResult[]> {
    const results: ToolExecutionResult[] = [];
    for await (const result of toolExecutor.execute(calls, { turnId, signal })) {
      results.push(result);
    }
    return results;
  }

  function goalToolCall(
    id: string,
    name: 'CreateGoal' | 'GetGoal' | 'SetGoalBudget' | 'UpdateGoal',
    args: Record<string, unknown>,
  ): ToolCall {
    return { type: 'function', id, name, arguments: JSON.stringify(args) };
  }
});
