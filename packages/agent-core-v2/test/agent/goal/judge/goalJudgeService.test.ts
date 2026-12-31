import { describe, expect, it } from 'bun:test';

import { requesterContents } from '@moonshot-ai/core/llm/requester';
import type { FullLoopLlmRequester } from '@moonshot-ai/core/loop/index';

import { AgentGoalJudgeService } from '#/agent/goal/judge/goalJudgeService';
import type { GoalSnapshot } from '#/features/goal/types';

import { stubLog } from '../../../_base/log/stubs';

type GenerateBehavior = () => unknown;

function makeService(
  behaviors: readonly GenerateBehavior[],
  agentId = 'main',
): {
  readonly service: AgentGoalJudgeService;
  readonly retryFailures: Array<Record<string, unknown> | undefined>;
} {
  const queue = [...behaviors];
  const retryFailures: Array<Record<string, unknown> | undefined> = [];
  const requester = {
    [requesterContents]: {},
    with: () => requester,
    request: () => {
      throw new Error('request() is not used by the judge');
    },
    generate: () => {
      const next = queue.shift();
      if (next === undefined) throw new Error('unexpected judge request');
      return Promise.resolve(next());
    },
  } as unknown as FullLoopLlmRequester;

  const log = stubLog();
  log.warn = (message: string, fields?: Record<string, unknown>) => {
    if (message === 'goal.judge.transcript.retryFailed') retryFailures.push(fields);
  };

  const service = new AgentGoalJudgeService(
    { requester, resolveMaxOutputTokens: () => 512 } as never,
    { get: () => [] } as never,
    { resolveModelContext: () => ({ maxOutputSize: 4096 }) } as never,
    { agentId } as never,
    log,
    {} as never,
    {} as never,
  );
  return { service, retryFailures };
}

function doneOutcome(text: string): unknown {
  return {
    type: 'done',
    message: { role: 'assistant', content: [{ type: 'text', text }], toolCalls: [] },
    usage: { inputOther: 0, output: 0, inputCacheRead: 0, inputCacheCreation: 0 },
    requestId: 'judge-request',
    finish: { finishReason: 'completed', rawFinishReason: 'stop' },
  };
}

const goal = {
  goalId: 'goal-1',
  objective: 'ship the fix',
  status: 'active',
} as unknown as GoalSnapshot;

function restoreGlobalRuntime(target: Record<string, unknown>, key: string, previous: unknown): void {
  if (previous === undefined) delete target[key];
  else target[key] = previous;
}

describe('AgentGoalJudgeService', () => {
  it('rejects evaluation outside the main agent instead of passing', async () => {
    const { service } = makeService([], 'sub-1');

    const verdict = await service.evaluate(goal);

    expect(verdict.ok).toBe(false);
    expect(verdict.reason).toContain('not main agent');
  });

  it('reports a retry request failure instead of blaming the response format', async () => {
    const { service, retryFailures } = makeService([
      () => doneOutcome('not a verdict'),
      () => {
        throw new Error('provider connection reset');
      },
    ]);

    const verdict = await service.evaluate(goal);

    expect(verdict.ok).toBe(false);
    expect(verdict.reason).toBe(
      'The judge could not evaluate the goal because its retry request failed; ' +
        'continue working toward the condition.',
    );
    expect(verdict.reason).not.toContain('could not be parsed');
    expect(verdict.reason).not.toContain('provider connection reset');
    expect(retryFailures).toEqual([{ goalId: 'goal-1', error: 'provider connection reset' }]);
  });

  it('still reports a parse failure when the retry answered with unusable text', async () => {
    const { service, retryFailures } = makeService([
      () => doneOutcome('not a verdict'),
      () => doneOutcome('still not a verdict'),
    ]);

    const verdict = await service.evaluate(goal);

    expect(verdict.ok).toBe(false);
    expect(verdict.reason).toContain('could not be parsed after retry');
    expect(retryFailures).toEqual([{ goalId: 'goal-1' }]);
  });

  it('returns the retry verdict when the retry answers with valid JSON', async () => {
    const { service } = makeService([
      () => doneOutcome('not a verdict'),
      () => doneOutcome('{"ok": true, "reason": "done"}'),
    ]);

    expect(await service.evaluate(goal)).toEqual({ ok: true, impossible: undefined, reason: 'done' });
  });

  it('reports started and completed phases through onPhase on the transcript path', async () => {
    const { service } = makeService([() => doneOutcome('{"ok": false, "reason": "not yet"}')]);
    const phases: unknown[] = [];

    const verdict = await service.evaluate(goal, {
      mode: 'checkin',
      onPhase: (update) => phases.push(update),
    });

    expect(verdict.ok).toBe(false);
    expect(phases).toEqual([
      { phase: 'started', mode: 'checkin', path: 'transcript' },
      {
        phase: 'completed',
        mode: 'checkin',
        path: 'transcript',
        ok: false,
        impossible: undefined,
        reason: 'not yet',
      },
    ]);
  });

  it('uses independent subagent verification on completion mode when subagent infra is wired', async () => {
    const { service: fallbackOnly } = makeService([
      () => doneOutcome('{"ok": true, "reason": "transcript ok"}'),
    ]);
    expect(await fallbackOnly.evaluate(goal, { mode: 'checkin' })).toEqual({
      ok: true,
      impossible: undefined,
      reason: 'transcript ok',
    });

    let cleanedUp = false;
    let runPrompt = '';
    const subagents = {
      planSpawn: async () => ({ profileName: 'goal-verifier' }),
      spawn: async (opts: { readonly prompt: string }) => ({
        agentId: 'verifier-1',
        promptText: opts.prompt,
      }),
      run: async (_ctx: unknown, req: { readonly prompt: string }) => {
        runPrompt = req.prompt;
        return {
          completion: Promise.resolve({
            summary: '{"ok": true, "reason": "verified files and command output"}',
          }),
        };
      },
    };
    const lifecycle = {
      handleOf: () => ({
        accessor: {
          get: (token: { toString(): string }) => {
            const name = token.toString();
            if (name === 'agentPermissionModeService') return { setMode: () => {} };
            if (name === 'agentToolExecutorService') {
              return { registerHook: () => ({ dispose: () => {} }) };
            }
            if (name === 'agentScopeContext') return { agentContext: {} };
            return {};
          },
        },
      }),
      removeById: async () => {
        cleanedUp = true;
      },
    };
    const subagentService = new AgentGoalJudgeService(
      { requester: { generate: () => Promise.reject(new Error('should not call transcript judge')) }, resolveMaxOutputTokens: () => 512 } as never,
      { get: () => [] } as never,
      { resolveModelContext: () => ({ maxOutputSize: 4096 }) } as never,
      { agentId: 'main' } as never,
      stubLog(),
      subagents as never,
      {} as never,
      { current: lifecycle, onDidChange: () => ({ dispose: () => {} }) } as never,
      { current: { workDir: '/repo' }, onDidChange: () => ({ dispose: () => {} }) } as never,
    );

    const verdict = await subagentService.evaluate(goal, { mode: 'completion' });
    expect(verdict).toEqual({
      ok: true,
      impossible: undefined,
      reason: 'verified files and command output',
    });
    expect(runPrompt).toContain('# Goal Verification Task');
    expect(runPrompt).toContain('Working directory: /repo');
    expect(cleanedUp).toBe(true);
  });

  it('falls back to transcript evaluation when subagent verification fails', async () => {
    const subagents = {
      planSpawn: async () => {
        throw new Error('subagent unavailable');
      },
      spawn: async () => {
        throw new Error('should not spawn');
      },
      run: async () => {
        throw new Error('should not run');
      },
    };
    const requester = {
      [requesterContents]: {},
      with: () => requester,
      request: () => {
        throw new Error('unused');
      },
      generate: () => Promise.resolve(doneOutcome('{"ok": false, "reason": "fallback verdict"}')),
    } as unknown as FullLoopLlmRequester;
    const service = new AgentGoalJudgeService(
      { requester, resolveMaxOutputTokens: () => 512 } as never,
      { get: () => [] } as never,
      { resolveModelContext: () => ({ maxOutputSize: 4096 }) } as never,
      { agentId: 'main' } as never,
      stubLog(),
      subagents as never,
      {} as never,
      { current: { handleOf: () => {} }, onDidChange: () => ({ dispose: () => {} }) } as never,
    );

    expect(await service.evaluate(goal, { mode: 'completion', useSubagent: true })).toEqual({
      ok: false,
      impossible: undefined,
      reason: 'fallback verdict',
    });
  });

  it('only accepts nonterminal edge checkins and escalates terminal or uncertain decisions', async () => {
    const g = globalThis as typeof globalThis & Record<string, unknown>;
    const prevRt = g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'];
    const prevFetch = globalThis.fetch;
    let npuRisk = { risky: false, riskProb: 0.05, supersedeProb: 0.01, loopProb: 0.01, route: 'B' };
    g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'] = {
      risk: () => Promise.resolve(npuRisk),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      gpuDecide: () => Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () => Promise.resolve({ text: '{}', tokens: 1, elapsedMs: 1 }),
      stop: () => Promise.resolve(),
    };
    let local: { ok: boolean; reason: string; impossible?: boolean } = {
      ok: false,
      reason: 'missing test evidence',
    };
    globalThis.fetch = Object.assign(
      () =>
        Promise.resolve(
          new Response(
            JSON.stringify({ content: JSON.stringify(local) }),
            { status: 200 },
          ),
        ),
      { preconnect: prevFetch.preconnect },
    ) as typeof fetch;
    const envValues: Readonly<Record<string, string | undefined>> = {
      KIMI_CODE_EDGE_LLM_ENABLED: 'true',
      KIMI_CODE_EDGE_LLM_MODE: 'sidecar',
      KIMI_CODE_EDGE_LLM_URL: 'http://127.0.0.1:8090',
    };
    let mainCalls = 0;
    const requester = {
      [requesterContents]: {},
      with: () => requester,
      request: () => {
        throw new Error('unused');
      },
      generate: () => {
        mainCalls += 1;
        return Promise.resolve(doneOutcome('{"ok": false, "reason": "escalated to main"}'));
      },
    } as unknown as FullLoopLlmRequester;
    const makeSvc = (text = 'tests passed 14/14', count = 1) =>
      new AgentGoalJudgeService(
        { requester, resolveMaxOutputTokens: () => 512 } as never,
        { get: () => Array.from({ length: count }, () => ({ role: 'assistant', content: [{ type: 'text', text }] })) } as never,
        { resolveModelContext: () => ({ maxOutputSize: 4096 }) } as never,
        { agentId: 'main' } as never,
        stubLog(),
        {} as never,
        {} as never,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        { current: { getEnv: (name: string) => envValues[name] } } as never,
      );
    try {
      const clean = await makeSvc().evaluate(goal, { mode: 'checkin' });
      expect(clean).toEqual({ ok: false, impossible: undefined, reason: 'missing test evidence' });
      expect(mainCalls).toBe(0);
      local = { ok: true, reason: 'done' };
      expect((await makeSvc().evaluate(goal, { mode: 'checkin' })).reason).toBe('escalated to main');
      local = { ok: false, impossible: true, reason: 'blocked' };
      expect((await makeSvc().evaluate(goal, { mode: 'checkin' })).reason).toBe('escalated to main');
      expect(mainCalls).toBe(2);
      local = { ok: false, reason: 'continue' };

      npuRisk = { risky: true, riskProb: 0.92, supersedeProb: 0.01, loopProb: 0.01, route: 'D' };
      const escalated = await makeSvc().evaluate(goal, { mode: 'checkin' });
      expect(escalated).toEqual({ ok: false, impossible: undefined, reason: 'escalated to main' });
      expect(mainCalls).toBe(3);

      npuRisk = { ...npuRisk, risky: false, riskProb: 0.01 };
      expect((await makeSvc().evaluate(goal)).reason).toBe('escalated to main');
      expect((await makeSvc('partial', 9).evaluate(goal, { mode: 'checkin' })).ok).toBe(false);
      expect((await makeSvc('x'.repeat(701)).evaluate(goal, { mode: 'checkin' })).ok).toBe(false);
      npuRisk = { ...npuRisk, riskProb: Number.NaN };
      expect((await makeSvc().evaluate(goal, { mode: 'checkin' })).ok).toBe(false);
      delete g['__KIMI_CODE_EDGE_NATIVE_RUNTIME__'];
      expect((await makeSvc().evaluate(goal, { mode: 'checkin' })).ok).toBe(false);
      expect(mainCalls).toBe(8);
    } finally {
      globalThis.fetch = prevFetch;
      restoreGlobalRuntime(g, '__KIMI_CODE_EDGE_NATIVE_RUNTIME__', prevRt);
    }
  });
});
