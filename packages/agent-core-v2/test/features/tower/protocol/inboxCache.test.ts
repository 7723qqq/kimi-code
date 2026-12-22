import { mkdirSync, mkdtempSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import {
  _clearInboxCacheForTests,
  readMarkdownDirCached,
} from '#/features/tower/protocol/inboxCache';

describe('readMarkdownDirCached', () => {
  let roots: string[] = [];

  beforeEach(() => {
    _clearInboxCacheForTests();
  });

  afterEach(() => {
    for (const root of roots) rmSync(root, { recursive: true, force: true });
    roots = [];
  });

  function makeDir(): string {
    const root = mkdtempSync(join(tmpdir(), 'inbox-cache-'));
    roots.push(root);
    const dir = join(root, 'inbox');
    mkdirSync(dir);
    return dir;
  }

  function writeMarkdown(dir: string, name: string, content: string): string {
    const file = join(dir, name);
    writeFileSync(file, content, 'utf8');
    return file;
  }

  it('prunes missing files and reparses when a path is recreated', async () => {
    const dir = makeDir();
    const file = writeMarkdown(dir, 'a.md', 'aa');
    const original = statSync(file);
    let calls = 0;
    const parse = (_fileName: string, text: string): string => {
      calls += 1;
      return text;
    };

    expect(await readMarkdownDirCached(dir, parse)).toEqual({ items: ['aa'], files: ['a.md'] });
    expect(calls).toBe(1);

    rmSync(file);
    expect(await readMarkdownDirCached(dir, parse)).toEqual({ items: [], files: [] });
    expect(calls).toBe(1);

    writeFileSync(file, 'bb', 'utf8');
    utimesSync(file, original.atime, original.mtime);
    expect(await readMarkdownDirCached(dir, parse)).toEqual({ items: ['bb'], files: ['a.md'] });
    expect(calls).toBe(2);
  });

  it('refreshes recency on cache hits', async () => {
    const dirA = makeDir();
    const dirB = makeDir();
    const dirC = makeDir();
    writeMarkdown(dirA, 'a.md', 'A');
    writeMarkdown(dirB, 'b.md', 'B');
    writeMarkdown(dirC, 'c.md', 'C');
    const counts = { a: 0, b: 0, c: 0 };
    const parser =
      (key: 'a' | 'b' | 'c') =>
      (_fileName: string, text: string): string => {
        counts[key] += 1;
        return text;
      };

    await readMarkdownDirCached(dirA, parser('a'), { maxFiles: 2 });
    await readMarkdownDirCached(dirB, parser('b'), { maxFiles: 2 });
    expect((await readMarkdownDirCached(dirA, parser('a'), { maxFiles: 2 })).items).toEqual(['A']);
    expect(counts.a).toBe(1);
    await readMarkdownDirCached(dirC, parser('c'), { maxFiles: 2 });
    expect((await readMarkdownDirCached(dirA, parser('a'), { maxFiles: 2 })).items).toEqual(['A']);
    expect(counts.a).toBe(1);
    expect((await readMarkdownDirCached(dirB, parser('b'), { maxFiles: 2 })).items).toEqual(['B']);
    expect(counts.b).toBe(2);
  });

  it('updates an existing entry without evicting another', async () => {
    const dirA = makeDir();
    const dirB = makeDir();
    writeMarkdown(dirA, 'a.md', 'A');
    const fileB = writeMarkdown(dirB, 'b.md', 'B');
    const counts = { a: 0, b: 0 };
    const parser =
      (key: 'a' | 'b') =>
      (_fileName: string, text: string): string => {
        counts[key] += 1;
        return text;
      };

    await readMarkdownDirCached(dirA, parser('a'), { maxFiles: 2 });
    await readMarkdownDirCached(dirB, parser('b'), { maxFiles: 2 });
    const before = statSync(fileB);
    writeFileSync(fileB, 'BB', 'utf8');
    utimesSync(fileB, before.atime, new Date(before.mtimeMs + 1000));
    expect((await readMarkdownDirCached(dirB, parser('b'), { maxFiles: 2 })).items).toEqual(['BB']);
    expect(counts.b).toBe(2);
    expect((await readMarkdownDirCached(dirA, parser('a'), { maxFiles: 2 })).items).toEqual(['A']);
    expect(counts.a).toBe(1);
  });
});
