import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'pathe';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore, toDisposable } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import { ContextApplyCompaction, ContextClear, ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage } from '#/agent/contextMemory/types';
import {
  DEFAULT_MICRO_COMPACTION_CONFIG,
  IAgentMicroCompactionService,
  type MicroCompactionConfig,
} from '#/agent/microCompaction/microCompaction';
import { microCompactionKey, MicroCompactionApplied } from '#/agent/microCompaction/microCompactionOps';
import { AgentMicroCompactionService } from '#/agent/microCompaction/microCompactionService';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import type { Event2 } from '#/app/event/event2';
import { type Event2Class } from '#/app/event/event2';
import type { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { OrderedHookSlot } from '#/hooks';
import { IHostClock } from '#/os/interface/hostClock';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import type { IEventDispatcher } from '#/state/eventDispatcher';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import type { WireRecord } from '#/wire/record';
import type { IWireService } from '#/wire/wire';

import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { resolveProviderWireCapabilities } from '#/features/returnShaping/wireCapabilities';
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
  const id = `call_${String(index)}`;
  return [
    userMessage(`lookup ${String(index)}`),
    {
      role: 'assistant',
      content: [{ type: 'text', text: `calling Lookup ${String(index)}` }],
      toolCalls: [{ type: 'function', id, name: 'Lookup', arguments: `{"query":"item-${String(index)}"}` }],
    },
    toolMessage(output, id),
  ];
}

function textOf(message: ContextMessage | undefined): string {
  return message?.content.map((part) => (part.type === 'text' ? part.text : '')).join('') ?? '';
}

describe('micro compaction cache bugs', () => {
  let disposables: DisposableStore;
  let history: ContextMessage[];
  let contextTokens: number;
  let maxContextTokens: number;
  let nowMs: number;

  beforeEach(() => {
    disposables = new DisposableStore();
    history = [];
    contextTokens = 0;
    maxContextTokens = 1_000_000;
    nowMs = 0;
  });

  afterEach(() => {
    disposables.dispose();
  });

  function createUnit(options: {
    readonly config?: Partial<MicroCompactionConfig>;
    readonly homeDir?: string;
    readonly sessionId?: string;
  } = {}) {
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
    const hooks = {
      onWillBeginStep: new OrderedHookSlot<never>(),
      onDidFinishStep: new OrderedHookSlot<never>(),
      onBeforeSubmitPrompt: new OrderedHookSlot<never>(),
    };

    ix.stub(IFlagService, { enabled: () => true });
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
        systemPrompt: 'sys',
      }),
      resolveModelContext: () => ({ model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' } }),
      getModelWireName: () => 'DeepSeek-Flash',
    } as never);
    ix.stub(IAgentLoopService, { hooks } as never);
    ix.stub(IHostClock, { now: () => new Date(nowMs) } as never);
    ix.stub(ISessionContext, { sessionId: options.sessionId ?? 'session-micro-test', cwd: process.cwd() } as never);
    if (options.homeDir !== undefined) {
      ix.stub(IBootstrapService, { homeDir: options.homeDir, getEnv: () => undefined } as never);
    }
    registerTestAgentWire(ix, 'wire/micro-compaction-cache', { log: recordingWireLog(records), eventBus });
    const dispatcher = registerTestEventDispatcher(ix);
    const agentState = ix.get(IAgentStateService);
    ix.set(IAgentMicroCompactionService, new SyncDescriptor(AgentMicroCompactionService));
    const svc = ix.get(IAgentMicroCompactionService);
    svc.setConfig({
      keepRecentMessages: 0,
      minContentTokens: 1,
      ...options.config,
    });
    return {
      svc,
      dispatcher,
      agentState,
      records,
      telemetryRecords,
      hooks: hooks as unknown as IAgentLoopService['hooks'],
      splice: (start: number, deleteCount: number) =>
        void (dispatcher as IEventDispatcher).dispatch(
          new ContextSpliced({ agentId: 'test-agent', start, deleteCount, messages: [] }),
        ),
    };
  }

  test('bug 1a: after a full compaction the frozen prefix is cleared once compact() sees cutoff 0', () => {
    const { svc, dispatcher } = createUnit();
    history.push(
      ...toolExchange(1, 'old result one'),
      ...toolExchange(2, 'old result two'),
      ...toolExchange(3, 'old result three'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    const first = svc.compact(history);
    expect(textOf(first[2])).toBe(DEFAULT_MARKER);
    expect(textOf(first[5])).toBe('old result two');

    history.splice(0, history.length, userMessage('Compacted summary.'), ...toolExchange(9, 'post compact'));
    void dispatcher.dispatch(
      new ContextApplyCompaction({ agentId: 'test-agent', summary: 'Compacted summary.', compactedCount: 5 }),
    );
    svc.compact(history);

    history.push(...toolExchange(10, 'grown one'), ...toolExchange(11, 'grown two'));
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 8 }));
    const after = svc.compact(history);
    expect(after.some((message) => textOf(message) === 'lookup 1')).toBe(false);
    expect(after.some((message) => textOf(message) === 'old result one')).toBe(false);
    expect(after.some((message) => textOf(message) === 'Compacted summary.')).toBe(true);
  });

  test('bug 1b regression: a new cutoff applied right after full compaction does not resurrect the old prefix', async () => {
    const { svc, dispatcher } = createUnit();
    history.push(
      ...toolExchange(1, 'old result one'),
      ...toolExchange(2, 'old result two'),
      ...toolExchange(3, 'old result three'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    const first = svc.compact(history);
    expect(textOf(first[2])).toBe(DEFAULT_MARKER);

    const oldLength = history.length;
    history.splice(0, history.length, userMessage('Compacted summary.'), ...toolExchange(9, 'post compact'));
    await dispatcher.dispatch(
      new ContextApplyCompaction({ agentId: 'test-agent', summary: 'Compacted summary.', compactedCount: 5 }),
    );
    await dispatcher.dispatch(
      new ContextSpliced({ agentId: 'test-agent', start: 0, deleteCount: oldLength, messages: [] }),
    );
    history.push(...toolExchange(10, 'grown one'), ...toolExchange(11, 'grown two'));
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 8 }));
    const after = svc.compact(history);
    const resurrectsOldPrefix = after.some(
      (message) => textOf(message) === 'lookup 1' || textOf(message) === 'calling Lookup 1',
    );
    expect(resurrectsOldPrefix).toBe(false);
    expect(after.some((message) => textOf(message) === 'Compacted summary.')).toBe(true);
  });

  test('bug 1c regression: a new cutoff applied right after context.clear does not resurrect the old prefix', async () => {
    const { svc, dispatcher } = createUnit();
    history.push(
      ...toolExchange(1, 'old result one'),
      ...toolExchange(2, 'old result two'),
      ...toolExchange(3, 'old result three'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    expect(textOf(svc.compact(history)[2])).toBe(DEFAULT_MARKER);

    const oldLength = history.length;
    history.splice(0);
    await dispatcher.dispatch(new ContextClear({ agentId: 'test-agent' }));
    await dispatcher.dispatch(
      new ContextSpliced({ agentId: 'test-agent', start: 0, deleteCount: oldLength, messages: [] }),
    );
    history.push(userMessage('Fresh start.'), ...toolExchange(10, 'fresh one'), ...toolExchange(11, 'fresh two'));
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    const after = svc.compact(history);
    expect(after.some((message) => textOf(message) === 'lookup 1')).toBe(false);
    expect(after.some((message) => textOf(message) === 'calling Lookup 1')).toBe(false);
    expect(textOf(after[0])).toBe('Fresh start.');
  });

  test('bug 2: a fresh service instance restores the frozen prefix without drift', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-mc-hydrate-'));
    try {
      history.push(
        userMessage('fix a.ts'),
        {
          role: 'assistant',
          content: [],
          toolCalls: [{ type: 'function', id: 'e1', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"x","new_text":"y"}' }],
        },
        toolMessage('Edited src/a.ts', 'e1'),
        ...toolExchange(2, 'recent two'),
        ...toolExchange(3, 'recent three'),
      );
      const first = createUnit({ homeDir: dir, sessionId: 'session-hydrate' });
      void first.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 4 }));
      const before = first.svc.compact(history);
      const beforePrefix = JSON.stringify(before.slice(0, 4));

      const fresh = createUnit({ homeDir: dir, sessionId: 'session-hydrate' });
      void fresh.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 4 }));
      const after = fresh.svc.compact(history);
      const afterPrefix = JSON.stringify(after.slice(0, 4));
      expect(afterPrefix).toBe(beforePrefix);

      history.push(...toolExchange(4, 'later result four'));
      void first.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 6 }));
      const continued = first.svc.compact(history);
      void fresh.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 6 }));
      const restarted = fresh.svc.compact(history);
      const continuationPrefix = JSON.stringify(continued.slice(0, 4));
      const restartedPrefix = JSON.stringify(restarted.slice(0, 4));
      expect(restartedPrefix).toBe(continuationPrefix);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('bug 3 regression: an epoch fact card fallback never mutates the frozen prefix', () => {
    const { svc, dispatcher } = createUnit();
    history.push(
      userMessage('edit a.ts'),
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'e1', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"a","new_text":"b"}' }],
      },
      toolMessage('Edited src/a.ts', 'e1'),
      { role: 'assistant', content: [{ type: 'text', text: 'assistant note one' }], toolCalls: [] },
      { role: 'assistant', content: [{ type: 'text', text: 'assistant note two' }], toolCalls: [] },
      ...toolExchange(3, 'recent tool result'),
    );
    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 3 }));
    const first = svc.compact(history);
    const frozenPrefix = JSON.stringify(first.slice(0, 3));
    expect(textOf(first[2])).toContain('<fact_card epoch="mc_3"');

    void dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 5 }));
    const second = svc.compact(history);
    expect(JSON.stringify(second.slice(0, 3))).toBe(frozenPrefix);
    expect(textOf(second[2])).not.toContain('mc_5');
    expect(textOf(second[2])).toContain('<fact_card epoch="mc_3"');
    expect(JSON.stringify(second.slice(3, 5))).toBe(JSON.stringify(history.slice(3, 5)));
  });

  test('resolves explicitCacheBreakpoints using protocol for kimi-on-anthropic and bedrock non-claude', () => {
    expect(resolveProviderWireCapabilities('kimi', 'kimi-k2', 'anthropic').explicitCacheBreakpoints).toBe(true);
    expect(resolveProviderWireCapabilities('kimi', 'kimi-k2', 'openai').explicitCacheBreakpoints).toBe(false);
    expect(
      resolveProviderWireCapabilities('bedrock', 'openai.gpt-oss-120b', 'openai').explicitCacheBreakpoints,
    ).toBe(false);
    expect(
      resolveProviderWireCapabilities('bedrock', 'anthropic.claude-sonnet-4', 'anthropic')
        .explicitCacheBreakpoints,
    ).toBe(true);
  });

  test('ignores unreported cache usage when adapting cache hit ratio', () => {
    const { svc, hooks, dispatcher } = createUnit({
      config: { keepRecentMessages: 0, minContentTokens: 1, semanticCompaction: false },
    });
    contextTokens = 600_000;
    history.push(
      ...toolExchange(1, 'x'.repeat(2_000)),
      ...toolExchange(2, 'y'.repeat(2_000)),
      userMessage('recent'),
    );
    const firstAssistant = history[1]!;
    const secondAssistant = history[4]!;
    if (firstAssistant.role === 'assistant') {
      history[1] = {
        ...firstAssistant,
        usage: { inputOther: 500_000, output: 10, inputCacheCreation: 0 },
      };
    }
    if (secondAssistant.role === 'assistant') {
      history[4] = {
        ...secondAssistant,
        usage: { inputOther: 550_000, output: 10, inputCacheCreation: 0 },
      };
    }
    svc.detect();
    expect(svc.compact(history)).toBe(history);
    void hooks;
    void dispatcher;
  });

  test('restores persisted frozenPrefix exactly across restart even after later messages arrive', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-mc-frozen-prefix-'));
    try {
      history.push(
        userMessage('edit a.ts'),
        {
          role: 'assistant',
          content: [],
          toolCalls: [{ type: 'function', id: 'e1', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"a","new_text":"b"}' }],
        },
        toolMessage('Edited src/a.ts', 'e1'),
        ...toolExchange(2, 'middle result ' + 'm'.repeat(300)),
      );
      const first = createUnit({ homeDir: dir, sessionId: 'session-exact-prefix' });
      void first.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 4 }));
      const before = first.svc.compact(history);
      const beforePrefix = JSON.stringify(before.slice(0, 4));

      history.push(
        {
          role: 'assistant',
          content: [],
          toolCalls: [{ type: 'function', id: 'w2', name: 'Write', arguments: '{"path":"src/a.ts","content":"new"}' }],
        },
        toolMessage('Wrote src/a.ts', 'w2'),
      );
      const fresh = createUnit({ homeDir: dir, sessionId: 'session-exact-prefix' });
      void fresh.dispatcher.dispatch(new MicroCompactionApplied({ cutoff: 4 }));
      const after = fresh.svc.compact(history);
      expect(JSON.stringify(after.slice(0, 4))).toBe(beforePrefix);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('keeps default cacheMissedThresholdMs at 60 minutes', () => {
    expect(DEFAULT_MICRO_COMPACTION_CONFIG.cacheMissedThresholdMs).toBe(60 * 60 * 1000);
  });

  test('does not fold during a warm cache even above hard watermark ratio and folds once cold', async () => {
    const { svc, hooks, records } = createUnit({
      config: { keepRecentMessages: 0, minContentTokens: 1 },
    });
    maxContextTokens = 1_000;
    contextTokens = 900;
    history.push(
      ...toolExchange(1, 'x'.repeat(2_000)),
      ...toolExchange(2, 'y'.repeat(2_000)),
      userMessage('recent'),
    );

    await hooks.onDidFinishStep.run({} as never);
    nowMs += 5 * 60 * 1000;
    svc.detect();

    expect(records.some((record) => record.type === 'micro_compaction.apply')).toBe(false);
    expect(svc.compact(history)).toBe(history);

    nowMs += 55 * 60 * 1000;
    svc.detect();

    expect(records.some((record) => record.type === 'micro_compaction.apply')).toBe(true);
  });
});
