import { CRASHED, STEERED } from '@moonshot-ai/core/loop/index';
import type { LlmResolveControl } from '@moonshot-ai/core/llm/policy/resolver';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import { describe, expect, it } from 'bun:test';

import type { IDisposable } from '#/_base/di/lifecycle';
import type { IEventBus } from '#/app/event/eventBus';
import {
  event2FromRecord,
  type Event2,
  type Event2Class,
  type SerializedEvent2,
} from '#/app/event/event2';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import {
  RequestMetadataTracker,
  createRequestMetadataResolver,
  requestMetadataHeaders,
} from '#/agent/loop/requestMetadata';
import { TurnEnded, TurnPrompt } from '#/agent/loop/turnOps';
import { makeAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import type { AgentLLMRequestSource } from '#/features/usage/agent/usage';
import type {
  DurableAgentRuntimeParticipant,
  IEventDispatcher,
  RestorePhase,
} from '#/state/eventDispatcher';
import type { FoldContext } from '#/state/state';

import { ContextApplyCompaction, ContextClear } from '#/agent/contextMemory/contextEvents';

const REPLAY_CLASSES: readonly Event2Class[] = [TurnPrompt, TurnEnded, ContextApplyCompaction, ContextClear];
const TURN_SOURCE: AgentLLMRequestSource = { type: 'turn', turnId: 0, step: 1 };
const COMPACT_SOURCE: AgentLLMRequestSource = { type: 'operation', requestKind: 'full_compaction' };

class FakeBus {
  private readonly handlers = new Set<(event: Event2) => void>();
  readonly bus: IEventBus = {
    _serviceBrand: undefined,
    publish: (event: Event2) => {
      for (const handler of [...this.handlers]) handler(event);
    },
    subscribe: (cls: Event2Class, handler: (event: Event2) => void): IDisposable => {
      const wrapped = (event: Event2): void => {
        if (event.type === cls.type) handler(event);
      };
      this.handlers.add(wrapped);
      return { dispose: () => this.handlers.delete(wrapped) };
    },
  } as unknown as IEventBus;

  emit(event: CoreLoopEvent['event']): void {
    this.bus.publish(new CoreLoopEvent({ agentId: 'main', event }));
  }

  listenerCount(): number {
    return this.handlers.size;
  }
}

function turnPrompt(turnId: number): TurnPrompt {
  return new TurnPrompt({
    agentId: 'main',
    input: [{ type: 'text', text: 'hi' }],
    origin: { kind: 'user' },
    promptId: `p-${turnId}`,
    turnId,
    trigger: 'normal',
  });
}

class DispatcherStub implements IEventDispatcher {
  declare readonly _serviceBrand: undefined;
  restorePhase: RestorePhase = 'new';
  private participant: DurableAgentRuntimeParticipant | undefined;
  readonly persisted: SerializedEvent2[] = [];

  attach(participant: DurableAgentRuntimeParticipant): IDisposable {
    this.participant = participant;
    if (this.restorePhase === 'ready') this.replayRecords(this.persisted);
    return {
      dispose: () => {
        if (this.participant === participant) this.participant = undefined;
      },
    };
  }

  afterRestore(): IDisposable {
    return { dispose: () => {} };
  }

  onDidCommit(): IDisposable {
    return { dispose: () => {} };
  }

  onDidDispatch(): IDisposable {
    return { dispose: () => {} };
  }

  async dispatch(event: Event2): Promise<void> {
    this.apply(event, false);
    if (REPLAY_CLASSES.includes(event.constructor as Event2Class)) {
      this.persisted.push(event.serialize());
    }
  }

  async restore(): Promise<void> {
    this.replayRecords(this.persisted);
    this.restorePhase = 'ready';
  }

  async whenRestored(): Promise<void> {}

  async flush(): Promise<void> {}

  replayRecords(records: readonly SerializedEvent2[]): void {
    if (this.participant === undefined) return;
    for (const record of records) {
      const cls = REPLAY_CLASSES.find((entry) => entry.type === record.type);
      if (cls === undefined) continue;
      const event = event2FromRecord(cls, record);
      if (event !== undefined) this.apply(event, true);
    }
  }

  private apply(event: Event2, silent: boolean): void {
    const participant = this.participant;
    if (participant === undefined) return;
    if (!participant.events.includes(event.constructor as Event2Class)) return;
    const ctx: FoldContext = {
      silent,
      checkpoint: () => {},
      clearCheckpoints: () => {},
      undoToCheckpoint: () => {},
      emit: () => {},
    };
    const next = participant.transition(participant.getState(), event, ctx);
    if (next !== undefined && next !== participant.getState()) participant.commit(next);
  }
}

function createTracker(dispatcher: IEventDispatcher, bus: IEventBus): RequestMetadataTracker {
  return new RequestMetadataTracker(
    makeAgentScopeContext({ agentId: 'main', agentScope: 'session-a/main' }),
    dispatcher,
    bus,
    'interactive',
  );
}

describe('request metadata session mode', () => {
  it('opts in only Responses turns, and advances the window on commit and replay', async () => {
    const dispatcher = new DispatcherStub();
    const tracker = createTracker(dispatcher, new FakeBus().bus);
    const resolver = createRequestMetadataResolver(tracker, () => false);
    const request = {
      protocol: { name: 'openai_responses' },
      attributes: { kind: 'compaction', compactionMetadata: true, logFields: { compactionSource: 'manual' } },
      endpoint: { headers: { 'x-existing': 'keep' } },
    } as unknown as LlmRequest;
    const ctl = { signal: new AbortController().signal, report: () => {}, appliedRecoveries: [] };
    const before = await resolver.resolve(request, ctl);
    expect(before.endpoint?.headers?.['x-existing']).toBe('keep');
    expect(JSON.parse(String(before.endpoint?.headers?.['x-codex-turn-metadata']))).toMatchObject({
      originator: 'kimi-code', request_kind: 'compaction', window_number: 0,
      compaction: { trigger: 'manual' },
    });
    const disabled = { ...request, attributes: { kind: 'loop' } };
    expect(await resolver.resolve(disabled, ctl)).toBe(disabled);
    await dispatcher.dispatch(new ContextApplyCompaction({ agentId: 'main', compactedCount: 2, summary: 'ok' }));
    await dispatcher.dispatch(turnPrompt(1));
    const loop = { ...request, attributes: { kind: 'loop', compactionMetadata: true } };
    const after = await resolver.resolve(loop, ctl);
    expect(after.endpoint?.headers?.['x-codex-window-id']).not.toBe(before.endpoint?.headers?.['x-codex-window-id']);
    const restored = new DispatcherStub();
    restored.persisted.push(...dispatcher.persisted);
    const replay = createTracker(restored, new FakeBus().bus);
    await restored.restore();
    expect(replay.windowHeaders(loop)).toEqual(tracker.windowHeaders(loop));
    await dispatcher.dispatch(new ContextClear({ agentId: 'main' }));
    expect(tracker.windowHeaders(loop)).not.toEqual(replay.windowHeaders(loop));
    tracker.dispose();
    replay.dispose();
  });

  for (const sessionMode of ['interactive', 'non_interactive'] as const) {
    it(`reports session_mode=${sessionMode}`, () => {
      const tracker = new RequestMetadataTracker(
        makeAgentScopeContext({ agentId: 'main', agentScope: '' }),
        new DispatcherStub(),
        new FakeBus().bus,
        sessionMode,
      );
      const metadata = tracker.resolve(undefined);

      expect(metadata.sessionMode).toBe(sessionMode);
      const header = String(requestMetadataHeaders(metadata)['X-Msh-Client-Metadata']);
      expect((JSON.parse(header) as { session_mode: string }).session_mode).toBe(sessionMode);
      tracker.dispose();
    });
  }
});

describe('RequestMetadataTracker stepReason', () => {
  it('flips to tool_results only on completed core steps, ignoring retries, crash settling, steer, and aborts', async () => {
    const dispatcher = new DispatcherStub();
    const events = new FakeBus();
    const tracker = createTracker(dispatcher, events.bus);
    await dispatcher.dispatch(turnPrompt(0));
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue', cause: { by: 'test-handler', reason: 'retry' } } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue', cause: CRASHED } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'done', cause: STEERED } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'failed', error: new Error('400') } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'aborted' } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 1, step: 1, outcome: { type: 'continue' } });
    expect(tracker.resolve(TURN_SOURCE).stepReason).toBe('turn_start');

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue' } });
    expect(tracker.resolve({ type: 'turn', turnId: 0, step: 2 }).stepReason).toBe('tool_results');

    events.emit({ type: 'step.ended', turnId: 0, step: 2, outcome: { type: 'continue', cause: { by: 'test-handler', reason: 'retry' } } });
    expect(tracker.resolve({ type: 'turn', turnId: 0, step: 2 }).stepReason).toBe('tool_results');

    expect(tracker.resolve(COMPACT_SOURCE).stepReason).toBe('compact');

    await dispatcher.dispatch(new TurnEnded({ agentId: 'main', turnId: 0, reason: 'completed' }));
    expect(tracker.resolve({ type: 'turn', turnId: 0, step: 3 }).stepReason).toBeUndefined();

    await dispatcher.dispatch(turnPrompt(1));
    expect(tracker.resolve({ type: 'turn', turnId: 1, step: 1 }).stepReason).toBe('turn_start');

    tracker.dispose();
    expect(events.listenerCount()).toBe(0);
  });

  it('stamps X-Msh-Client-Metadata with tool_results after the first step ends', async () => {
    const dispatcher = new DispatcherStub();
    const events = new FakeBus();
    const tracker = createTracker(dispatcher, events.bus);
    const resolver = createRequestMetadataResolver(tracker, () => true);
    const request = {
      content: { messages: [] },
      attributes: { kind: 'loop', turnId: 0, step: 1 },
      endpoint: { url: 'https://127.0.0.1:9/v1', headers: { 'X-Existing': '1' } },
    } as unknown as LlmRequest;
    const ctl: LlmResolveControl = {
      signal: new AbortController().signal,
      report: () => {},
      appliedRecoveries: [],
    };

    await dispatcher.dispatch(turnPrompt(0));
    const first = await resolver.resolve(request, ctl);
    expect(first.endpoint?.headers?.['X-Existing']).toBe('1');
    expect(JSON.parse(first.endpoint?.headers?.['X-Msh-Client-Metadata'] ?? '{}')).toMatchObject({
      step_reason: 'turn_start',
    });

    events.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue' } });
    const second = await resolver.resolve({
      ...request,
      attributes: { kind: 'loop', turnId: 0, step: 2 },
    }, ctl);
    expect(JSON.parse(second.endpoint?.headers?.['X-Msh-Client-Metadata'] ?? '{}')).toMatchObject({
      step_reason: 'tool_results',
    });
  });

  it('resets stepReason to turn_start on wire replay of an unfinished turn and tracks subsequent live steps', async () => {
    const live = new DispatcherStub();
    const liveEvents = new FakeBus();
    createTracker(live, liveEvents.bus);
    await live.dispatch(turnPrompt(0));
    liveEvents.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue' } });

    const restored = new DispatcherStub();
    restored.persisted.push(...live.persisted);
    await restored.restore();
    const restoredEvents = new FakeBus();
    const restoredTracker = createTracker(restored, restoredEvents.bus);
    await restoredTracker.ready;
    expect(restoredTracker.resolve({ type: 'turn', turnId: 0, step: 2 }).stepReason).toBe('turn_start');
    expect(restoredTracker.resolve(COMPACT_SOURCE).stepReason).toBe('compact');

    restoredEvents.emit({ type: 'step.ended', turnId: 0, step: 1, outcome: { type: 'continue', cause: CRASHED } });
    expect(restoredTracker.resolve({ type: 'turn', turnId: 0, step: 2 }).stepReason).toBe('turn_start');

    restoredEvents.emit({ type: 'step.ended', turnId: 0, step: 2, outcome: { type: 'continue' } });
    expect(restoredTracker.resolve({ type: 'turn', turnId: 0, step: 3 }).stepReason).toBe('tool_results');

    const late = new DispatcherStub();
    late.restorePhase = 'ready';
    late.persisted.push(...live.persisted);
    const lateTracker = createTracker(late, new FakeBus().bus);
    await lateTracker.ready;
    expect(lateTracker.resolve({ type: 'turn', turnId: 0, step: 2 }).stepReason).toBe('turn_start');
  });
});
