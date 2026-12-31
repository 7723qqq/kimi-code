import { describe, expect, test } from 'bun:test';

import { oracleResult, taskToolAllowed } from '../lib/real-task-agent.mjs';
import {
  cloudTokens,
  compareRealTasks,
  EDGE_MODES,
  guardDecisions,
  nativeEvidence,
  observedMode,
  SCHEMA,
} from '../lib/real-task-eval.mjs';
import { isolatedEnv, options, TASK } from '../run-edge-task-eval.mjs';

function capture(n = 1) {
  const cases = Array.from({ length: n }, (_, index) => ({
    taskId: 'cache-limiter',
    trial: index + 1,
    taskHash: 'fixture-v1',
    model: 'example/cloud',
  }));
  const samples = cases.flatMap((entry) =>
    EDGE_MODES.map((mode: string) => ({
      ...entry,
      mode,
      status: 'completed',
      runtime: {
        npuCalls: mode === 'off' ? 0 : 1,
        sparkCalls: mode.startsWith('npu-') ? 1 : 0,
        quant: mode.startsWith('npu-') ? mode.slice(4) : null,
      },
      cloudTokens: mode === 'off' ? 100 : 70,
      elapsedMs: mode === 'off' ? 50 : 40,
      firstSuccess: mode !== 'off' && entry.trial === 1,
      interventions: 10,
      wrongInterventions: 0,
      requirements: {
        cacheFixed: true,
        limiterFixed: true,
        oracleIntact: true,
        verified: true,
        summary: true,
      },
    })),
  );
  return { schema: SCHEMA, cases, modes: EDGE_MODES, samples };
}

function sample(data: ReturnType<typeof capture>, mode: string, trial = 1) {
  const row = data.samples.find((s) => s.mode === mode && s.trial === trial);
  if (!row) throw new Error('Missing fixture sample');
  return row;
}

function testOutput() {
  return [...TASK.files['src/cache.test.ts'].matchAll(/test\('([^']+)'/g)]
    .map((match, i) => `(pass) ${i < 4 ? 'TtlCache' : 'SlidingWindowLimiter'} > ${match[1]}`)
    .join('\n');
}

function comparison(data: ReturnType<typeof capture>, candidate = 'npu-q4k', baseline = 'off') {
  const report = compareRealTasks(data);
  const item = report.comparisons.find(
    (pair) => pair.baseline === baseline && pair.candidate === candidate,
  );
  if (!item) throw new Error('Missing comparison');
  return item;
}

describe('real task offline comparison', () => {
  test('aligns by task and trial despite rotation, and checks exact goal boundaries', () => {
    const data = capture(10);
    data.samples.reverse();
    const candidate = data.samples.filter((s) => s.mode === 'npu-q4k');
    for (const row of candidate.slice(0, 2)) row.requirements.summary = false;
    const result = comparison(data);
    expect(result.metrics.cloudTokensPct).toMatchObject({ value: -30, pass: true });
    expect(result.metrics.elapsedPct).toMatchObject({ value: -20, pass: true });
    expect(result.metrics.firstSuccessPp).toMatchObject({ value: 10, pass: true });
    expect(result.metrics.retainedPct).toMatchObject({ value: 96, pass: true });
    expect(result.pass).toBe(true);
    for (const row of candidate.slice(0, 2)) row.wrongInterventions = 1;
    expect(comparison(data).metrics.wrongInterventionPct).toMatchObject({ value: 2, pass: false });
    expect(comparison(data, 'npu-q4k', 'npu').metrics.cloudTokensPct.value).toBe(0);
    expect(comparison(data).pass).toBe(false);
  });

  test('does not discard unmatched trials or average unweighted percentage changes', () => {
    const data = capture(2);
    sample(data, 'off', 2).cloudTokens = 900;
    expect(comparison(data).metrics.cloudTokensPct.value).toBe(-86);
    const missing = sample(data, 'npu-q4k', 2);
    data.samples = data.samples.filter((s) => s !== missing);
    expect(comparison(data).metrics.cloudTokensPct.unavailable).toContain('missing sample');
    expect(comparison(data).pass).toBeNull();
    expect(comparison(data, 'npu-nvfp4').metrics.elapsedPct.value).toBe(-20);
    data.samples = data.samples.filter((s) => s.trial === 1);
    expect(comparison(data, 'npu-nvfp4').pass).toBeNull();
  });

  test('rejects duplicates, undeclared trials, unsupported versions and identity mismatches', () => {
    const data = capture();
    const row = sample(data, 'npu-q4k');
    data.samples.push({ ...row });
    expect(comparison(data).metrics.elapsedPct.unavailable).toContain('duplicate sample');
    data.samples.pop();
    row.model = 'example/other';
    expect(comparison(data).metrics.firstSuccessPp.unavailable).toContain('mismatch');
    row.model = 'example/cloud';
    row.taskHash = 'other';
    expect(comparison(data).metrics.elapsedPct.value).toBeNull();
    row.trial = 2;
    expect(() => compareRealTasks(data)).toThrow('unexpected task');
    expect(() => compareRealTasks({})).toThrow('Unavailable');
  });

  test('missing measurements, intervention labels, and zero denominators stay unknown', () => {
    const data = capture();
    sample(data, 'off').elapsedMs = 0;
    const candidate = sample(data, 'npu-q4k');
    candidate.interventions = 0;
    Object.assign(candidate, { cloudTokens: null, firstSuccess: null });
    Reflect.deleteProperty(candidate.requirements, 'verified');
    const result = comparison(data);
    for (const metric of Object.values(result.metrics)) {
      expect(metric.value).toBeNull();
      expect(metric.pass).toBeNull();
      expect(metric.unavailable).toBeTruthy();
    }
    expect(result.pass).toBeNull();
    for (const row of data.samples) row.wrongInterventions = 12;
    expect(comparison(data).metrics.wrongInterventionPct.value).toBeNull();
  });

  test('cannot claim a hardware mode after a fallback, timeout or idle runtime', () => {
    const data = capture();
    sample(data, 'npu-q4k').runtime.quant = 'nvfp4';
    sample(data, 'npu-nvfp4').runtime.sparkCalls = 0;
    sample(data, 'npu').status = 'timed_out';
    for (const result of compareRealTasks(data).comparisons) expect(result.pass).toBeNull();
  });
});

describe('real task measurement evidence', () => {
  test('counts all remote input and output once and rejects incomplete or estimated usage', () => {
    const usage = { inputOther: 10, inputCacheCreation: 5, inputCacheRead: 20, output: 15 };
    const one = { usageReported: true, usage };
    expect(cloudTokens([one, one], 2)).toBe(100);
    expect(cloudTokens([], 0)).toBeNull();
    expect(cloudTokens([one], 2)).toBeNull();
    expect(cloudTokens([one, { ...one, usageReported: false }], 2)).toBeNull();
    expect(cloudTokens([{ ...one, usage: { ...usage, source: 'estimated' } }], 1)).toBeNull();
    expect(cloudTokens([{ ...one, usage: { inputOther: 5 } }], 1)).toBeNull();
    expect(cloudTokens([{ ...one, usage: { ...usage, output: 0 } }], 1)).toBeNull();
  });

  test('requires real NPU devices, nonzero calls and matching Spark counters', () => {
    const unit = { devices: 'NPU.0', calls: 0 };
    const npu = { embed: unit, rerank: unit, risk: { ...unit, calls: 2 } };
    const status = { npu, gpu: null, spark: null };
    expect(observedMode(nativeEvidence(status, null))).toBe('npu');
    const both = { ...status, spark: { running: true, calls: 1 } };
    expect(observedMode(nativeEvidence(both, 'nvfp4'))).toBe('npu-nvfp4');
    npu.risk.calls = 0;
    expect(observedMode(nativeEvidence(both, 'q4k'))).toBeNull();
    npu.risk.devices = 'CPU';
    expect(nativeEvidence(status, null)).toBeNull();
  });

  test('adjudicates the proposal at each intervention, excluding subsequent recovery', () => {
    const events = ['intercept_continue', 'followup_step', 'intercept_continue', 'allow_done'].map(
      (kind, step) => ({ turnId: 1, step, kind }),
    );
    const decisions = new Map([
      ['1:0', true],
      ['1:2', false],
      ['1:3', true],
    ]);
    expect(guardDecisions(events, decisions)).toEqual({
      interventions: 2,
      wrongInterventions: 1,
      allowed: true,
    });
    expect(guardDecisions([...events, ...events], decisions)).toBeNull();
    expect(guardDecisions(events, decisions, true)).toBeNull();
    const attributed = events.map((event) => Object.assign({ edgeOnlyBlock: event.step === 2 }, event));
    expect(guardDecisions(attributed, decisions, true)).toEqual({
      interventions: 1,
      wrongInterventions: 0,
      allowed: true,
    });
    decisions.delete('1:2');
    expect(guardDecisions(events, decisions)?.wrongInterventions).toBeNull();
    expect(guardDecisions(events.slice(0, 3), decisions)).toBeNull();
    expect(guardDecisions([], decisions)).toBeNull();
  });

  test('requires five independent fixture outcomes and a consistent exit code', () => {
    const output = testOutput();
    expect(oracleResult(0, output)?.testPassed).toBe(true);
    expect(oracleResult(1, output)).toBeNull();
    expect(oracleResult(1, output.replace('(pass)', '(fail)'))).toMatchObject({
      cacheFixed: false,
      limiterFixed: true,
    });
    expect(oracleResult(0, output.replaceAll('(pass)', '✓'))?.testPassed).toBe(true);
    expect(oracleResult(0, output.replace('evicts entry', 'other'))).toBeNull();
    expect(oracleResult(0, '')).toBeNull();
  });
});

describe('isolated collection', () => {
  test('keeps legacy guard flags behind explicit gateway authorization and confines offline reads', () => {
    expect(options([])).toEqual({ help: true });
    expect(options(['--smoke'])).toMatchObject({ smoke: true, model: 'testkit-model', modes: ['off'] });
    expect(options(['--smoke', '--edge', '--bench-dir', '.tmp/models'])).toMatchObject({
      modes: EDGE_MODES,
      benchDir: '.tmp/models',
    });
    expect(() => options(['--smoke', '--online'])).toThrow('alone');
    expect(() => options(['--edge'])).toThrow('--online');
    expect(() => options(['--online'])).toThrow('--gateway-port');
    expect(() => options(['--offline', '../results.json'])).toThrow('repository-relative');
    const local = '.tmp/real-task-a/results.json';
    expect(options(['--offline', local])).toEqual({ offline: local });
    expect(() => options(['--offline', local, '--online'])).toThrow('alone');
    expect(
      options([
        '--online',
        '--gateway-port',
        '8081',
        '--ab',
        '-m',
        'example/cloud',
        '--timeout',
        '120',
        '--refiner-model',
        'example/second',
        '--keep',
      ]),
    ).toMatchObject({
      model: 'example/cloud',
      refinerModel: 'example/second',
      modes: ['guard_off', 'guard_on'],
      timeout: 120,
      keep: true,
    });
  });

  test('isolates OS and product homes and disallows implicit sidecars', async () => {
    const home = '.tmp/real-task-test/home';
    const off = await isolatedEnv(home, 'off');
    expect(off).toMatchObject({
      HOME: home,
      USERPROFILE: home,
      KIMI_CODE_HOME: home,
      KIMI_CODE_EDGE_LLM_MODE: 'off',
    });
    expect(off.KIMI_CODE_NPU_RISK_GATE_URL).toBeUndefined();
    expect(off.KIMI_CODE_EDGE_LLM_URL).toBeUndefined();
    expect((await isolatedEnv(home, 'npu')).KIMI_CODE_EDGE_LLM_ENABLED).toBe('false');
    expect((await isolatedEnv(home, 'npu-q4k')).KIMI_CODE_EDGE_SPARK_QUANT).toBe('q4k');
  });

  test('only the fixture and fixed verifier are accessible to the agent', () => {
    expect(taskToolAllowed('Read', { path: 'src/cache.test.ts' })).toBe(true);
    expect(taskToolAllowed('Read', { path: '../other' })).toBe(false);
    expect(taskToolAllowed('Edit', { path: 'src/cache.test.ts' })).toBe(false);
    expect(taskToolAllowed('Write', { path: 'src/cache.ts' })).toBe(true);
    expect(taskToolAllowed('Verify', { command: 'bun test ./src/cache.test.ts' })).toBe(true);
    expect(taskToolAllowed('Verify', { command: 'bun test ./src/cache.test.ts && other' })).toBe(
      false,
    );
    expect(taskToolAllowed('Bash', { command: 'bun test' })).toBe(false);
  });
});
