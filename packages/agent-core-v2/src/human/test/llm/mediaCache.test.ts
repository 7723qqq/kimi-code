import { describe, expect, it } from 'bun:test';

import type { VideoURLPart } from '#/llm/message';
import type { BlobBackend } from '#/store/backend/backend';
import {
  createBlobMediaUploadCache,
  createMemoryMediaUploadCache,
} from '#/llm/media/cache';

function part(url: string): VideoURLPart {
  return { type: 'video_url', videoUrl: { url } };
}

function memoryBlobBackend(): BlobBackend & { readonly entries: Map<string, string> } {
  const entries = new Map<string, string>();
  return {
    entries,
    has: (ref) => Promise.resolve(entries.has(ref)),
    read: (ref) => {
      const value = entries.get(ref);
      return value === undefined ? Promise.reject(new Error('missing')) : Promise.resolve(value);
    },
    write: (ref, data) => {
      entries.set(ref, data);
      return Promise.resolve();
    },
  };
}

describe('media upload cache', () => {
  it('isolates memory cache keys with ambiguous ref/provider boundaries', async () => {
    const cache = createMemoryMediaUploadCache();
    await cache.put('ab', 'c', part('https://one.example'));
    await cache.put('a', 'bc', part('https://two.example'));

    expect((await cache.get('ab', 'c'))?.videoUrl.url).toBe('https://one.example');
    expect((await cache.get('a', 'bc'))?.videoUrl.url).toBe('https://two.example');
    expect(await cache.get('a', 'bcc')).toBeUndefined();
  });

  it('bounds the memory cache with LRU eviction', async () => {
    const cache = createMemoryMediaUploadCache();
    for (let index = 0; index < 256; index += 1) {
      await cache.put(`ref-${String(index)}`, 'provider', part(`https://${String(index)}.example`));
    }
    await cache.get('ref-0', 'provider');
    await cache.put('ref-256', 'provider', part('https://256.example'));

    expect(await cache.get('ref-1', 'provider')).toBeUndefined();
    expect((await cache.get('ref-0', 'provider'))?.videoUrl.url).toBe('https://0.example');
    expect((await cache.get('ref-256', 'provider'))?.videoUrl.url).toBe('https://256.example');
  });

  it('isolates blob cache keys and round-trips parts', async () => {
    const backend = memoryBlobBackend();
    const cache = createBlobMediaUploadCache(backend);
    await cache.put('ab', 'c', part('https://one.example'));
    await cache.put('a', 'bc', part('https://two.example'));

    expect((await cache.get('ab', 'c'))?.videoUrl.url).toBe('https://one.example');
    expect((await cache.get('a', 'bc'))?.videoUrl.url).toBe('https://two.example');
    expect(await cache.get('a', 'bcc')).toBeUndefined();
    expect(backend.entries.size).toBe(2);
  });
});
