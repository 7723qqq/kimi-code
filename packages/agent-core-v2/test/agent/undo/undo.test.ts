import { afterEach, describe, expect, it, spyOn } from 'bun:test';

import { deferred } from '@moonshot-ai/testkit/fixtures';

import { type IDisposable } from '#/_base/di/lifecycle';
import {
  resetUnexpectedErrorHandler,
  setUnexpectedErrorHandler,
} from '#/_base/errors/unexpectedError';
import { IAgentChangeNotifierService } from '#/agent/changeNotifier/changeNotifier';
import {
  ChangeNotifierSnapshotEvent,
  changeNotifierSnapshotKey,
} from '#/agent/changeNotifier/changeNotifierOps';
import { ContextApplyCompaction } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { isPromptOwnedInjection, isUndoAnchor } from '#/agent/contextMemory/conversationTime';
import { IAgentConversationUndoParticipantRegistry } from '#/agent/contextMemory/conversationUndoParticipants';
import { userPromptSubmitHookPart } from '#/agent/contextMemory/hookParts';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import { IAgentFullCompactionService } from '#/features/compaction/fullCompaction';
import { IAgentLoopService } from '#/agent/loop/loop';
import { turnKey } from '#/agent/loop/turnOps';
import { LOADABLE_TOOLS_VARIANT } from '#/features/toolSelect/dynamicTools';
import { IAgentTaskService, type AgentTask } from '#/features/task/agent/task';
import { taskNotificationDeliveryKey } from '#/features/task/agent/taskService';
import { IAgentConversationUndoService } from '#/agent/undo/undo';
import { ContextUndone } from '#/agent/undo/undoService';
import { AgentStatusUpdated } from '#/features/usage/agent/usageEvents';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { ErrorCodes } from '#/errors';
import { OPERATION_LOG_FLAG_ID } from '#/features/operationLog/flag';
import { IAgentOperationService } from '#/features/operationLog/operationService';
import { IAgentPlanService } from '#/features/plan/plan';
import { planKey } from '#/features/plan/planOps';
import type { TodoItem } from '#/features/todo/todoItem';
import { TodoUpdated, ToolsUpdateStore } from '#/features/todo/todoOps';
import { IAgentTodoService } from '#/features/todo/todoService';
import { APIRequestTooLargeError, APIStatusError } from '#/llm-adapter/contract/errors';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { ISessionMcpHandle } from '#/features/mcp/session/sessionMcpHandle';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { ISessionRunGate } from '#/session/sessionActivity/sessionRunGate';
import type { DurableAgentRuntimeParticipant } from '#/state/eventDispatcher';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { WIRE_PROTOCOL_VERSION } from '#/wire/migration/migration';
import type { WireRecord } from '#/wire/record';
import { IWireService } from '#/wire/wire';

import { stubFlag } from '../../app/flag/stubs';
import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { sessionService } from '../../harness/agent';
import {
  agentService,
  appService,
  createTestAgent,
  openTestAgent,
  execEnvServices,
  telemetryServices,
  InMemoryWireRecordPersistence,
  requesterFromGenerateFn,
  type TestAgentOptions,
  type TestAgentContext,
  type TestAgentServiceOverride,
} from '../../harness';
import { createFakeHostFs } from '../../tools/fixtures/fake-exec';
import { appendContext } from '../contextMemory/stubs';
import { submitPromptTurn } from '../loop/stubs';

describe('AgentConversationUndoService', () => {
  let ctx: TestAgentContext;
  let records: TelemetryRecord[];

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  async function setup(
    options: TestAgentOptions = {},
    overrides: readonly TestAgentServiceOverride[] = [],
  ) {
    records = [];
    ctx = createTestAgent(
      options,
      ...overrides,
      telemetryServices(recordingTelemetry(records)),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    await ctx.open();
    ctx.get(IAgentContextMemoryService);
    await ctx.restorePersisted();
    return ctx;
  }

  it('runs transcript reconciliation after restored messages are persisted', async () => {
    await setup();
    ctx.appendTurnExchange('kept', 'answer');
    ctx.appendTurnExchange('removed', 'answer');
    const participants = ctx.get(IAgentConversationUndoParticipantRegistry);
    const observed: string[] = [];
    let restored = false;
    let persisted = false;
    const wire = ctx.get(IWireService);
    const originalFlush = wire.flush.bind(wire);
    const flush = spyOn(wire, 'flush').mockImplementation(async () => {
      await originalFlush();
      if (restored) persisted = true;
    });
    participants.register({
      id: 'test.transcript',
      phase: 'after-flush',
      reconcileAfterUndo: () => {
        observed.push(persisted ? 'flushed' : 'not flushed');
        return Promise.resolve();
      },
    });
    participants.register({
      id: 'test.notification',
      reconcileAfterUndo: async () => {
        await Promise.resolve();
        ctx.context.append({
          role: 'user',
          content: [{ type: 'text', text: 'restored notification' }],
          toolCalls: [],
          origin: {
            kind: 'task',
            taskId: 'task-1',
            status: 'completed',
            notificationId: 'notification-1',
          },
        });
        restored = true;
      },
    });
    await ctx.get(IAgentConversationUndoService).undo(1);
    expect(observed).toEqual(['flushed']);
    flush.mockRestore();
  });

  it('restores the repository before switching the conversation branch', async () => {
    const order: string[] = [];
    const removedTurnIds: number[] = [];
    const operations = {
      restoreBeforeTurn: (turnId: number) => {
        removedTurnIds.push(turnId);
        order.push('restore');
        return Promise.resolve(undefined);
      },
    } as unknown as IAgentOperationService;
    await setup({}, [
      appService(IFlagService, stubFlag((id) => id === OPERATION_LOG_FLAG_ID)),
      agentService(IAgentOperationService, operations),
    ]);
    ctx.mockNextResponse({ type: 'text', text: 'answer' });
    const { turn } = submitPromptTurn(ctx.get(IAgentLoopService), {
      message: { role: 'user', content: [{ type: 'text', text: 'work' }] },
      meta: { origin: { kind: 'user' } },
    });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });
    if (turn.id === undefined) throw new Error('Expected an engine turn id');
    const wire = ctx.get(IWireService);
    const originalSwitch = wire.switchBranch.bind(wire);
    const switchBranch = spyOn(wire, 'switchBranch').mockImplementation((input) => {
      order.push('switch');
      return originalSwitch(input);
    });

    try {
      await ctx.get(IAgentConversationUndoService).undo(1);
      expect(removedTurnIds).toEqual([turn.id]);
      expect(order).toEqual(['restore', 'switch']);
    } finally {
      switchBranch.mockRestore();
    }
  });

  it('does not switch the conversation branch when repository restoration fails', async () => {
    const failure = new Error('repository restore failed');
    const operations = {
      restoreBeforeTurn: () => Promise.reject(failure),
    } as unknown as IAgentOperationService;
    await setup({}, [
      appService(IFlagService, stubFlag((id) => id === OPERATION_LOG_FLAG_ID)),
      agentService(IAgentOperationService, operations),
    ]);
    ctx.mockNextResponse({ type: 'text', text: 'answer' });
    const { turn } = submitPromptTurn(ctx.get(IAgentLoopService), {
      message: { role: 'user', content: [{ type: 'text', text: 'work' }] },
      meta: { origin: { kind: 'user' } },
    });
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });
    const history = ctx.context.get();

    await expect(ctx.get(IAgentConversationUndoService).undo(1)).rejects.toBe(failure);
    expect(ctx.context.get()).toBe(history);
    expect((await ctx.persistedWireRecords()).some((record) => record.type === 'agent.switched')).toBe(
      false,
    );
  });

  it('exposes availability from context history', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    expect(undo.availability()).toEqual({ maxTurns: 0, stoppedAtCompaction: false });

    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    expect(undo.availability()).toEqual({ maxTurns: 2, stoppedAtCompaction: false });
  });

  it('rejects undo with structured reasons', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);

    await expect(undo.undo(1)).rejects.toMatchObject({
      code: ErrorCodes.SESSION_UNDO_UNAVAILABLE,
      details: { reason: 'empty', requestedCount: 1, undoableCount: 0 },
    });

    ctx.appendTurnExchange('u1', 'a1');
    await expect(undo.undo(2)).rejects.toMatchObject({
      code: ErrorCodes.SESSION_UNDO_UNAVAILABLE,
      details: { reason: 'insufficient', requestedCount: 2, undoableCount: 1 },
    });
  });

  it.each([0, -1, 0.5, Number.MAX_SAFE_INTEGER + 1, Number.POSITIVE_INFINITY, Number.NaN])(
    'rejects invalid undo count %s without mutating history',
    async (count) => {
      await setup();
      ctx.appendTurnExchange('u1', 'a1');
      const history = ctx.context.get();

      await expect(ctx.get(IAgentConversationUndoService).undo(count)).rejects.toMatchObject({
        code: ErrorCodes.REQUEST_INVALID,
        details: { field: 'count' },
      });

      expect(ctx.context.get()).toBe(history);
    },
  );

  it('returns session.busy for an active turn without cancelling it', async () => {
    await setup();
    const loop = ctx.get(IAgentLoopService);
    let started!: () => void;
    let release!: () => void;
    const didStart = new Promise<void>((resolve) => {
      started = resolve;
    });
    const canFinish = new Promise<void>((resolve) => {
      release = resolve;
    });
    const hook = loop.hooks.onWillBeginStep.register(
      'test-invalid-undo',
      async (_hookCtx, next) => {
        started();
        await canFinish;
        await next();
      },
    );
    ctx.mockNextResponse({ type: 'text', text: 'system result' });
    const turn = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'system work' }] },
      meta: { origin: { kind: 'system_trigger', name: 'test' } as PromptOrigin },
    }).turn;
    await didStart;
    const history = ctx.context.get();

    await expect(ctx.get(IAgentConversationUndoService).undo(1)).rejects.toMatchObject({
      code: ErrorCodes.SESSION_BUSY,
      details: { reason: 'loop' },
    });
    expect(turn.signal.aborted).toBe(false);
    expect(loop.snapshot().state).toBe('running');
    expect(ctx.context.get()).toBe(history);

    hook.dispose();
    release();
    await expect(turn.result).resolves.toMatchObject({ type: 'completed' });
  });

  it('returns session.busy for active compaction without cancelling it', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    const history = ctx.context.get();
    const compaction = ctx.get(IAgentFullCompactionService);
    const abortController = new AbortController();
    const original = Object.getOwnPropertyDescriptor(compaction, 'compacting');
    Object.defineProperty(compaction, 'compacting', {
      configurable: true,
      get: () => ({
        abortController,
        promise: new Promise<never>(() => {}),
        trigger: 'manual',
        tokenCount: 2,
        startedAt: Date.now(),
      }),
    });

    try {
      await expect(ctx.get(IAgentConversationUndoService).undo(1)).rejects.toMatchObject({
        code: ErrorCodes.SESSION_BUSY,
        details: { reason: 'compaction' },
      });
      expect(abortController.signal.aborted).toBe(false);
      expect(ctx.context.get()).toBe(history);
    } finally {
      if (original === undefined) {
        Reflect.deleteProperty(compaction, 'compacting');
      } else {
        Object.defineProperty(compaction, 'compacting', original);
      }
    }
  });

  it('refuses to cross a compaction boundary', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    ctx.appendTurnExchange('u1', 'a1');
    ctx.get(IAgentContextMemoryService).applyCompaction({
      summary: 'summary of u1',
      compactedCount: 2,
      tokensBefore: 100,
      tokensAfter: 10,
    });
    ctx.appendTurnExchange('u2', 'a2');

    expect(undo.availability()).toEqual({ maxTurns: 1, stoppedAtCompaction: true });
    await expect(undo.undo(2)).rejects.toMatchObject({
      code: ErrorCodes.SESSION_UNDO_UNAVAILABLE,
      details: { reason: 'compaction_boundary', requestedCount: 2, undoableCount: 1 },
    });

    await undo.undo(1);
    const history = ctx.context.get();
    expect(history.map((m) => m.role)).toEqual(['user', 'user', 'user']);
    expect(history[1]?.origin?.kind).toBe('compaction_summary');
    expect(history[2]?.origin).toEqual({ kind: 'injection', variant: 'compaction_continuation' });
  });

  it('rejects undo across a legacy compaction boundary even when the in-memory precheck allows it', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    await ctx.dispatcher.dispatch(
      new ContextApplyCompaction({ agentId: 'main', summary: 'legacy summary', compactedCount: 2 }),
    );
    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'assistant']);

    await expect(undo.undo(1)).rejects.toMatchObject({
      code: ErrorCodes.SESSION_UNDO_UNAVAILABLE,
      details: { reason: 'compaction_boundary', requestedCount: 1, undoableCount: 0 },
    });
    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'assistant']);
  });

  it('cuts before the anchor that survives a legacy unpaired undo', async () => {
    records = [];
    const prompt = (text: string): WireRecord => ({
      type: 'context.append_message',
      agentId: 'main',
      message: {
        role: 'user',
        content: [{ type: 'text', text }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      time: 1,
    });
    const reply = (text: string): WireRecord => ({
      type: 'context.append_message',
      agentId: 'main',
      message: {
        role: 'assistant',
        content: [{ type: 'text', text }],
        toolCalls: [],
      },
      time: 1,
    });
    const persistence = new InMemoryWireRecordPersistence([
      { type: 'metadata', protocol_version: WIRE_PROTOCOL_VERSION, created_at: 1 },
      prompt('u1'),
      reply('a1'),
      prompt('u2'),
      reply('a2'),
      { type: 'context.undo', agentId: 'main', count: 1, time: 2 },
      prompt('u3'),
      reply('a3'),
    ] as WireRecord[]);
    ctx = await openTestAgent(
      { autoConfigure: false, persistence },
      telemetryServices(recordingTelemetry(records)),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    ctx.get(IAgentContextMemoryService);
    await ctx.restorePersisted();
    expect(
      ctx.context
        .get()
        .map((m) => m.content.map((p) => (p.type === 'text' ? p.text : '')).join('')),
    ).toEqual(['u1', 'a1', 'u3', 'a3']);

    await ctx.get(IAgentConversationUndoService).undo(2);

    expect(ctx.context.get()).toEqual([]);
    const persisted = await ctx.persistedWireRecords();
    const edgeIndex = persisted.findIndex((record) => record.type === 'agent.switched');
    expect(persisted[edgeIndex]).toMatchObject({
      branch: 'b1',
      base: { branch: 'main', line: 1 },
      turns: 2,
      legacyUndoLine: 10,
    });
    expect(persisted[edgeIndex + 1]).toMatchObject({ type: 'context.undo', count: 2 });
    expect(persisted[edgeIndex + 2]).toMatchObject({ type: 'context.undone', turns: 2 });
  });

  it('restores plan mode and its telemetry mirror to their pre-turn value', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    await ctx.get(IAgentPlanService).enter('plan-x', false);
    const restoredModes: boolean[] = [];
    const subscription = ctx.get(IEventBus).subscribe(AgentStatusUpdated, (event) => {
      if (event.planMode !== undefined) restoredModes.push(event.planMode);
    });

    try {
      await undo.undo(1);

      expect(ctx.agentState.get(planKey).active).toBe(false);
      expect(ctx.get(ITelemetryService).getContext().mode).toBe('agent');
      expect(restoredModes).toEqual([false]);
    } finally {
      subscription.dispose();
    }
  });

  it('rolls change-notifier beliefs back with the undone turn', async () => {
    await setup();
    ctx.get(IAgentChangeNotifierService);
    const dispatcher = ctx.get(IEventDispatcher);
    ctx.appendTurnExchange('u1', 'a1');
    await dispatcher.dispatch(
      new ChangeNotifierSnapshotEvent({
        agentId: 'main',
        agentsMdHash: null,
        skillsHash: null,
        subagentNames: ['default'],
      }),
    );
    ctx.appendTurnExchange('u2', 'a2');
    await dispatcher.dispatch(
      new ChangeNotifierSnapshotEvent({
        agentId: 'main',
        agentsMdHash: null,
        skillsHash: null,
        subagentNames: ['default', 'deploy'],
      }),
    );
    expect(ctx.agentState.get(changeNotifierSnapshotKey).subagentNames).toEqual([
      'default',
      'deploy',
    ]);

    await ctx.get(IAgentConversationUndoService).undo(1);

    expect(ctx.agentState.get(changeNotifierSnapshotKey).subagentNames).toEqual(['default']);
  });

  it('resets change-notifier beliefs on context clear', async () => {
    await setup();
    ctx.get(IAgentChangeNotifierService);
    const dispatcher = ctx.get(IEventDispatcher);
    ctx.appendTurnExchange('u1', 'a1');
    await dispatcher.dispatch(
      new ChangeNotifierSnapshotEvent({
        agentId: 'main',
        agentsMdHash: null,
        skillsHash: null,
        subagentNames: ['default'],
      }),
    );
    expect(ctx.agentState.get(changeNotifierSnapshotKey).subagentNames).toEqual(['default']);

    ctx.get(IAgentContextMemoryService).clear();
    await ctx.get(IWireService).flush();

    expect(ctx.agentState.get(changeNotifierSnapshotKey)).toEqual({});
  });

  it('resets change-notifier beliefs on compaction', async () => {
    await setup();
    ctx.get(IAgentChangeNotifierService);
    const dispatcher = ctx.get(IEventDispatcher);
    ctx.appendTurnExchange('u1', 'a1');
    await dispatcher.dispatch(
      new ChangeNotifierSnapshotEvent({
        agentId: 'main',
        agentsMdHash: null,
        skillsHash: null,
        subagentNames: ['default'],
      }),
    );
    expect(ctx.agentState.get(changeNotifierSnapshotKey).subagentNames).toEqual(['default']);

    await dispatcher.dispatch(
      new ContextApplyCompaction({ agentId: 'main', summary: 'summary', compactedCount: 1 }),
    );

    expect(ctx.agentState.get(changeNotifierSnapshotKey)).toEqual({});
  });

  it.each(['degraded', 'stripped'] as const)(
    'restores visible media after undoing the turn that triggered %s recovery',
    async (mode) => {
      const inlineImageUrl = (label: string): string =>
        `data:image/png;base64,${Buffer.concat([
          Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
          Buffer.from(label),
        ]).toString('base64')}`;
      const imageCounts: number[] = [];
      await setup({
        generate: requesterFromGenerateFn((_provider, _system, _tools, history) => {
          const images = history
            .flatMap((message) => message.content)
            .filter((part) => part.type === 'image_url');
          imageCounts.push(images.length);
          if (mode === 'degraded' && images.length > 3) {
            return Promise.reject(new APIRequestTooLargeError(413, 'Request Entity Too Large'));
          }
          if (mode === 'stripped' && images.some((part) => part.imageUrl.url === inlineImageUrl('1-0.png'))) {
            return Promise.reject(new APIStatusError(400, 'unsupported image format', false));
          }
          return Promise.resolve({
            id: 'media-response',
            message: { role: 'assistant', content: [{ type: 'text', text: 'ok' }], toolCalls: [] },
            usage: { inputOther: 1, output: 1, inputCacheRead: 0, inputCacheCreation: 0 },
            finishReason: 'completed',
            rawFinishReason: 'stop',
          });
        }),
      });
      ctx.configure({
        modelCapabilities: {
          image_in: true,
          video_in: false,
          audio_in: false,
          thinking: false,
          tool_use: true,
          max_context_tokens: 128_000,
        },
      });
      const runTurn = async (count: number) => {
        const { turn } = submitPromptTurn(ctx.get(IAgentLoopService), {
          message: {
            role: 'user',
            content: [
              { type: 'text', text: 'describe the images' },
              ...Array.from({ length: count }, (_, index) => ({
                type: 'image_url' as const,
                imageUrl: { url: inlineImageUrl(`${imageCounts.length}-${index}.png`) },
              })),
            ],
          },
          meta: { origin: { kind: 'user' } },
        });
        await expect(turn.result).resolves.toMatchObject({ type: 'completed' });
        return turn.id;
      };
      const revision = ctx.context.prefixRevision();
      const originalCount = mode === 'degraded' ? 3 : 1;
      const recoveredCount = mode === 'degraded' ? 2 : 0;
      expect(await runTurn(originalCount)).toBe(0);
      expect(await runTurn(1)).toBe(1);
      expect(imageCounts).toEqual([originalCount, originalCount + 1, recoveredCount]);
      expect(ctx.context.prefixRevision()).toBe(revision);

      await ctx.get(IAgentConversationUndoService).undo(1);
      expect(await runTurn(0)).toBe(2);

      expect(imageCounts).toEqual([originalCount, originalCount + 1, recoveredCount, originalCount]);
      expect(ctx.context.prefixRevision()).toBeGreaterThan(revision);
    },
  );

  it('keeps machine and wire turn ids aligned across undo, a continued turn, and a restart', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);

    const runTurn = async (target: TestAgentContext, text: string): Promise<number | undefined> => {
      target.mockNextResponse({ type: 'text', text: `answer to ${text}` });
      const { turn } = submitPromptTurn(target.get(IAgentLoopService), {
        message: { role: 'user', content: [{ type: 'text', text }] },
        meta: { origin: { kind: 'user' } },
      });
      await expect(turn.result).resolves.toMatchObject({ type: 'completed' });
      return turn.id;
    };

    await runTurn(ctx, 'u1');
    await runTurn(ctx, 'u2');
    expect(ctx.agentState.get(turnKey).nextTurnId).toBe(2);

    await undo.undo(1);

    expect(ctx.agentState.get(turnKey).nextTurnId).toBe(2);

    await expect(runTurn(ctx, 'u3')).resolves.toBe(2);

    const persisted = await ctx.persistedWireRecords();
    expect(
      persisted.filter((record) => record.type === 'turn.prompt').map((record) => record['turnId']),
    ).toEqual([0, 1, 2]);

    const resumed = await openTestAgent(
      { autoConfigure: false, persistence: new InMemoryWireRecordPersistence(persisted) },
      telemetryServices(recordingTelemetry(records)),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    try {
      resumed.get(IAgentContextMemoryService);
      await resumed.restorePersisted();
      expect(resumed.agentState.get(turnKey).nextTurnId).toBe(3);
      await expect(runTurn(resumed, 'u4')).resolves.toBe(3);
      const repersisted = await resumed.persistedWireRecords();
      expect(
        repersisted
          .filter((record) => record.type === 'turn.prompt')
          .map((record) => record['turnId']),
      ).toEqual([0, 1, 2, 3]);
    } finally {
      await resumed.dispose();
    }
  });

  it('reports the removed turn id only when context anchors were opened by engine turns', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    const loop = ctx.get(IAgentLoopService);

    ctx.mockNextResponse({ type: 'text', text: 'a1' });
    const userTurn = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'u1' }] },
      meta: { origin: { kind: 'user' } },
    }).turn;
    await expect(userTurn.result).resolves.toMatchObject({ type: 'completed' });

    ctx.mockNextResponse({ type: 'text', text: 'cron done' });
    const cronTurn = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'cron work' }] },
      meta: {
        origin: {
          kind: 'cron_job',
          jobId: 'j1',
          cron: '0 9 * * *',
          recurring: true,
          coalescedCount: 0,
          stale: false,
        } as PromptOrigin,
      },
    }).turn;
    await expect(cronTurn.result).resolves.toMatchObject({ type: 'completed' });

    let fromTurnId: number | undefined;
    const subscription = ctx.get(IEventBus).subscribe(ContextUndone, (event) => {
      fromTurnId = event.fromTurnId;
    });
    try {
      await undo.undo(1);
      expect(fromTurnId).toBe(userTurn.id);
      expect(ctx.agentState.get(turnKey).anchorTurnIds).toEqual([]);
      expect(
        ctx.context.get().filter(
          (message) =>
            message.origin?.kind !== 'injection' ||
            message.origin.variant !== LOADABLE_TOOLS_VARIANT,
        ),
      ).toHaveLength(0);
    } finally {
      subscription.dispose();
    }

    ctx.get(IAgentContextMemoryService).append(
      {
        role: 'user',
        content: [{ type: 'text', text: 'u2' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'a2' }],
        toolCalls: [],
      },
    );

    let absentTurnId: number | undefined = Number.NaN;
    const second = ctx.get(IEventBus).subscribe(ContextUndone, (event) => {
      absentTurnId = event.fromTurnId;
    });
    try {
      await undo.undo(1);
      expect(absentTurnId).toBeUndefined();
    } finally {
      second.dispose();
    }
  });

  it('flushes state reconciliation before publishing undo', async () => {
    await setup();
    const wire = ctx.get(IWireService);
    const order: string[] = [];
    const originalFlush = wire.flush.bind(wire);
    const flush = spyOn(wire, 'flush');
    flush.mockImplementation(async () => {
      order.push('flush');
      await originalFlush();
    });
    const participants = ctx.get(IAgentConversationUndoParticipantRegistry);
    participants.register({
      id: 'test.state',
      reconcileAfterUndo: () => {
        order.push('state');
        return Promise.resolve();
      },
    });
    const subscription = ctx.get(IEventBus).subscribe(ContextUndone, () => {
      order.push('context.undone');
    });
    ctx.appendTurnExchange('u1', 'a1');

    try {
      await ctx.get(IAgentConversationUndoService).undo(1);

      expect(order).toEqual(['flush', 'flush', 'state', 'flush', 'context.undone']);
    } finally {
      subscription.dispose();
      flush.mockRestore();
    }
  });

  it.each<[number, string[]]>([
    [1, []],
    [3, ['state']],
  ])('rejects the undo when wire flush %i fails', async (failureCall, expectedReconciled) => {
    await setup();
    const wire = ctx.get(IWireService);
    const originalFlush = wire.flush.bind(wire);
    let flushCalls = 0;
    const storageError = new Error('storage unavailable');
    const flush = spyOn(wire, 'flush').mockImplementation(async () => {
      flushCalls += 1;
      if (flushCalls === failureCall) throw storageError;
      await originalFlush();
    });
    const originalAppend = wire.appendRecord.bind(wire);
    const appendRecord = spyOn(wire, 'appendRecord');
    if (failureCall === 1) {
      appendRecord.mockImplementation((record, dehydrate) => {
        if (
          record.type === 'agent.switched' ||
          record.type === 'context.undo' ||
          record.type === 'context.undone'
        ) {
          return;
        }
        originalAppend(record, dehydrate);
      });
    }
    const reconciled: string[] = [];
    const participants = ctx.get(IAgentConversationUndoParticipantRegistry);
    participants.register({
      id: 'test.flush-failure-state',
      reconcileAfterUndo: () => {
        reconciled.push('state');
        return Promise.resolve();
      },
    });
    const undone: number[] = [];
    const subscription = ctx.get(IEventBus).subscribe(ContextUndone, ({ turns }) => {
      undone.push(turns);
    });
    ctx.appendTurnExchange('u1', 'a1');

    try {
      await expect(ctx.get(IAgentConversationUndoService).undo(1)).rejects.toBe(storageError);
      if (failureCall === 1) {
        expect(ctx.context.get().map((message) => message.role)).toEqual(['user', 'assistant']);
      } else {
        expect(ctx.context.get()).toEqual([]);
      }
      expect(reconciled).toEqual(expectedReconciled);
      expect(undone).toEqual([]);
      expect(records.filter((record) => record.event === 'conversation_undo')).toEqual([]);
    } finally {
      subscription.dispose();
      appendRecord.mockRestore();
      flush.mockRestore();
    }
  });

  it('serializes concurrent undos through state reconciliation', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    let releaseFirst!: () => void;
    const firstBlocked = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    let markFirstStarted!: () => void;
    const firstStarted = new Promise<void>((resolve) => {
      markFirstStarted = resolve;
    });
    let calls = 0;
    let active = 0;
    let maxActive = 0;
    ctx.get(IAgentConversationUndoParticipantRegistry).register({
      id: 'test.serial-state',
      reconcileAfterUndo: async () => {
        calls += 1;
        active += 1;
        maxActive = Math.max(maxActive, active);
        if (calls === 1) {
          markFirstStarted();
          await firstBlocked;
        }
        active -= 1;
      },
    });

    const first = ctx.get(IAgentConversationUndoService).undo(1);
    await firstStarted;
    const second = ctx.get(IAgentConversationUndoService).undo(1);
    await Promise.resolve();

    expect(calls).toBe(1);
    expect(ctx.context.get().map((message) => message.role)).toEqual(['user', 'assistant']);
    releaseFirst();
    await Promise.all([first, second]);

    expect(calls).toBe(2);
    expect(maxActive).toBe(1);
    expect(ctx.context.get()).toEqual([]);
  });

  it('publishes context.undone and tracks conversation_undo', async () => {
    await setup();
    ctx.get(IAgentConversationUndoService);
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');

    await ctx.rpc.undoHistory({ count: 1 });

    expect(records).toContainEqual({
      event: 'conversation_undo',
      properties: {
        agent_id: 'main',
        count: 1,
        mode: 'agent',
        model: 'mock-model',
        protocol: 'openai',
        provider_type: 'kimi',
      },
    });
    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'assistant']);
  });

  it('reconciles lastPrompt after undo', async () => {
    await setup();
    const metadata = ctx.get(ISessionMetadata);
    await metadata.ready;
    await metadata.update({ lastPrompt: 'u1' });
    ctx.appendTurnExchange('u1', 'a1');

    await ctx.get(IAgentConversationUndoService).undo(1);
    await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: undefined });

    ctx.context.append({
      role: 'user',
      content: [
        userPromptSubmitHookPart(
          '<hook_result hook_event="UserPromptSubmit">\nhook note\n</hook_result>',
        ),
        { type: 'text', text: 'u2' },
      ],
      toolCalls: [],
      origin: { kind: 'user' },
    });
    ctx.appendTurnExchange('u3', 'a3');

    await ctx.get(IAgentConversationUndoService).undo(1);
    await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: 'u2' });
  });

  it('rolls lastPrompt back to the newest consumed prompt and ignores queued prompts after undo', async () => {
    await setup();
    const metadata = ctx.get(ISessionMetadata);
    await metadata.ready;
    appendContext(ctx.get(IAgentLoopService), {
      role: 'user',
      content: [{ type: 'text', text: 'raw u1' }],
      toolCalls: [],
      origin: { kind: 'user', clientMetadata: [{ display_text: 'Save button · Rename it' }] } as PromptOrigin,
    });
    appendContext(ctx.get(IAgentLoopService), {
      role: 'assistant',
      content: [{ type: 'text', text: 'a1' }],
      toolCalls: [],
    });
    ctx.appendTurnExchange('u2', 'a2');
    ctx.appendTurnExchange('u3', 'a3');
    const list = spyOn(ctx.get(IAgentLoopService), 'snapshot').mockReturnValue({
      state: 'idle',
      activeTurnId: undefined,
      activePromptId: undefined,
      queue: [
        {
          role: 'user',
          content: [{ type: 'text', text: 'queued prompt' }],
          attributes: {
            promptId: 'queued',
            origin: { kind: 'user' } as PromptOrigin,
          },
        },
      ],
      notificationCount: 0,
      paused: false,
      hasPendingRequests: true,
      turn: undefined,
      activeRequestId: undefined,
    });

    try {
      await ctx.get(IAgentConversationUndoService).undo(1);
      await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: 'u2' });
      await ctx.get(IAgentConversationUndoService).undo(1);
      await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: 'Save button · Rename it' });
    } finally {
      list.mockRestore();
    }
  });

  it('treats metadata persistence failure as non-fatal after committing undo', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    const metadata = ctx.get(ISessionMetadata);
    await metadata.ready;
    const store = ctx.get(IAtomicDocumentStore);
    const set = store.set.bind(store);
    const update = spyOn(store, 'set').mockImplementation(async (...args: Parameters<typeof store.set>) => {
      if (args[1] === 'state.json') throw new Error('metadata write failed');
      return set(...args);
    });
    const undone: number[] = [];
    const subscription = ctx.get(IEventBus).subscribe(ContextUndone, ({ turns }) => {
      undone.push(turns);
    });

    try {
      await expect(ctx.get(IAgentConversationUndoService).undo(1)).resolves.toBe(1);

      expect(ctx.context.get().map((message) => message.role)).toEqual(['user', 'assistant']);
      expect(undone).toEqual([1]);
      await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: 'u1' });
      expect(records).toContainEqual({
        event: 'conversation_undo',
        properties: {
          agent_id: 'main',
          count: 1,
          mode: 'agent',
          model: 'mock-model',
          protocol: 'openai',
          provider_type: 'kimi',
        },
      });
    } finally {
      subscription.dispose();
      update.mockRestore();
    }
  });

  it('holds an operation lease on the session lock while resetting the engine', async () => {
    await setup();
    const gate = ctx.get(ISessionRunGate);
    const begin = spyOn(gate, 'begin');
    const acquire = spyOn(gate, 'acquire');
    ctx.appendTurnExchange('u1', 'a1');

    await ctx.get(IAgentConversationUndoService).undo(1);

    expect(begin).toHaveBeenCalledTimes(2);
    expect(acquire).toHaveBeenCalledTimes(1);
  });

  it('does not re-deliver wait-reported task notifications after conversation undo', async () => {
    await setup();
    const undo = ctx.get(IAgentConversationUndoService);
    const tasks = ctx.get(IAgentTaskService);
    ctx.appendTurnExchange('u1', 'a1');

    const completingTask = (output: string): AgentTask => ({
      idPrefix: 'test',
      kind: 'process',
      description: 'fake process task',
      start: async (sink) => {
        sink.appendOutput(output);
        await sink.settle({ status: 'completed' });
      },
      toInfo: (base) => ({ ...base, kind: 'process', command: 'echo', pid: 0, exitCode: null }),
    });

    const taskA = tasks.registerTask(completingTask('a\n'));
    const taskB = tasks.registerTask(completingTask('b\n'));
    tasks.markTasksDeliveredViaWait([
      { taskId: taskA, status: 'completed' },
      { taskId: taskB, status: 'completed' },
    ]);
    await tasks.wait(taskA, 1000);
    await tasks.wait(taskB, 1000);

    expect(ctx.context.get().some((message) => message.origin?.kind === 'task')).toBe(false);
    expect(ctx.agentState.get(taskNotificationDeliveryKey)).toHaveLength(2);

    await undo.undo(1);

    const redelivered = ctx.context.get().filter((message) => message.origin?.kind === 'task');
    expect(redelivered).toEqual([]);
    expect(ctx.agentState.get(taskNotificationDeliveryKey)).toHaveLength(2);
  });

  it('registers a participant that late-attaches inside the undo rerun window', async () => {
    await setup();
    const unexpected: unknown[] = [];
    setUnexpectedErrorHandler((error) => unexpected.push(error));
    try {
      const dispatcher = ctx.dispatcher;
      const box: { todos: readonly TodoDraft[] } = { todos: [] };
      const folded: TodoDraft[][] = [];
      const participant: DurableAgentRuntimeParticipant<{ todos: readonly TodoDraft[] }> = {
        id: 'runtime.test.rerun-late',
        events: [ToolsUpdateStore],
        undoable: true,
        transition: (draft, event) => {
          if (event instanceof ToolsUpdateStore && event.key === 'todo') {
            const value = event.value as TodoItem[];
            draft.todos = value;
            folded.push(value);
          }
        },
        getState: () => box,
        commit: (next) => {
          box.todos = next.todos;
        },
      };
      const update = (title: string) =>
        new ToolsUpdateStore({
          agentId: 'main',
          key: 'todo',
          value: [{ title, status: 'pending' }],
        });
      await dispatcher.dispatch(update('kept'));
      ctx.appendTurnExchange('u1', 'a1');
      await dispatcher.dispatch(update('doomed'));

      let lateAttach: IDisposable | undefined;
      let liveDispatch: Promise<void> | undefined;
      const originalRestore = dispatcher.restore.bind(dispatcher);
      const restoreSpy = spyOn(dispatcher, 'restore').mockImplementation(async () => {
        const restored = originalRestore();
        lateAttach = dispatcher.attach(participant);
        liveDispatch = dispatcher.dispatch(update('live'));
        await restored;
      });
      try {
        await ctx.get(IAgentConversationUndoService).undo(1);

        expect(lateAttach).toBeDefined();
        await liveDispatch;
        expect(folded).toEqual([
          [{ title: 'kept', status: 'pending' }],
          [{ title: 'live', status: 'pending' }],
        ]);
        expect(box.todos).toEqual([{ title: 'live', status: 'pending' }]);

        await dispatcher.dispatch(update('after'));
        expect(box.todos).toEqual([{ title: 'after', status: 'pending' }]);
        expect(ctx.get(IAgentTodoService).get()).toEqual([
          { id: 'T1', parentId: null, kind: 'task', title: 'after', status: 'pending' },
        ]);
        expect(
          unexpected.filter((error) => String((error as Error)?.message).includes('late-attached')),
        ).toEqual([]);
      } finally {
        restoreSpy.mockRestore();
      }
    } finally {
      resetUnexpectedErrorHandler();
    }
  });

  it('recovers the undo when the rerun restore fails transiently', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    const wire = ctx.get(IWireService);
    const originalFlush = wire.flush.bind(wire);
    const failure = new Error('transient storage failure');
    let flushCalls = 0;
    const flush = spyOn(wire, 'flush').mockImplementation(async () => {
      flushCalls += 1;
      if (flushCalls === 2) throw failure;
      await originalFlush();
    });

    try {
      await expect(ctx.get(IAgentConversationUndoService).undo(1)).resolves.toBe(1);

      expect(ctx.context.get()).toEqual([]);
      expect(ctx.dispatcher.restorePhase).toBe('ready');
      const persisted = await ctx.persistedWireRecords();
      expect(persisted.filter((record) => record.type === 'agent.switched')).toHaveLength(1);
      expect(records.filter((record) => record.event === 'conversation_undo')).toHaveLength(1);
    } finally {
      flush.mockRestore();
    }
  });

  it('publishes a single todo.updated when undo replays a long todo history', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    const todo = ctx.get(IAgentTodoService);
    const writes: TodoItem[][] = [];
    for (let i = 0; i < 101; i += 1) {
      writes.push([
        { id: 'T1', parentId: null, kind: 'task', title: `write ${i}`, status: 'pending' },
      ]);
    }
    for (const items of writes) await todo.replace(items);
    ctx.appendTurnExchange('u2', 'a2');

    const seen: TodoUpdated[] = [];
    const subscription = ctx.get(IEventBus).subscribe(TodoUpdated, (event) => {
      seen.push(event as unknown as TodoUpdated);
    });
    await ctx.get(IAgentConversationUndoService).undo(1);

    const restored = writes.at(-1)!;
    expect(seen).toHaveLength(1);
    expect(seen[0]?.todos).toEqual(restored);
    expect(todo.get()).toEqual(restored);

    const after: TodoItem[] = [
      { id: 'T1', parentId: null, kind: 'task', title: 'after undo', status: 'done' },
    ];
    await todo.replace(after);
    subscription.dispose();
    expect(todo.get()).toEqual(after);
    expect(seen).toHaveLength(2);
    expect(seen[1]?.todos).toEqual(after);
    expect(seen[1]!.rev).toBeGreaterThan(seen[0]!.rev);
  });

  it('keeps terminal state equivalent across a legacy record-level downgrade round trip, and documents the orphan-edge crash window', async () => {
    records = [];
    const persistence = new InMemoryWireRecordPersistence();
    ctx = await openTestAgent(
      { persistence },
      telemetryServices(recordingTelemetry(records)),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    ctx.get(IAgentContextMemoryService);
    await ctx.restorePersisted();

    ctx.appendTurnExchange('u1', 'a1');
    await ctx.dispatcher.dispatch(
      new ToolsUpdateStore({
        agentId: 'main',
        key: 'todo',
        value: [{ title: 'kept', status: 'pending' }],
      }),
    );
    ctx.appendTurnExchange('u2', 'a2');
    await ctx.dispatcher.dispatch(
      new ToolsUpdateStore({
        agentId: 'main',
        key: 'todo',
        value: [{ title: 'doomed', status: 'pending' }],
      }),
    );
    ctx.get(IWireService).append({
      type: 'human.agent.turn.ended',
      kind: 'event',
      turnId: 0,
      outcome: 'done',
      time: 100,
    });
    await ctx.get(IAgentConversationUndoService).undo(1);

    expect(ctx.context.get().map(messageText)).toEqual(['user:u1', 'assistant:a1']);
    expect(
      ctx
        .get(IAgentTodoService)
        .get()
        .map((item) => item.title),
    ).toEqual(['kept']);
    const afterNew = await ctx.persistedWireRecords();
    const legacyAfterNew = legacyWireFold(afterNew);
    expect(legacyAfterNew.context).toEqual(['user:u1', 'assistant:a1']);
    expect(legacyAfterNew.todo).toEqual(['kept']);
    expect(legacyAfterNew.skippedUnknownTypes).toEqual([
      'human.agent.turn.ended',
      'agent.switched',
    ]);

    persistence.records.push(
      {
        type: 'context.append_message',
        agentId: 'main',
        message: {
          role: 'user',
          content: [{ type: 'text', text: 'u3' }],
          toolCalls: [],
          origin: { kind: 'user' },
        },
        time: 200,
      },
      {
        type: 'context.append_message',
        agentId: 'main',
        message: { role: 'assistant', content: [{ type: 'text', text: 'a3' }], toolCalls: [] },
        time: 201,
      },
      { type: 'context.undo', agentId: 'main', count: 1, time: 202 },
    );
    const finalRecords = [...persistence.records];
    const legacyFinal = legacyWireFold(finalRecords);
    expect(legacyFinal.context).toEqual(['user:u1', 'assistant:a1']);
    expect(legacyFinal.todo).toEqual(['kept']);
    expect(legacyFinal.skippedUnknownTypes).toEqual(['human.agent.turn.ended', 'agent.switched']);

    const reopened = await openTestAgent(
      { autoConfigure: false, persistence: new InMemoryWireRecordPersistence(finalRecords) },
      telemetryServices(recordingTelemetry([])),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    try {
      reopened.get(IAgentContextMemoryService);
      await reopened.restorePersisted();
      expect(reopened.context.get().map(messageText)).toEqual(legacyFinal.context);
      expect(
        reopened
          .get(IAgentTodoService)
          .get()
          .map((item) => item.title),
      ).toEqual(legacyFinal.todo);
    } finally {
      await reopened.dispose();
    }
    await ctx.dispose();

    const orphanRecords: WireRecord[] = [
      { type: 'metadata', protocol_version: WIRE_PROTOCOL_VERSION, created_at: 1 },
      {
        type: 'context.append_message',
        agentId: 'main',
        message: {
          role: 'user',
          content: [{ type: 'text', text: 'u1' }],
          toolCalls: [],
          origin: { kind: 'user' },
        },
        time: 1,
      },
      {
        type: 'context.append_message',
        agentId: 'main',
        message: { role: 'assistant', content: [{ type: 'text', text: 'a1' }], toolCalls: [] },
        time: 2,
      },
      {
        type: 'context.append_message',
        agentId: 'main',
        message: {
          role: 'user',
          content: [{ type: 'text', text: 'u2' }],
          toolCalls: [],
          origin: { kind: 'user' },
        },
        time: 3,
      },
      {
        type: 'context.append_message',
        agentId: 'main',
        message: { role: 'assistant', content: [{ type: 'text', text: 'a2' }], toolCalls: [] },
        time: 4,
      },
      {
        type: 'agent.switched',
        agentId: 'main',
        branch: 'b1',
        reason: 'undo',
        base: { branch: 'main', line: 3 },
        turns: 1,
        legacyUndoLine: 7,
        time: 5,
      },
    ];
    const legacyOrphan = legacyWireFold(orphanRecords);
    expect(legacyOrphan.context).toEqual(['user:u1', 'assistant:a1', 'user:u2', 'assistant:a2']);
    expect(legacyOrphan.skippedUnknownTypes).toEqual(['agent.switched']);

    ctx = await openTestAgent(
      { autoConfigure: false, persistence: new InMemoryWireRecordPersistence(orphanRecords) },
      telemetryServices(recordingTelemetry([])),
      execEnvServices({ hostFs: createFakeHostFs({ mkdir: async () => {} }) }),
    );
    ctx.get(IAgentContextMemoryService);
    await ctx.restorePersisted();
    expect(ctx.context.get().map(messageText)).toEqual(['user:u1', 'assistant:a1']);
  });

  it('recovers undo after a restore that failed twice', async () => {
    await setup();
    ctx.appendTurnExchange('u1', 'a1');
    ctx.appendTurnExchange('u2', 'a2');
    const undo = ctx.get(IAgentConversationUndoService);
    const dispatcher = ctx.get(IEventDispatcher);

    (dispatcher as unknown as { restorePhase: string }).restorePhase = 'failed';

    const removed = await undo.undo(1);
    expect(removed).toBe(1);
    expect(dispatcher.restorePhase).toBe('ready');
  });
});

function messageText(message: ContextMessage): string {
  return `${message.role}:${message.content
    .map((part) => (part.type === 'text' ? part.text : ''))
    .join('')}`;
}

type TodoDraft = Pick<TodoItem, 'title' | 'status'>;

function legacyWireFold(records: readonly WireRecord[]): {
  context: string[];
  todo: string[];
  skippedUnknownTypes: string[];
} {
  const transcript: ContextMessage[] = [];
  const todoCheckpoints: string[][] = [];
  let todo: string[] = [];
  const skippedUnknownTypes: string[] = [];
  let clearFloor = 0;
  const applyUndo = (count: number): void => {
    let removedUserCount = 0;
    for (let i = transcript.length - 1; i >= clearFloor; i--) {
      const message = transcript[i]!;
      if (message.origin?.kind === 'injection') continue;
      if (message.origin?.kind === 'compaction_summary') break;
      transcript.splice(i, 1);
      if (!isUndoAnchor(message)) continue;
      removedUserCount++;
      while (i > clearFloor && isPromptOwnedInjection(transcript[i - 1]!, message)) {
        transcript.splice(i - 1, 1);
        i--;
      }
      if (removedUserCount >= count) break;
    }
    const targetIndex = todoCheckpoints.length - count;
    const target = todoCheckpoints[targetIndex];
    if (target === undefined) return;
    todo = [...target];
    todoCheckpoints.length = targetIndex;
  };
  for (const record of records) {
    switch (record.type) {
      case 'metadata':
        break;
      case 'context.append_message': {
        const message = record['message'] as ContextMessage;
        transcript.push(message);
        if (isUndoAnchor(message)) todoCheckpoints.push([...todo]);
        break;
      }
      case 'context.undo': {
        const count = record['count'];
        if (typeof count === 'number') applyUndo(count);
        break;
      }
      case 'context.clear':
        clearFloor = transcript.length;
        todoCheckpoints.length = 0;
        break;
      case 'tools.update_store': {
        if (record['key'] === 'todo') {
          todo = (record['value'] as { title: string }[]).map((item) => item.title);
        }
        break;
      }
      case 'context.undone':
        break;
      default:
        if (record.type.startsWith('agent.') || record.type.startsWith('human.')) {
          skippedUnknownTypes.push(record.type);
        }
        break;
    }
  }
  return {
    context: transcript.slice(clearFloor).map(messageText),
    todo,
    skippedUnknownTypes,
  };
}


describe('AgentLoopService disposing hold guard', () => {
  it('rejects undo and manual compaction once loop close begins during startup', async () => {
    const mcpReady = deferred();
    const ctx = createTestAgent(
      sessionService(ISessionMcpHandle, {
        _serviceBrand: undefined,
        ready: mcpReady.promise,
        connectionManager: new McpConnectionManager(),
      }),
    );
    await ctx.restorePersisted(false);
    const loop = ctx.get(IAgentLoopService);
    ctx.appendTurnExchange('kept', 'answer');
    const starting = loop.ready();
    const closing = loop.close();
    try {
      expect(() => loop.tryAcquireHold('quiescence')).toThrow(/disposed/i);
      let undoError: unknown;
      try {
        await ctx.get(IAgentConversationUndoService).undo(1);
      } catch (error) {
        undoError = error;
      }
      expect(String(undoError)).toMatch(/disposed/i);
      expect(() => ctx.get(IAgentFullCompactionService).begin({ source: 'manual' })).toThrow(/disposed/i);
      expect(ctx.llmCalls).toHaveLength(0);
    } finally {
      mcpReady.resolve();
      await starting.catch(() => undefined);
      await closing;
      await ctx.dispose();
    }
  });
});
