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
} from '#/features/associativeMemory/embeddings';
import { AssociativeMemoryService } from '#/features/associativeMemory/service';
import type { RecallQuery } from '#/features/associativeMemory/types';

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

describe('associative memory integration', () => {
  let homeDir: string;
  const createdServices: AssociativeMemoryService[] = [];

  beforeEach(async () => {
    homeDir = await fsp.mkdtemp(join(os.tmpdir(), 'associative-memory-int-'));
  });

  afterEach(async () => {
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
