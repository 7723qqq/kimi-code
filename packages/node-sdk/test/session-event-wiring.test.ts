/**
 * `SessionEventWiring` — the in-process v1 edge over the v2 per-agent event
 * bus. Covers the status-snapshot fold: v2 emits `agent.status.updated` in
 * slices and the model slice rides only the bind-time emission, so the
 * wiring merges a consistent usage + context + model snapshot into every
 * status event (mirrors kap-server's broadcaster bridge).
 * Run: bun test test/session-event-wiring.test.ts
 */
import { describe, expect, it } from 'bun:test';

import {
  Error2,
  ErrorCodes,
  IAgentLifecycleService,
  IAgentProfileService,
  IAgentScopeContext,
  IEventBus,
  IModelCatalog,
  IModelService,
  ISessionTokenCountingService,
  ISessionUsageService,
  MAIN_AGENT_ID,
  makeAgentScopeContext,
  type ISessionScopeHandle,
} from '@moonshot-ai/agent-core-v2';

import type { Event } from '#/index';
import { readStatusModelContext, SessionEventWiring, type SessionEventSink } from '#/v2/session-wiring';

// ---------------------------------------------------------------------------
// Fakes
// ---------------------------------------------------------------------------

type FakeBusEvent = { type: string } & Record<string, unknown>;

class FakeAgentBus {
  private handlers: Array<(e: FakeBusEvent) => void> = [];
  private perType = new Map<string, Array<(e: FakeBusEvent) => void>>();
  subscribe(handler: (e: FakeBusEvent) => void): { dispose(): void };
  subscribe(type: string | { readonly type: string }, handler: (e: FakeBusEvent) => void): { dispose(): void };
  subscribe(
    typeOrHandler: string | { readonly type: string } | ((e: FakeBusEvent) => void),
    handler?: (e: FakeBusEvent) => void,
  ): { dispose(): void } {
    if (typeof typeOrHandler === 'function' && !('type' in typeOrHandler)) {
      this.handlers.push(typeOrHandler);
      return {
        dispose: () => {
          const i = this.handlers.indexOf(typeOrHandler);
          if (i >= 0) this.handlers.splice(i, 1);
        },
      };
    }
    const key: string =
      typeof typeOrHandler === 'string'
        ? typeOrHandler
        : (typeOrHandler as { readonly type: string }).type;
    const list = this.perType.get(key) ?? [];
    list.push(handler!);
    this.perType.set(key, list);
    return {
      dispose: () => {
        const i = list.indexOf(handler!);
        if (i >= 0) list.splice(i, 1);
      },
    };
  }
  emit(e: FakeBusEvent): void {
    for (const h of [...this.handlers]) h(e);
    for (const h of [...(this.perType.get(e.type) ?? [])]) h(e);
  }
}

class FakeAgentHandle {
  readonly kind = 2;
  readonly bus = new FakeAgentBus();
  readonly accessor;
  readonly context;
  private readonly services = new Map<unknown, unknown>();
  constructor(readonly id: string) {
    const scopeContext = makeAgentScopeContext({ agentId: id, agentScope: `agents/${id}` });
    this.context = scopeContext.agentContext;
    this.services.set(IAgentScopeContext, scopeContext);
    this.services.set(IEventBus, this.bus);
    this.accessor = {
      get: (token: unknown) => this.services.get(token),
    };
  }
  set(token: unknown, service: unknown): void {
    this.services.set(token, service);
  }
  dispose(): void {}
}

function makeSession(agents: FakeAgentHandle[]): ISessionScopeHandle {
  const lifecycle = {
    list: () => agents.map((agent) => agent.context),
    get: (agentId: string) => agents.find((agent) => agent.id === agentId)?.context,
    handleOf: (agentId: string) => agents.find((agent) => agent.id === agentId),
    onDidCreate: () => ({ dispose: () => {} }),
    onDidClose: () => ({ dispose: () => {} }),
  };
  const accessor = {
    get: (token: unknown): unknown => {
      if (token === IAgentLifecycleService) return lifecycle;
      return undefined;
    },
  };
  return { id: 's1', kind: 1, accessor, dispose: () => {} } as unknown as ISessionScopeHandle;
}

function collectingSink(): { sink: SessionEventSink; events: Event[] } {
  const events: Event[] = [];
  return {
    events,
    sink: {
      receiveEvent: (event) => {
        events.push(event);
      },
      requestApproval: () => Promise.resolve('cancelled' as never),
      requestQuestion: () => Promise.resolve(null),
      toolCall: () => Promise.resolve({ output: 'not supported', isError: true }),
    },
  };
}

const USAGE = {
  total: { inputOther: 1, output: 2, inputCacheRead: 0, inputCacheCreation: 0 },
};

function bindStatusServices(agent: FakeAgentHandle, model: string): void {
  agent.set(ISessionTokenCountingService, { statusSize: () => 10 });
  agent.set(IAgentProfileService, {
    getModel: () => model,
    getModelCapabilities: () => ({ max_context_tokens: 128_000 }),
  });
  agent.set(ISessionUsageService, { status: () => USAGE });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('SessionEventWiring status snapshot fold', () => {
  it('folds a consistent usage + context + model snapshot into every status event', () => {
    const sub = new FakeAgentHandle('agent-1');
    bindStatusServices(sub, 'sub-model');
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([sub]), sink);
    try {
      // The v2 model slice rides only the subagent's bind-time emission, which
      // reaches clients before `subagent.spawned` and is dropped there; a
      // later usage-only slice must still carry the model at this edge.
      sub.bus.emit({ type: 'agent.status.updated', usage: USAGE });
      // Non-status events pass through untouched.
      sub.bus.emit({ type: 'assistant.delta', delta: 'Hi', time: 1_700_000_000_123 });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(2);
    expect(events[0]).toMatchObject({
      type: 'agent.status.updated',
      sessionId: 's1',
      agentId: 'agent-1',
      usage: USAGE,
      contextTokens: 10,
      maxContextTokens: 128_000,
      contextUsage: 10 / 128_000,
      model: 'sub-model',
    });
    expect(events[1]).toMatchObject({
      type: 'assistant.delta',
      delta: 'Hi',
      time: 1_700_000_000_123,
    });
    expect(events[1]).not.toHaveProperty('model');
  });

  it('refreshes the context after an assistant reply commits behind the usage notification', () => {
    const main = new FakeAgentHandle(MAIN_AGENT_ID);
    bindStatusServices(main, 'main-model');
    let tokens = 315_000;
    main.set(ISessionTokenCountingService, { statusSize: () => tokens });
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([main]), sink);
    const append = (source: 'partial' | 'llm') => {
      main.bus.emit({
        type: 'core.loop.event',
        event: { type: 'message.appended', source, message: { role: 'assistant', content: [], toolCalls: [] } },
      });
    };
    try {
      main.bus.emit({ type: 'agent.status.updated', usage: USAGE });
      tokens = 32_000;
      main.bus.emit({ type: 'agent.status.updated', contextTokens: tokens });
      main.bus.emit({ type: 'agent.status.updated', usage: USAGE });
      tokens = 21_000;
      append('partial');
      expect(events).toHaveLength(3);
      append('llm');
      append('llm');
      expect(events).toHaveLength(4);
      expect(events.at(-1)).toMatchObject({
        type: 'agent.status.updated', agentId: MAIN_AGENT_ID, sessionId: 's1', usage: USAGE,
        contextTokens: 21_000, maxContextTokens: 128_000, contextUsage: 21 / 128,
      });
    } finally {
      wiring.dispose();
    }
  });

  it('passes status events through unchanged when the agent services are incomplete', () => {
    const sub = new FakeAgentHandle('agent-1');
    // No profile/usage/context/wire services bound — nothing to fold in.
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([sub]), sink);
    try {
      sub.bus.emit({ type: 'agent.status.updated', usage: USAGE });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(1);
    expect(events[0]).toMatchObject({ type: 'agent.status.updated', usage: USAGE });
    expect(events[0]).not.toHaveProperty('model');
  });

  it('forwards turn.prompt and strips the internal promptAttachments field from turn.started', () => {
    const sub = new FakeAgentHandle('agent-1');
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([sub]), sink);
    try {
      // `promptAttachments` is transcript-projection metadata: kap-server
      // strips it from the WS wire event, so SDK consumers must not see it
      // either.
      sub.bus.emit({
        type: 'turn.prompt',
        turnId: 1,
        promptId: 'prompt-1',
        input: [{ type: 'text', text: '<notification>internal only</notification>' }],
        origin: { kind: 'task', taskId: 'task_1' },
      });
      sub.bus.emit({
        type: 'turn.started',
        turnId: 1,
        promptId: 'prompt-1',
        origin: { kind: 'user' },
        prompt: 'describe this',
        promptAttachments: [{ kind: 'image', fileId: 'f_1' }],
      });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(2);
    expect(events[0]).toMatchObject({
      type: 'turn.prompt',
      turnId: 1,
      sessionId: 's1',
      agentId: 'agent-1',
      input: [{ type: 'text', text: '<notification>internal only</notification>' }],
    });
    expect(events[1]).toMatchObject({
      type: 'turn.started',
      turnId: 1,
      sessionId: 's1',
      agentId: 'agent-1',
      promptId: 'prompt-1',
      prompt: 'describe this',
    });
    expect(events[1]).not.toHaveProperty('promptAttachments');
  });

  it.each(['blocked', 'failed'] as const)(
    'forwards prompt.completed(%s) so rejected prompts can settle clients',
    (reason) => {
      const sub = new FakeAgentHandle('agent-1');
      const { sink, events } = collectingSink();
      const wiring = new SessionEventWiring(makeSession([sub]), sink);
      try {
        sub.bus.emit({
          type: 'prompt.completed',
          promptId: 'prompt-1',
          finishedAt: '2026-01-01T00:00:00.000Z',
          reason,
        });
      } finally {
        wiring.dispose();
      }

      expect(events).toHaveLength(1);
      expect(events[0]).toMatchObject({
        type: 'prompt.completed',
        sessionId: 's1',
        agentId: 'agent-1',
        promptId: 'prompt-1',
        reason,
      });
    },
  );

  it('keeps prompt.completed(completed) on the internal bus', () => {
    const sub = new FakeAgentHandle('agent-1');
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([sub]), sink);
    try {
      sub.bus.emit({
        type: 'prompt.completed',
        promptId: 'prompt-1',
        finishedAt: '2026-01-01T00:00:00.000Z',
        reason: 'completed',
      });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(0);
  });

  it('falls back to the default model context window when the main agent model was removed from config', () => {
    const main = new FakeAgentHandle(MAIN_AGENT_ID);
    main.set(ISessionTokenCountingService, { statusSize: () => 10 });
    main.set(IAgentProfileService, {
      getModel: () => 'removed',
      getModelCapabilities: () => ({ max_context_tokens: 0 }),
    });
    main.set(ISessionUsageService, { status: () => USAGE });
    main.set(IModelService, { getDefaultModel: () => 'fallback' });
    main.set(IModelCatalog, {
      get: () => ({ maxInputSize: 64_000, maxContextSize: 128_000 }),
    });
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([main]), sink);
    try {
      main.bus.emit({ type: 'agent.status.updated', usage: USAGE });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(1);
    expect(events[0]).toMatchObject({
      type: 'agent.status.updated',
      sessionId: 's1',
      agentId: MAIN_AGENT_ID,
      usage: USAGE,
      contextTokens: 10,
      maxContextTokens: 64_000,
      contextUsage: 10 / 64_000,
      model: 'removed',
    });
  });

  it('reads zero max context tokens when the removed main agent model has no default fallback', () => {
    const main = new FakeAgentHandle(MAIN_AGENT_ID);
    main.set(IAgentProfileService, {
      getModel: () => 'removed',
      getModelCapabilities: () => ({ max_context_tokens: 0 }),
    });

    expect(readStatusModelContext(main as never)).toEqual({
      modelAlias: 'removed',
      maxContextTokens: 0,
    });
  });

  it('falls back to the default model context window when a subagent model was removed from config', () => {
    const sub = new FakeAgentHandle('agent-1');
    bindStatusServices(sub, 'legacy-provider/retired-model');
    sub.set(IAgentProfileService, {
      getModel: () => 'legacy-provider/retired-model',
      getModelCapabilities: () => {
        throw new Error2(ErrorCodes.CONFIG_INVALID, 'Model "legacy-provider/retired-model" is not configured in config.toml.', {
          details: { model: 'legacy-provider/retired-model' },
        });
      },
    });
    sub.set(IModelService, { getDefaultModel: () => 'fallback' });
    sub.set(IModelCatalog, { get: () => ({ maxInputSize: 64_000, maxContextSize: 128_000 }) });
    const { sink, events } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([sub]), sink);
    try {
      sub.bus.emit({ type: 'agent.status.updated', usage: USAGE });
    } finally {
      wiring.dispose();
    }

    expect(events).toHaveLength(1);
    expect(events[0]).toMatchObject({
      type: 'agent.status.updated',
      sessionId: 's1',
      agentId: 'agent-1',
      usage: USAGE,
      contextTokens: 10,
      maxContextTokens: 64_000,
      contextUsage: 10 / 64_000,
      model: 'legacy-provider/retired-model',
    });
  });

  it('keeps rejecting model configuration errors other than a removed model or provider', () => {
    const main = new FakeAgentHandle(MAIN_AGENT_ID);
    bindStatusServices(main, 'broken');
    main.set(IAgentProfileService, {
      getModel: () => 'broken',
      getModelCapabilities: () => {
        throw new Error2(ErrorCodes.CONFIG_INVALID, 'provider settings are invalid', {
          details: { model: 'broken' },
        });
      },
    });
    const sub = new FakeAgentHandle('agent-1');
    bindStatusServices(sub, 'broken');
    sub.set(IAgentProfileService, {
      getModel: () => 'broken',
      getModelCapabilities: () => {
        throw new Error2(ErrorCodes.CONFIG_INVALID, 'provider settings are invalid', {
          details: { model: 'broken' },
        });
      },
    });
    const { sink } = collectingSink();
    const wiring = new SessionEventWiring(makeSession([main, sub]), sink);
    try {
      expect(() =>{  main.bus.emit({ type: 'agent.status.updated', usage: USAGE }); }).toThrow(
        'provider settings are invalid',
      );
      expect(() =>{  sub.bus.emit({ type: 'agent.status.updated', usage: USAGE }); }).toThrow(
        'provider settings are invalid',
      );
    } finally {
      wiring.dispose();
    }
  });
});
