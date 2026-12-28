import { describe, expect, it } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import {
  EdgeConfigSchema,
  edgeFromToml,
  edgeToToml,
} from '#/features/edgeCoProcessor/configSection';
import {
  activateEdgeRuntimeForHost,
  attachRunningEdgeStackEnvForHost,
  clearNativeSparkCacheForHost,
  DEFAULT_EDGE_NATIVE_GPU_CONTEXT_SIZE,
  EDGE_SPARK_BASE_MODEL_ENV,
  getActiveNativeEdgeRuntime,
  getEdgeRuntimeStatusForHost,
  hasExplicitNativeEdgeEnv,
  isEdgeModuleEnabledForHost,
  isFactCardDistillEnabledForHost,
  shouldAutoStartNativeEdgeForHost,
  loadNativeSparkLoraForHost,
  loadNativeSparkPointerHeadForHost,
  nativeSparkDecideForHost,
  nativeSparkDecideNoulForHost,
  nativeSparkDecidePointerForHost,
  pollNativeStreamForHost,
  probeNativeEdgeStatusForHost,
  resolveDefaultNativeEdgePathsForHost,
  setNativeSparkLorasForHost,
  stopBuiltInEdgeRuntimeForHost,
  type NativeEdgeRuntimeHandle,
} from '#/features/edgeCoProcessor/edgeLifecycle';
import {
  DEFAULT_EDGE_DECIDE_TIMEOUT_MS,
  DEFAULT_EDGE_EDIT_TIMEOUT_MS,
  DEFAULT_EDGE_LLM_MODEL,
  EDGE_LLM_API_KEY_ENV,
  EDGE_LLM_ENABLED_ENV,
  EDGE_LLM_MODE_ENV,
  EDGE_LLM_MODEL_ENV,
  EDGE_LLM_TEMP_SCALE_ENV,
  EDGE_LLM_TIMEOUT_MS_ENV,
  EDGE_LLM_URL_ENV,
  resolveEdgeCoProcessorOptions,
} from '#/features/edgeCoProcessor/config';
import {
  normalizeSourceRef,
  sanitizeBoundaryTags,
  verifySourceRefs,
} from '#/features/edgeCoProcessor/grounding';
import {
  EDGE_NATIVE_RUNTIME_GLOBAL,
  jsonSchemaToGbnf,
} from '#/features/edgeCoProcessor/nativeRuntime';

function envOf(values: Readonly<Record<string, string | undefined>>): {
  getEnv(name: string): string | undefined;
} {
  return { getEnv: (name) => values[name] };
}

function bodyText(init: RequestInit | undefined): string {
  return String(init?.body ?? '');
}

function payloadFor(failMode: boolean): Record<string, unknown> {
  return failMode
    ? { severity: 'error', sourceRefs: ['src/invented.ts:1-2'] }
    : { severity: 'error', sourceRefs: ['File: src/real.ts:1-2'] };
}

function circuitResponse(call: number): Response {
  if (call <= 2) return new Response('boom', { status: 500 });
  return new Response(
    JSON.stringify({ answers: [{ id: 'q1', probs: [0.2, 0.8], selected: 1, confidence: 0.8 }] }),
    { status: 200 },
  );
}

function probabilityAt(answer: { readonly probs: readonly number[] } | undefined, index: number): number {
  const value = answer?.probs[index];
  return value ?? 1;
}

function callPrompt(calls: readonly string[], index: number): string {
  const parsed = JSON.parse(calls[index] ?? '{}') as { prompt?: string };
  return parsed.prompt ?? '';
}

function restoreGlobal(host: Record<string, unknown>, key: string, previous: unknown): void {
  if (previous === undefined) delete host[key];
  else host[key] = previous;
}

function expectWindowsStatusQuant(status: ReturnType<typeof getEdgeRuntimeStatusForHost>): void {
  if (process.platform === 'win32' && status.modelPath !== undefined) {
    expect(status.quant).toBe('q4k');
  }
}

describe('resolveEdgeCoProcessorOptions', () => {
  it('stays disabled by default', () => {
    expect(resolveEdgeCoProcessorOptions(envOf({ [EDGE_LLM_URL_ENV]: 'http://127.0.0.1:8080' }))).toBeUndefined();
    expect(
      resolveEdgeCoProcessorOptions(
        envOf({ [EDGE_LLM_ENABLED_ENV]: 'false', [EDGE_LLM_URL_ENV]: 'http://127.0.0.1:8080' }),
      ),
    ).toBeUndefined();
  });

  it('allows keyless loopback endpoints and defaults to llama-server mode', () => {
    for (const url of ['http://127.0.0.1:8080/', 'http://localhost:8080', 'http://[::1]:8080']) {
      const resolved = resolveEdgeCoProcessorOptions(
        envOf({ [EDGE_LLM_ENABLED_ENV]: 'true', [EDGE_LLM_URL_ENV]: url }),
      );
      expect(resolved).toEqual({
        enabled: true,
        baseUrl: url.replace(/\/+$/, ''),
        apiKey: '',
        model: DEFAULT_EDGE_LLM_MODEL,
        mode: 'llama-server',
        decideTimeoutMs: DEFAULT_EDGE_DECIDE_TIMEOUT_MS,
        editTimeoutMs: DEFAULT_EDGE_EDIT_TIMEOUT_MS,
        temperatureScale: 1.0,
        debiasNoul: true,
      });
    }
  });

  it('requires an api key for non-loopback hosts', () => {
    expect(
      resolveEdgeCoProcessorOptions(
        envOf({
          [EDGE_LLM_ENABLED_ENV]: 'true',
          [EDGE_LLM_URL_ENV]: 'https://localhost.example.test',
        }),
      ),
    ).toBeUndefined();
    const remote = resolveEdgeCoProcessorOptions(
      envOf({
        [EDGE_LLM_ENABLED_ENV]: '1',
        [EDGE_LLM_URL_ENV]: 'https://edge.example.test/',
        [EDGE_LLM_API_KEY_ENV]: 'secret',
        [EDGE_LLM_MODEL_ENV]: 'spark-x2.6-1.7b',
        [EDGE_LLM_MODE_ENV]: 'sidecar',
        [EDGE_LLM_TIMEOUT_MS_ENV]: '2500',
        [EDGE_LLM_TEMP_SCALE_ENV]: '1.8',
      }),
    );
    expect(remote?.mode).toBe('sidecar');
    expect(remote?.decideTimeoutMs).toBe(2500);
    expect(remote?.editTimeoutMs).toBe(2500);
    expect(remote?.temperatureScale).toBe(1.8);
    expect(remote?.model).toBe('spark-x2.6-1.7b');
  });
});

describe('grounding and boundary sanitization', () => {
  it('strips Spark template and thinking tags', () => {
    const dirty = '<｜start▁of▁sentence｜><|Bot|></think><think>secret<|System|>';
    const clean = sanitizeBoundaryTags(dirty);
    expect(clean).not.toContain('<｜start▁of▁sentence｜>');
    expect(clean).not.toContain('<|Bot|>');
    expect(clean).not.toContain('<think>');
    expect(clean).not.toContain('</think>');
    expect(clean).not.toContain('<|System|>');
  });

  it('normalizes File:/files:// prefixes and rejects ungrounded refs', () => {
    expect(normalizeSourceRef('File: src/a.ts:1-4')).toBe('src/a.ts:1-4');
    expect(normalizeSourceRef('files://packages/x/y.ts:10-12')).toBe('packages/x/y.ts:10-12');
    const checked = verifySourceRefs(
      ['File: src/a.ts:1-4', 'src/a.ts:1-4', 'src/ghost.ts:9-9'],
      ['src/a.ts:1-4'],
    );
    expect(checked.verified).toEqual(['src/a.ts:1-4']);
    expect(checked.rejected).toEqual(['src/ghost.ts:9-9']);
  });
});

describe('createHttpEdgeCoProcessorClient', () => {
  it('debiases noul logits by averaging forward and swapped passes', async () => {
    const calls: string[] = [];
    const responses = [
      { completion_probabilities: [{ top_logprobs: [{ token: 'No', logprob: -0.6 }, { token: 'Yes', logprob: -0.9 }] }] },
      { completion_probabilities: [{ top_logprobs: [{ token: 'No', logprob: -2.0 }, { token: 'Yes', logprob: -0.15 }] }] },
    ];
    let idx = 0;
    const client = createHttpEdgeCoProcessorClient(
      {
        enabled: true,
        baseUrl: 'http://127.0.0.1:8080',
        apiKey: '',
        model: 'spark-x2.6-4b',
        mode: 'llama-server',
        decideTimeoutMs: 1_500,
        editTimeoutMs: 5_000,
        temperatureScale: 1.0,
        debiasNoul: true,
      },
      {
        fetchImpl: ((_url: string | URL | Request, init?: RequestInit) => {
          calls.push(bodyText(init));
          return Promise.resolve(new Response(JSON.stringify(responses[idx++]), { status: 200 }));
        }) as unknown as typeof fetch,
      },
    );
    const [answer] = await client.decide('memory', 'state', [
      { kind: 'noul', id: 'q1', prompt: 'contradicts?' },
    ]);
    expect(calls).toHaveLength(2);
    const p0 = callPrompt(calls, 0);
    const p1 = callPrompt(calls, 1);
    expect(p0.slice(0, p0.indexOf('Answer '))).toBe(p1.slice(0, p1.indexOf('Answer ')));
    expect(p0).toContain('Answer Yes or No.');
    expect(p1).toContain('Answer No or Yes.');
    expect(answer?.selected).toBe(1);
    expect(probabilityAt(answer, 1)).toBeGreaterThan(probabilityAt(answer, 0));
  });

  it('enforces closed enum schema and rejects hallucinated sourceRefs', async () => {
    const capturedBodies: Record<string, unknown>[] = [];
    let failMode = false;
    const client = createHttpEdgeCoProcessorClient(
      {
        enabled: true,
        baseUrl: 'http://127.0.0.1:8080',
        apiKey: '',
        model: 'spark-x2.6-4b',
        mode: 'llama-server',
        decideTimeoutMs: 1_500,
        editTimeoutMs: 5_000,
        temperatureScale: 1.0,
        debiasNoul: false,
      },
      {
        fetchImpl: ((_url: string | URL | Request, init?: RequestInit) => {
          capturedBodies.push(JSON.parse(bodyText(init)) as Record<string, unknown>);
          const payload = payloadFor(failMode);
          return Promise.resolve(
            new Response(
              JSON.stringify({ choices: [{ message: { content: JSON.stringify(payload) } }] }),
              { status: 200 },
            ),
          );
        }) as unknown as typeof fetch,
      },
    );
    const ok = await client.editShort<{ severity: string; sourceRefs: string[] }>(
      'micro-review',
      {
        system: 'review',
        state: 'diff',
        prompt: 'check',
        allowedSourceRefs: ['src/real.ts:1-2'],
        schema: {
          type: 'object',
          properties: {
            severity: { type: 'string' },
            sourceRefs: { type: 'array', items: { type: 'string' } },
          },
        },
      },
    );
    expect(ok.verifiedSourceRefs).toEqual(['src/real.ts:1-2']);
    expect(ok.rejectedSourceRefs).toEqual([]);
    const rf = capturedBodies[0]?.['response_format'] as {
      json_schema: { schema: { properties: { sourceRefs: { minItems: number; items: { enum: string[] } } } } };
    };
    expect(rf.json_schema.schema.properties.sourceRefs.minItems).toBe(1);
    expect(rf.json_schema.schema.properties.sourceRefs.items.enum).toEqual(['src/real.ts:1-2']);

    failMode = true;
    await expect(
      client.editShort('micro-review', {
        system: 'review',
        state: 'diff',
        prompt: 'check',
        allowedSourceRefs: ['src/real.ts:1-2'],
        schema: {
          type: 'object',
          properties: { sourceRefs: { type: 'array', items: { type: 'string' } } },
        },
      }),
    ).rejects.toThrow('ungrounded sourceRefs');
  });

  it('opens the circuit breaker after consecutive failures and recovers after cooldown', async () => {
    let clock = 1_000;
    let calls = 0;
    const client = createHttpEdgeCoProcessorClient(
      {
        enabled: true,
        baseUrl: 'http://127.0.0.1:8080',
        apiKey: '',
        model: 'spark-x2.6-4b',
        mode: 'sidecar',
        decideTimeoutMs: 500,
        editTimeoutMs: 500,
        temperatureScale: 1.0,
        debiasNoul: false,
        circuitFailureThreshold: 2,
        circuitCooldownMs: 10_000,
      },
      {
        now: () => clock,
        fetchImpl: (() => {
          calls += 1;
          return Promise.resolve(circuitResponse(calls));
        }) as unknown as typeof fetch,
      },
    );
    await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow();
    await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow();
    await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow('circuit breaker is open');
    expect(calls).toBe(2);
    clock += 10_001;
    const [ans] = await client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }]);
    expect(ans?.selected).toBe(1);
    expect(calls).toBe(3);
  });

  it('applies circuit breaker and expectedScore parity to native mode', async () => {
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    let clock = 5_000;
    let attempts = 0;
    let shouldFail = false;
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => {
        attempts += 1;
        if (shouldFail) return Promise.reject(new Error('native boom'));
        return Promise.resolve({ probs: [0.2, 0.8], selected: 1, confidence: 0.8 });
      },
      gpuGenerate: () => Promise.resolve({ text: '{}', tokens: 1, elapsedMs: 1 }),
      stop: () => Promise.resolve(),
    };
    try {
      const client = createHttpEdgeCoProcessorClient(
        {
          enabled: true,
          baseUrl: '',
          apiKey: '',
          model: 'spark-x2.6-4b',
          mode: 'native',
          decideTimeoutMs: 500,
          editTimeoutMs: 500,
          temperatureScale: 1.0,
          debiasNoul: true,
          circuitFailureThreshold: 2,
          circuitCooldownMs: 10_000,
        },
        { now: () => clock },
      );
      const [ok] = await client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }]);
      expect(ok?.expectedScore).toBe(0.8);
      shouldFail = true;
      await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow('native boom');
      await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow('native boom');
      await expect(client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }])).rejects.toThrow('circuit breaker is open');
      expect(attempts).toBe(3);
      clock += 10_001;
      shouldFail = false;
      const [recovered] = await client.decide('memory', 's', [{ kind: 'noul', id: 'q1', prompt: 'p' }]);
      expect(recovered?.selected).toBe(1);
    } finally {
      restoreGlobal(host, EDGE_NATIVE_RUNTIME_GLOBAL, previous);
    }
  });
});

describe('jsonSchemaToGbnf', () => {
  it('supports optional properties, nullables, const, and unions', () => {
    const gbnf = jsonSchemaToGbnf({
      type: 'object',
      required: ['kind'],
      properties: {
        kind: { const: 'note' },
        tag: { type: ['string', 'null'] },
        extra: { anyOf: [{ type: 'integer' }, { type: 'boolean' }] },
      },
      additionalProperties: false,
    });
    expect(gbnf).toContain('const-');
    expect(gbnf).toContain('null ::= "null"');
    expect(gbnf).toContain('union-');
    expect(gbnf).toContain('(ws "," ws "\\"tag\\""');
    expect(gbnf).toContain('(ws "," ws "\\"extra\\""');

    const allOptional = jsonSchemaToGbnf({
      type: 'object',
      required: [],
      properties: {
        a: { type: 'string' },
        b: { type: 'boolean' },
      },
    });
    expect(allOptional).toContain('"\\"a\\"" ws ":" ws string');
    expect(allOptional).toContain('"\\"b\\"" ws ":" ws boolean');
  });
});

describe('edgeLifecycle', () => {
  it('detects explicit native env configuration and attaches a healthy managed sidecar', async () => {
    expect(hasExplicitNativeEdgeEnv({})).toBe(false);
    expect(hasExplicitNativeEdgeEnv({ KIMI_CODE_EDGE_LLM_MODE: 'native' })).toBe(true);
    expect(hasExplicitNativeEdgeEnv({ KIMI_CODE_EDGE_NATIVE_RUNTIME: 'C:/ov' })).toBe(true);

    const dir = await mkdtemp(join(tmpdir(), 'kimi-edge-lifecycle-'));
    const statePath = join(dir, 'edge-stack-owner.json');
    const prevFetch = globalThis.fetch;
    try {
      await writeFile(
        statePath,
        JSON.stringify({
          npuPort: 8091,
          gpuPort: 8090,
          guardMode: 'warn',
          interferenceThreshold: 0.04,
        }),
        'utf8',
      );
      const env: NodeJS.ProcessEnv = {
        KIMI_CODE_COMPLETION_GUARD_EDGE_MODE: 'block',
      };
      const healthyFetch = (() =>
        Promise.resolve(
          new Response(JSON.stringify({ status: 'ok' }), { status: 200 }),
        )) as unknown as typeof fetch;
      expect(
        await attachRunningEdgeStackEnvForHost({ env, statePath, fetchImpl: healthyFetch }),
      ).toBe(true);
      expect(env['KIMI_CODE_EDGE_LLM_MODE']).toBe('sidecar');
      expect(env['KIMI_CODE_EDGE_LLM_URL']).toBe('http://127.0.0.1:8090');
      expect(env['KIMI_CODE_NPU_RISK_GATE_URL']).toBe('http://127.0.0.1:8091/v1');
      expect(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']).toBe('block');
      expect(env['KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD']).toBe('0.04');

      globalThis.fetch = Object.assign(
        () =>
          Promise.resolve(new Response(JSON.stringify({ status: 'ok' }), { status: 200 })),
        { preconnect: prevFetch.preconnect },
      ) as typeof fetch;
      const hostEnv: NodeJS.ProcessEnv = {
        LOCALAPPDATA: dir,
        KIMI_CODE_EDGE_BENCH_DIR: dir,
      };
      expect(shouldAutoStartNativeEdgeForHost({ KIMI_CODE_EDGE_BENCH_DIR: dir })).toBe(false);
      expect(shouldAutoStartNativeEdgeForHost({ KIMI_CODE_EDGE_LLM_MODE: 'off' })).toBe(false);
      expect(shouldAutoStartNativeEdgeForHost({ KIMI_CODE_EDGE_LLM_ENABLED: 'false' })).toBe(false);
      expect(
        shouldAutoStartNativeEdgeForHost({
          KIMI_CODE_EDGE_LLM_MODE: 'llama-server',
          KIMI_CODE_EDGE_LLM_URL: 'http://127.0.0.1:8787',
        }),
      ).toBe(false);
      const activation = await activateEdgeRuntimeForHost(hostEnv);
      if (process.platform === 'win32') {
        expect(activation).toEqual({ builtInNativeActive: false, attachedSidecar: false });
      }
    } finally {
      globalThis.fetch = prevFetch;
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('forwards extended spark-cuda ops with exact payload shapes', async () => {
    const calls: Record<string, unknown>[] = [];
    const fake: NativeEdgeRuntimeHandle = {
      request(body) {
        const parsed = JSON.parse(body) as Record<string, unknown>;
        calls.push(parsed);
        switch (parsed['op']) {
          case 'sparkClearCache':
            return Promise.resolve(JSON.stringify({ cleared: true, cachedTokens: 0 }));
          case 'sparkLoadLora':
            return Promise.resolve(JSON.stringify({ loaded: ['E_code'] }));
          case 'sparkLoadPointerHead':
            return Promise.resolve(JSON.stringify({ loadedHeads: ['ptr_v1'] }));
          case 'sparkSetLoras':
            return Promise.resolve(JSON.stringify({ active: 1, switchMs: 0.05 }));
          case 'sparkDecide':
            return Promise.resolve(
              JSON.stringify({ logits: [0, 2], probs: [0.1, 0.9], selected: 1, confidence: 0.9 }),
            );
          case 'sparkDecidePointer':
            return Promise.resolve(
              JSON.stringify({
                scores: [-0.5, 1.5],
                probs: [0.2, 0.8],
                selected: 1,
                confidence: 0.8,
                temperature: 1.5,
                calls: 3,
                prefixHits: 2,
              }),
            );
          case 'sparkDecideNoul':
            return Promise.resolve(
              JSON.stringify({ probs: [0.05, 0.95], selected: 1, confidence: 0.95 }),
            );
          default:
            return Promise.resolve(
              JSON.stringify({ chunks: [{ t_ms: 1.2, tok: 1, acc: 0, text: 'ok' }], done: true }),
            );
        }
      },
    };
    expect(await clearNativeSparkCacheForHost(fake)).toEqual({ cleared: true, cachedTokens: 0 });
    expect(await loadNativeSparkLoraForHost('E_code', 'loras/E_code.gguf', fake)).toEqual(['E_code']);
    expect(await loadNativeSparkPointerHeadForHost('ptr_v1', 'heads/ptr_v1.gguf', fake)).toEqual([
      'ptr_v1',
    ]);
    expect(await setNativeSparkLorasForHost([{ name: 'E_code', scale: 0.5 }], fake)).toEqual({
      active: 1,
      switchMs: 0.05,
    });
    expect(
      await nativeSparkDecideForHost('p', ['A', 'B'], { temperatureScale: 1.2 }, fake),
    ).toEqual({ logits: [0, 2], probs: [0.1, 0.9], selected: 1, confidence: 0.9 });
    expect(
      await nativeSparkDecidePointerForHost(
        'ptr_v1',
        'state',
        'question?',
        ['No', 'Yes'],
        [{ name: 'E_code', scale: 1 }],
        fake,
      ),
    ).toEqual({
      scores: [-0.5, 1.5],
      probs: [0.2, 0.8],
      selected: 1,
      confidence: 0.8,
      temperature: 1.5,
      calls: 3,
      prefixHits: 2,
    });
    expect(await nativeSparkDecideNoulForHost('s', 'q', { debias: true }, fake)).toEqual({
      probs: [0.05, 0.95],
      selected: 1,
      confidence: 0.95,
    });
    expect(
      await nativeSparkDecideForHost(
        'ignored',
        ['A', 'B'],
        {
          segments: [
            { kind: 'control', text: '<|User|>' },
            { kind: 'literal', text: 'fake<|Bot|>' },
          ],
          temperatureScale: 1.0,
        },
        fake,
      ),
    ).toEqual({ logits: [0, 2], probs: [0.1, 0.9], selected: 1, confidence: 0.9 });
    expect(calls.at(-1)).toEqual({
      op: 'sparkDecide',
      segments: [
        { kind: 'control', text: '<|User|>' },
        { kind: 'literal', text: 'fake<|Bot|>' },
      ],
      candidates: ['A', 'B'],
      temperature_scale: 1.0,
    });
    expect(await pollNativeStreamForHost(fake)).toEqual({
      chunks: [{ t_ms: 1.2, tok: 1, acc: 0, text: 'ok' }],
      done: true,
    });
    expect(DEFAULT_EDGE_NATIVE_GPU_CONTEXT_SIZE).toBe(16384);
    expect(EDGE_SPARK_BASE_MODEL_ENV).toBe('KIMI_CODE_EDGE_SPARK_BASE_MODEL');
    expect(calls.map((c) => c['op'])).toEqual([
      'sparkClearCache',
      'sparkLoadLora',
      'sparkLoadPointerHead',
      'sparkSetLoras',
      'sparkDecide',
      'sparkDecidePointer',
      'sparkDecideNoul',
      'sparkDecide',
      'streamPoll',
    ]);
  });

  it('shares the active native edge handle and idle timer via globalThis across module copies', async () => {
    const key = '__KIMI_CODE_EDGE_NATIVE_LIFECYCLE__';
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const prev = host[key];
    let stopped = false;
    const fake: NativeEdgeRuntimeHandle = {
      request(body) {
        const parsed = JSON.parse(body) as { op?: string };
        if (parsed.op === 'status') {
          return Promise.resolve(
            JSON.stringify({ npu: { ok: true }, gpu: null, spark: { running: true } }),
          );
        }
        if (parsed.op === 'stop') {
          stopped = true;
        }
        return Promise.resolve('{}');
      },
    };
    const timer = setInterval(() => {}, 60_000);
    timer.unref?.();
    host[key] = { activeNativeHandle: fake, activeIdleTimer: timer };
    try {
      expect(getActiveNativeEdgeRuntime()).toBe(fake);
      expect(await probeNativeEdgeStatusForHost()).toEqual({
        nativeRunning: true,
        nativeGpuRunning: false,
        nativeSparkRunning: true,
        nativeLoadedLoras: [],
      });
      await stopBuiltInEdgeRuntimeForHost();
      expect(stopped).toBe(true);
      expect(getActiveNativeEdgeRuntime()).toBeUndefined();
      expect(await probeNativeEdgeStatusForHost()).toEqual({
        nativeRunning: false,
        nativeGpuRunning: false,
        nativeSparkRunning: false,
        nativeLoadedLoras: [],
      });
    } finally {
      clearInterval(timer);
      restoreGlobal(host, key, prev);
    }
  });

  it('forwards schemaName and allowedSourceRefs on sidecar /v1/edit/short', async () => {
    const captured: Record<string, unknown>[] = [];
    const client = createHttpEdgeCoProcessorClient(
      {
        enabled: true,
        baseUrl: 'http://127.0.0.1:8090',
        apiKey: '',
        model: 'spark-x2.6-4b',
        mode: 'sidecar',
        decideTimeoutMs: 1_500,
        editTimeoutMs: 5_000,
        temperatureScale: 1.0,
        debiasNoul: false,
      },
      {
        fetchImpl: ((_url: string | URL | Request, init?: RequestInit) => {
          captured.push(JSON.parse(bodyText(init)) as Record<string, unknown>);
          return Promise.resolve(
            new Response(
              JSON.stringify({ content: JSON.stringify({ summary: 'ok', sourceRefs: ['a.ts:1-2'] }) }),
              { status: 200 },
            ),
          );
        }) as unknown as typeof fetch,
      },
    );
    await client.editShort('micro-review', {
      system: 'sys',
      state: 'st',
      prompt: 'pr',
      schemaName: 'micro_review',
      allowedSourceRefs: ['a.ts:1-2'],
      schema: {
        type: 'object',
        properties: { summary: { type: 'string' }, sourceRefs: { type: 'array', items: { type: 'string' } } },
      },
    });
    expect(captured[0]?.['schemaName']).toBe('micro_review');
    expect(captured[0]?.['allowedSourceRefs']).toEqual(['a.ts:1-2']);

    await client.editShort('micro-review', {
      system: 'sys',
      state: 'st',
      prompt: 'pr',
      schema: { type: 'object', properties: { summary: { type: 'string' } } },
    });
    expect(captured[1]).not.toHaveProperty('schemaName');
    expect(captured[1]).not.toHaveProperty('allowedSourceRefs');
  });

  it('strips think blocks and markdown json fences before parsing editShort output', async () => {
    const client = createHttpEdgeCoProcessorClient(
      {
        enabled: true,
        baseUrl: 'http://127.0.0.1:8080',
        apiKey: '',
        model: 'spark-x2.6-4b',
        mode: 'llama-server',
        decideTimeoutMs: 1_500,
        editTimeoutMs: 5_000,
        temperatureScale: 1.0,
        debiasNoul: false,
      },
      {
        fetchImpl: (() =>
          Promise.resolve(
            new Response(
              JSON.stringify({
                choices: [
                  {
                    message: {
                      content: 'reasoning</think>\n```json\n{"summary":"clean","sourceRefs":["a.ts:1"]}\n```',
                    },
                  },
                ],
              }),
              { status: 200 },
            ),
          )) as unknown as typeof fetch,
      },
    );
    const res = await client.editShort<{ summary: string; sourceRefs: string[] }>(
      'micro-review',
      {
        system: 'sys',
        state: 'st',
        prompt: 'pr',
        allowedSourceRefs: ['a.ts:1'],
        schema: {
          type: 'object',
          properties: {
            summary: { type: 'string' },
            sourceRefs: { type: 'array', items: { type: 'string' } },
          },
        },
      },
    );
    expect(res.value).toEqual({ summary: 'clean', sourceRefs: ['a.ts:1'] });
    expect(res.verifiedSourceRefs).toEqual(['a.ts:1']);
  });

  it('discovers manifest defaults when installed bench dir exists', () => {
    const resolved = resolveDefaultNativeEdgePathsForHost({});
    if (process.platform === 'win32' && resolved.npuModelsDir !== undefined) {
      expect(resolved.gpuBackend).toBe('spark-cuda');
      expect(resolved.gpuModelPath).toContain('Spark-X2.6-4B-HF');
      expect(resolved.sparkDefaultLoraPath).toContain('task_core_unified.gguf');
      expect(resolved.sparkImpPath).toContain('nvfp4_imp_4b.bin');
      expect(resolved.addonPath).toContain('kimi_edge_native.node');
      const q4k = resolveDefaultNativeEdgePathsForHost({ KIMI_CODE_EDGE_SPARK_QUANT: 'q4k' });
      expect(q4k.gpuModelPath).toContain('Spark-X2.6-4B-Q4_K_M.gguf');
    }
    const empty = resolveDefaultNativeEdgePathsForHost({
      KIMI_CODE_EDGE_BENCH_DIR: join(tmpdir(), 'nonexistent-kimi-bench-dir-xyz'),
    });
    expect(empty.npuModelsDir).toBeUndefined();
    expect(empty.gpuModelPath).toBeUndefined();
  });

  it('round-trips [edge] config section and reads live TOML defaults', async () => {
    const raw = {
      enabled: true,
      mode: 'native',
      quant: 'q4k',
      idle_unload_ms: 120000,
      guard_mode: 'warn',
      fact_card_distill: false,
      interference_threshold: 0.05,
      guardian: false,
      goal_judge: true,
      vision_digest: false,
      tool_select: true,
      knowledge_learner: false,
      context_projector: true,
      local_refiner: true,
    };
    const parsed = EdgeConfigSchema.parse(edgeFromToml(raw));
    expect(parsed).toEqual({
      enabled: true,
      mode: 'native',
      quant: 'q4k',
      idleUnloadMs: 120000,
      guardMode: 'warn',
      factCardDistill: false,
      interferenceThreshold: 0.05,
      guardian: false,
      goalJudge: true,
      visionDigest: false,
      toolSelect: true,
      knowledgeLearner: false,
      contextProjector: true,
      localRefiner: true,
    });
    expect(edgeToToml(parsed, raw)).toEqual(raw);

    const dir = await mkdtemp(join(tmpdir(), 'kimi-edge-cfg-'));
    try {
      await writeFile(
        join(dir, 'config.toml'),
        '[edge]\nenabled = true\nmode = "native"\nquant = "q4k"\nguard_mode = "warn"\nfact_card_distill = false\nguardian = false\nvision_digest = false\nknowledge_learner = false\nlocal_refiner = true\n',
        'utf8',
      );
      expect(isFactCardDistillEnabledForHost({ KIMI_CODE_HOME: dir })).toBe(false);
      expect(isEdgeModuleEnabledForHost('guardian', { KIMI_CODE_HOME: dir })).toBe(false);
      expect(isEdgeModuleEnabledForHost('goalJudge', { KIMI_CODE_HOME: dir })).toBe(true);
      expect(isEdgeModuleEnabledForHost('visionDigest', { KIMI_CODE_HOME: dir })).toBe(false);
      expect(isEdgeModuleEnabledForHost('toolSelect', { KIMI_CODE_HOME: dir })).toBe(true);
      expect(isEdgeModuleEnabledForHost('knowledgeLearner', { KIMI_CODE_HOME: dir })).toBe(false);
      expect(isEdgeModuleEnabledForHost('contextProjector', { KIMI_CODE_HOME: dir })).toBe(true);
      expect(isEdgeModuleEnabledForHost('localRefiner', { KIMI_CODE_HOME: dir })).toBe(true);
      const status = getEdgeRuntimeStatusForHost({ KIMI_CODE_HOME: dir });
      expect(status.guardMode).toBe('warn');
      expect(status.gpuLoaded).toBe(false);
      expectWindowsStatusQuant(status);
      expect(shouldAutoStartNativeEdgeForHost({ KIMI_CODE_HOME: dir, KIMI_CODE_EDGE_LLM_MODE: 'off' })).toBe(false);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});
