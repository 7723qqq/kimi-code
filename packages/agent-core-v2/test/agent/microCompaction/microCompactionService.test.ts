import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'pathe';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore, toDisposable } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import {
  ContextApplyCompaction,
  ContextClear,
  ContextSpliced,
} from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { type ContextMessage } from '#/agent/contextMemory/types';
import {
  IAgentMicroCompactionService,
  type MicroCompactionConfig,
} from '#/agent/microCompaction/microCompaction';
import {
  microCompactionKey,
  MicroCompactionApplied,
} from '#/agent/microCompaction/microCompactionOps';
import { AgentMicroCompactionService } from '#/agent/microCompaction/microCompactionService';
import { createStructureResolver } from '@moonshot-ai/core/llm/policy/structure';
import type { Message as CoreMessage } from '@moonshot-ai/core/llm/message';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import type { Event2 } from '#/app/event/event2';
import { type Event2Class } from '#/app/event/event2';
import type { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { OrderedHookSlot } from '#/hooks';
import { IHostClock } from '#/os/interface/hostClock';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';
import type { IEventDispatcher } from '#/state/eventDispatcher';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import { type WireRecord } from '#/wire/record';
import type { IWireService } from '#/wire/wire';

import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { stubLog } from '../../_base/log/stubs';
import { recordingWireLog, registerTestAgentWire, registerTestEventDispatcher } from '../../wire/stubs';

const DEFAULT_MARKER = '[Old tool result content cleared]';

function userMessage(text: string): ContextMessage {
  return { role: 'user', content: [{ type: 'text', text }], toolCalls: [] };
}

function toolMessage(text: string, toolCallId = 'call_1'): ContextMessage {
  return { role: 'tool', content: [{ type: 'text', text }], toolCalls: [], toolCallId };
}

function toolExchange(index: number, output: string): ContextMessage[] {
  const i = String(index);
  const toolCallId = `call_${i}`;
  return [
    userMessage(`lookup ${i}`),
    {
      role: 'assistant',
      content: [{ type: 'text', text: `calling Lookup ${i}` }],
      toolCalls: [
        { type: 'function', id: toolCallId, name: 'Lookup', arguments: `{"query":"item-${i}"}` },
      ],
    },
    toolMessage(output, toolCallId),
  ];
}

function textOf(message: ContextMessage | undefined): string {
  return message?.content.map((part) => (part.type === 'text' ? part.text : '')).join('') ?? '';
}

function hasMarker(messages: readonly ContextMessage[]): boolean {
  return messages.some((message) => textOf(message) === DEFAULT_MARKER);
}

function toolTexts(messages: readonly ContextMessage[]): string[] {
  return messages.filter((message) => message.role === 'tool').map((message) => textOf(message));
}

interface UnitHarness {
  readonly svc: IAgentMicroCompactionService;
  readonly wire: IWireService;
  readonly dispatcher: IEventDispatcher;
  readonly agentState: IAgentStateService;
  readonly records: WireRecord[];
  readonly telemetryRecords: TelemetryRecord[];
  readonly hooks: IAgentLoopService['hooks'];
  readonly splice: (start: number, deleteCount: number) => void;
}

let flagEnabled = true;
let history: ContextMessage[];
let nowMs = 0;
let contextTokens = 0;
let maxContextTokens = 1000;

function createUnit(
  disposables: DisposableStore,
  config: Partial<MicroCompactionConfig> = {},
): UnitHarness {
  const ix = disposables.add(new TestInstantiationService());
  const records: WireRecord[] = [];
  const telemetryRecords: TelemetryRecord[] = [];
  const listeners = new Set<(event: Event2<any>) => void>();
  const eventBus: IEventBus = {
    _serviceBrand: undefined,
    publish: (event) => {
      for (const listener of listeners) listener(event);
    },
    subscribe: ((typeOrHandler: unknown, handler?: unknown) => {
      if (typeof typeOrHandler === 'function' && typeOrHandler.prototype !== undefined) {
        const cls = typeOrHandler as Event2Class<any, any>;
        const onEvent = handler as (event: Event2<any>) => void;
        const wrapper = (event: Event2<any>): void => {
          if (event instanceof cls) onEvent(event);
        };
        listeners.add(wrapper);
        return toDisposable(() => listeners.delete(wrapper));
      }
      const onEvent = typeOrHandler as (event: Event2<any>) => void;
      listeners.add(onEvent);
      return toDisposable(() => listeners.delete(onEvent));
    }) as IEventBus['subscribe'],
  };

  ix.stub(IFlagService, { enabled: () => flagEnabled });
  ix.stub(ILogService, stubLog());
  ix.stub(IAgentContextMemoryService, { get: () => history });
  ix.stub(ITelemetryService, recordingTelemetry(telemetryRecords));
  ix.stub(IAgentScopeContext, {
    _serviceBrand: undefined,
    agentId: 'test-agent',
    agentContext: { agentId: 'test-agent', generation: 0 },
    scope: () => 'agents/test-agent',
  } as never);
  ix.stub(ISessionTokenCountingService, { get: () => ({ size: contextTokens }) } as never);
  ix.stub(IAgentProfileService, {
    data: () => ({
      modelCapabilities: { max_input_tokens: maxContextTokens },
      thinkingLevel: 'medium',
    }),
    getModelWireName: () => 'kimi-test',
  } as never);
  const hooks = {
    onWillBeginStep: new OrderedHookSlot<never>(),
    onDidFinishStep: new OrderedHookSlot<never>(),
    onBeforeSubmitPrompt: new OrderedHookSlot<never>(),
  };
  ix.stub(IAgentLoopService, { hooks } as never);
  ix.stub(IHostClock, { now: () => new Date(nowMs) } as never);
  const wire = registerTestAgentWire(ix, 'wire/micro-compaction', {
    log: recordingWireLog(records),
    eventBus,
  });
  const dispatcher = registerTestEventDispatcher(ix);
  const agentState = ix.get(IAgentStateService);
  ix.set(IAgentMicroCompactionService, new SyncDescriptor(AgentMicroCompactionService));
  const svc = ix.get(IAgentMicroCompactionService);
  if (Object.keys(config).length > 0) {
    svc.setConfig(config);
  }
  return {
    svc,
    wire,
    dispatcher,
    agentState,
    records,
    telemetryRecords,
    hooks: hooks as unknown as IAgentLoopService['hooks'],
    splice: (start, deleteCount) =>
      void dispatcher.dispatch(
        new ContextSpliced({ agentId: 'test-agent', start, deleteCount, messages: [] }),
      ),
  };
}

describe('AgentMicroCompactionService', () => {
  let disposables: DisposableStore;

  beforeEach(() => {
    disposables = new DisposableStore();
    flagEnabled = true;
    history = [];
    nowMs = 0;
    contextTokens = 0;
    maxContextTokens = 1000;
  });

  afterEach(() => {
    disposables.dispose();
  });

  it('leaves messages untouched and claims nothing when no cutoff was applied', () => {
    const { svc, records, telemetryRecords } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'));

    expect(svc.compact(history)).toBe(history);
    expect(records.some((record) => record.type === 'micro_compaction.apply')).toBe(false);
    expect(
      telemetryRecords.filter((record) => record.event === 'micro_compaction_finished'),
    ).toEqual([]);
  });

  it('truncates old tool results below an applied cutoff', () => {
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 4,
      minContentTokens: 1,
    });
    history.push(
      ...toolExchange(1, 'old result one'),
      ...toolExchange(2, 'middle result two'),
      ...toolExchange(3, 'recent result three'),
    );

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    const messages = svc.compact(history);
    expect(messages).toHaveLength(9);
    expect(textOf(messages[2])).toBe(DEFAULT_MARKER);
    expect(textOf(messages[5])).toBe('middle result two');
    expect(textOf(messages[8])).toBe('recent result three');
    expect(textOf(history[2])).toBe('old result one');
  });

  it('skips tool results below minContentTokens and truncates at the boundary', () => {
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 100,
    });
    history.push(...toolExchange(1, 'ok'), ...toolExchange(2, 'x'.repeat(400)));

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: history.length }));
    expect(toolTexts(svc.compact(history))).toEqual(['ok', DEFAULT_MARKER]);
  });

  it('skips non-tool messages and tool-shaped messages without a toolCallId', () => {
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'), {
      role: 'tool',
      content: [{ type: 'text', text: 'orphan tool-like output' }],
      toolCalls: [],
    });

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: history.length }));
    expect(toolTexts(svc.compact(history))).toEqual([DEFAULT_MARKER, 'orphan tool-like output']);
  });

  it('resets the cutoff to zero and only ever shrinks it', () => {
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(
      ...toolExchange(1, 'result one'),
      ...toolExchange(2, 'result two'),
      ...toolExchange(3, 'result three'),
    );

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 7 }));
    expect(toolTexts(svc.compact(history))).toEqual([
      DEFAULT_MARKER,
      DEFAULT_MARKER,
      'result three',
    ]);

    svc.reset();
    expect(hasMarker(svc.compact(history))).toBe(false);

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 7 }));
    svc.reset(5);
    expect(toolTexts(svc.compact(history))).toEqual([DEFAULT_MARKER, 'result two', 'result three']);
    svc.reset(8);
    expect(toolTexts(svc.compact(history))).toEqual([DEFAULT_MARKER, 'result two', 'result three']);
  });

  it('clamps the cutoff via context.spliced undo events', () => {
    const { svc, dispatcher, splice } = createUnit(disposables, {
      keepRecentMessages: 2,
      minContentTokens: 1,
    });
    history.push(
      ...toolExchange(1, 'result one'),
      ...toolExchange(2, 'result two'),
      ...toolExchange(3, 'result three'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 7 }));
    expect(toolTexts(svc.compact(history))).toEqual([
      DEFAULT_MARKER,
      DEFAULT_MARKER,
      'result three',
    ]);

    splice(3, 6);
    expect(toolTexts(svc.compact(history))).toEqual([DEFAULT_MARKER, 'result two', 'result three']);

    splice(5, 1);
    expect(toolTexts(svc.compact(history))).toEqual([DEFAULT_MARKER, 'result two', 'result three']);
  });

  it('zeroes the cutoff on context clear and compaction via state folds', () => {
    const { svc, dispatcher, agentState } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'));

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    expect(agentState.get(microCompactionKey).cutoff).toBe(5);

    void dispatcher.dispatch(new ContextClear({ agentId: 'test-agent' }));
    expect(agentState.get(microCompactionKey).cutoff).toBe(0);

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    void dispatcher.dispatch(
      new ContextApplyCompaction({
        agentId: 'test-agent',
        summary: 'Summary.',
        compactedCount: 1,
      }),
    );
    expect(agentState.get(microCompactionKey).cutoff).toBe(0);
  });

  it('leaves messages unchanged when the flag is disabled', () => {
    flagEnabled = false;
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'));

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: history.length }));
    expect(svc.compact(history)).toBe(history);
    expect(toolTexts(svc.compact(history))).toEqual(['result one']);
  });

  it('persists the cutoff as a wire record', () => {
    const { dispatcher, records } = createUnit(disposables, {
      keepRecentMessages: 2,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'), ...toolExchange(2, 'result two'));

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 7 }));
    const record = records.findLast((candidate) => candidate.type === 'micro_compaction.apply');
    expect(record?.['cutoff']).toBe(7);
  });

  it('applies a cutoff and tracks micro_compaction_finished after a prompt-cache miss', async () => {
    const { svc, agentState, records, telemetryRecords, hooks } = createUnit(disposables, {
      keepRecentMessages: 2,
      minContentTokens: 1,
      cacheMissedThresholdMs: 1000,
      minContextUsageRatio: 0.5,
    });
    history.push(
      ...toolExchange(1, 'old result one'),
      ...toolExchange(2, 'middle result two'),
      ...toolExchange(3, 'recent result three'),
    );
    contextTokens = 900;

    await hooks.onDidFinishStep.run({} as never);
    nowMs += 5000;
    svc.detect();

    expect(agentState.get(microCompactionKey).cutoff).toBe(7);
    expect(records.some((record) => record.type === 'micro_compaction.apply')).toBe(true);
    const tracked = telemetryRecords.filter(
      (record) => record.event === 'micro_compaction_finished',
    );
    expect(tracked).toHaveLength(1);
    expect(tracked[0]?.properties).toMatchObject({
      cutoff: 7,
      previous_cutoff: 0,
      message_count: 9,
      cache_age_ms: 5000,
      truncated_tool_result_count: 2,
    });

    svc.detect();
    expect(
      telemetryRecords.filter((record) => record.event === 'micro_compaction_finished'),
    ).toHaveLength(1);
  });

  it('does not detect a cutoff before the first finished step', () => {
    const { svc, agentState, telemetryRecords } = createUnit(disposables, {
      keepRecentMessages: 2,
      minContentTokens: 1,
    });
    history.push(...toolExchange(1, 'result one'));
    contextTokens = 900;

    svc.detect();

    expect(agentState.get(microCompactionKey).cutoff).toBe(0);
    expect(
      telemetryRecords.filter((record) => record.event === 'micro_compaction_finished'),
    ).toEqual([]);
  });

  it('truncates old tool results in the outgoing request prefix', async () => {
    const { svc, dispatcher } = createUnit(disposables, { minContentTokens: 1 });
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 3 }));

    const resolver = createStructureResolver({
      renderWallTime: () => false,
      compact: (messages) =>
        svc.compact(messages as unknown as readonly ContextMessage[]) as unknown as readonly CoreMessage[],
    });
    const request = {
      content: {
        messages: [
          { role: 'user', content: [{ type: 'text', text: 'q1' }] },
          {
            role: 'assistant',
            content: [],
            toolCalls: [{ type: 'function', id: 'call_1', name: 'Lookup', arguments: '{}' }],
          },
          {
            role: 'tool',
            content: [{ type: 'text', text: 'old result one' }],
            toolCallId: 'call_1',
          },
          { role: 'user', content: [{ type: 'text', text: 'q2' }] },
          {
            role: 'assistant',
            content: [],
            toolCalls: [{ type: 'function', id: 'call_2', name: 'Lookup', arguments: '{}' }],
          },
          {
            role: 'tool',
            content: [{ type: 'text', text: 'recent result two' }],
            toolCallId: 'call_2',
          },
        ],
      },
    } as never;

    const resolved = await resolver.resolve(request, { appliedRecoveries: [] } as never);
    const rendered = JSON.stringify(resolved.content.messages);

    expect(rendered).toContain(DEFAULT_MARKER);
    expect(rendered).not.toContain('old result one');
    expect(rendered).toContain('recent result two');
  });

  it('prepends an epoch fact_card with eliminated edit errors to the first folded tool slot', () => {
    const { svc, dispatcher } = createUnit(disposables, { minContentTokens: 1 });
    history.push(
      userMessage('fix a.ts'),
      {
        role: 'assistant',
        content: [],
        toolCalls: [
          {
            type: 'function',
            id: 'edit_err_1',
            name: 'Edit',
            arguments: '{"path":"src/a.ts","old_text":"missing","new_text":"fixed"}',
          },
        ],
      },
      {
        role: 'tool',
        toolCallId: 'edit_err_1',
        toolCalls: [],
        attributes: { isError: true },
        content: [{ type: 'text', text: 'Error: old_text not found in src/a.ts\n'.repeat(4) }],
      },
      ...toolExchange(2, 'recent tool result'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 3 }));

    const compacted = svc.compact(history);
    const firstFolded = toolTexts(compacted)[0] ?? '';
    expect(firstFolded).toContain('<fact_card epoch="mc_3"');
    expect(firstFolded).toContain('eliminated:');
    expect(firstFolded).toContain('src/a.ts: Error: old_text not found in src/a.ts');
    expect(toolTexts(compacted)[1]).toBe('recent tool result');

     
    const extended = [...history, ...toolExchange(3, 'newer result three')];
    const compactedAgain = svc.compact(extended);
    expect(JSON.stringify(compactedAgain.slice(0, 3))).toBe(JSON.stringify(compacted.slice(0, 3)));
    expect(toolTexts(compactedAgain)[2]).toBe('newer result three');
  });

  it('forces a fact_card onto the folded prefix even when no tool slot qualifies for truncation', () => {
    const { svc, dispatcher } = createUnit(disposables, { minContentTokens: 500 });
    history.push(
      userMessage('edit a.ts'),
      {
        role: 'assistant',
        content: [],
        toolCalls: [
          {
            type: 'function',
            id: 'edit_ok_1',
            name: 'Edit',
            arguments: '{"path":"src/a.ts","old_text":"a","new_text":"b"}',
          },
        ],
      },
      {
        role: 'tool',
        toolCallId: 'edit_ok_1',
        toolCalls: [],
        content: [{ type: 'text', text: 'Edited src/a.ts' }],
      },
      ...toolExchange(2, 'recent tool result'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 3 }));

    const compacted = svc.compact(history);
    expect(compacted).toHaveLength(history.length);
    const foldedTool = toolTexts(compacted)[0] ?? '';
    expect(foldedTool).toContain('<fact_card epoch="mc_3"');
    expect(foldedTool).toContain('unverified=src/a.ts');
    expect(foldedTool).toContain('Edited src/a.ts');
    expect(JSON.stringify(compacted.slice(0, 3))).toBe(JSON.stringify(compacted.slice(0, 3)));
  });

  it('persists epoch-manifest.json on epoch advance and restores metadata in a fresh service instance', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-mc-manifest-'));
    try {
      const makeBootSvc = (sessionId = 'session-test-1') => {
        let cutoff = 0;
        const fakeState = {
          contributeState: () => {},
          get: () => ({ cutoff }),
        };
        const fakeEventBus = { subscribe: () => ({ dispose: () => {} }) };
        const fakeHooks = {
          onWillBeginStep: { register: () => ({ dispose: () => {} }) },
          onDidFinishStep: { register: () => ({ dispose: () => {} }) },
        };
        const instance = new AgentMicroCompactionService(
          { enabled: () => true } as never,
          { get: () => history } as never,
          { scope: () => 'agents/main' } as never,
          { get: () => ({ size: 100 }) } as never,
          {
            data: () => ({ modelCapabilities: { max_input_tokens: 1000 }, thinkingLevel: 'medium', systemPrompt: 'sys' }),
            resolveModelContext: () => ({ model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' } }),
            getModelWireName: () => 'DeepSeek-Flash',
          } as never,
          { hooks: fakeHooks } as never,
          fakeState as never,
          { dispatch: async () => {} } as never,
          { track2: () => {} } as never,
          fakeEventBus as never,
          { sessionId } as never,
          { now: () => new Date(0) } as never,
          stubLog(),
          { current: { homeDir: dir, getEnv: () => undefined } } as never,
        );
        instance.setConfig({ minContentTokens: 1 });
        return {
          instance,
          setCutoff: (next: number) => {
            cutoff = next;
          },
        };
      };

      history.push(
        userMessage('fix a.ts'),
        {
          role: 'assistant',
          content: [],
          toolCalls: [{ type: 'function', id: 'e1', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"x","new_text":"y"}' }],
        },
        {
          role: 'tool',
          toolCallId: 'e1',
          toolCalls: [],
          attributes: { isError: true },
          content: [{ type: 'text', text: 'Error: old_text not found\n'.repeat(4) }],
        },
        ...toolExchange(2, 'recent'),
      );

      const s1 = makeBootSvc();
      s1.setCutoff(3);
      s1.instance.compact(history);

      const manifestPath = join(dir, 'agents/main', 'epoch-manifest.json');
      expect(existsSync(manifestPath)).toBe(true);
      const saved = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
        sessionId: string;
        conversationRootHash: string;
        epochRevision: number;
        frozenWatermarkIndex: number;
        frozenFactCards: unknown[];
        prefixHashes: string[];
      };
      expect(saved.sessionId).toBe('session-test-1');
      expect(saved.conversationRootHash.length).toBeGreaterThan(0);
      expect(saved.epochRevision).toBe(1);
      expect(saved.frozenWatermarkIndex).toBe(3);
      expect(saved.frozenFactCards.length).toBe(1);
      expect(saved.prefixHashes.length).toBe(3);

      const s2 = makeBootSvc();
      s2.setCutoff(3);
      expect(s2.instance.compact(history)).toHaveLength(history.length);
      const afterRestore = JSON.parse(readFileSync(manifestPath, 'utf8')) as { epochRevision: number };
      expect(afterRestore.epochRevision).toBe(1);

      history.push(...toolExchange(3, 'extra '.repeat(80)));
      s2.setCutoff(6);
      s2.instance.compact(history);
      const afterAdvance = JSON.parse(readFileSync(manifestPath, 'utf8')) as { epochRevision: number };
      expect(afterAdvance.epochRevision).toBe(2);

       
      const s3 = makeBootSvc('session-other');
      s3.setCutoff(3);
      s3.instance.compact(history);
      const afterMismatch = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
        sessionId: string;
        epochRevision: number;
      };
      expect(afterMismatch.sessionId).toBe('session-other');
      expect(afterMismatch.epochRevision).toBe(1);

       
      const tampered = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>;
      tampered['conversationRootHash'] = 'deadbeefdeadbeef';
      writeFileSync(manifestPath, JSON.stringify(tampered), 'utf8');
      const s4 = makeBootSvc('session-other');
      s4.setCutoff(3);
      s4.instance.compact(history);
      const afterRootMismatch = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
        conversationRootHash: string;
        epochRevision: number;
      };
      expect(afterRootMismatch.conversationRootHash).not.toBe('deadbeefdeadbeef');
      expect(afterRootMismatch.epochRevision).toBe(1);

      s1.instance.dispose();
      s2.instance.dispose();
      s3.instance.dispose();
      s4.instance.dispose();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('stamps frozenCacheBoundary at cutoff-1 only for providers with explicit cache breakpoints', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-mc-boundary-'));
    try {
      const makeSvc = (provider: string, name: string) => {
        let cutoff = 0;
        const fakeState = {
          contributeState: () => {},
          get: () => ({ cutoff }),
        };
        const fakeEventBus = { subscribe: () => ({ dispose: () => {} }) };
        const fakeHooks = {
          onWillBeginStep: { register: () => ({ dispose: () => {} }) },
          onDidFinishStep: { register: () => ({ dispose: () => {} }) },
        };
        const instance = new AgentMicroCompactionService(
          { enabled: () => true } as never,
          { get: () => history } as never,
          { scope: () => 'agents/main' } as never,
          { get: () => ({ size: 100 }) } as never,
          {
            data: () => ({
              modelCapabilities: { max_input_tokens: 100000 },
              thinkingLevel: 'medium',
              systemPrompt: 'sys',
            }),
            resolveModelContext: () => ({ model: { provider, name } }),
            getModelWireName: () => name,
          } as never,
          { hooks: fakeHooks } as never,
          fakeState as never,
          { dispatch: async () => {} } as never,
          { track2: () => {} } as never,
          fakeEventBus as never,
          { sessionId: 'session-boundary' } as never,
          { now: () => new Date(0) } as never,
          stubLog(),
          { current: { homeDir: dir, getEnv: () => undefined } } as never,
        );
        instance.setConfig({ minContentTokens: 1, semanticCompaction: false });
        return {
          instance,
          setCutoff: (next: number) => {
            cutoff = next;
          },
        };
      };

      history.push(...toolExchange(1, 'x'.repeat(400)), userMessage('recent one'), userMessage('recent two'));
      const anthropic = makeSvc('anthropic', 'claude-sonnet-4.6');
      anthropic.setCutoff(3);
      const compacted = anthropic.instance.compact(history);
      const marked = compacted
        .map((message, index) => ({ index, flag: message.attributes?.['frozenCacheBoundary'] === true }))
        .filter((entry) => entry.flag);
      expect(marked.map((entry) => entry.index)).toEqual([2]);
      expect(compacted[2]?.attributes?.['frozenCacheBoundary']).toBe(true);
      expect(history[2]?.attributes?.['frozenCacheBoundary']).toBeUndefined();

      const longcat = makeSvc('LongCat', 'LongCat-2.6-Flash-Preview');
      longcat.setCutoff(3);
      const longcatCompacted = longcat.instance.compact(history);
      expect(
        longcatCompacted.some((message) => message.attributes?.['frozenCacheBoundary'] === true),
      ).toBe(false);

      anthropic.instance.dispose();
      longcat.instance.dispose();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('attaches epoch fact card at the newly folded tail without mutating the frozen prefix', () => {
    const { svc, dispatcher } = createUnit(disposables, {
      keepRecentMessages: 0,
      minContentTokens: 1,
    });
    history.push(
      userMessage('step 1'),
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'e1', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"a","new_text":"b"}' }],
      },
      {
        role: 'tool',
        toolCallId: 'e1',
        toolCalls: [],
        content: [{ type: 'text', text: 'Edited src/a.ts' }],
      },
      userMessage('step 2'),
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'e2', name: 'Edit', arguments: '{"path":"src/b.ts","old_text":"c","new_text":"d"}' }],
      },
      {
        role: 'tool',
        toolCallId: 'e2',
        toolCalls: [],
        content: [{ type: 'text', text: 'Edited src/b.ts' }],
      },
      ...toolExchange(3, 'recent tool result'),
    );

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 3 }));
    const first = svc.compact(history);
    const frozenPrefixSnapshot = JSON.stringify(first.slice(0, 3));
    expect(textOf(first[2])).toContain('<fact_card epoch="mc_3"');

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 6 }));
    const second = svc.compact(history);
    expect(JSON.stringify(second.slice(0, 3))).toBe(frozenPrefixSnapshot);
    expect(textOf(second[5])).toContain('<fact_card epoch="mc_6"');
    expect(textOf(second[5])).toContain('src/b.ts');
  });

  it('persists edge-enriched establishedConstraints to epoch-manifest.json and carries them forward', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-mc-edge-'));
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () =>
        Promise.resolve({
          text: JSON.stringify({
            establishedConstraints: ['Keep Bun >= 1.5 toolchain'],
            sourceRefs: ['src/a.ts'],
          }),
          tokens: 18,
          elapsedMs: 12,
        }),
      stop: () => Promise.resolve(),
    };
    const envValues: Readonly<Record<string, string | undefined>> = {
      KIMI_CODE_EDGE_LLM_ENABLED: 'true',
      KIMI_CODE_EDGE_LLM_MODE: 'native',
      KIMI_CODE_EDGE_LLM_MODEL: 'spark-x2.6-4b',
    };
    let cutoff = 0;
    const instance = new AgentMicroCompactionService(
      { enabled: () => true } as never,
      { get: () => history } as never,
      { scope: () => 'agents/main' } as never,
      { get: () => ({ size: 100 }) } as never,
      {
        data: () => ({
          modelCapabilities: { max_input_tokens: 1000 },
          thinkingLevel: 'medium',
          systemPrompt: 'sys',
        }),
        resolveModelContext: () => ({
          model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' },
        }),
        getModelWireName: () => 'DeepSeek-Flash',
      } as never,
      {
        hooks: {
          onWillBeginStep: { register: () => ({ dispose: () => {} }) },
          onDidFinishStep: { register: () => ({ dispose: () => {} }) },
        },
      } as never,
      { contributeState: () => {}, get: () => ({ cutoff }) } as never,
      { dispatch: async () => {} } as never,
      { track2: () => {} } as never,
      { subscribe: () => ({ dispose: () => {} }) } as never,
      { sessionId: 'session-edge-1' } as never,
      { now: () => new Date(1000) } as never,
      stubLog(),
      { current: { homeDir: dir, getEnv: (key: string) => envValues[key] } } as never,
    );
    try {
      instance.setConfig({ minContentTokens: 1, keepRecentMessages: 0 });
      history.push(
        userMessage('edit a.ts'),
        {
          role: 'assistant',
          content: [],
          toolCalls: [
            {
              type: 'function',
              id: 'e1',
              name: 'Edit',
              arguments: '{"path":"src/a.ts","old_text":"x","new_text":"y"}',
            },
          ],
        },
        {
          role: 'tool',
          toolCallId: 'e1',
          toolCalls: [],
          content: [{ type: 'text', text: 'Edited src/a.ts\n'.repeat(4) }],
        },
        userMessage('edit b.ts'),
        {
          role: 'assistant',
          content: [],
          toolCalls: [
            {
              type: 'function',
              id: 'e2',
              name: 'Edit',
              arguments: '{"path":"src/b.ts","old_text":"m","new_text":"n"}',
            },
          ],
        },
        {
          role: 'tool',
          toolCallId: 'e2',
          toolCalls: [],
          content: [{ type: 'text', text: 'Edited src/b.ts\n'.repeat(4) }],
        },
      );
      cutoff = 3;
      const first = instance.compact(history);
      const frozenFirst = JSON.stringify(first.slice(0, 3));
      const manifestPath = join(dir, 'agents/main', 'epoch-manifest.json');
      await new Promise((resolvePromise) => setTimeout(resolvePromise, 40));
      const saved = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
        frozenFactCards: { establishedConstraints?: string[] }[];
      };
      expect(saved.frozenFactCards[0]?.establishedConstraints).toEqual([
        'Keep Bun >= 1.5 toolchain',
      ]);

      cutoff = 6;
      const second = instance.compact(history);
      expect(JSON.stringify(second.slice(0, 3))).toBe(frozenFirst);
      expect(textOf(second[5])).toContain('Keep Bun >= 1.5 toolchain');
      instance.dispose();
    } finally {
      if (previous === undefined) delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
      else host[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
