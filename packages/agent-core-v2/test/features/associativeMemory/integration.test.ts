import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { promises as fsp } from 'node:fs';
import os from 'node:os';
import { join } from 'node:path';

import {
  EMBEDDINGS_API_KEY_ENV,
  EMBEDDINGS_MODEL_ENV,
  EMBEDDINGS_RERANKER_ENV,
  EMBEDDINGS_TIMEOUT_MS_ENV,
  EMBEDDINGS_URL_ENV,
  INTERFERENCE_THRESHOLD_ENV,
} from '#/features/associativeMemory/embeddings';
import { AssociativeMemoryService } from '#/features/associativeMemory/service';
import type { RecallQuery } from '#/features/associativeMemory/types';
import { EDGE_LLM_ENABLED_ENV, EDGE_LLM_MODE_ENV } from '#/features/edgeCoProcessor/config';
import {
  EDGE_NATIVE_RUNTIME_GLOBAL,
  type InProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';

import { stubBootstrap } from '../../app/bootstrap/stubs';

interface Harness {
  readonly service: AssociativeMemoryService;
  setNow(now: number): void;
}

function toUint32(value: number): number {
  return ((value % 0x100000000) + 0x100000000) % 0x100000000;
}

function mulberry32(seed: number): () => number {
  let state = toUint32(seed);
  return () => {
    state = toUint32(state + 0x6d2b79f5);
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return toUint32(value ^ (value >>> 14)) / 4294967296;
  };
}

function syntheticVector(seed: number, dim = 384): number[] {
  const next = mulberry32(seed);
  const values = Array.from({ length: dim }, () => next() - 0.5);
  const norm = Math.sqrt(values.reduce((sum, value) => sum + value * value, 0));
  return values.map((value) => Math.fround(value / norm));
}

const nativeEnv = {
  [EDGE_LLM_ENABLED_ENV]: 'true',
  [EDGE_LLM_MODE_ENV]: 'native',
  [INTERFERENCE_THRESHOLD_ENV]: '0.3',
};
const nativeHost = globalThis as typeof globalThis & {
  [EDGE_NATIVE_RUNTIME_GLOBAL]?: InProcessEdgeNativeRuntime;
};
const originalRuntime = nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL];
const affirmative = { probs: [0.05, 0.95], selected: 1, confidence: 0.95 };

function replies<T>(...steps: (T | Error)[]): () => Promise<T> {
  return () => {
    const value = steps.shift();
    if (value === undefined) throw new Error('Unexpected native request');
    if (value instanceof Error) return Promise.reject(value);
    return Promise.resolve(value);
  };
}

function pauseEmbedding(text: string, calls: string[][] = []) {
  const started = Promise.withResolvers<void>();
  const pending = Promise.withResolvers<number[][]>();
  let paused = false;
  return {
    started,
    pending,
    embed(texts: readonly string[]) {
      calls.push([...texts]);
      if (paused || texts[0] !== text) return Promise.resolve([[1, 0]]);
      paused = true;
      started.resolve();
      return pending.promise;
    },
  };
}

function useRuntime(overrides: Partial<InProcessEdgeNativeRuntime>): void {
  nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL] = {
    risk: () => Promise.resolve(undefined),
    embed: (texts) => Promise.resolve(texts.map(() => [1, 0])),
    rerank: () => Promise.resolve([1]),
    ensureGpuStarted: () => Promise.resolve(),
    gpuDecide: () => Promise.resolve({ logits: [0, 1], ...affirmative }),
    gpuDecideNoul: () => Promise.resolve(affirmative),
    gpuGenerate: () => Promise.resolve({ text: '{}', tokens: 1, elapsedMs: 0 }),
    stop: () => Promise.resolve(),
    ...overrides,
  };
}

describe('associative memory integration', () => {
  let homeDir: string;
  const createdServices: AssociativeMemoryService[] = [];

  beforeEach(async () => {
    homeDir = await fsp.mkdtemp(join(os.tmpdir(), 'associative-memory-int-'));
  });

  afterEach(async () => {
    if (originalRuntime === undefined) delete nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL];
    else nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL] = originalRuntime;
    for (const service of createdServices.splice(0)) service.dispose();
    await fsp.rm(homeDir, { recursive: true, force: true });
  });

  function build(cwd: string, flagOn = true, env: NodeJS.ProcessEnv = {}): Harness {
    let now = 1_000;
    const bootstrap = { ...stubBootstrap(homeDir, env), cwd };
    const service = new (class extends AssociativeMemoryService {
      constructor() {
        super(
          bootstrap as never,
          { enabled: () => flagOn } as never,
          { debug() {}, info() {}, warn() {}, error() {} } as never,
          { register: () => ({ dispose() {} }) } as never,
          { get: () => [] } as never,
          { cwd } as never,
          { list: async () => [], get: async () => undefined, setReadOnly() {} } as never,
        );
      }
      protected override now(): number {
        return now;
      }
    })();
    createdServices.push(service);
    return {
      service,
      setNow(value: number) {
        now = value;
      },
    };
  }

  function query(cue: string): RecallQuery {
    return { cue, limit: undefined, maxTokens: undefined, includeHistory: false };
  }

  it('requires an affirmative edge decision even during failure backoff', async () => {
    const original = 'the cache ttl is 30 seconds';
    const correction = 'the cache ttl is 60 seconds';
    const calls: string[] = [];
    const decision = replies(
      { probs: [0.45, 0.55], selected: 1, confidence: 0.55 },
      { probs: [0.95, 0.05], selected: 0, confidence: 0.95 },
      new Error('native decision unavailable'),
      affirmative,
    );
    useRuntime({
      gpuDecideNoul: (state) => {
        calls.push(state);
        return decision();
      },
    });
    const h = build(join(homeDir, 'proj-correction'), true, nativeEnv);
    const { service } = h;
    const previous = await service.writeNote(original);
    for (let attempt = 0; attempt < 4; attempt += 1) {
      const result = await service.reconsolidate(previous.atomIds[0], correction);
      expect(result.superseded).toBe(false);
      expect(result.atomIds).toEqual([]);
      expect((await service.recall(query('cache ttl'))).items.map((item) => item.text)).toEqual([original]);
    }
    expect(calls).toHaveLength(3);
    expect((await service.stats()).notes).toBe(1);
    h.setNow(61_001);
    const corrected = await service.reconsolidate(previous.atomIds[0], correction);
    expect(corrected.superseded).toBe(true);
    expect(calls).toHaveLength(4);
    await service.rebuild('project');
    expect((await service.recall(query('cache ttl'))).items.map((item) => item.text)).toEqual([correction]);
    expect(calls).toHaveLength(4);
  });

  it('requires valid interference evidence before consulting the edge classifier', async () => {
    let decisions = 0;
    useRuntime({
      rerank: replies([0.05], [Number.NaN], new Error('unavailable'), [0.98]),
      gpuDecideNoul: () => {
        decisions += 1;
        return Promise.resolve(affirmative);
      },
    });
    const { service } = build(join(homeDir, 'rerank'), true, nativeEnv);
    const original = await service.writeNote('the cache ttl is 30 seconds');
    const correct = () => service.reconsolidate(original.atomIds[0], 'the cache ttl is 60 seconds');
    for (let i = 0; i < 3; i += 1) expect((await correct()).superseded).toBe(false);
    expect(decisions).toBe(0);
    expect((await correct()).superseded).toBe(true);
    expect(decisions).toBe(1);
  });

  it('keeps the original when a configured edge provider is missing', async () => {
    delete nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL];
    for (const mode of ['native', 'sidecar']) {
      const { service } = build(join(homeDir, mode), true, {
        [EDGE_LLM_ENABLED_ENV]: 'true',
        [EDGE_LLM_MODE_ENV]: mode,
      });
      const original = await service.writeNote('the cache ttl is 30 seconds');
      const result = await service.reconsolidate(original.atomIds[0], 'the cache ttl is 60 seconds');
      expect(result.atomIds).toEqual([]);
      expect((await service.list({})).atoms.map((atom) => atom.id)).toEqual([...original.atomIds]);
    }
  });

  it('drops an in-flight correction when another session forgets the target', async () => {
    const started = Promise.withResolvers<void>();
    const pending = Promise.withResolvers<typeof affirmative>();
    useRuntime({
      gpuDecideNoul: () => {
        started.resolve();
        return pending.promise;
      },
    });
    const cwd = join(homeDir, 'proj-race');
    const first = build(cwd, true, nativeEnv);
    const second = build(cwd, true, nativeEnv);
    const original = await first.service.writeNote('the cache ttl is 30 seconds');
    const id = original.atomIds[0]!;
    const correction = first.service.reconsolidate(id, 'the cache ttl is 60 seconds');
    await started.promise;
    await second.service.forget(id);
    pending.resolve(affirmative);
    expect((await correction).atomIds).toEqual([]);
    await first.service.rebuild();
    expect((await second.service.recall({ ...query('cache ttl'), includeHistory: true })).items).toEqual([]);
  });

  it('keeps a concurrent forget effective while rebuilding dense vectors', async () => {
    const cwd = join(homeDir, 'proj-rebuild');
    const { service } = build(cwd);
    const other = build(cwd);
    const original = await service.writeNote('cache ttl 30 seconds');
    const { started, pending, embed } = pauseEmbedding('cache ttl 30 seconds');
    useRuntime({ embed });
    const rebuild = service.rebuild('project');
    await started.promise;
    await other.service.forget(original.atomIds[0]!);
    pending.resolve([[1, 0]]);
    await rebuild;
    const history = await service.recall({ ...query('cache ttl'), includeHistory: true });
    expect(history.items).toEqual([]);
  });

  it('recalls a written note in the same project', async () => {
    const h = build(join(homeDir, 'proj-a'));
    await h.service.writeNote('the login module retries twice');
    const result = await h.service.recall(query('login retries'));
    expect(result.items.length).toBeGreaterThan(0);
  });

  it('does not leak memories across projects', async () => {
    const a = build(join(homeDir, 'proj-a'));
    await a.service.writeNote('the login module retries twice');
    const b = build(join(homeDir, 'proj-b'));
    const result = await b.service.recall(query('login retries'));
    expect(result.items).toEqual([]);
  });

  it('does not store a note blocked by the code', async () => {
    const h = build(join(homeDir, 'proj-a'));
    const result = await h.service.writeNote('key sk-abcdefghijklmnopqrstuvwxyz123456');
    expect(result.blockedByCode).toBe(true);
    expect((await h.service.stats()).atoms).toBe(0);
  });

  it('rebuilds the graph from notes and still recalls', async () => {
    const h = build(join(homeDir, 'proj-a'));
    await h.service.writeNote('the login module retries twice');
    await h.service.rebuild();
    const result = await h.service.recall(query('login retries'));
    expect(result.items.length).toBeGreaterThan(0);
  });

  it('serializes concurrent writes without duplicate atoms', async () => {
    const h = build(join(homeDir, 'proj-a'));
    const writes = await Promise.all([
      h.service.writeNote('alpha note'),
      h.service.writeNote('beta note'),
      h.service.writeNote('gamma note'),
    ]);
    const total = writes.reduce((sum, write) => sum + write.atomIds.length, 0);
    expect((await h.service.stats()).atoms).toBe(total);
  });

  it('keeps a re-written note as one note instead of superseding it', async () => {
    const h = build(join(homeDir, 'proj-a'));
    const first = await h.service.writeNote('the cache ttl is 30 seconds');
    const second = await h.service.writeNote('the cache ttl is 30 seconds');
    expect(second.decision).toBe('noop');
    expect(second.noteId).toBe(first.noteId);
    expect((await h.service.stats()).notes).toBe(1);
    expect((await h.service.stats()).suppressed).toBe(0);
  });

  it('uses an exact, one-shot native prediction only in its originating agent', async () => {
    const calls: string[][] = [];
    const cue = 'prepare quarterly review';
    const note = 'departmental expense forecast';
    useRuntime({
      embed: (texts) => {
        calls.push([...texts]);
        return Promise.resolve(texts.map(() => [1, 0]));
      },
    });
    const cwd = join(homeDir, 'proj-prediction');
    const first = build(cwd);
    const other = build(cwd);
    await first.service.writeNote(note);
    const before = await first.service.stats();
    const audit = await first.service.audit();
    await first.service.prefetchCue(cue);
    expect(calls).toEqual([[note], [cue]]);
    expect(await first.service.stats()).toEqual(before);
    expect(await first.service.audit()).toEqual(audit);
    expect((await first.service.reconsolidate(undefined, 'updated forecast')).atomIds).toEqual([]);
    await other.service.recall(query(cue));
    expect(calls).toHaveLength(3);
    expect(await first.service.signalBlock(cue)).toContain(note);
    expect(calls).toHaveLength(3);
    await first.service.recall(query(cue));
    expect(calls).toHaveLength(4);
    await first.service.prefetchCue(cue);
    await first.service.recall(query('different prompt'));
    await first.service.recall(query(cue));
    expect(calls.slice(4)).toEqual([[cue], ['different prompt'], [cue]]);
    await first.service.prefetchCue(cue);
    first.setNow(62_000);
    await first.service.recall(query(cue));
    expect(calls).toHaveLength(9);
  });

  it('does not await a late prediction or let it replace the actual query embedding', async () => {
    const calls: string[][] = [];
    const cue = 'run the tests';
    const { started, pending, embed } = pauseEmbedding(cue, calls);
    useRuntime({ embed });
    const { service } = build(join(homeDir, 'proj-busy'));
    const warm = service.prefetchCue(cue);
    await started.promise;
    await service.prefetchCue('another guess');
    await service.recall(query(cue));
    expect(calls).toEqual([[cue], [cue]]);
    pending.resolve([[0, 1]]);
    await warm;
    await service.recall(query(cue));
    expect(calls).toHaveLength(3);
  });

  it('discards failed, invalid, cancelled and obsolete native prefetches without backing off recall', async () => {
    const cue = 'run all checks';
    let calls = 0;
    const valid = [[1, 0]];
    const next = replies(new Error('busy'), valid, [[Number.NaN]], valid, valid, valid, valid);
    useRuntime({
      embed: () => {
        calls += 1;
        return next();
      },
    });
    const { service } = build(join(homeDir, 'invalid-prefetch'));
    for (let i = 0; i < 2; i += 1) {
      await service.prefetchCue(cue);
      await service.recall(query(cue));
    }
    expect(calls).toBe(4);
    const stop = new AbortController();
    await service.prefetchCue(cue, stop.signal);
    stop.abort();
    await service.recall(query(cue));
    expect(calls).toBe(6);
    await service.prefetchCue(cue);
    let replacementCalls = 0;
    useRuntime({
      embed: () => {
        replacementCalls += 1;
        return Promise.resolve([[0, 1]]);
      },
    });
    await service.recall(query(cue));
    expect(replacementCalls).toBe(1);
    expect(calls).toBe(7);
  });

  it('never prefetches through HTTP or when memory rules or flags forbid embedding', async () => {
    let fetched = 0;
    const original = globalThis.fetch;
    globalThis.fetch = Object.assign(() => {
      fetched += 1;
      return Promise.resolve(new Response('{}'));
    }, { preconnect: original.preconnect });
    try {
      delete nativeHost[EDGE_NATIVE_RUNTIME_GLOBAL];
      const { service } = build(join(homeDir, 'proj-http'), true, {
        [EMBEDDINGS_URL_ENV]: 'https://example.test/v1',
        [EMBEDDINGS_API_KEY_ENV]: 'test',
      });
      await service.prefetchCue('inspect reports');
      expect(fetched).toBe(0);
      let nativeCalls = 0;
      useRuntime({
        embed: () => {
          nativeCalls += 1;
          return Promise.resolve([[1, 0]]);
        },
      });
      await build(join(homeDir, 'disabled'), false).service.prefetchCue('inspect reports');
      await service.prefetchCue('x'.repeat(2001));
      await service.prefetchCue('inspect reports', AbortSignal.abort());
      await service.proposeRule({
        id: 'private',
        action: 'block_embed',
        scope: 'note',
        pattern: 'all',
        regex: false,
        reason: 'privacy',
      });
      await service.approveProposal(0);
      await service.prefetchCue('inspect reports');
      expect(nativeCalls).toBe(0);
      expect(fetched).toBe(0);
    } finally {
      globalThis.fetch = original;
    }
  });

  it('reranks recall through the ebm reranker when enabled', async () => {
    const env: NodeJS.ProcessEnv = {
      [EMBEDDINGS_URL_ENV]: 'http://127.0.0.1:9/v1',
      [EMBEDDINGS_API_KEY_ENV]: '',
      [EMBEDDINGS_MODEL_ENV]: 'bge-small-en-v1.5',
      [EMBEDDINGS_TIMEOUT_MS_ENV]: '5000',
    };
    const lookup: Record<string, number[]> = {
      qqxx: syntheticVector(1),
      'quarterly report content': syntheticVector(2756),
    };
    const original = globalThis.fetch;
    globalThis.fetch = ((_url: string, init: RequestInit) => {
      const body = JSON.parse(init.body as string) as { input: string[] };
      const data = body.input.map((text) => ({ embedding: lookup[text] }));
      return Promise.resolve(new Response(JSON.stringify({ data }), { status: 200 }));
    }) as typeof fetch;
    try {
      const plain = build(join(homeDir, 'proj-off'), true, env);
      await plain.service.writeNote('quarterly report content');
      expect((await plain.service.recall(query('qqxx'))).items).toEqual([]);
      const reranked = build(join(homeDir, 'proj-on'), true, {
        ...env,
        [EMBEDDINGS_RERANKER_ENV]: 'ebm',
      });
      await reranked.service.writeNote('quarterly report content');
      const result = await reranked.service.recall(query('qqxx'));
      expect(result.items.length).toBe(1);
      expect(result.items[0]?.score).toBeGreaterThan(0.4);
    } finally {
      globalThis.fetch = original;
    }
  });

  it('backfills dense vectors for existing memories when embeddings become available', async () => {
    const env: NodeJS.ProcessEnv = {};
    const h = build(join(homeDir, 'proj-backfill'), true, env);
    await h.service.writeNote('quarterly report content');
    const before = await h.service.list({ kind: 'atom' });
    expect(before.atoms[0]?.denseVector).toBeUndefined();
    env[EMBEDDINGS_URL_ENV] = 'http://127.0.0.1:9/v1';
    env[EMBEDDINGS_API_KEY_ENV] = '';
    env[EMBEDDINGS_MODEL_ENV] = 'bge-small-en-v1.5';
    const lookup: Record<string, number[]> = {
      qqxx: syntheticVector(1),
      'quarterly report content': syntheticVector(1),
    };
    const original = globalThis.fetch;
    globalThis.fetch = ((_url: string, init: RequestInit) => {
      const body = JSON.parse(init.body as string) as { input: string[] };
      const data = body.input.map((text) => ({ embedding: lookup[text] }));
      return Promise.resolve(new Response(JSON.stringify({ data }), { status: 200 }));
    }) as typeof fetch;
    try {
      h.setNow(61_000);
      const result = await h.service.recall(query('qqxx'));
      expect(result.items.length).toBe(1);
      const after = await h.service.list({ kind: 'atom' });
      expect(after.atoms[0]?.denseVector).toHaveLength(384);
    } finally {
      globalThis.fetch = original;
    }
  });

  it('re-embeds existing dense vectors whose dimension no longer matches', async () => {
    const env: NodeJS.ProcessEnv = {
      [EMBEDDINGS_URL_ENV]: 'http://127.0.0.1:9/v1',
      [EMBEDDINGS_API_KEY_ENV]: '',
      [EMBEDDINGS_MODEL_ENV]: 'bge-small-en-v1.5',
    };
    const lookup: Record<string, number[]> = {
      qqxx: [1, 0, 0],
      'quarterly report content': [1, 0, 0],
    };
    const original = globalThis.fetch;
    globalThis.fetch = ((_url: string, init: RequestInit) => {
      const body = JSON.parse(init.body as string) as { input: string[] };
      const data = body.input.map((text) => ({ embedding: lookup[text] }));
      return Promise.resolve(new Response(JSON.stringify({ data }), { status: 200 }));
    }) as typeof fetch;
    try {
      const h = build(join(homeDir, 'proj-stale-dim'), true, env);
      await h.service.writeNote('quarterly report content');
      const initial = await h.service.list({ kind: 'atom' });
      expect(initial.atoms[0]?.denseVector).toHaveLength(3);
      lookup['qqxx'] = syntheticVector(1);
      lookup['quarterly report content'] = syntheticVector(1);
      const result = await h.service.recall(query('qqxx'));
      expect(result.items.length).toBe(1);
      const refreshed = await h.service.list({ kind: 'atom' });
      expect(refreshed.atoms[0]?.denseVector).toHaveLength(384);
    } finally {
      globalThis.fetch = original;
    }
  });

  it('falls back to sparse recall when the reranker dimension is unsupported', async () => {
    const env: NodeJS.ProcessEnv = {
      [EMBEDDINGS_URL_ENV]: 'http://127.0.0.1:9/v1',
      [EMBEDDINGS_API_KEY_ENV]: '',
      [EMBEDDINGS_MODEL_ENV]: 'other-model',
      [EMBEDDINGS_RERANKER_ENV]: 'ebm',
    };
    const original = globalThis.fetch;
    globalThis.fetch = ((_url: string, init: RequestInit) => {
      const body = JSON.parse(init.body as string) as { input: string[] };
      const data = body.input.map(() => ({ embedding: [1, 0, 0] }));
      return Promise.resolve(new Response(JSON.stringify({ data }), { status: 200 }));
    }) as typeof fetch;
    try {
      const h = build(join(homeDir, 'proj-small-dim'), true, env);
      await h.service.writeNote('the login module retries twice');
      const result = await h.service.recall(query('login retries'));
      expect(result.items.length).toBeGreaterThan(0);
    } finally {
      globalThis.fetch = original;
    }
  });
});
