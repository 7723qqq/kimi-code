import { describe, expect, it, jest, mock } from 'bun:test';

import { advanceTimersByTimeAsync } from '#test/helpers/waitFor';
import { Emitter } from '#/_base/event';
import type { ILogService } from '#/_base/log/log';
import { ContextClear, ContextUndo } from '#/agent/contextMemory/contextEvents';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import type { TurnEndedPayload, TurnModelState } from '#/agent/loop/turnOps';
import { IAgentModeMutexService } from '#/agent/modeMutex/modeMutex';
import { IAgentStateService } from '#/agent/state/agentState';
import type { IBootstrapService } from '#/app/bootstrap/bootstrap';
import type { ClientKind } from '#/app/clientKind/clientKind';
import { IConfigService, type ConfigChangedEvent } from '#/app/config/config';
import { getConfigSectionContributions } from '#/app/config/configSectionContributions';
import { IEventBus } from '#/app/event/eventBus';
import { EventBusService } from '#/app/event/eventBusService';
import type { IFlagService } from '#/app/flag/flag';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAgentPlanService } from '#/features/plan/plan';
import {
  PROMPT_PREDICTION_SECTION,
  PromptPredictionConfigSchema,
} from '#/features/promptPrediction/configSection';
import { SessionPromptPredictionService } from '#/features/promptPrediction/promptPredictionService';
import type { LlmOutcome } from '@moonshot-ai/core/llm/response';
import {
  contentsOf,
  createRequester,
  requesterContents,
  type LlmDimension,
  type LlmRequestPart,
  type LlmRequester,
} from '@moonshot-ai/core/llm/requester';
import type { FullLoopLlmRequester } from '@moonshot-ai/core/loop/request';
import type { TurnContinuation } from '@moonshot-ai/core/loop/index';
import type { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import type {
  ISessionActivityView,
  SessionActivityChangedEvent,
  SessionActivityState,
} from '#/session/sessionActivity/sessionActivity';

import { stubAgentContext } from '../../agent/agentContext/stubs';

async function waitFor(assert: () => void, timeoutMs = 2000): Promise<void> {
  const startedAt = Date.now();
  for (;;) {
    try {
      assert();
      return;
    } catch (error) {
      if (Date.now() - startedAt > timeoutMs) throw error;
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
  }
}

type PredictionDone = Extract<LlmOutcome, { type: 'done' }>;

function finish(
  text: string,
  toolCalls: PredictionDone['message']['toolCalls'] = [],
  finishReason: NonNullable<PredictionDone['finish']>['finishReason'] = 'completed',
): PredictionDone {
  const usage = { inputOther: 3, output: 2, inputCacheRead: 5, inputCacheCreation: 1 };
  return {
    type: 'done',
    finish: { finishReason, rawFinishReason: finishReason },
    message: {
      role: 'assistant',
      content: text.length === 0 ? [] : [{ type: 'think', think: 'reasoning' }, { type: 'text', text }],
      toolCalls,
      attributes: { usage },
    },
    usage,
    timing: {
      firstTokenLatencyMs: 120,
      streamDurationMs: 230,
      requestBuildMs: 3,
      serverFirstTokenMs: 117,
      serverDecodeMs: 220,
      clientConsumeMs: 4,
      clientBlockedMs: 200,
    },
    requestId: 'request-1',
  };
}

function structured(message: string | null): string {
  return JSON.stringify({ show: message === null ? 'no' : 'yes', message: message ?? '' });
}

interface HarnessOptions {
  readonly enabled?: boolean;
  readonly nonInteractive?: boolean;
  readonly clientKind?: ClientKind;
  readonly managedEnabled?: boolean;
  readonly memoryEnabled?: boolean;
  readonly memory?: { readonly prefetchCue: (text: string, signal: AbortSignal) => Promise<void> };
  readonly modeMutex?: { readonly activeModes: () => readonly string[] };
  readonly goal?: { readonly getGoal: () => { readonly goal: { readonly status: string } | null } };
}

function createHarness(options: HarnessOptions = {}) {
  let enabled = options.enabled;
  const managedEnabled = options.managedEnabled;
  const memoryEnabled = options.memoryEnabled;
  const resolveEnabled = (): boolean => managedEnabled ?? memoryEnabled ?? enabled ?? true;
  let lastEnded: TurnModelState['lastEnded'];
  let contextSnapshot: readonly ContextMessage[] = [
    { role: 'user', content: [{ type: 'text', text: 'hello' }], toolCalls: [] },
  ];
  let activityState: SessionActivityState = {
    busy: false,
    mainTurnActive: false,
    pendingInteraction: 'none',
    lastTurnReason: 'completed',
  };
  let nextResult: () => Promise<PredictionDone> = () =>
    Promise.resolve({ ...finish(structured('inspect the failing test')), requestId: undefined });

  const requests: Array<{ input?: LlmRequestPart; maxOutputSize?: number; signal?: AbortSignal }> = [];
  const wrap = (current: FullLoopLlmRequester): FullLoopLlmRequester => ({
    [requesterContents]: contentsOf(current),
    with: ((next: LlmRequestPart | LlmRequester<LlmDimension>) =>
      wrap(current.with(contentsOf(next)))) as FullLoopLlmRequester['with'],
    request: (rest) => current.request(rest),
    generate: (rest, control) => {
      requests.push({ input: contentsOf(current.with(rest)), signal: control.signal });
      control.onEvent?.({ type: 'llm.delta.request_id', requestId: 'request-1' });
      return nextResult();
    },
  });
  const requester = wrap(createRequester() as FullLoopLlmRequester);
  const loop = {
    requester,
    resolveMaxOutputTokens: (maxOutputSize?: number) => {
      requests.push({ maxOutputSize });
      return maxOutputSize;
    },
    history: () => contextSnapshot,
    rawHistory: () => contextSnapshot,
    snapshot: () => ({
      state: 'idle',
      queue: [],
      notificationCount: 0,
      paused: false,
      hasPendingRequests: false,
    }),
  };

  const bus = new EventBusService();
  const agent = stubAgentContext(MAIN_AGENT_ID);
  bus.activateAgent(agent);
  const telemetry = { track2: mock(() => undefined) } as unknown as ITelemetryService;
  const handle = {
    id: MAIN_AGENT_ID,
    accessor: {
      get: (token: unknown) => {
        if (token === IAgentLoopService) return loop;
        if (token === IAgentStateService) return { get: () => ({ lastEnded }) };
        if (token === IAgentPlanService) return { status: () => Promise.resolve(null) };
        if (token === ITelemetryService) return telemetry;
        if (token === IEventBus) return bus;
        if (token === IAssociativeMemoryService && options.memory !== undefined) return options.memory;
        if (token === IAgentModeMutexService && options.modeMutex !== undefined) return options.modeMutex;
        if (token === IAgentGoalService && options.goal !== undefined) return options.goal;
        throw new Error('unexpected service');
      },
    },
  };

  const activityEmitter = new Emitter<SessionActivityChangedEvent>();
  const configEmitter = new Emitter<ConfigChangedEvent>();
  const flagEmitter = new Emitter<void>();
  const willClose = new Emitter<{ agentId: string }>();
  const didCreateScope = new Emitter<{ handle: unknown }>();
  const didClose = new Emitter<{ agentId: string }>();
  const lifecycle = {
    handleOf: (id: string) => (id === MAIN_AGENT_ID ? handle : undefined),
    onWillClose: willClose.event,
    onDidCreateScope: didCreateScope.event,
    onDidClose: didClose.event,
  } as unknown as IAgentLifecycleService;
  const activity = {
    state: () => activityState,
    onDidChange: activityEmitter.event,
  } as unknown as ISessionActivityView;
  const flags = {
    enabled: () => true,
    onDidChangeFlags: flagEmitter.event,
  } as unknown as IFlagService;
  const config = {
    get: (domain: string) =>
      domain === PROMPT_PREDICTION_SECTION ? { enabled: resolveEnabled() } : undefined,
    inspect: (domain: string) =>
      domain === PROMPT_PREDICTION_SECTION
        ? {
            value: { enabled: resolveEnabled() },
            defaultValue: { enabled: true },
            envValue: undefined,
            userValue: enabled === undefined ? undefined : { enabled },
            memoryValue: memoryEnabled === undefined ? undefined : { enabled: memoryEnabled },
            managedValue: managedEnabled === undefined ? undefined : { enabled: managedEnabled },
          }
        : {},
    onDidChangeConfiguration: configEmitter.event,
  } as unknown as IConfigService;
  const log = { info: mock(() => undefined), debug: mock(() => undefined) } as unknown as ILogService;
  const bootstrap = {
    clientKind: options.clientKind,
    args: { nonInteractive: options.nonInteractive === true },
    getEnv: () => undefined,
  } as unknown as IBootstrapService;
  const service = new SessionPromptPredictionService(lifecycle, activity, flags, config, log, bootstrap);

  const generatedRequests = () => requests.filter((entry) => entry.input !== undefined);

  function endTurn(
    turnId: number,
    overrides: {
      readonly continuation?: TurnContinuation;
      readonly reason?: TurnEndedPayload['reason'];
      readonly promptIds?: readonly string[];
      readonly committed?: boolean;
      readonly endedAt?: number;
    } = {},
  ): void {
    const endedAt = overrides.endedAt ?? Date.now();
    lastEnded = { turnId, reason: overrides.reason ?? 'completed', endedAt };
    const committed: TurnEndedPayload = {
      agentId: MAIN_AGENT_ID,
      turnId,
      reason: overrides.reason ?? 'completed',
      continuation: overrides.continuation ?? 'none',
      ...(overrides.promptIds === undefined ? {} : { promptIds: overrides.promptIds }),
    };
    bus.publish(new CoreLoopEvent({
      agentId: MAIN_AGENT_ID,
      event: { type: 'turn.ended', turnId, outcome: { type: 'done', cause: { by: 'loop', reason: 'stop' } }, promptIds: [] },
      ...(overrides.committed === false ? {} : { committed }),
    }, endedAt), agent);
  }

  return {
    service,
    log,
    telemetry,
    requests,
    generatedRequests,
    endTurn,
    startTurn: (turnId: number, trigger: 'normal' | 'notify' | 'continue' = 'normal') => {
      bus.publish(new CoreLoopEvent({
        agentId: MAIN_AGENT_ID,
        event: { type: 'turn.started', turnId, trigger, promptIds: [] },
      }), agent);
    },
    undo: () => bus.publish(new ContextUndo({ agentId: MAIN_AGENT_ID, count: 1 }), agent),
    clear: () => bus.publish(new ContextClear({ agentId: MAIN_AGENT_ID }), agent),
    setActivity: (next: Partial<SessionActivityState>, cause: SessionActivityChangedEvent['cause']) => {
      activityState = { ...activityState, ...next };
      activityEmitter.fire({ state: activityState, cause });
    },
    setEnabled: (value: boolean) => {
      const previousValue = { enabled: resolveEnabled() };
      enabled = value;
      configEmitter.fire({
        domain: PROMPT_PREDICTION_SECTION,
        source: 'set',
        value: { enabled },
        previousValue,
      });
    },
    setNextResult: (fn: () => Promise<PredictionDone>) => {
      nextResult = fn;
    },
    setContext: (next: readonly ContextMessage[]) => {
      contextSnapshot = next;
    },
    getContext: () => contextSnapshot,
    dispose: () => service.dispose(),
    disposeBus: () => bus.dispose(),
  };
}

describe('SessionPromptPredictionService', () => {
  it('registers the promptPrediction config section with enabled defaulting to true', () => {
    expect(PROMPT_PREDICTION_SECTION).toBe('promptPrediction');
    expect(PromptPredictionConfigSchema.parse({})).toEqual({});
    expect(PromptPredictionConfigSchema.parse({ enabled: false })).toEqual({ enabled: false });
    expect(PromptPredictionConfigSchema.safeParse({ enabled: 'no' }).success).toBe(false);
    const contribution = getConfigSectionContributions().find(
      (entry) => entry.domain === PROMPT_PREDICTION_SECTION,
    );
    expect(contribution?.options.defaultValue).toEqual({ enabled: true });
  });

  it('starts on committed turn end and shares one promise and result across callers', async () => {
    const h = createHarness();
    const originalContext = h.getContext();
    try {
      await expect(h.service.predict({ predictionId: 'before-turn' })).resolves.toBeNull();
      expect(h.generatedRequests()).toHaveLength(0);

      h.endTurn(0);
      const [first, second, mismatch] = await Promise.all([
        h.service.predict({ predictionId: 'desktop' }),
        h.service.predict({ predictionId: 'rc-web', expectedTurnId: 0 }),
        h.service.predict({ predictionId: 'stale-client', expectedTurnId: 9 }),
      ]);
      expect(first).toBe('inspect the failing test');
      expect(second).toBe('inspect the failing test');
      expect(mismatch).toBeNull();
      expect(h.generatedRequests()).toHaveLength(1);

      await expect(h.service.predict({ predictionId: 'late-caller' })).resolves.toBe('inspect the failing test');
      expect(h.generatedRequests()).toHaveLength(1);

      expect(h.log.info).toHaveBeenCalledWith('prompt prediction finished', expect.objectContaining({
        turn_id: 0,
        status: 'generated',
        input_other: 3,
        cache_read_pct: 55.56,
        ttft_ms: 120,
        request_id: 'request-1',
      }));
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({
        turn_id: 0,
        status: 'generated',
        output_tokens: 2,
        input_cache_read: 5,
      }));
      const input = h.generatedRequests()[0]?.input;
      expect(input?.attributes).toEqual({ kind: 'prediction', turnId: 0 });
      expect(input?.model?.maxOutputTokens).toBe(512);
      expect(input?.content?.messages).toHaveLength(2);
      expect(input?.profile).toBeUndefined();
      expect(h.getContext()).toBe(originalContext);
    } finally {
      h.dispose();
      h.disposeBus();
    }
  });

  it('skips prediction when the turn is not truly ended or not eligible', async () => {
    const continued = createHarness();
    const nonInteractive = createHarness({ nonInteractive: true });
    const disabled = createHarness({ enabled: false });
    try {
      continued.endTurn(0, { continuation: 'turn' });
      await expect(continued.service.predict({ predictionId: 'a' })).resolves.toBeNull();
      expect(continued.generatedRequests()).toHaveLength(0);

      continued.endTurn(1, { committed: false });
      await expect(continued.service.predict({ predictionId: 'b' })).resolves.toBeNull();
      expect(continued.generatedRequests()).toHaveLength(0);

      continued.endTurn(2, { promptIds: ['p-1'], reason: 'failed' });
      await expect(continued.service.predict({ predictionId: 'c' })).resolves.toBeNull();
      expect(continued.generatedRequests()).toHaveLength(0);

      continued.endTurn(3, { reason: 'cancelled' });
      await expect(continued.service.predict({ predictionId: 'd' })).resolves.toBeNull();
      expect(continued.generatedRequests()).toHaveLength(0);

      nonInteractive.endTurn(0);
      await expect(nonInteractive.service.predict({ predictionId: 'e' })).resolves.toBeNull();
      expect(nonInteractive.generatedRequests()).toHaveLength(0);

      disabled.endTurn(0);
      await expect(disabled.service.predict({ predictionId: 'f' })).resolves.toBeNull();
      expect(disabled.generatedRequests()).toHaveLength(0);
    } finally {
      continued.dispose();
      continued.disposeBus();
      nonInteractive.dispose();
      nonInteractive.disposeBus();
      disabled.dispose();
      disabled.disposeBus();
    }
  });

  it('defaults off outside TUI, desktop, and web hosts unless explicitly enabled', async () => {
    const offByDefault = [
      createHarness({ clientKind: 'acp' }),
      createHarness({ clientKind: 'vscode' }),
      createHarness({ clientKind: 'acp', enabled: false }),
      createHarness({ clientKind: 'vscode', enabled: false }),
    ];
    const onHosts = [
      createHarness({ clientKind: 'acp', enabled: true }),
      createHarness({ clientKind: 'vscode', enabled: true }),
      createHarness({ clientKind: 'vscode', managedEnabled: true }),
      createHarness({ clientKind: 'acp', memoryEnabled: true }),
      createHarness({ clientKind: 'cli' }),
      createHarness({ clientKind: 'cli/web' }),
      createHarness({ clientKind: 'cli/rc' }),
      createHarness({ clientKind: 'desktop' }),
      createHarness({ clientKind: 'desktop/rc' }),
      createHarness(),
    ];
    const all = [...offByDefault, ...onHosts];
    try {
      for (const h of offByDefault) {
        h.endTurn(0);
        await expect(h.service.predict({ predictionId: 'default-off' })).resolves.toBeNull();
        expect(h.generatedRequests()).toHaveLength(0);
      }

      const acp = offByDefault[0]!;
      acp.setEnabled(true);
      acp.endTurn(1);
      await expect(acp.service.predict({ predictionId: 'acp-opt-in' })).resolves.toBe(
        'inspect the failing test',
      );
      expect(acp.generatedRequests()).toHaveLength(1);
      acp.setEnabled(false);
      await expect(acp.service.predict({ predictionId: 'acp-opt-in-revoked' })).resolves.toBeNull();
      acp.endTurn(2);
      await expect(acp.service.predict({ predictionId: 'acp-opt-out-again' })).resolves.toBeNull();
      expect(acp.generatedRequests()).toHaveLength(1);

      const vscode = offByDefault[1]!;
      vscode.setEnabled(true);
      vscode.endTurn(1);
      await expect(vscode.service.predict({ predictionId: 'vscode-opt-in' })).resolves.toBe(
        'inspect the failing test',
      );
      expect(vscode.generatedRequests()).toHaveLength(1);
      vscode.setEnabled(false);
      await expect(
        vscode.service.predict({ predictionId: 'vscode-opt-in-revoked' }),
      ).resolves.toBeNull();
      vscode.endTurn(2);
      await expect(
        vscode.service.predict({ predictionId: 'vscode-opt-out-again' }),
      ).resolves.toBeNull();
      expect(vscode.generatedRequests()).toHaveLength(1);

      for (const h of onHosts) {
        h.endTurn(0);
        await expect(h.service.predict({ predictionId: 'enabled' })).resolves.toBe(
          'inspect the failing test',
        );
        expect(h.generatedRequests()).toHaveLength(1);
      }
    } finally {
      for (const h of all) {
        h.dispose();
        h.disposeBus();
      }
    }
  });

  it('predicts on background continuation and ignores background or subagent activity', async () => {
    const h = createHarness();
    try {
      h.setNextResult(() => new Promise<PredictionDone>(() => undefined));
      h.endTurn(0, { continuation: 'background' });
      const pending = h.service.predict({ predictionId: 'waiting' });
      await waitFor(() => { expect(h.generatedRequests()).toHaveLength(1); });

      h.setActivity({ busy: true }, 'background');
      expect(h.generatedRequests()[0]?.signal?.aborted).toBe(false);

      h.startTurn(1, 'notify');
      expect(h.generatedRequests()[0]?.signal?.aborted).toBe(true);
      await expect(pending).resolves.toBeNull();
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({
        status: 'cancelled',
        reason: 'activity_turn_started',
      }));
      await expect(h.service.predict({ predictionId: 'after-turn-started' })).resolves.toBeNull();
    } finally {
      h.dispose();
      h.disposeBus();
    }
  });

  it('invalidates a settled prediction on turn start, undo, clear, config off, and TTL', async () => {
    const h = createHarness();
    try {
      h.endTurn(0);
      await expect(h.service.predict({ predictionId: 't0' })).resolves.toBe('inspect the failing test');
      h.startTurn(1);
      await expect(h.service.predict({ predictionId: 't0-after-start' })).resolves.toBeNull();

      h.endTurn(1);
      await expect(h.service.predict({ predictionId: 't1' })).resolves.toBe('inspect the failing test');
      h.undo();
      await expect(h.service.predict({ predictionId: 't1-after-undo' })).resolves.toBeNull();

      h.endTurn(2);
      await expect(h.service.predict({ predictionId: 't2' })).resolves.toBe('inspect the failing test');
      h.clear();
      await expect(h.service.predict({ predictionId: 't2-after-clear' })).resolves.toBeNull();

      h.endTurn(3);
      await expect(h.service.predict({ predictionId: 't3' })).resolves.toBe('inspect the failing test');
      h.setEnabled(false);
      await expect(h.service.predict({ predictionId: 't3-after-config-off' })).resolves.toBeNull();

      h.setEnabled(true);
      h.endTurn(4, { endedAt: Date.now() - 16 * 60 * 1000 });
      await expect(h.service.predict({ predictionId: 't4-expired' })).resolves.toBeNull();
      await expect(h.service.predict({ predictionId: 't4-expired-again' })).resolves.toBeNull();
    } finally {
      h.dispose();
      h.disposeBus();
    }
  });

  it('cancels by caller id and aborts on pending interaction, stale context, timeout, and dispose', async () => {
    const h = createHarness();
    try {
      h.setNextResult(() => new Promise<PredictionDone>(() => undefined));
      h.endTurn(0);
      const cancelled = h.service.predict({ predictionId: 'cancel-me' });
      await waitFor(() => { expect(h.generatedRequests()).toHaveLength(1); });
      expect(h.service.cancel('unknown')).toBe(false);
      expect(h.service.cancel('cancel-me', 'escape')).toBe(true);
      expect(h.service.cancel('cancel-me', 'escape')).toBe(false);
      await expect(cancelled).resolves.toBeNull();
      expect(h.generatedRequests()[0]?.signal?.aborted).toBe(true);
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({
        status: 'cancelled',
        reason: 'escape',
      }));

      h.endTurn(1);
      const interacted = h.service.predict({ predictionId: 'interaction' });
      await waitFor(() => { expect(h.generatedRequests()).toHaveLength(2); });
      h.setActivity({ busy: true, pendingInteraction: 'approval' }, 'interaction');
      await expect(interacted).resolves.toBeNull();
      expect(h.generatedRequests()[1]?.signal?.aborted).toBe(true);
      h.setActivity({ busy: false, pendingInteraction: 'none' }, 'interaction');

      let resolveStale!: (result: PredictionDone) => void;
      h.setNextResult(() => new Promise<PredictionDone>((resolve) => {
        resolveStale = resolve;
      }));
      h.endTurn(2);
      const stale = h.service.predict({ predictionId: 'stale' });
      await waitFor(() => { expect(h.generatedRequests()).toHaveLength(3); });
      h.setContext([]);
      resolveStale(finish(structured('must not leak')));
      await expect(stale).resolves.toBeNull();

      h.setContext([{ role: 'user', content: [{ type: 'text', text: 'hello' }], toolCalls: [] }]);
      h.setNextResult(() => new Promise<PredictionDone>(() => undefined));
      jest.useFakeTimers();
      try {
        h.endTurn(3);
        const timedOut = h.service.predict({ predictionId: 'timeout' });
        await advanceTimersByTimeAsync((ms) => {
          jest.advanceTimersByTime(ms);
        }, 0);
        expect(h.generatedRequests()).toHaveLength(4);
        await advanceTimersByTimeAsync((ms) => {
          jest.advanceTimersByTime(ms);
        }, 20_000);
        await expect(timedOut).resolves.toBeNull();
        expect(h.generatedRequests()[3]?.signal?.aborted).toBe(true);
        expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({
          status: 'timeout',
        }));
      } finally {
        jest.useRealTimers();
      }

      h.endTurn(4);
      const disposed = h.service.predict({ predictionId: 'dispose' });
      await waitFor(() => { expect(h.generatedRequests()).toHaveLength(5); });
      h.dispose();
      await expect(disposed).resolves.toBeNull();
      expect(h.generatedRequests()[4]?.signal?.aborted).toBe(true);
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({
        status: 'cancelled',
        reason: 'disposed',
      }));
      expect(h.service.cancel('dispose')).toBe(false);
    } finally {
      h.disposeBus();
    }
  });

  it('rejects tool calls, control characters, filtered output, empty and invalid payloads', async () => {
    const h = createHarness();
    try {
      h.setNextResult(() => Promise.resolve(finish(structured('ignored'), [{ type: 'function', id: 'call-1', name: 'Read', arguments: '{}' }])));
      h.endTurn(0);
      await expect(h.service.predict({ predictionId: 'tools' })).resolves.toBeNull();
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({ status: 'tool_call' }));

      h.setNextResult(() => Promise.resolve(finish(structured('run this\u001b[2J'))));
      h.endTurn(1);
      await expect(h.service.predict({ predictionId: 'control' })).resolves.toBeNull();

      h.setNextResult(() => Promise.resolve(finish(structured('partial'), [], 'filtered')));
      h.endTurn(2);
      await expect(h.service.predict({ predictionId: 'filtered' })).resolves.toBeNull();

      h.setNextResult(() => Promise.resolve(finish(structured(null))));
      h.endTurn(3);
      await expect(h.service.predict({ predictionId: 'no-prediction' })).resolves.toBeNull();
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({ status: 'empty' }));

      h.setNextResult(() => Promise.resolve(finish('not json')));
      h.endTurn(4);
      await expect(h.service.predict({ predictionId: 'invalid-json' })).resolves.toBeNull();
      expect(h.telemetry.track2).toHaveBeenCalledWith('prediction_generated', expect.objectContaining({ status: 'invalid' }));

      expect(h.generatedRequests()).toHaveLength(5);
    } finally {
      h.dispose();
      h.disposeBus();
    }
  });

  it('suppresses prediction when another structured mode or active goal is present', async () => {
    const modeState = {
      activeModes: [] as readonly string[],
      goal: null as { status: string } | null,
    };
    const h = createHarness({
      modeMutex: { activeModes: () => modeState.activeModes },
      goal: { getGoal: () => ({ goal: modeState.goal }) },
    });
    try {
      modeState.activeModes = ['spec'];
      h.endTurn(0);
      await expect(h.service.predict({ predictionId: 'spec-active' })).resolves.toBeNull();

      modeState.activeModes = [];
      modeState.goal = { status: 'active' };
      h.endTurn(1);
      await expect(h.service.predict({ predictionId: 'goal-active' })).resolves.toBeNull();
      expect(h.generatedRequests()).toHaveLength(0);
    } finally {
      h.dispose();
      h.disposeBus();
    }
  });

  it('uses local native edge runtime for prediction without calling main requester', async () => {
    const g = globalThis as typeof globalThis & Record<string, unknown>;
    const prev = g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'];
    let gpuCalls = 0;
    g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () => Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () => {
        gpuCalls += 1;
        return Promise.resolve({
          text: '{"show":"yes","message":"run the tests"}',
          tokens: 8,
          elapsedMs: 12,
        });
      },
      stop: () => Promise.resolve(),
    };
    const pending = Promise.withResolvers<void>();
    const prefetchCue = mock((_text: string, _signal: AbortSignal) => pending.promise);
    const h = createHarness({ memory: { prefetchCue } });
    try {
      h.setContext([{ role: 'user', content: [{ type: 'text', text: 'fix the bug and run tests' }], toolCalls: [] }]);
      h.endTurn(0);
      const result = await h.service.predict({ predictionId: 'edge-pred' });
      expect(result).toBe('run the tests');
      expect(gpuCalls).toBe(1);
      expect(h.generatedRequests()).toHaveLength(0);
      expect(prefetchCue).toHaveBeenCalledTimes(1);
      expect(prefetchCue.mock.calls[0]?.[0]).toBe('run the tests');
      const signal = prefetchCue.mock.calls[0]?.[1];
      expect(signal?.aborted).toBe(false);
      h.dispose();
      expect(signal?.aborted).toBe(true);
      pending.resolve();
    } finally {
      h.disposeBus();
      if (prev === undefined) delete g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'];
      else g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'] = prev;
    }
  });
});
