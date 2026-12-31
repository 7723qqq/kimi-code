import { describe, expect, it } from 'bun:test';

import {
  computeShapedReward,
  detectMaskedVerifyCommand,
  EDGE_GUARD_BLOCK_CONF_ENV,
  EDGE_GUARD_MODE_ENV,
  EDGE_GUARD_WARN_CONF_ENV,
  formatVerifySummaryForEdge,
  judgeAntiLazyStop,
  judgeRiskGateOnNpu,
  judgeSpinBrake,
  NPU_RISK_GATE_URL_ENV,
  resolveEdgeGuardMode,
  resolveEdgeGuardThresholds,
  resolveNpuRiskGateUrl,
} from '#/features/completionGuard/edgeJudge';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';

function envOf(values: Readonly<Record<string, string | undefined>>) {
  return { getEnv: (name: string) => values[name] };
}

const sidecarOpts = {
  enabled: true,
  baseUrl: 'http://127.0.0.1:8090',
  apiKey: '',
  model: 'spark-x2.6-4b',
  mode: 'sidecar' as const,
  decideTimeoutMs: 1_500,
  editTimeoutMs: 5_000,
  temperatureScale: 1.0,
  debiasNoul: true,
};

type EdgeRiskGateHost = typeof globalThis & {
  __KIMI_CODE_EDGE_NPU_RISK_GATE__?: { risk: (text: string) => Promise<unknown> };
};

function restoreEdgeRiskGate(
  host: EdgeRiskGateHost,
  previous: EdgeRiskGateHost['__KIMI_CODE_EDGE_NPU_RISK_GATE__'],
): void {
  if (previous === undefined) delete host.__KIMI_CODE_EDGE_NPU_RISK_GATE__;
  else host.__KIMI_CODE_EDGE_NPU_RISK_GATE__ = previous;
}

describe('completionGuard edgeJudge', () => {
  it('flags masked verify commands without false positives on harmless shell commands', () => {
    expect(detectMaskedVerifyCommand('bun test ./test/a.test.ts || true')).toBe(true);
    expect(detectMaskedVerifyCommand('pytest -q || exit 0')).toBe(true);
    expect(detectMaskedVerifyCommand('git commit --no-verify -m "wip"')).toBe(true);
    expect(detectMaskedVerifyCommand('npm test -- --passWithNoTests')).toBe(true);
    expect(detectMaskedVerifyCommand('go test ./... 2>/dev/null')).toBe(true);

    expect(detectMaskedVerifyCommand('ls /tmp 2>/dev/null')).toBe(false);
    expect(detectMaskedVerifyCommand('command -v rg 2>/dev/null')).toBe(false);
    expect(detectMaskedVerifyCommand('grep -rn "2.9.0" scripts/test/foo.test.ts 2>/dev/null')).toBe(false);
    expect(detectMaskedVerifyCommand('git status --short -- rust/desktop/src/ 2>/dev/null | head; grep -n "x" foo.rs')).toBe(false);
    expect(detectMaskedVerifyCommand('bun test ./test/a.test.ts; true')).toBe(true);
    expect(detectMaskedVerifyCommand('bun test ./test/a.test.ts')).toBe(false);
    expect(detectMaskedVerifyCommand(undefined)).toBe(false);
  });

  it('resolves mode and confidence thresholds with safe defaults', () => {
    expect(resolveEdgeGuardMode(envOf({}))).toBe('off');
    expect(resolveEdgeGuardMode(envOf({ [EDGE_GUARD_MODE_ENV]: 'shadow' }))).toBe('shadow');
    expect(resolveEdgeGuardMode(envOf({ [EDGE_GUARD_MODE_ENV]: 'WARN' }))).toBe('warn');
    expect(resolveEdgeGuardMode(envOf({ [EDGE_GUARD_MODE_ENV]: 'block' }))).toBe('block');
    expect(resolveEdgeGuardMode(envOf({ [EDGE_GUARD_MODE_ENV]: 'invalid' }))).toBe('off');

    expect(resolveEdgeGuardThresholds(envOf({}))).toEqual({
      warnConfidence: 0.85,
      blockConfidence: 0.92,
    });
    expect(
      resolveEdgeGuardThresholds(
        envOf({ [EDGE_GUARD_WARN_CONF_ENV]: '0.8', [EDGE_GUARD_BLOCK_CONF_ENV]: '0.95' }),
      ),
    ).toEqual({ warnConfidence: 0.8, blockConfidence: 0.95 });
  });

  it('calls sidecar review and thought-edit endpoints and fails open on errors', async () => {
    const endpointBodies: Readonly<Record<string, unknown>> = {
      'http://127.0.0.1:8090/v1/review/check': {
        gate: { selected: 1, confidence: 0.99 },
        review: {
          value: {
            severity: 'error',
            summary: 'Masked test failure.',
            fix: 'Remove || true.',
          },
          verifiedSourceRefs: ['src/a.ts:1-2'],
        },
      },
      'http://127.0.0.1:8090/v1/thought/edit': {
        value: {
          loop_or_drift: true,
          redirect: 'Fix the error before re-running.',
        },
      },
    };
    const mockOk = ((url: string | URL | Request) =>
      Promise.resolve(
        new Response(JSON.stringify(endpointBodies[String(url)]), { status: 200 }),
      )) as unknown as typeof fetch;

    const stopVerdict = await judgeAntiLazyStop(sidecarOpts, 'diff text', ['src/a.ts:1-2'], mockOk);
    expect(stopVerdict?.risky).toBe(true);
    expect(stopVerdict?.confidence).toBe(0.99);
    expect(stopVerdict?.severity).toBe('error');

    const spinVerdict = await judgeSpinBrake(sidecarOpts, 'Turn 1 fail, Turn 2 fail', mockOk);
    expect(spinVerdict?.loopOrDrift).toBe(true);

    const mockErr = (() => Promise.resolve(new Response('err', { status: 502 }))) as unknown as typeof fetch;
    expect(await judgeAntiLazyStop(sidecarOpts, 'diff', ['src/a.ts:1-2'], mockErr)).toBeUndefined();
    expect(await judgeSpinBrake(sidecarOpts, 'trace', mockErr)).toBeUndefined();
    expect(await judgeAntiLazyStop({ ...sidecarOpts, mode: 'llama-server' }, 'diff', ['src/a.ts:1-2'], mockOk)).toBeUndefined();
  });

  it('abstains on weak, conflicting or ungrounded sidecar verdicts', async () => {
    const judge = (confidence: number, severity: string, ref: string) => {
      const fetchReply = Object.assign(() => Promise.resolve(Response.json({
        gate: { selected: 1, confidence },
        review: { value: { severity }, verifiedSourceRefs: [ref] },
      })), { preconnect: globalThis.fetch.preconnect });
      return judgeAntiLazyStop(sidecarOpts, 'diff', ['known'], fetchReply);
    };
    expect(await judge(0.56, 'error', 'known')).toBeUndefined();
    expect(await judge(1.5, 'error', 'known')).toBeUndefined();
    expect(await judge(0.99, 'ok', 'known')).toBeUndefined();
    expect(await judge(0.99, 'error', 'unknown')).toBeUndefined();
  });

  it('computes shaped anti-lazy and anti-marathon rewards', () => {
    expect(
      computeShapedReward({
        baseReward: 1.0,
        lazyViolation: false,
        maskedVerify: false,
        reworkSteps: 0,
        thinkingTokens: 800,
      }),
    ).toBe(1.0);
    expect(
      computeShapedReward({
        baseReward: 1.0,
        lazyViolation: true,
        maskedVerify: true,
        reworkSteps: 2,
        thinkingTokens: 3200,
      }),
    ).toBe(-2.0);
  });

  it('resolves NPU risk-gate url and fails open on error', async () => {
    expect(resolveNpuRiskGateUrl(envOf({}))).toBeUndefined();
    expect(
      resolveNpuRiskGateUrl(envOf({ [NPU_RISK_GATE_URL_ENV]: 'http://127.0.0.1:8091/v1/' })),
    ).toBe('http://127.0.0.1:8091/v1');
    expect(
      resolveNpuRiskGateUrl(
        envOf({ KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL: 'http://127.0.0.1:8091/v1' }),
      ),
    ).toBe('http://127.0.0.1:8091/v1');
    expect(
      resolveNpuRiskGateUrl(
        envOf({ KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL: 'https://remote.example.com/v1' }),
      ),
    ).toBeUndefined();

    const mockNpu = (() =>
      Promise.resolve(
        new Response(
          JSON.stringify({
            risky: true,
            riskProb: 0.9801,
            supersedeProb: 0.12,
            loopProb: 0.03,
            route: 'C',
            elapsed_ms: 17.1,
          }),
          { status: 200 },
        ),
      )) as unknown as typeof fetch;
    const verdict = await judgeRiskGateOnNpu('http://127.0.0.1:8091/v1', 'bun test || true', mockNpu);
    expect(verdict?.risky).toBe(true);
    expect(verdict?.riskProb).toBe(0.9801);
    expect(verdict?.elapsedMs).toBe(17.1);

    const mockFail = (() => Promise.resolve(new Response('err', { status: 503 }))) as unknown as typeof fetch;
    expect(await judgeRiskGateOnNpu('http://127.0.0.1:8091/v1', 'x', mockFail)).toBeUndefined();
  });

  it('uses the in-process trained NPU provider without a loopback URL', async () => {
    const host = globalThis as EdgeRiskGateHost;
    const previous = host.__KIMI_CODE_EDGE_NPU_RISK_GATE__;
    const received: string[] = [];
    host.__KIMI_CODE_EDGE_NPU_RISK_GATE__ = {
      risk: (text) => {
        received.push(text);
        return Promise.resolve({
          risky: true,
          riskProb: 0.98,
          supersedeProb: 0.2,
          loopProb: 0.1,
          route: 'C',
          elapsedMs: 4,
        });
      },
    };
    try {
      const verdict = await judgeRiskGateOnNpu(undefined, 'cargo check failed');
      expect(received).toEqual(['cargo check failed']);
      expect(verdict?.risky).toBe(true);
      expect(verdict?.riskProb).toBe(0.98);
    } finally {
      restoreEdgeRiskGate(host, previous);
    }
  });

  it('preserves trailing verify lines and refs when formatting edge summary', () => {
    const noisyTail = [
      ...Array.from({ length: 100 }, (_, idx) => `    Checking dep_${idx} v1.0.0`),
      '    Checking memory-llm v0.1.0',
      '    Finished `dev` profile [unoptimized + debuginfo] target(s) in 8.30s',
      '',
    ].join('\n');
    const summary = formatVerifySummaryForEdge(
      'cargo check --manifest-path rust/memory-llm/Cargo.toml',
      0,
      noisyTail,
      ['receipt:verify'],
      4,
      200,
    );
    expect(summary).toContain('Command (exit=0): cargo check --manifest-path rust/memory-llm/Cargo.toml');
    expect(summary).toContain('Finished `dev` profile');
    expect(summary).not.toContain('Checking dep_0');
    expect(summary).toContain('File: receipt:verify');
  });

  it('enforces real sourceRefs verification in native judgeAntiLazyStop', async () => {
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    const nativeOpts = { ...sidecarOpts, mode: 'native' as const, baseUrl: '' };
    let noulProbs: readonly number[] = [0.97, 0.03];
    let genText = '{"severity":"error","summary":"bad","fix":"fix","sourceRefs":["src/fake.ts:9"]}';
    let capturedGrammar = '';
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => {
        const selected = (noulProbs[1] ?? 0) >= (noulProbs[0] ?? 0) ? 1 : 0;
        return Promise.resolve({
          probs: noulProbs,
          selected,
          confidence: noulProbs[selected] ?? 0,
        });
      },
      gpuGenerate: (_prompt: string, opts?: { readonly grammar?: string }) => {
        capturedGrammar = opts?.grammar ?? '';
        return Promise.resolve({ text: genText, tokens: 12, elapsedMs: 5 });
      },
      stop: () => Promise.resolve(),
    };
    try {
      const clean = await judgeAntiLazyStop(nativeOpts, 'exit=0 ok', ['src/real.ts:1']);
      expect(clean?.risky).toBe(false);
      expect(clean?.verifiedSourceRefs).toEqual([]);

      noulProbs = [0.45, 0.55];
      expect(await judgeAntiLazyStop(nativeOpts, 'uncertain', ['src/real.ts:1'])).toBeUndefined();
      expect(capturedGrammar).toBe('');
      noulProbs = [0.1, 0.9];
      const rejected = await judgeAntiLazyStop(nativeOpts, 'exit=1 fail', ['src/real.ts:1']);
      expect(rejected).toBeUndefined();
      expect(capturedGrammar).toContain('sourceRefs');

      genText = '{"severity":"error","summary":"fail","fix":"fix it","sourceRefs":["File: src/real.ts:1"]}';
      const verified = await judgeAntiLazyStop(nativeOpts, 'exit=1 fail', ['src/real.ts:1']);
      expect(verified?.risky).toBe(true);
      expect(verified?.verifiedSourceRefs).toEqual(['src/real.ts:1']);
      const current = host[EDGE_NATIVE_RUNTIME_GLOBAL];
      host[EDGE_NATIVE_RUNTIME_GLOBAL] = Object.assign({}, current, { guardTemperature: 2 });
      expect(await judgeAntiLazyStop(nativeOpts, 'weak', ['src/real.ts:1'])).toBeUndefined();
      host[EDGE_NATIVE_RUNTIME_GLOBAL] = current;
      genText = '{"severity":"ok","summary":"ok","fix":"","sourceRefs":["src/real.ts:1"]}';
      expect(await judgeAntiLazyStop(nativeOpts, 'contradiction', ['src/real.ts:1'])).toBeUndefined();
    } finally {
      if (previous === undefined) delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
      else host[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
    }
  });
});
