import { call, say } from '@moonshot-ai/testkit/model';
import { describe, expect } from 'bun:test';

import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { PromptCompleted, PromptSubmitted } from '#/agent/prompt/promptEvents';
import { IEventBus } from '#/app/event/eventBus';
import { IAgentGoalJudgeService } from '#/agent/goal/judge/goalJudgeService';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAgentSwarmService } from '#/features/swarm/agent/swarm';
import {
  INTERACTION_TAG_AGENT_ID,
  INTERACTION_TAG_SESSION_ID,
} from '#/human/interaction/interaction';
import { interactions } from '#/human/interaction/facade';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import type { WireRecord } from '#/wire/record';

import {
  agentService,
  InMemoryWireRecordPersistence,
  swarmServices,
  wireRecordPersistenceServices,
} from '../../harness';
import { stubGoalJudgeDynamic } from '../../features/goal/stubs';
import { waitForAssertion } from '#test/helpers/waitFor';
import { testkitAgentFixtures, testkitAgentTest } from '../../harness/testkit';

function indexOfRecord(records: readonly WireRecord[], type: string, from = 0): number {
  return records.findIndex((record, index) => index >= from && record.type === type);
}

describe('committed turn.ended boundary subscribers (testkit engine)', () => {
  const persistence = new InMemoryWireRecordPersistence();
  const test = testkitAgentTest(
    testkitAgentFixtures(wireRecordPersistenceServices(persistence), swarmServices(async () => [])),
  );

  test(
    'commits interaction cancellation and swarm auto-exit between turn.ended and prompt.completed',
    async ({ agent, model }) => {
      await agent.restorePersisted();
      const loop = agent.get(IAgentLoopService);
      const swarm = agent.get(IAgentSwarmService);
      const sessionId = agent.get(ISessionContext).sessionId;
      swarm.enter('task');

      let interactionId = '';
      const enqueueOnFinalStep = loop.hooks.onDidFinishStep.register(
        'test-enqueue-interaction',
        async (ctx, next) => {
          if (interactionId === '') {
            interactionId = interactions.enqueue({
              kind: 'question',
              payload: { questions: [] },
              tags: {
                [INTERACTION_TAG_AGENT_ID]: 'main',
                [INTERACTION_TAG_SESSION_ID]: sessionId,
                turnId: ctx.turnId,
              },
            }).id;
          }
          await next();
        },
      );
      try {
        model.script(say('answer'));
        await agent.rpc.prompt({ input: [{ type: 'text', text: 'run turn' }] });
        await loop.settled();
      } finally {
        enqueueOnFinalStep.dispose();
      }
      await agent.wire.flush();

      expect(interactions.findOne({ id: interactionId })).toMatchObject({
        resolved: true,
        response: { cancelled: true, reason: 'turn_ended' },
      });
      expect(swarm.isActive).toBe(false);

      const records = persistence.records;
      const turnEnded = indexOfRecord(records, 'turn.ended');
      const promptCompleted = indexOfRecord(records, 'prompt.completed');
      const interactionResolved = indexOfRecord(records, 'interaction.resolved');
      const swarmExited = indexOfRecord(records, 'swarm_mode.exit');

      expect(turnEnded).toBeGreaterThanOrEqual(0);
      expect(promptCompleted).toBeGreaterThan(turnEnded);
      expect(indexOfRecord(records, 'token_counting.turn_recorded')).toBe(-1);
      for (const derived of [interactionResolved, swarmExited]) {
        expect(derived).toBeGreaterThan(turnEnded);
        expect(derived).toBeLessThan(promptCompleted);
      }
      expect(records.slice(turnEnded, promptCompleted + 1).map((record) => record.type)).toEqual([
        'turn.ended',
        'interaction.resolved',
        'swarm_mode.exit',
        'prompt.completed',
      ]);

      await agent.expectResumeMatches();
    },
  );
});

describe('goal continuation at the committed turn.ended boundary (testkit engine)', () => {
  const persistence = new InMemoryWireRecordPersistence();
  const test = testkitAgentTest(
    testkitAgentFixtures(
      agentService(IAgentGoalJudgeService, stubGoalJudgeDynamic(() => {})),
      wireRecordPersistenceServices(persistence),
      swarmServices(async () => []),
    ),
  );

  test(
    'evaluates the goal after the committed turn.ended boundary and orders the continuation turn after the starter completes',
    async ({ agent, model }) => {
      await agent.restorePersisted();
      const loop = agent.get(IAgentLoopService);
      const goals = agent.get(IAgentGoalService);
      const bus = agent.get(IEventBus);
      const busOrder: string[] = [];
      bus.subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.event.type === 'turn.ended') {
          busOrder.push(`core:turn.ended:${String(envelope.event.turnId)}`);
        }
      });
      bus.subscribe(PromptSubmitted, (event) => {
        busOrder.push(`submitted:${event.promptId}:${event.origin.kind}`);
      });
      bus.subscribe(PromptCompleted, (event) => {
        busOrder.push(`completed:${event.promptId}`);
      });

      await goals.createGoal({ objective: 'finish two bounded slices' });
      model.script(
        say('first slice done'),
        call('UpdateGoal', { status: 'complete' }),
        say('goal complete'),
      );
      await agent.rpc.prompt({ promptId: 'starter', input: [{ type: 'text', text: 'start goal' }] });
      await loop.settled();
      await agent.wire.flush();

      await waitForAssertion(() => {
        expect(busOrder.filter((entry) => entry.startsWith('core:turn.ended:')).length).toBe(2);
        expect(goals.getGoal().goal).toBeNull();
      });
      const firstEndedIndex = busOrder.indexOf('core:turn.ended:0');
      const starterCompletedIndex = busOrder.indexOf('completed:starter');
      const continuationSubmittedIndex = busOrder.findIndex(
        (entry, index) =>
          index > starterCompletedIndex &&
          entry.startsWith('submitted:') &&
          entry.endsWith(':system_trigger'),
      );
      const secondEndedIndex = busOrder.indexOf('core:turn.ended:1');
      expect(busOrder[0]).toBe('submitted:starter:user');
      expect(firstEndedIndex).toBeGreaterThan(0);
      expect(starterCompletedIndex).toBeGreaterThan(firstEndedIndex);
      expect(continuationSubmittedIndex).toBeGreaterThan(starterCompletedIndex);
      expect(secondEndedIndex).toBeGreaterThan(continuationSubmittedIndex);
      expect(goals.getGoal().goal).toBeNull();

      const records = persistence.records;
      const firstEnded = indexOfRecord(records, 'turn.ended');
      const firstCompleted = indexOfRecord(records, 'prompt.completed');
      const secondPrompt = records.findIndex(
        (record) =>
          record.type === 'turn.prompt' &&
          (record as { origin?: { kind?: string; name?: string } }).origin?.name === 'goal_continuation',
      );
      const secondEnded = indexOfRecord(records, 'turn.ended', firstEnded + 1);
      const secondCompleted = indexOfRecord(records, 'prompt.completed', firstCompleted + 1);

      expect(firstCompleted).toBeGreaterThan(firstEnded);
      expect(indexOfRecord(records, 'token_counting.turn_recorded')).toBe(-1);
      expect(secondPrompt).toBeGreaterThan(firstCompleted);
      expect(secondEnded).toBeGreaterThan(secondPrompt);
      expect(secondCompleted).toBeGreaterThan(secondEnded);

      await agent.expectResumeMatches();
    },
  );
});

describe('gate-blocked prompt during an active goal (testkit engine)', () => {
  const persistence = new InMemoryWireRecordPersistence();
  const test = testkitAgentTest(
    testkitAgentFixtures(wireRecordPersistenceServices(persistence), swarmServices(async () => [])),
  );

  test('leaves the goal active and writes only a blocked turn.ended when a prompt is gate-blocked', async ({ agent }) => {
    await agent.restorePersisted();
    const loop = agent.get(IAgentLoopService);
    const goals = agent.get(IAgentGoalService);
    await goals.createGoal({ objective: 'stay active when blocked' });

    const gate = loop.hooks.onBeforeSubmitPrompt.register('test-gate-block', async (ctx, next) => {
      ctx.block = true;
      await next();
    });
    try {
      const submitted = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'blocked' }],
        attributes: { promptId: 'blocked-goal-turn' },
      });
      expect(submitted).toEqual({ id: 'blocked-goal-turn', acceptedAs: 'turn' });
      await expect(loop.promptHandle('blocked-goal-turn')!.completion).resolves.toMatchObject({
        state: 'blocked',
      });
    } finally {
      gate.dispose();
    }
    await agent.wire.flush();

    expect(goals.getGoal().goal?.status).toBe('active');
    const turnEndedIndex = indexOfRecord(persistence.records, 'turn.ended');
    expect(turnEndedIndex).toBeGreaterThanOrEqual(0);
    expect(persistence.records[turnEndedIndex]).toMatchObject({
      type: 'turn.ended',
      reason: 'blocked',
      promptIds: ['blocked-goal-turn'],
      durationMs: expect.any(Number),
    });
    expect(indexOfRecord(persistence.records, 'token_counting.turn_recorded')).toBe(-1);
  });
});
