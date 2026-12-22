import {
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { dirname, join } from 'node:path';

import { KIMI_BUILD_INFO } from '#/cli/build-info';

export function currentTarget(): string {
  return KIMI_BUILD_INFO.buildTarget ?? `${process.platform}-${process.arch}`;
}

export function toBuffer(value: ArrayBuffer | ArrayBufferView | Buffer | string): Buffer {
  if (Buffer.isBuffer(value)) return value;
  if (typeof value === 'string') return Buffer.from(value);
  if (ArrayBuffer.isView(value)) {
    return Buffer.from(value.buffer, value.byteOffset, value.byteLength);
  }
  return Buffer.from(value);
}

export function sha256(bytes: Buffer | Uint8Array | string): string {
  return new Bun.CryptoHasher('sha256').update(bytes).digest('hex');
}

export function sanitizeSegment(value: string): string {
  const sanitized = value.replaceAll(/[^a-zA-Z0-9._-]/g, '_');
  return sanitized.length > 0 ? sanitized : 'unknown';
}

export function readFileSha256(path: string): string | null {
  try {
    return sha256(readFileSync(path));
  } catch {
    return null;
  }
}

export function ensureFile(
  path: string,
  bytes: Buffer,
  expectedSha256: string,
  mode?: number,
): void {
  if (readFileSha256(path) === expectedSha256) return;

  mkdirSync(dirname(path), { recursive: true });
  const tempPath = `${path}.${process.pid}.${Date.now()}.tmp`;
  writeFileSync(tempPath, bytes, { mode: mode ?? 0o644 });

  try {
    renameSync(tempPath, path);
    return;
  } catch {
    if (readFileSha256(path) === expectedSha256) {
      rmSync(tempPath, { force: true });
      return;
    }
  }

  try {
    rmSync(path, { force: true });
    renameSync(tempPath, path);
  } catch (error) {
    rmSync(tempPath, { force: true });
    if (readFileSha256(path) === expectedSha256) return;
    throw error;
  }
}

export interface CacheCleanupResult {
  readonly kept: string[];
  readonly removed: string[];
  readonly errors: Array<{ path: string; error: unknown }>;
}

export interface GenerationCleanupOptions {
  readonly targetDir: string;
  readonly currentGeneration: string;
  readonly protectedPaths?: readonly string[];
}

export function cleanupGenerationDirs(options: GenerationCleanupOptions): CacheCleanupResult {
  const result: CacheCleanupResult = { kept: [], removed: [], errors: [] };
  let entries: string[];
  try {
    entries = readdirSync(options.targetDir);
  } catch {
    return result;
  }

  const siblings: Array<{ path: string; mtimeMs: number }> = [];
  for (const name of entries) {
    const path = join(options.targetDir, name);
    try {
      const info = statSync(path);
      if (!info.isDirectory()) continue;
      siblings.push({ path, mtimeMs: info.mtimeMs });
    } catch (error) {
      result.errors.push({ path, error });
    }
  }
  if (siblings.length === 0) return result;

  siblings.sort((a, b) => b.mtimeMs - a.mtimeMs);
  const protectedPaths = new Set([...(options.protectedPaths ?? []), options.currentGeneration]);
  const mostRecentOther = siblings.find((entry) => !protectedPaths.has(entry.path))?.path;
  const keepSet = new Set<string>(protectedPaths);
  if (mostRecentOther !== undefined) keepSet.add(mostRecentOther);

  for (const { path } of siblings) {
    if (keepSet.has(path)) {
      result.kept.push(path);
      continue;
    }
    try {
      rmSync(path, { recursive: true, force: true });
      result.removed.push(path);
    } catch (error) {
      result.errors.push({ path, error });
    }
  }
  return result;
}

export const STALE_ASSET_TARGET_MAX_AGE_MS = 30 * 24 * 60 * 60 * 1000;

export interface OldAssetTargetCleanupOptions {
  readonly root: string;
  readonly currentVersion: string;
  readonly currentTarget: string;
  readonly now?: number;
  readonly maxAgeMs?: number;
}

export function pruneOldAssetTargets(options: OldAssetTargetCleanupOptions): CacheCleanupResult {
  const result: CacheCleanupResult = { kept: [], removed: [], errors: [] };
  const now = options.now ?? Date.now();
  const maxAgeMs = options.maxAgeMs ?? STALE_ASSET_TARGET_MAX_AGE_MS;
  let versions;
  try {
    versions = readdirSync(options.root, { withFileTypes: true });
  } catch {
    return result;
  }

  for (const versionEntry of versions) {
    if (!versionEntry.isDirectory()) continue;
    const versionDir = join(options.root, versionEntry.name);
    let targets;
    try {
      targets = readdirSync(versionDir, { withFileTypes: true });
    } catch (error) {
      result.errors.push({ path: versionDir, error });
      continue;
    }
    let remaining = targets.length;
    for (const targetEntry of targets) {
      if (!targetEntry.isDirectory()) continue;
      const targetDir = join(versionDir, targetEntry.name);
      const isCurrent =
        versionEntry.name === options.currentVersion && targetEntry.name === options.currentTarget;
      if (isCurrent) {
        result.kept.push(targetDir);
        continue;
      }
      let info;
      try {
        info = statSync(targetDir);
      } catch (error) {
        result.errors.push({ path: targetDir, error });
        continue;
      }
      if (now - info.mtimeMs < maxAgeMs) {
        result.kept.push(targetDir);
        continue;
      }
      try {
        rmSync(targetDir, { recursive: true, force: true });
        result.removed.push(targetDir);
        remaining -= 1;
      } catch (error) {
        result.errors.push({ path: targetDir, error });
      }
    }
    if (remaining === 0) {
      try {
        rmSync(versionDir, { recursive: true, force: true });
      } catch (error) {
        result.errors.push({ path: versionDir, error });
      }
    }
  }
  return result;
}

export function mergeCacheCleanupResults(
  ...results: readonly CacheCleanupResult[]
): CacheCleanupResult {
  return {
    kept: results.flatMap((result) => result.kept),
    removed: results.flatMap((result) => result.removed),
    errors: results.flatMap((result) => result.errors),
  };
}
