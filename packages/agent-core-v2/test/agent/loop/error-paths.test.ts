import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { lastUserMessage } from '#/agent/loop/coreLoopEvent';
import { subscribeLegacyTurnEvents, type ProjectedTurnEvent } from '#/agent/loop/legacyTurnEventProjector';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IEventBus } from '#/app/event/eventBus';

import { type TestAgentContext } from '../../harness';
import { createLoopTestAgent, nextTurnMessage, submitTurn, turnEndedPayload } from './helpers';

function rpcEvents(ctx: TestAgentContext, event: string): Array<Record<string, unknown>> {
  if (event === 'turn.ended') {
    const payload = turnEndedPayload(ctx);
    return payload === undefined ? [] : [payload as unknown as Record<string, unknown>];
  }
  return ctx.allEvents
    .filter((entry) => entry.type === '[rpc]' && entry.event === event)
    .map((entry) => entry.args as Record<string, unknown>);
}

describe('Agent loop — error paths', () => {
  let ctx: TestAgentContext;
  let projected: ProjectedTurnEvent[] = [];
  let projectorSubscription: { dispose(): void } | undefined;

  beforeEach(async () => {
    ctx = createLoopTestAgent();
    await ctx.open();
    projected = [];
    const loop = ctx.get(IAgentLoopService);
    projectorSubscription = subscribeLegacyTurnEvents(ctx.get(IEventBus), {
      agentId: 'main',
      fallbackMessage: () => lastUserMessage(loop.rawHistory()),
      isTurnEnding: () => loop.snapshot().turn?.ending === true,
      snapshot: () => loop.snapshot(),
      onEvent: (event) => projected.push(event),
    });
  });

  afterEach(async () => {
    projectorSubscription?.dispose();
    await ctx.dispose();
  });

  function interruptedEvents(): Array<Extract<ProjectedTurnEvent, { type: 'turn.step.interrupted' }>> {
    return projected.filter(
      (event): event is Extract<ProjectedTurnEvent, { type: 'turn.step.interrupted' }> =>
        event.type === 'turn.step.interrupted',
    );
  }

  function interruptedReasons(): unknown[] {
    return interruptedEvents().map((event) => event.reason);
  }

  it('fails the turn on an LLM error with one turn.step.interrupted{reason:"error"}', async () => {
    const loop = ctx.get(IAgentLoopService);

    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'failed' });

    expect(rpcEvents(ctx, 'turn.ended')[0]).toMatchObject({ reason: 'failed' });
    expect(interruptedReasons()).toEqual(['error']);
    const interrupted = interruptedEvents()[0];
    expect(interrupted?.step).toBe(1);
    expect(String(interrupted?.message)).toContain('Unexpected generate call');
  });

  it('emits turn.step.interrupted exactly once per failure', async () => {
    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'failed' });

    expect(interruptedReasons()).toEqual(['error']);
  });

  it('does not emit turn.step.interrupted for a normal end_turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'ok' });
    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    expect(interruptedReasons()).toEqual([]);
    expect(rpcEvents(ctx, 'turn.ended')[0]).toMatchObject({ reason: 'completed' });
  });

  it('converges an AbortError thrown by a step hook to cancelled (no failed turn)', async () => {
    const loop = ctx.get(IAgentLoopService);
    loop.hooks.onWillBeginStep.register('test-abort-from-hook', async () => {
      const error = new Error('aborted from hook');
      error.name = 'AbortError';
      throw error;
    });

    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

    expect(ctx.llmCalls).toHaveLength(0);
    expect(rpcEvents(ctx, 'turn.ended')[0]).toMatchObject({
      reason: 'cancelled',
      interruptReason: 'aborted',
    });
  });

  it('fails the turn when a step hook throws a non-abort error', async () => {
    const loop = ctx.get(IAgentLoopService);
    loop.hooks.onWillBeginStep.register('test-hook-crash', async () => {
      throw new Error('hook crashed');
    });

    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'failed' });

    expect(ctx.llmCalls).toHaveLength(0);
    expect(interruptedReasons()).toEqual(['error']);
    expect(String(interruptedEvents()[0]?.message)).toContain('hook crashed');
  });

  it('lets a loop error handler recover a non-context loop error by retrying', async () => {
    const loop = ctx.get(IAgentLoopService);
    let recoveries = 0;
    loop.registerLoopErrorHandler({
      id: 'test-recover-generate-error',
      match: () => true,
      handle: async (hookCtx) => {
        recoveries += 1;
        if (recoveries === 1) {
          ctx.mockNextResponse({ type: 'text', text: 'Recovered.' });
          hookCtx.retry();
          return true;
        }
        return;
      },
    });

    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

    expect(recoveries).toBe(1);
    expect(ctx.llmCalls).toHaveLength(1);
    expect(interruptedReasons()).toEqual([]);
  });

  it('fails with the error handler error when recovery throws', async () => {
    const loop = ctx.get(IAgentLoopService);
    const recoveryError = new Error('recovery failed');
    loop.registerLoopErrorHandler({
      id: 'test-throw-recovery-error',
      match: () => true,
      handle: async () => {
        throw recoveryError;
      },
    });

    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'failed' });
  });
});
