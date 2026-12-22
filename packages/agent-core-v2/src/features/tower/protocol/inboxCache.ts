import { readdir, readFile, stat } from 'node:fs/promises';
import { join, sep } from 'node:path';

import { mapWithConcurrency, TOWER_FILE_IO_CONCURRENCY } from './concurrency';

interface CacheSlot {
  readonly mtimeMs: number;
  readonly size: number;
  readonly value: unknown;
}

const MAX_CACHED_FILES = 50_000;
const slots = new Map<string, CacheSlot>();

export interface ReadMarkdownDirOptions {
  readonly maxFiles?: number;
}

export function _clearInboxCacheForTests(): void {
  slots.clear();
}

export async function readMarkdownDirCached<T>(
  dir: string,
  parse: (fileName: string, text: string) => T | undefined,
  options: ReadMarkdownDirOptions = {},
): Promise<{ readonly items: T[]; readonly files: readonly string[] }> {
  let files: string[];
  try {
    files = await readdir(dir);
  } catch {
    return { items: [], files: [] };
  }
  const candidates = files.filter((file) => file.endsWith('.md'));
  const maxFiles = Math.max(1, options.maxFiles ?? MAX_CACHED_FILES);
  const dirPrefix = dir.endsWith(sep) ? dir : `${dir}${sep}`;
  const candidatePaths = new Set(candidates.map((file) => join(dir, file)));
  for (const key of slots.keys()) {
    if (key.startsWith(dirPrefix) && !candidatePaths.has(key)) slots.delete(key);
  }
  const loaded = await mapWithConcurrency(
    candidates,
    TOWER_FILE_IO_CONCURRENCY,
    async (file): Promise<T | undefined> => {
      const abs = join(dir, file);
      let mtimeMs: number;
      let size: number;
      try {
        const info = await stat(abs);
        mtimeMs = info.mtimeMs;
        size = info.size;
      } catch {
        slots.delete(abs);
        return undefined;
      }
      const hit = slots.get(abs);
      if (hit !== undefined && hit.mtimeMs === mtimeMs && hit.size === size) {
        slots.delete(abs);
        slots.set(abs, hit);
        return hit.value as T | undefined;
      }
      let value: T | undefined;
      try {
        value = parse(file, await readFile(abs, 'utf8'));
      } catch {
        value = undefined;
      }
      const existed = slots.has(abs);
      if (existed) slots.delete(abs);
      if (!existed) {
        while (slots.size >= maxFiles) {
          const oldest = slots.keys().next().value;
          if (oldest === undefined) break;
          slots.delete(oldest);
        }
      }
      slots.set(abs, { mtimeMs, size, value });
      return value;
    },
  );
  const items = loaded.filter((item): item is T => item !== undefined);
  return { items, files: candidates.toSorted() };
}
