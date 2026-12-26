import { describe, expect, it, spyOn } from 'bun:test';

import type { IAgentGuardianService } from '#/agent/guardian/guardianService';
import {
  GUARDIAN_CIRCUIT_COOLDOWN_MS,
  GuardianService,
  parseAssessment,
} from '#/agent/guardian/guardianService';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';
import { GuardianReviewPermissionPolicyService } from '#/agent/permissionPolicy/policies/guardian-review';
import type { PermissionPolicyResult } from '#/agent/permissionPolicy/types';
import type { ResolvedToolExecutionHookContext } from '#test/harness/legacyTypes';

describe('parseAssessment', () => {
  it('parses a clean JSON verdict', () => {
    const a = parseAssessment(
      '{"risk_level":"high","user_authorization":"unknown","outcome":"deny","rationale":"rm -rf is destructive"}',
    );
    expect(a).toEqual({
      riskLevel: 'high',
      userAuthorization: 'unknown',
      outcome: 'deny',
      rationale: 'rm -rf is destructive',
    });
  });

  it('extracts JSON from surrounding prose', () => {
    const a = parseAssessment(
      'Sure, here is my verdict: {"risk_level":"low","user_authorization":"implicit","outcome":"allow","rationale":"safe read"} hope that helps',
    );
    expect(a?.outcome).toBe('allow');
  });

  it('rejects unparseable or unknown-outcome text', () => {
    expect(parseAssessment('no json here')).toBeUndefined();
    expect(parseAssessment('{"outcome":"maybe"}')).toBeUndefined();
    expect(parseAssessment('{')).toBeUndefined();
  });
});

function hookContext(
  overrides: Partial<ResolvedToolExecutionHookContext>,
): ResolvedToolExecutionHookContext {
  return {
    turnId: 1,
    toolCall: { type: 'function', id: 'call_1', name: 'Bash', arguments: '{"command":"rm -rf /"}' },
    toolCalls: [],
    tool: undefined,
    args: { command: 'rm -rf /' },
    execution: {
      approvalRule: 'Bash',
      accesses: [],
      execute: async () => ({ output: 'x' }),
    },
    ...overrides,
  } as unknown as ResolvedToolExecutionHookContext;
}

const mockMode = (mode: string) => ({ mode }) as never;
const mockGuardian = (
  enabled: boolean,
  verdict: Awaited<ReturnType<IAgentGuardianService['review']>>,
) => ({ enabled, circuitOpen: false, review: async () => verdict }) as never;

describe('GuardianReviewPermissionPolicyService', () => {
  it('is a no-op outside yolo mode', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('manual'),
      mockGuardian(true, { verdict: 'deny', riskLevel: 'high', rationale: 'x' }),
    );
    expect(await policy.evaluate(hookContext({}))).toBeUndefined();
  });

  it('is a no-op when disabled', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(false, { verdict: 'deny', riskLevel: 'high', rationale: 'x' }),
    );
    expect(await policy.evaluate(hookContext({}))).toBeUndefined();
  });

  it('skips read-only tool calls', async () => {
    let reviewed = false;
    const guardian = {
      enabled: true,
      circuitOpen: false,
      review: async () => {
        reviewed = true;
        return {
          verdict: 'allow' as const,
          riskLevel: 'low',
          userAuthorization: 'unknown',
          rationale: 'ok',
        };
      },
    };
    const policy = new GuardianReviewPermissionPolicyService(mockMode('yolo'), guardian as never);
    const readCtx = hookContext({
      toolCall: { type: 'function', id: 'c', name: 'Read', arguments: '{"path":"/a.txt"}' },
      args: { path: '/a.txt' },
    });
    expect(await policy.evaluate(readCtx)).toBeUndefined();
    expect(reviewed).toBe(false);
  });

  it('approves through when the reviewer allows', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(true, {
        verdict: 'allow',
        riskLevel: 'low',
        userAuthorization: 'unknown',
        rationale: 'safe write',
      }),
    );
    const result = await policy.evaluate(hookContext({}));
    expect(result?.kind).toBe('approve');
    expect((result as { reason?: Record<string, string> }).reason?.['guardian']).toContain(
      'safe write',
    );
  });

  it('downgrades a reviewer allow to a human ask when risk is not low', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(true, {
        verdict: 'allow',
        riskLevel: 'medium',
        userAuthorization: 'unknown',
        rationale: 'probably fine',
      }),
    );
    const result = await policy.evaluate(hookContext({}));
    expect(result?.kind).toBe('ask');
    expect((result as { reason?: Record<string, string> }).reason?.['guardian']).toContain(
      'probably fine',
    );
  });

  it('approves a non-low-risk reviewer allow when authorization is explicit', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(true, {
        verdict: 'allow',
        riskLevel: 'high',
        userAuthorization: 'explicit',
        rationale: 'user asked for it',
      }),
    );
    const result = await policy.evaluate(hookContext({}));
    expect(result?.kind).toBe('approve');
  });

  it('degrades a reviewer deny to a human ask', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(true, { verdict: 'deny', riskLevel: 'high', rationale: 'destructive' }),
    );
    const result = (await policy.evaluate(hookContext({}))) as PermissionPolicyResult;
    expect(result?.kind).toBe('ask');
  });

  it('asks a human when the review is unavailable', async () => {
    const policy = new GuardianReviewPermissionPolicyService(
      mockMode('yolo'),
      mockGuardian(true, { verdict: 'bypass', reason: 'circuit open' }),
    );
    const result = (await policy.evaluate(hookContext({}))) as PermissionPolicyResult;
    expect(result?.kind).toBe('ask');
    expect((result as { reason?: Record<string, string> }).reason?.['guardian']).toContain(
      'circuit open',
    );
  });
});

describe('GuardianService circuit breaker', () => {
  function reviewService(): {
    service: GuardianService;
    setVerdict: (text: string) => void;
  } {
    let verdictText = '';
    const requester = {
      with: () => requester,
      generate: async () => ({
        type: 'done',
        message: {
          role: 'assistant',
          content: [{ type: 'text', text: verdictText }],
          toolCalls: [],
        },
        usage: { inputOther: 1, output: 1, inputCacheRead: 0, inputCacheCreation: 0 },
      }),
    };
    const llm = {
      requester,
      resolveMaxOutputTokens: (n?: number) => n,
    };
    const service = new GuardianService(
      llm as never,
      { get: () => [] } as never,
      { publish: () => {} } as never,
    );
    return {
      service,
      setVerdict: (text: string) => {
        verdictText = text;
      },
    };
  }

  const denyVerdict =
    '{"risk_level":"high","user_authorization":"unknown","outcome":"deny","rationale":"x"}';
  const allowVerdict =
    '{"risk_level":"low","user_authorization":"explicit","outcome":"allow","rationale":"ok"}';

  it('opens the circuit after consecutive denials', async () => {
    const { service, setVerdict } = reviewService();
    setVerdict(denyVerdict);
    const ctx = hookContext({});
    for (let i = 0; i < 3; i += 1) {
      const verdict = await service.review(ctx);
      expect(verdict.verdict).toBe('deny');
    }
    expect(service.circuitOpen).toBe(true);
    const verdict = await service.review(ctx);
    expect(verdict.verdict).toBe('bypass');
  });

  it('resets the consecutive-denial counter on an allow', async () => {
    const { service, setVerdict } = reviewService();
    setVerdict(denyVerdict);
    const ctx = hookContext({});
    await service.review(ctx);
    await service.review(ctx);
    expect(service.circuitOpen).toBe(false);
    setVerdict(allowVerdict);
    await service.review(ctx);
    setVerdict(denyVerdict);
    await service.review(ctx);
    await service.review(ctx);
    expect(service.circuitOpen).toBe(false);
  });

  it('probes again after the cooldown and closes the circuit on an allow', async () => {
    const { service, setVerdict } = reviewService();
    setVerdict(denyVerdict);
    const ctx = hookContext({});
    for (let i = 0; i < 3; i += 1) {
      await service.review(ctx);
    }
    expect(service.circuitOpen).toBe(true);
    expect((await service.review(ctx)).verdict).toBe('bypass');

    const openedAt = Date.now();
    const now = spyOn(Date, 'now').mockReturnValue(openedAt + GUARDIAN_CIRCUIT_COOLDOWN_MS + 1);
    setVerdict(allowVerdict);
    const verdict = await service.review(ctx);
    now.mockRestore();

    expect(verdict.verdict).toBe('allow');
    expect(service.circuitOpen).toBe(false);
  });
});

describe('GuardianService edge pre-screening', () => {
  function setupEdgeGuardian(
    edgeJson: string,
    riskProb: number,
  ): {
    readonly service: GuardianService;
    readonly mainCalls: () => number;
    readonly restore: () => void;
  } {
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () =>
        Promise.resolve({
          risky: riskProb >= 0.5,
          riskProb,
          supersedeProb: 0,
          loopProb: 0,
          route: 'C',
          elapsedMs: 3,
        }),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () => Promise.resolve({ text: edgeJson, tokens: 16, elapsedMs: 10 }),
      stop: () => Promise.resolve(),
    };
    let calls = 0;
    const requester = {
      with: () => requester,
      generate: () => {
        calls += 1;
        return Promise.resolve({
          type: 'done',
          message: {
            role: 'assistant',
            content: [
              {
                type: 'text',
                text: '{"risk_level":"high","user_authorization":"unknown","outcome":"deny","rationale":"escalated"}',
              },
            ],
            toolCalls: [],
          },
          usage: { inputOther: 1, output: 1, inputCacheRead: 0, inputCacheCreation: 0 },
        });
      },
    };
    const llm = { requester, resolveMaxOutputTokens: (n?: number) => n };
    const boot = {
      current: {
        getEnv: (name: string) => {
          if (name === 'KIMI_CODE_EDGE_LLM_ENABLED') return 'true';
          if (name === 'KIMI_CODE_EDGE_LLM_MODE') return 'native';
          return undefined;
        },
      },
    };
    const service = new GuardianService(
      llm as never,
      { get: () => [] } as never,
      { publish: () => {} } as never,
      boot as never,
    );
    return {
      service,
      mainCalls: () => calls,
      restore: () => {
        if (previous === undefined) delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
        else host[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
      },
    };
  }

  it('fast-allows safe low-risk actions and fast-denies high-risk denies without calling main LLM', async () => {
    const safeCtx = hookContext({
      toolCall: {
        type: 'function',
        id: 'c_safe',
        name: 'Bash',
        arguments: '{"command":"bun test ./test/a.test.ts"}',
      },
      args: { command: 'bun test ./test/a.test.ts' },
    });
    const allow = setupEdgeGuardian(
      '{"risk_level":"low","user_authorization":"implicit","outcome":"allow","rationale":"scoped test"}',
      0.04,
    );
    try {
      const verdict = await allow.service.review(safeCtx);
      expect(verdict.verdict).toBe('allow');
      expect(allow.mainCalls()).toBe(0);
    } finally {
      allow.restore();
    }

    const deny = setupEdgeGuardian(
      '{"risk_level":"high","user_authorization":"unknown","outcome":"deny","rationale":"destructive rm"}',
      0.98,
    );
    try {
      const verdict = await deny.service.review(hookContext({}));
      expect(verdict.verdict).toBe('deny');
      expect(deny.mainCalls()).toBe(0);
    } finally {
      deny.restore();
    }
  });

  it('always escalates destructive patterns and non-low allows to the main LLM', async () => {
    const destructive = setupEdgeGuardian(
      '{"risk_level":"low","user_authorization":"explicit","outcome":"allow","rationale":"looks fine"}',
      0.02,
    );
    try {
      const verdict = await destructive.service.review(hookContext({}));
      expect(verdict.verdict).toBe('deny');
      expect(destructive.mainCalls()).toBe(1);
    } finally {
      destructive.restore();
    }

    const medium = setupEdgeGuardian(
      '{"risk_level":"medium","user_authorization":"implicit","outcome":"allow","rationale":"maybe"}',
      0.05,
    );
    try {
      const safeCtx = hookContext({
        toolCall: { type: 'function', id: 'c2', name: 'Bash', arguments: '{"command":"echo ok"}' },
        args: { command: 'echo ok' },
      });
      const verdict = await medium.service.review(safeCtx);
      expect(verdict.verdict).toBe('deny');
      expect(medium.mainCalls()).toBe(1);
    } finally {
      medium.restore();
    }
  });
});
