import { describe, expect, it } from 'bun:test';

import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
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
});
