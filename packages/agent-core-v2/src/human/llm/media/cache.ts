import type { VideoURLPart } from '#/llm/message';
import type { BlobBackend } from '#/store/backend/backend';
import { sha256Hex } from '#/store/internal/blob';

const CACHE_PREFIX = 'media-upload';
const MEMORY_CACHE_LIMIT = 256;

function uploadCacheKey(ref: string, providerKey: string): string {
  return JSON.stringify([ref, providerKey]);
}

export interface MediaUploadCache {
  get(ref: string, providerKey: string): Promise<VideoURLPart | undefined>;
  put(ref: string, providerKey: string, part: VideoURLPart): Promise<void>;
}

export function createMemoryMediaUploadCache(): MediaUploadCache {
  const map = new Map<string, VideoURLPart>();
  const touch = (key: string, part: VideoURLPart): void => {
    map.delete(key);
    map.set(key, part);
    while (map.size > MEMORY_CACHE_LIMIT) {
      const oldest = map.keys().next().value;
      if (oldest === undefined) break;
      map.delete(oldest);
    }
  };
  return {
    get: (ref, providerKey) => {
      const key = uploadCacheKey(ref, providerKey);
      const part = map.get(key);
      if (part === undefined) return Promise.resolve(part);
      touch(key, part);
      return Promise.resolve(part);
    },
    put: (ref, providerKey, part) => {
      touch(uploadCacheKey(ref, providerKey), part);
      return Promise.resolve();
    },
  };
}

export function createBlobMediaUploadCache(blobs: BlobBackend): MediaUploadCache {
  const key = (ref: string, providerKey: string) =>
    sha256Hex(`${CACHE_PREFIX}:${uploadCacheKey(ref, providerKey)}`);
  return {
    get: async (ref, providerKey) => {
      const refKey = await key(ref, providerKey);
      if (!(await blobs.has(refKey))) return undefined;
      const raw = await blobs.read(refKey).catch(() => undefined);
      if (raw === undefined) return undefined;
      return parseCachedPart(raw);
    },
    put: async (ref, providerKey, part) => {
      const refKey = await key(ref, providerKey);
      await blobs.write(refKey, JSON.stringify(part.videoUrl)).catch(() => undefined);
    },
  };
}

function parseCachedPart(raw: string): VideoURLPart | undefined {
  try {
    const data = JSON.parse(raw) as { url?: unknown; id?: unknown };
    if (typeof data.url !== 'string' || data.url.length === 0) return undefined;
    return {
      type: 'video_url',
      videoUrl: { url: data.url, id: typeof data.id === 'string' ? data.id : undefined },
    };
  } catch {
    return undefined;
  }
}
