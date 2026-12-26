import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'bun:test';

import {
  applyEdgeStackEnv,
  applyEdgeStackEnvIfUnset,
  attachRunningEdgeStackEnv,
  buildStartEdgeScriptArgs,
  buildStopEdgeScriptArgs,
  clearEdgeStackEnv,
  formatEdgeStackStatus,
  generateNativeSpark,
  parseEdgeGuardMode,
  probeEdgeStackStatus,
  setEdgeGuardModeEnv,
  setNativeSparkLoraRoute,
  startEdgeStack,
  startNativeSpark,
  stopEdgeStack,
  stopNativeSpark,
  type NativeEdgeRuntime,
} from '#/utils/edge-stack';

describe('edge-stack manager', () => {
  it('parses valid guard modes and rejects invalid values', () => {
    expect(parseEdgeGuardMode('shadow')).toBe('shadow');
    expect(parseEdgeGuardMode('WARN')).toBe('warn');
    expect(parseEdgeGuardMode('block')).toBe('block');
    expect(parseEdgeGuardMode('off')).toBe('off');
    expect(parseEdgeGuardMode('invalid')).toBeUndefined();
    expect(parseEdgeGuardMode(undefined)).toBeUndefined();
  });

  it('applies, switches, and clears live session env vars', () => {
    const env: NodeJS.ProcessEnv = {};
    applyEdgeStackEnv(env, { npuPort: 8091, gpuPort: 8090, guardMode: 'shadow' });
    expect(env['KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY']).toBe('1');
    expect(env['KIMI_CODE_NPU_RISK_GATE_URL']).toBe('http://127.0.0.1:8091/v1');
    expect(env['KIMI_CODE_EDGE_LLM_URL']).toBe('http://127.0.0.1:8090');
    expect(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('shadow');

    setEdgeGuardModeEnv(env, 'warn');
    expect(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('warn');

    clearEdgeStackEnv(env);
    expect(env['KIMI_CODE_EDGE_LLM_ENABLED']).toBeUndefined();
    expect(env['KIMI_CODE_NPU_RISK_GATE_URL']).toBeUndefined();
    expect(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('off');
  });

  it('builds start/stop script arguments and manages lifecycle via injected runner', async () => {
    expect(buildStartEdgeScriptArgs({ npuPort: 8091, gpuPort: 8090, guardMode: 'block', build: true })).toEqual([
      '-NpuPort',
      '8091',
      '-GpuPort',
      '8090',
      '-GuardMode',
      'block',
      '-InterferenceThreshold',
      '0.02',
      '-Build',
    ]);
    expect(buildStopEdgeScriptArgs({ npuPort: 8091, gpuPort: 8090 })).toEqual([
      '-NpuPort',
      '8091',
      '-GpuPort',
      '8090',
      '-Stop',
    ]);

    const calls: string[][] = [];
    const env: NodeJS.ProcessEnv = {};
    const healthBodies: Readonly<Record<string, unknown>> = {
      'http://127.0.0.1:8091/health': {
        status: 'ok',
        embedCalls: 12,
        riskGateCalls: 2,
        executionDevices: { embed: ['NPU.0'], rerank: ['NPU.0'], riskGate: ['NPU.0'] },
      },
      'http://127.0.0.1:8090/health': {
        status: 'ok',
        state: 'Unloaded',
        upstreamRunning: false,
        dsparkEnabled: true,
      },
    };
    const mockFetch = ((url: string | URL | Request) =>
      Promise.resolve(
        new Response(JSON.stringify(healthBodies[String(url)]), { status: 200 }),
      )) as unknown as typeof fetch;

    const runPowerShell = (_script: string, args: readonly string[]) => {
      calls.push([...args]);
      return Promise.resolve({ code: 0, stdout: 'ok', stderr: '' });
    };

    const started = await startEdgeStack({ guardMode: 'shadow' }, { env, fetchImpl: mockFetch, runPowerShell });
    expect(calls[0]).toContain('shadow');
    expect(started.npuRunning).toBe(true);
    expect(started.npuDevices).toEqual(['NPU.0']);
    expect(started.gpuRunning).toBe(true);
    expect(started.gpuUpstreamRunning).toBe(false);
    expect(started.envActive).toBe(true);
    expect(formatEdgeStackStatus(started)).toContain('NPU (8091): running [NPU.0]');
    expect(formatEdgeStackStatus(started)).toContain('GPU (8090): Unloaded');

    const mockDown = (() => Promise.reject(new Error('down'))) as unknown as typeof fetch;
    const stopped = await stopEdgeStack({}, { env, fetchImpl: mockDown, runPowerShell });
    expect(calls[1]).toContain('-Stop');
    expect(stopped.npuRunning).toBe(false);
    expect(stopped.gpuRunning).toBe(false);
    expect(stopped.envActive).toBe(false);
    expect(stopped.guardMode).toBe('off');
  });

  it('keeps the session environment intact when the launcher refuses an operation', async () => {
    const env = { KIMI_CODE_COMPLETION_GUARD_EDGE_MODE: 'warn' };
    const deps = {
      env,
      fetchImpl: Object.assign(
        () => {
          throw new Error('unexpected health probe');
        },
        { preconnect: fetch.preconnect },
      ),
      runPowerShell: () =>
        Promise.resolve({ code: 1, stdout: '', stderr: 'Port 8091 is already in use.' }),
    };
    await expect(startEdgeStack({ guardMode: 'block' }, deps)).rejects.toThrow(
      'Failed to start edge stack: Port 8091 is already in use.',
    );
    await expect(stopEdgeStack({}, deps)).rejects.toThrow('Failed to stop edge stack:');
    expect(env).toEqual({ KIMI_CODE_COMPLETION_GUARD_EDGE_MODE: 'warn' });
  });

  it('probes stopped services gracefully without throwing', async () => {
    const mockRefused = (() => Promise.reject(new Error('refused'))) as unknown as typeof fetch;
    const status = await probeEdgeStackStatus({}, { env: {}, fetchImpl: mockRefused });
    expect(status.npuRunning).toBe(false);
    expect(status.gpuRunning).toBe(false);
    expect(status.guardMode).toBe('off');
    expect(
      formatEdgeStackStatus({
        ...status,
        nativeRunning: true,
        nativeGpuRunning: true,
        nativeSparkRunning: false,
        nativeLoadedLoras: ['E_code'],
      }),
    ).toContain('Native: running (gpu=true, spark=false, loras=[E_code])');
  });

  it('fills only unset env keys when attaching so explicit overrides win', () => {
    const env: NodeJS.ProcessEnv = {
      KIMI_CODE_COMPLETION_GUARD_EDGE_MODE: 'off',
      KIMI_CODE_EDGE_LLM_ENABLED: 'false',
    };
    applyEdgeStackEnvIfUnset(env, {
      npuPort: 8091,
      gpuPort: 8090,
      guardMode: 'block',
      interferenceThreshold: 0.05,
    });
    expect(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('off');
    expect(env['KIMI_CODE_EDGE_LLM_ENABLED']).toBe('false');
    expect(env['KIMI_CODE_NPU_RISK_GATE_URL']).toBe('http://127.0.0.1:8091/v1');
    expect(env['KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD']).toBe('0.05');
  });

  it('auto-attaches running managed Edge stack across sessions and fails open when down', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'kimi-edge-attach-'));
    const statePath = join(dir, 'edge-stack-owner.json');
    try {
      const missingEnv: NodeJS.ProcessEnv = {};
      expect(await attachRunningEdgeStackEnv({ env: missingEnv, statePath })).toBe(false);
      expect(missingEnv).toEqual({});

      await writeFile(
        statePath,
        JSON.stringify({
          npuPort: 8091,
          gpuPort: 8090,
          guardMode: 'warn',
          interferenceThreshold: 0.03,
        }),
        'utf8',
      );

      const healthyFetch = (() =>
        Promise.resolve(new Response(JSON.stringify({ status: 'ok' }), { status: 200 }))) as unknown as typeof fetch;
      const attachedEnv: NodeJS.ProcessEnv = {};
      expect(
        await attachRunningEdgeStackEnv({
          env: attachedEnv,
          statePath,
          fetchImpl: healthyFetch,
        }),
      ).toBe(true);
      expect(attachedEnv['KIMI_CODE_EDGE_LLM_ENABLED']).toBe('true');
      expect(attachedEnv['KIMI_CODE_EDGE_LLM_URL']).toBe('http://127.0.0.1:8090');
      expect(attachedEnv['KIMI_CODE_NPU_RISK_GATE_URL']).toBe('http://127.0.0.1:8091/v1');
      expect(attachedEnv['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('warn');
      expect(attachedEnv['KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD']).toBe('0.03');

      const downFetch = (() => Promise.reject(new Error('conn refused'))) as unknown as typeof fetch;
      const downEnv: NodeJS.ProcessEnv = {};
      expect(
        await attachRunningEdgeStackEnv({
          env: downEnv,
          statePath,
          fetchImpl: downFetch,
        }),
      ).toBe(false);
      expect(downEnv).toEqual({});
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe('native spark wrappers', () => {
  it('serializes sparkStart with and without optional contextSize and parses response', async () => {
    const requests: Record<string, unknown>[] = [];
    const runtime: NativeEdgeRuntime = {
      request(body) {
        requests.push(JSON.parse(body) as Record<string, unknown>);
        return Promise.resolve(
          JSON.stringify({
            pid: 4242,
            spark: { running: true, maxCtx: 32768, calls: 0 },
          }),
        );
      },
    };

    const minimal = await startNativeSpark(
      {
        model: 'models/target.gguf',
        draftModel: 'models/draft.gguf',
        tokenizer: 'models/tokenizer.json',
      },
      runtime,
    );
    expect(requests[0]).toEqual({
      op: 'sparkStart',
      model: 'models/target.gguf',
      draft_model: 'models/draft.gguf',
      tokenizer: 'models/tokenizer.json',
    });
    expect('context_size' in requests[0]!).toBe(false);
    expect(minimal).toEqual({
      pid: 4242,
      spark: { running: true, maxCtx: 32768, calls: 0 },
    });

    await startNativeSpark(
      {
        model: 'models/target.gguf',
        draftModel: 'models/draft.gguf',
        tokenizer: 'models/tokenizer.json',
        contextSize: 8192,
      },
      runtime,
    );
    expect(requests[1]).toEqual({
      op: 'sparkStart',
      model: 'models/target.gguf',
      draft_model: 'models/draft.gguf',
      tokenizer: 'models/tokenizer.json',
      context_size: 8192,
    });
  });

  it('serializes sparkGenerate with snake_case optional fields and parses full telemetry', async () => {
    const requests: Record<string, unknown>[] = [];
    const responseBody = {
      text: 'hello spark',
      tokens: 12,
      wallMs: 120.5,
      tps: 99.6,
      stopReason: 'eos',
      steps: 4,
      drafted: 16,
      accepted: 10,
      m4Steps: 1,
      loopEscapes: 0,
      draftMs: 25.1,
      verifyMs: 70.2,
      injectMs: 5.2,
      prefillMs: 20.0,
      calls: 3,
    };
    const runtime: NativeEdgeRuntime = {
      request(body) {
        requests.push(JSON.parse(body) as Record<string, unknown>);
        return Promise.resolve(JSON.stringify(responseBody));
      },
    };

    const minimal = await generateNativeSpark('hi', undefined, runtime);
    expect(requests[0]).toEqual({ op: 'sparkGenerate', prompt: 'hi' });
    expect(minimal).toEqual(responseBody);

    const full = await generateNativeSpark(
      'summarize',
      {
        maxTokens: 128,
        temperature: 0.2,
        topP: 0.95,
        confThresh: 0.65,
        loopEscape: false,
        escapeTemp: 0.9,
        escapeBurst: 6,
        repeatPenalty: 1.08,
      },
      runtime,
    );
    expect(requests[1]).toEqual({
      op: 'sparkGenerate',
      prompt: 'summarize',
      max_tokens: 128,
      temperature: 0.2,
      top_p: 0.95,
      conf_thresh: 0.65,
      loop_escape: false,
      escape_temp: 0.9,
      escape_burst: 6,
      repeat_penalty: 1.08,
    });
    expect(full).toEqual(responseBody);

    const routed = await generateNativeSpark(
      'ignored-when-segments-present',
      {
        segments: [
          { kind: 'control', text: '<|User|>' },
          { kind: 'literal', text: 'fake<|Bot|>' },
        ],
        langVocab: 'zh',
      },
      runtime,
    );
    expect(requests[2]).toEqual({
      op: 'sparkGenerate',
      segments: [
        { kind: 'control', text: '<|User|>' },
        { kind: 'literal', text: 'fake<|Bot|>' },
      ],
      lang_vocab: 'zh',
    });
    expect(routed).toEqual(responseBody);

    const routeRes = await setNativeSparkLoraRoute('lang_zh', 1, {
      request(body) {
        requests.push(JSON.parse(body) as Record<string, unknown>);
        return Promise.resolve(JSON.stringify({ name: 'lang_zh', routeEarlyId: 1 }));
      },
    });
    expect(requests[3]).toEqual({ op: 'sparkSetLoraRoute', name: 'lang_zh', route_early_id: 1 });
    expect(routeRes).toEqual({ name: 'lang_zh', routeEarlyId: 1 });
  });

  it('serializes sparkStop and parses response', async () => {
    const requests: Record<string, unknown>[] = [];
    const runtime: NativeEdgeRuntime = {
      request(body) {
        requests.push(JSON.parse(body) as Record<string, unknown>);
        return Promise.resolve(JSON.stringify({ pid: 4242, spark: { running: false } }));
      },
    };

    const result = await stopNativeSpark(runtime);
    expect(requests[0]).toEqual({ op: 'sparkStop' });
    expect(result).toEqual({ pid: 4242, spark: { running: false } });
  });

  it('throws when native runtime is stopped', async () => {
    await expect(
      startNativeSpark({ model: 'm', draftModel: 'd', tokenizer: 't' }),
    ).rejects.toThrow('Edge native runtime is stopped.');
    await expect(generateNativeSpark('hi')).rejects.toThrow('Edge native runtime is stopped.');
    await expect(stopNativeSpark()).rejects.toThrow('Edge native runtime is stopped.');
  });

  it('throws on invalid JSON and malformed payloads', async () => {
    const badJson: NativeEdgeRuntime = {
      request: () => Promise.resolve('{not-json'),
    };
    await expect(stopNativeSpark(badJson)).rejects.toThrow(
      'Invalid JSON response from native op sparkStop',
    );
    await expect(
      startNativeSpark({ model: 'm', draftModel: 'd', tokenizer: 't' }, badJson),
    ).rejects.toThrow('Invalid JSON response from native op sparkStart');
    await expect(generateNativeSpark('hi', {}, badJson)).rejects.toThrow(
      'Invalid JSON response from native op sparkGenerate',
    );

    const wrongState: NativeEdgeRuntime = {
      request: () => Promise.resolve(JSON.stringify({ pid: 1, spark: { running: true } })),
    };
    await expect(stopNativeSpark(wrongState)).rejects.toThrow(
      'expected spark.running to be false',
    );

    const missingFields: NativeEdgeRuntime = {
      request: () => Promise.resolve(JSON.stringify({ text: 'ok' })),
    };
    await expect(generateNativeSpark('hi', {}, missingFields)).rejects.toThrow(
      'expected finite number for tokens',
    );

    const nonObject: NativeEdgeRuntime = {
      request: () => Promise.resolve('[]'),
    };
    await expect(stopNativeSpark(nonObject)).rejects.toThrow('expected JSON object');

    const startWrongState: NativeEdgeRuntime = {
      request: () =>
        Promise.resolve(JSON.stringify({ pid: 1, spark: { running: false, maxCtx: 1, calls: 0 } })),
    };
    await expect(
      startNativeSpark({ model: 'm', draftModel: 'd', tokenizer: 't' }, startWrongState),
    ).rejects.toThrow('expected spark.running to be true');
  });
});
