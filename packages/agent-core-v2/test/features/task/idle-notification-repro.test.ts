import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';

import { join } from 'pathe';

import { type IAgentScopeHandle } from '#/_base/di/scope';
import { IAgentLoopService } from '#/agent/loop/loop';
import { lastUserMessage, onCoreTurnLifecycle, type CoreTurnStart } from '#/agent/loop/coreLoopEvent';
import { subscribeLegacyTurnEvents, type ProjectedTurnEvent } from '#/agent/loop/legacyTurnEventProjector';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentTaskService } from '#/features/task/agent/task';
import { SubagentTask } from '#/features/subagent/tools/agent/subagent-task';
import { IEventBus } from '#/app/event/eventBus';
import { LifecycleScope } from '#/app/scopes';
import { runAgentTurn } from '#/features/subagent/session/runAgentTurn';
import type { LlmRequester } from '#human/llm/requester/requester';
import { waitForAssertion } from '#test/helpers/waitFor';

import {
  taskServices,
  openTestAgent,
  homeDirServices,
  type TestAgentContext,
} from '../../harness';
import { createAgentTaskPersistence, type TaskServiceTestManager } from './stubs';

function agentTask(completion: Promise<{ result: string }>, description: string): SubagentTask {
  return new SubagentTask(
    { agentId: 'agent-child', profileName: 'coder', completion },
    description,
    new AbortController(),
  );
}

function notifiedCount(ctx: TestAgentContext): number {
  return ctx.allEvents.filter((e) => e.event === 'task.notified').length;
}

describe('task notification → main agent (real Agent instance)', () => {
  describe('live notification delivery', () => {
    let ctx: TestAgentContext;
    let background: IAgentTaskService;
    let loop: IAgentLoopService;
    let profile: IAgentProfileService;

    beforeEach(async () => {
      ctx = await openTestAgent();
      background = ctx.get(IAgentTaskService);
      loop = ctx.get(IAgentLoopService);
      profile = ctx.get(IAgentProfileService);
      profile.update({ activeToolNames: [] });
    });

    afterEach(async () => {
      try {
        await ctx.expectResumeMatches();
      } finally {
        await ctx.dispose();
      }
    });

    it('IDLE: completed bg agent notification auto-launches a turn that consumes it', async () => {
      expect(loop.snapshot().activeTurnId).toBeUndefined();
      expect(ctx.llmCalls.length).toBe(0);

      ctx.mockNextResponse({ type: 'text', text: 'ack from main agent' });
      const turnStarted: CoreTurnStart[] = [];
      const turnPrompts: Array<Extract<ProjectedTurnEvent, { type: 'turn.prompt' }>> = [];
      const loopHandle = ctx.get(IAgentLoopService);
      const subscription = onCoreTurnLifecycle(
        ctx.get(IEventBus),
        {
          onStarted: (_turnId, _envelope, started) => {
            turnStarted.push(started);
          },
        },
        { fallbackMessage: () => lastUserMessage(loopHandle.rawHistory()) },
      );
      const promptSubscription = subscribeLegacyTurnEvents(ctx.get(IEventBus), {
        agentId: 'main',
        onEvent: (event) => {
          if (event.type === 'turn.prompt') turnPrompts.push(event);
        },
      });
      const turnEnd = ctx.untilTurnEnd();
      const taskId = background.registerTask(
        agentTask(
          Promise.resolve({ result: 'background agent finished its job' }),
          'idle-state repro',
        ),
      );
      await background.wait(taskId);

      await waitForAssertion(
        () => {
          expect(notifiedCount(ctx)).toBe(1);
        },
        { timeout: 2000 },
      );
      await turnEnd;

      expect(ctx.llmCalls.length).toBe(1);
      const lastCall = ctx.llmCalls.at(-1)!;
      const flatHistoryText = JSON.stringify(lastCall.history);
      expect(flatHistoryText).toContain('<notification');
      expect(flatHistoryText).toContain('task.completed');
      expect(flatHistoryText).toContain(taskId);
      expect(flatHistoryText).toContain('idle-state repro completed.');
      expect(flatHistoryText).toContain('<output-preview');
      expect(flatHistoryText).not.toContain('<output-file');
      expect(flatHistoryText).toContain('background agent finished its job');
      const notificationTurn = turnStarted.find((event) => event.origin?.kind === 'task');
      expect(notificationTurn?.origin).toMatchObject({
        kind: 'task',
        taskId,
        status: 'completed',
      });
      expect(notificationTurn?.prompt).toContain('<notification');
      expect(notificationTurn?.promptId).toEqual(expect.any(String));
      const notificationPromptText = JSON.stringify(
        turnPrompts.find(
          (event) => event.origin.kind === 'task' && event.turnId === notificationTurn?.turnId,
        )?.input,
      );
      expect(notificationPromptText).toContain('<notification');
      expect(notificationPromptText).toContain(taskId);
      expect(notificationPromptText).toContain('<output-preview');
      expect(notificationPromptText).toContain('background agent finished its job');
      expect(notificationPromptText).toContain('</notification>');
      subscription.dispose();
      promptSubscription.dispose();
    });

    it('BUSY: completed bg agent during an active turn is flushed into an LLM call', async () => {
      ctx.mockNextResponse({ type: 'text', text: 'first turn ack' });
      ctx.mockNextResponse({ type: 'text', text: 'notification ack' });
      ctx.mockNextResponse({ type: 'text', text: 'drain turn ack' });

      const promptPromise = ctx.rpc.prompt({
        input: [{ type: 'text', text: 'kick off a turn' }],
      });

      const taskId = background.registerTask(
        agentTask(Promise.resolve({ result: 'busy-state bg result' }), 'busy-state repro'),
      );

      await promptPromise;
      await ctx.untilTurnEnd();
      await waitForAssertion(
        () => {
          expect(notifiedCount(ctx)).toBe(1);
        },
        { timeout: 2000 },
      );

      await ctx.rpc.prompt({
        input: [{ type: 'text', text: 'drain the queue' }],
      });
      await ctx.untilTurnEnd();

      const delivered = ctx.llmCalls.some((call) => {
        const flat = JSON.stringify(call.history);
        return flat.includes('<notification') && flat.includes(taskId);
      });
      expect(delivered).toBe(true);

      const data = ctx.contextData();
      const flatContext = JSON.stringify(data);
      expect(flatContext).toContain('<notification');
      expect(flatContext).toContain('task.completed');
      expect(flatContext).toContain(taskId);
      expect(flatContext).toContain('busy-state repro completed.');
      expect(flatContext).toContain('<output-preview');
      expect(flatContext).not.toContain('<output-file');
      expect(flatContext).toContain('busy-state bg result');
    });

    it('IDLE × N: a GROUP of bg agents completes — the first notification launches one turn, the rest fold in', async () => {
      ctx.mockNextResponse({ type: 'text', text: 'ack group 1' });
      ctx.mockNextResponse({ type: 'text', text: 'ack group 2' });
      ctx.mockNextResponse({ type: 'text', text: 'ack group 3' });
      const turnEnd = ctx.untilTurnEnd();
      const taskIds = [
        background.registerTask(agentTask(Promise.resolve({ result: 'bg #1 result' }), 'group-1')),
        background.registerTask(agentTask(Promise.resolve({ result: 'bg #2 result' }), 'group-2')),
        background.registerTask(agentTask(Promise.resolve({ result: 'bg #3 result' }), 'group-3')),
      ];

      for (const id of taskIds) {
        await background.wait(id);
      }

      await waitForAssertion(
        () => {
          expect(notifiedCount(ctx)).toBe(3);
        },
        { timeout: 2000 },
      );
      await turnEnd;
      await waitForAssertion(
        () => {
          expect(loop.snapshot().state).toBe('idle');
          expect(loop.snapshot().hasPendingRequests).toBe(false);
        },
        { timeout: 2000 },
      );

      const flatHistoryText = JSON.stringify(ctx.llmCalls.map((call) => call.history));
      for (const id of taskIds) {
        expect(flatHistoryText).toContain(id);
      }
      expect(flatHistoryText).toContain('group-1 completed.');
      expect(flatHistoryText).toContain('group-2 completed.');
      expect(flatHistoryText).toContain('group-3 completed.');
      expect(flatHistoryText).toContain('<output-preview');
      expect(flatHistoryText).not.toContain('<output-file');
      expect(flatHistoryText).toContain('bg #1 result');
      expect(flatHistoryText).toContain('bg #2 result');
      expect(flatHistoryText).toContain('bg #3 result');
    });

    it('RACE: bg completion right after turn end launches its own turn', async () => {
      ctx.mockNextResponse({ type: 'text', text: 'first user-prompted ack' });
      await ctx.rpc.prompt({
        input: [{ type: 'text', text: 'hello main agent' }],
      });
      await ctx.untilTurnEnd();
      expect(ctx.llmCalls.length).toBe(1);

      ctx.mockNextResponse({ type: 'text', text: 'ack from bg notification' });
      const turnEnd = ctx.untilTurnEnd();
      const taskId = background.registerTask(
        agentTask(Promise.resolve({ result: 'post-turn bg result' }), 'race-after-turn'),
      );
      await background.wait(taskId);
      await waitForAssertion(
        () => {
          expect(notifiedCount(ctx)).toBe(1);
        },
        { timeout: 2000 },
      );
      await turnEnd;

      expect(ctx.llmCalls.length).toBe(2);
      const lastCall = ctx.llmCalls.at(-1)!;
      const flatHistoryText = JSON.stringify(lastCall.history);
      expect(flatHistoryText).toContain('<notification');
      expect(flatHistoryText).toContain(taskId);
      expect(flatHistoryText).toContain('race-after-turn completed.');
      expect(flatHistoryText).toContain('<output-preview');
      expect(flatHistoryText).not.toContain('<output-file');
      expect(flatHistoryText).toContain('post-turn bg result');
    });
  });

  describe('kill ordering vs child loop unwind', () => {
    type GenerateFn = LlmRequester;

    function agentScopeHandle(ctx: TestAgentContext, id: string): IAgentScopeHandle {
      return {
        id,
        kind: LifecycleScope.Agent,
        accessor: { get: ctx.get.bind(ctx) },
        dispose: () => {},
      } as IAgentScopeHandle;
    }

    it('stop settles killed + notifies only after the child loop goes idle', async () => {
      let generateStarted!: () => void;
      const inFlight = new Promise<void>((resolve) => {
        generateStarted = resolve;
      });
      const slowToCancelGenerate: GenerateFn = {
        generate: (_config, _content, control) => {
          const signal = control.signal;
          signal.throwIfAborted();
          generateStarted();
          return new Promise<never>((_resolve, reject) => {
            signal.addEventListener(
              'abort',
              () => {
                setTimeout(() => {
                  reject(signal.reason);
                }, 200);
              },
              { once: true },
            );
          });
        },
      };

      const main = await openTestAgent(taskServices());
      const child = await openTestAgent({ generate: slowToCancelGenerate });
      try {
        const childHandle = agentScopeHandle(child, 'agent-child');
        const childLoop = child.get(IAgentLoopService);

        const controller = new AbortController();
        const run = await runAgentTurn(
          childHandle,
          { kind: 'prompt', prompt: 'do background work' },
          { signal: controller.signal },
        );
        const completion = run.completion.then((r) => ({ result: r.summary, usage: r.usage }));
        void completion.catch(() => {});

        await inFlight;
        expect(childLoop.snapshot().state).toBe('running');

        const background = main.get(IAgentTaskService);
        const taskId = background.registerTask(
          new SubagentTask(
            { agentId: 'agent-child', profileName: 'coder', completion },
            'kill-order repro',
            controller,
          ),
          { detached: true, timeoutMs: 0 },
        );

        main.mockNextResponse({ type: 'text', text: 'ack from main agent' });
        const notificationTurnEnd = main.untilTurnEnd();

        const info = await background.stop(taskId, 'User initiated stop');
        expect(info?.status).toBe('killed');
        expect(childLoop.snapshot().state).toBe('idle');

        await waitForAssertion(
          () => {
            expect(main.llmCalls.length).toBeGreaterThanOrEqual(1);
          },
          { timeout: 2000 },
        );
        const notified = JSON.stringify(main.llmCalls.at(-1)!.history);
        expect(notified).toContain('task.killed');
        expect(notified).toContain(taskId);
        expect(childLoop.snapshot().state).toBe('idle');

        await notificationTurnEnd;
      } finally {
        await main.dispose();
        await child.dispose();
      }
    });
  });

  describe('resumed notifications', () => {
    let sessionDir: string;
    let ctx: TestAgentContext;
    let background: TaskServiceTestManager;
    let loop: IAgentLoopService;

    beforeEach(async () => {
      sessionDir = await mkdtemp(join(tmpdir(), 'kimi-bg-resume-repro-'));
      const backgroundPersistence = createAgentTaskPersistence(sessionDir);
      await backgroundPersistence.writeTask({
        taskId: 'bash-prev0000',
        kind: 'process',
        command: 'echo previous',
        description: 'previous bash task',
        pid: 12345,
        startedAt: 1_700_000_000,
        endedAt: 1_700_000_005,
        exitCode: 0,
        status: 'completed',
      });
      await backgroundPersistence.appendTaskOutput('bash-prev0000', 'previous bash output');

      await backgroundPersistence.writeTask({
        taskId: 'agent-prev0000',
        kind: 'agent',
        description: 'previous agent task',
        startedAt: 1_700_000_000,
        endedAt: null,
        status: 'running',
      });

      ctx = await openTestAgent(homeDirServices(sessionDir), taskServices());
      background = ctx.get(IAgentTaskService) as TaskServiceTestManager;
      loop = ctx.get(IAgentLoopService);
      const profile = ctx.get(IAgentProfileService);
      profile.update({ activeToolNames: [] });
    });

    afterEach(async () => {
      try {
        await ctx.expectResumeMatches();
      } finally {
        await ctx.dispose();
        await rm(sessionDir, { recursive: true, force: true });
      }
    });

    it('RESUME: previous-session lost tasks surface as one unified reminder (no auto-turn)', async () => {
      const launches: number[] = [];
      const loopHandle = ctx.get(IAgentLoopService);
      const launchSubscription = onCoreTurnLifecycle(
        ctx.get(IEventBus),
        {
          onStarted: (turnId) => {
            launches.push(turnId);
          },
        },
        { fallbackMessage: () => lastUserMessage(loopHandle.rawHistory()) },
      );

      await background.loadFromDisk();
      await background.reconcile();

      expect(background.getTask('agent-prev0000')?.status).toBe('lost');

      await waitForAssertion(() => {
        const flatContext = JSON.stringify(ctx.contextData());
        expect(flatContext).toContain('task_resume_termination');
        expect(flatContext).toContain('<system-reminder>');
        expect(flatContext).toContain('agent-prev0000');
        expect(flatContext).toContain('bash-prev0000');
      });

      expect(launches).toEqual([]);
      expect(ctx.llmCalls.length).toBe(0);
      expect(loop.snapshot().activeTurnId).toBeUndefined();
      launchSubscription.dispose();

      const flatContext = JSON.stringify(ctx.contextData());
      expect(flatContext).toContain('<output-preview');
      expect(flatContext).not.toContain('<output-file');
      expect(flatContext).toContain('previous bash output');
      expect(flatContext).toMatch(/task\.completed/);
      expect(flatContext).not.toMatch(/task\.lost/);
    });
  });
});
