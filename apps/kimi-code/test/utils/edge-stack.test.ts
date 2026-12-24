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
  parseEdgeGuardMode,
  probeEdgeStackStatus,
  setEdgeGuardModeEnv,
  startEdgeStack,
  stopEdgeStack,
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
