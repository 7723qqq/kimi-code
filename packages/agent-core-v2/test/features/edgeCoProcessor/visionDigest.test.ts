import { describe, expect, it } from 'bun:test';

import { collectEvictedImageUrls } from '#/agent/contextProjector/mediaProjection';
import { EDGE_NATIVE_RUNTIME_GLOBAL } from '#/features/edgeCoProcessor/nativeRuntime';
import {
  formatVisionDigestNote,
  requestVisionDigest,
} from '#/features/edgeCoProcessor/visionDigest';
import type { Message } from '#/llm-adapter/contract/message';

describe('visionDigest and eviction hook', () => {
  it('collects only leading evicted image URLs', () => {
    const messages: Message[] = [
      { role: 'user', toolCalls: [], content: [{ type: 'image_url', imageUrl: { url: 'file:///a.png' } }] },
      { role: 'user', toolCalls: [], content: [{ type: 'text', text: 'hello' }] },
      { role: 'user', toolCalls: [], content: [{ type: 'image_url', imageUrl: { url: 'file:///b.png' } }] },
      { role: 'user', toolCalls: [], content: [{ type: 'image_url', imageUrl: { url: 'file:///c.png' } }] },
    ];
    expect(collectEvictedImageUrls(messages, 2)).toEqual(['file:///a.png', 'file:///b.png']);
    expect(collectEvictedImageUrls(messages, 0)).toEqual([]);
  });

  it('posts to /v1/vision/digest only in sidecar mode', async () => {
    let calledUrl = '';
    const mockFetch = ((url: string | URL | Request) => {
      calledUrl = String(url);
      return Promise.resolve(
        new Response(
          JSON.stringify({
            sha256: 'abc',
            cacheHit: true,
            ocrText: 'SQLITE_BUSY',
            digest: {
              errorText: 'SQLITE_BUSY',
              uiElements: ['Retry'],
              status: 'error',
              paths: ['src/app/memory/memoryStore.ts:48'],
              summary: 'database locked',
            },
            elapsedMs: 1.2,
          }),
          { status: 200 },
        ),
      );
    }) as unknown as typeof fetch;

    const baseOpts = {
      enabled: true,
      baseUrl: 'http://127.0.0.1:8090',
      apiKey: '',
      model: 'spark-x2.6-4b',
      mode: 'llama-server' as const,
      decideTimeoutMs: 1_500,
      editTimeoutMs: 5_000,
      temperatureScale: 1.0,
      debiasNoul: true,
    };
    expect(await requestVisionDigest(baseOpts, 'file:///a.png', mockFetch)).toBeUndefined();
    expect(calledUrl).toBe('');

    const res = await requestVisionDigest({ ...baseOpts, mode: 'sidecar' }, 'file:///a.png', mockFetch);
    expect(calledUrl).toBe('http://127.0.0.1:8090/v1/vision/digest');
    expect(res?.cacheHit).toBe(true);
    expect(res?.digest.status).toBe('error');
    const note = formatVisionDigestNote(res!);
    expect(note).toContain('[vision_digest sha256=abc status=error]');
    expect(note).toContain('SQLITE_BUSY');
    expect(note).toContain('src/app/memory/memoryStore.ts:48');
  });

  it('runs native in-process OCR and JSON digest when mode is native', async () => {
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    const previous = host[EDGE_NATIVE_RUNTIME_GLOBAL];
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = {
      risk: () => Promise.resolve(undefined),
      embed: () => Promise.resolve([]),
      rerank: () => Promise.resolve([]),
      visionOcr: () =>
        Promise.resolve({
          sha256: 'deadbeef1234',
          ocrText: 'Error: SQLITE_BUSY in memoryStore.ts:48',
          elapsedMs: 12,
        }),
      ensureGpuStarted: () => Promise.resolve(),
      gpuDecide: () =>
        Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuDecideNoul: () => Promise.resolve({ probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
      gpuGenerate: () =>
        Promise.resolve({
          text: JSON.stringify({
            errorText: 'SQLITE_BUSY',
            uiElements: ['Retry'],
            status: 'error',
            paths: ['memoryStore.ts:48', 'src/invented.ts'],
            summary: 'SQLite database busy during write',
          }),
          tokens: 24,
          elapsedMs: 18,
        }),
      stop: () => Promise.resolve(),
    };
    try {
      const res = await requestVisionDigest(
        {
          enabled: true,
          baseUrl: '',
          apiKey: '',
          model: 'spark-x2.6-4b',
          mode: 'native',
          decideTimeoutMs: 1_500,
          editTimeoutMs: 5_000,
          temperatureScale: 1.0,
          debiasNoul: true,
        },
        'file:///screen.png',
      );
      expect(res?.sha256).toBe('deadbeef1234');
      expect(res?.cacheHit).toBe(false);
      expect(res?.digest.status).toBe('error');
      expect(res?.digest.errorText).toBe('SQLITE_BUSY');
      expect(res?.digest.paths).toEqual(['memoryStore.ts:48']);
    } finally {
      if (previous === undefined) delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
      else host[EDGE_NATIVE_RUNTIME_GLOBAL] = previous;
    }
  });
});
