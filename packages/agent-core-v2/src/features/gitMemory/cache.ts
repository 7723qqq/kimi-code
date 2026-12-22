import { createHash, randomBytes } from 'node:crypto';
import { mkdir, rename, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

import { GIT_MEMORY_INDEX_VERSION } from './types';
import type { CommitRecord, GitMemoryIndex } from './types';

export type IndexReadResult =
  | { readonly kind: 'hit'; readonly index: GitMemoryIndex }
  | { readonly kind: 'miss' }
  | { readonly kind: 'corrupt' };

export function cachePath(storeDir: string, repoRoot: string): string {
  const normalized = repoRoot.replaceAll('\\', '/');
  const digest = createHash('sha256').update(normalized).digest('hex').slice(0, 16);
  return join(storeDir, 'git-memory', `${digest}.json`);
}

export function buildIndex(
  repoRoot: string,
  headSha: string,
  window: number,
  commits: readonly CommitRecord[],
  computedAt: string,
  dirs: readonly string[] = [],
): GitMemoryIndex {
  const byPath: Record<string, number[]> = {};
  commits.forEach((commit, index) => {
    for (const file of commit.files) {
      const list = byPath[file];
      if (list === undefined) {
        byPath[file] = [index];
        continue;
      }
      list.push(index);
    }
  });
  return {
    version: GIT_MEMORY_INDEX_VERSION,
    repoRoot,
    headSha,
    window,
    computedAt,
    commits,
    byPath,
    dirs,
  };
}

function stableStringify(value: unknown): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value) ?? 'null';
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => stableStringify(item)).join(',')}]`;
  }
  const entries = Object.entries(value as Record<string, unknown>).sort(([a], [b]) =>
    a < b ? -1 : a > b ? 1 : 0,
  );
  return `{${entries
    .map(([key, item]) => `${JSON.stringify(key)}:${stableStringify(item)}`)
    .join(',')}}`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === 'string');
}

function isNumberArray(value: unknown): value is number[] {
  return (
    Array.isArray(value) &&
    value.every((item) => typeof item === 'number' && Number.isFinite(item))
  );
}

function isCommitRecord(value: unknown): value is CommitRecord {
  if (!isRecord(value)) return false;
  return (
    typeof value['sha'] === 'string' &&
    typeof value['date'] === 'string' &&
    typeof value['author'] === 'string' &&
    typeof value['subject'] === 'string' &&
    typeof value['body'] === 'string' &&
    isStringArray(value['files'])
  );
}

function isGitMemoryIndex(value: unknown): value is GitMemoryIndex {
  if (!isRecord(value)) return false;
  const commits = value['commits'];
  const byPath = value['byPath'];
  const dirs = value['dirs'];
  return (
    typeof value['version'] === 'number' &&
    typeof value['repoRoot'] === 'string' &&
    typeof value['headSha'] === 'string' &&
    typeof value['window'] === 'number' &&
    typeof value['computedAt'] === 'string' &&
    Array.isArray(commits) &&
    commits.every(isCommitRecord) &&
    isRecord(byPath) &&
    Object.values(byPath).every(isNumberArray) &&
    isStringArray(dirs)
  );
}

export async function readIndex(
  path: string,
  headSha: string,
  window: number,
): Promise<IndexReadResult> {
  let raw: string;
  try {
    raw = await Bun.file(path).text();
  } catch {
    return { kind: 'miss' };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return { kind: 'corrupt' };
  }
  if (!isRecord(parsed)) return { kind: 'corrupt' };
  if (parsed['version'] !== GIT_MEMORY_INDEX_VERSION) return { kind: 'miss' };
  if (parsed['headSha'] !== headSha) return { kind: 'miss' };
  if (parsed['window'] !== window) return { kind: 'miss' };
  if (!isGitMemoryIndex(parsed)) return { kind: 'corrupt' };
  return { kind: 'hit', index: parsed };
}

export async function readAnyIndex(path: string): Promise<GitMemoryIndex | undefined> {
  let raw: string;
  try {
    raw = await Bun.file(path).text();
  } catch {
    return undefined;
  }
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!isGitMemoryIndex(parsed)) return undefined;
    if (parsed.version !== GIT_MEMORY_INDEX_VERSION) return undefined;
    return parsed;
  } catch {
    return undefined;
  }
}

export function legacyCachePath(repoRoot: string): string {
  return join(repoRoot, '.kimi-code', 'git-memory.json');
}

export async function removeLegacyIndex(repoRoot: string): Promise<boolean> {
  const path = legacyCachePath(repoRoot);
  const parsed = await readAnyIndex(path);
  if (parsed === undefined) return false;
  try {
    await rm(path, { force: true });
    return true;
  } catch {
    return false;
  }
}

export async function writeIndex(
  path: string,
  index: GitMemoryIndex,
  shouldCommit?: () => boolean,
): Promise<boolean> {
  const tmpPath = `${path}.${randomBytes(6).toString('hex')}.tmp`;
  try {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(tmpPath, `${stableStringify(index)}\n`, 'utf8');
    if (shouldCommit !== undefined && !shouldCommit()) {
      await rm(tmpPath, { force: true }).catch(() => {});
      return false;
    }
    await rename(tmpPath, path);
    return true;
  } catch {
    try {
      await rm(tmpPath, { force: true });
    } catch (cleanupError) {
      const code =
        typeof cleanupError === 'object' && cleanupError !== null && 'code' in cleanupError
          ? (cleanupError as { readonly code?: unknown }).code
          : undefined;
      if (code !== 'ENOENT') throw cleanupError;
    }
    return false;
  }
}
