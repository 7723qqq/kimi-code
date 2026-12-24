import { describe, expect, it } from 'bun:test';

import { codeAllowsEmbeddings } from '#/features/associativeMemory/code';
import { DEFAULT_CODE } from '#/features/associativeMemory/code/defaults';
import {
  createHttpEmbeddingsClient,
  EMBEDDINGS_API_KEY_ENV,
  EMBEDDINGS_MODEL_ENV,
  EMBEDDINGS_RERANKER_ENV,
  EMBEDDINGS_TIMEOUT_MS_ENV,
  EMBEDDINGS_URL_ENV,
  INTERFERENCE_THRESHOLD_ENV,
  resolveEmbeddingsOptions,
  resolveEmbeddingsReranker,
  resolveInterferenceThreshold,
} from '#/features/associativeMemory/embeddings';
import type { MemoryCode } from '#/features/associativeMemory/types';
import { averageDense, cosineDense } from '#/features/associativeMemory/vector';

function envOf(values: Readonly<Record<string, string | undefined>>): {
  getEnv(name: string): string | undefined;
} {
  return { getEnv: (name) => values[name] };
}

describe('resolveEmbeddingsReranker', () => {
  it('resolves the ebm reranker and ignores other values', () => {
    expect(resolveEmbeddingsReranker(envOf({}))).toBeUndefined();
    expect(resolveEmbeddingsReranker(envOf({ [EMBEDDINGS_RERANKER_ENV]: 'ebm' }))).toBe('ebm');
    expect(resolveEmbeddingsReranker(envOf({ [EMBEDDINGS_RERANKER_ENV]: ' EBM ' }))).toBe('ebm');
    expect(resolveEmbeddingsReranker(envOf({ [EMBEDDINGS_RERANKER_ENV]: 'off' }))).toBeUndefined();
  });
});

describe('resolveEmbeddingsOptions', () => {
  it('is undefined without a base url', () => {
    expect(resolveEmbeddingsOptions({ getEnv: () => undefined })).toBeUndefined();
  });

  it('is undefined without an api key', () => {
    const options = resolveEmbeddingsOptions({
      getEnv: (name) => (name === EMBEDDINGS_URL_ENV ? 'https://example.test/v1' : undefined),
    });
    expect(options).toBeUndefined();
  });

  it('resolves the url, key and default model', () => {
    const options = resolveEmbeddingsOptions({
      getEnv: (name) => {
        if (name === EMBEDDINGS_URL_ENV) return 'https://example.test/v1/';
        if (name === EMBEDDINGS_API_KEY_ENV) return 'key';
        return undefined;
      },
    });
    expect(options).toEqual({
      baseUrl: 'https://example.test/v1',
      apiKey: 'key',
      model: 'text-embedding-3-small',
    });
  });

  it('honours a custom model', () => {
    const options = resolveEmbeddingsOptions({
      getEnv: (name) => {
        if (name === EMBEDDINGS_URL_ENV) return 'https://example.test/v1';
        if (name === EMBEDDINGS_API_KEY_ENV) return 'key';
        if (name === EMBEDDINGS_MODEL_ENV) return 'custom-model';
        return undefined;
      },
    });
    expect(options?.model).toBe('custom-model');
  });

  it('allows a keyless loopback url', () => {
    const expected = (baseUrl: string) => ({
      baseUrl,
      apiKey: '',
      model: 'text-embedding-3-small',
      timeoutMs: undefined,
    });
    expect(
      resolveEmbeddingsOptions(envOf({ [EMBEDDINGS_URL_ENV]: 'http://127.0.0.1:8080/v1' })),
    ).toEqual(expected('http://127.0.0.1:8080/v1'));
    expect(
      resolveEmbeddingsOptions(envOf({ [EMBEDDINGS_URL_ENV]: 'http://localhost:8080/v1/' })),
    ).toEqual(expected('http://localhost:8080/v1'));
    expect(
      resolveEmbeddingsOptions(envOf({ [EMBEDDINGS_URL_ENV]: 'http://[::1]:8080/v1' })),
    ).toEqual(expected('http://[::1]:8080/v1'));
  });

  it('still requires an api key for non-loopback hosts', () => {
    const options = resolveEmbeddingsOptions(
      envOf({ [EMBEDDINGS_URL_ENV]: 'http://localhost.example.test/v1' }),
    );
    expect(options).toBeUndefined();
  });

  it('resolves a positive timeout and ignores invalid values', () => {
    const base = {
      [EMBEDDINGS_URL_ENV]: 'https://example.test/v1',
      [EMBEDDINGS_API_KEY_ENV]: 'key',
    };
    const resolveWithTimeout = (value: string) =>
      resolveEmbeddingsOptions(envOf({ ...base, [EMBEDDINGS_TIMEOUT_MS_ENV]: value }));
    expect(resolveWithTimeout('15000')?.timeoutMs).toBe(15000);
    expect(resolveWithTimeout('0')?.timeoutMs).toBeUndefined();
    expect(resolveWithTimeout('-5')?.timeoutMs).toBeUndefined();
    expect(resolveWithTimeout('abc')?.timeoutMs).toBeUndefined();
  });
});

describe('createHttpEmbeddingsClient', () => {
  it('posts to the embeddings endpoint and parses the vectors', async () => {
    const calls: { url: string; init: RequestInit }[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = ((url: string, init: RequestInit) => {
      calls.push({ url, init });
      return Promise.resolve(
        new Response(JSON.stringify({ data: [{ embedding: [1, 2] }, { embedding: [3, 4] }] }), {
          status: 200,
          headers: { 'content-type': 'application/json' },
        }),
      );
    }) as typeof fetch;
    try {
      const client = createHttpEmbeddingsClient({
        baseUrl: 'https://example.test/v1',
        apiKey: 'key',
        model: 'm',
      });
      const vectors = await client.embed(['a', 'b']);
      expect(vectors).toEqual([
        [1, 2],
        [3, 4],
      ]);
      expect(calls[0]?.url).toBe('https://example.test/v1/embeddings');
      expect(calls[0]?.init.method).toBe('POST');
      expect(calls[0]?.init.headers).toEqual({
        'content-type': 'application/json',
        authorization: 'Bearer key',
      });
    } finally {
      globalThis.fetch = original;
    }
  });

  it('omits the authorization header without an api key', async () => {
    const calls: RequestInit[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = ((_url: string, init: RequestInit) => {
      calls.push(init);
      return Promise.resolve(
        new Response(JSON.stringify({ data: [{ embedding: [1, 2] }] }), { status: 200 }),
      );
    }) as typeof fetch;
    try {
      const client = createHttpEmbeddingsClient({
        baseUrl: 'http://127.0.0.1:8080/v1',
        apiKey: '',
        model: 'm',
      });
      const vectors = await client.embed(['a']);
      expect(vectors).toEqual([[1, 2]]);
      expect(calls[0]?.headers).toEqual({ 'content-type': 'application/json' });
    } finally {
      globalThis.fetch = original;
    }
  });
  it('resolves a valid interference threshold and ignores invalid values', () => {
    expect(resolveInterferenceThreshold(envOf({}))).toBeUndefined();
    expect(resolveInterferenceThreshold(envOf({ [INTERFERENCE_THRESHOLD_ENV]: '0.02' }))).toBe(0.02);
    expect(resolveInterferenceThreshold(envOf({ [INTERFERENCE_THRESHOLD_ENV]: '0' }))).toBeUndefined();
    expect(resolveInterferenceThreshold(envOf({ [INTERFERENCE_THRESHOLD_ENV]: '1' }))).toBeUndefined();
    expect(resolveInterferenceThreshold(envOf({ [INTERFERENCE_THRESHOLD_ENV]: 'bad' }))).toBeUndefined();
  });

  it('posts to the rerank endpoint and orders scores by index', async () => {
    const calls: { url: string; init: RequestInit }[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = ((url: string, init: RequestInit) => {
      calls.push({ url, init });
      return Promise.resolve(
        new Response(
          JSON.stringify({
            scores: [
              { index: 1, score: 0.0004 },
              { index: 0, score: 0.3895 },
            ],
          }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        ),
      );
    }) as typeof fetch;
    try {
      const client = createHttpEmbeddingsClient({
        baseUrl: 'http://127.0.0.1:8091/v1',
        apiKey: '',
        model: 'bge-small-zh-v1.5-fp16',
      });
      const scores = await client.rerank!('query', ['doc-a', 'doc-b']);
      expect(scores).toEqual([0.3895, 0.0004]);
      expect(calls[0]?.url).toBe('http://127.0.0.1:8091/v1/rerank');
    } finally {
      globalThis.fetch = original;
    }
  });
});

describe('codeAllowsEmbeddings', () => {
  it('allows embeddings unless a rule blocks them', () => {
    expect(codeAllowsEmbeddings(DEFAULT_CODE)).toBe(true);
    const blocked: MemoryCode = {
      rules: [
        {
          id: 'no-external',
          pattern: '.*',
          regex: true,
          action: 'block_embed',
          scope: 'note',
          reason: 'privacy',
        },
      ],
      guidance: '',
    };
    expect(codeAllowsEmbeddings(blocked)).toBe(false);
  });
});

describe('dense vector math', () => {
  it('averages dense vectors', () => {
    expect(averageDense([[1, 3], [3, 5]])).toEqual([2, 4]);
    expect(averageDense([])).toBeUndefined();
    expect(averageDense([[1, 2], [1, 2, 3]])).toBeUndefined();
  });

  it('computes cosine similarity', () => {
    expect(cosineDense([1, 0], [1, 0])).toBeCloseTo(1, 5);
    expect(cosineDense([1, 0], [0, 1])).toBeCloseTo(0, 5);
  });
});
