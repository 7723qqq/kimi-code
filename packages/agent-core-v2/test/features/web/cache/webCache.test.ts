import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Database } from 'bun:sqlite';
import { afterEach, describe, expect, it } from 'bun:test';

import { WebCache } from '#/features/web/app/cache/webCache';

const STALE_URL = 'https://example.com/replaced';
const STALE_TERM = 'zebra';

describe('WebCache FTS5 external-content index', () => {
  let dir: string | undefined;

  afterEach(() => {
    if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
    dir = undefined;
  });

  function open(now?: () => number): { dbPath: string; cache: WebCache } {
    dir = mkdtempSync(join(tmpdir(), 'web-cache-fts-'));
    const dbPath = join(dir, 'cache.sqlite');
    return { dbPath, cache: new WebCache(now === undefined ? { dbPath } : { dbPath, now }) };
  }

  it('drops the indexed terms of a page that INSERT OR REPLACE overwrote', () => {
    const { dbPath, cache } = open();
    cache.put({ url: STALE_URL, content: `${STALE_TERM} stale body`, kind: 'extracted' });
    cache.put({ url: STALE_URL, content: 'fresh body', kind: 'extracted' });
    cache.close();

    const db = new Database(dbPath);
    const orphans = db
      .query('SELECT rowid FROM pages_fts WHERE pages_fts MATCH ?1')
      .all(`"${STALE_TERM}"`);
    const fresh = db.query('SELECT rowid FROM pages_fts WHERE pages_fts MATCH ?1').all('"fresh"');
    db.close();

    expect(orphans).toEqual([]);
    expect(fresh.length).toBe(1);
  });

  it('does not match a stale term against an unrelated page that reused its rowid', () => {
    let clock = 1_000;
    const { cache } = open(() => clock);

    cache.put({ url: STALE_URL, content: `${STALE_TERM} stale body`, kind: 'extracted', ttlMs: 10 });
    cache.put({ url: STALE_URL, content: 'fresh body', kind: 'extracted', ttlMs: 10 });

    clock += 100;
    for (let i = 0; i < 16; i += 1) {
      clock += 1;
      cache.put({
        url: `https://example.com/filler-${i}`,
        content: `filler body ${i}`,
        kind: 'extracted',
      });
    }

    const hits = cache.searchPassages(STALE_TERM, 50);
    cache.close();

    expect(hits.some((hit) => hit.url === 'https://example.com/filler-0')).toBe(false);
  });
});

describe('WebCache scheme-aware keys', () => {
  it('never serves an http entry for an https lookup in the sqlite backend', () => {
    const dir = mkdtempSync(join(tmpdir(), 'web-cache-scheme-'));
    const cache = new WebCache({ dbPath: join(dir, 'cache.sqlite') });
    try {
      cache.put({ url: 'http://example.com/page', content: 'insecure body', kind: 'extracted' });

      expect(cache.get('https://example.com/page')).toBeUndefined();
      expect(cache.get('http://example.com/page')?.content).toBe('insecure body');
      expect(cache.get('http://example.com/page?utm_source=x')?.content).toBe('insecure body');

      cache.put({ url: 'https://example.com/other', content: 'secure body', kind: 'extracted' });
      expect(cache.get('http://example.com/other')).toBeUndefined();
      expect(cache.get('https://example.com/other')?.content).toBe('secure body');
    } finally {
      cache.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('never serves an http entry for an https lookup in the memory backend', () => {
    const cache = new WebCache();
    try {
      cache.put({ url: 'http://example.com/page', content: 'insecure body', kind: 'extracted' });

      expect(cache.get('https://example.com/page')).toBeUndefined();
      expect(cache.get('http://example.com/page')?.content).toBe('insecure body');
    } finally {
      cache.close();
    }
  });
});

describe('WebCache sqlite failure handling', () => {
  let dir: string | undefined;

  afterEach(() => {
    if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
    dir = undefined;
  });

  function tempDir(): string {
    dir = mkdtempSync(join(tmpdir(), 'web-cache-failure-'));
    return dir;
  }

  it('falls back to memory when the sqlite file is corrupt', () => {
    const dbPath = join(tempDir(), 'cache.sqlite');
    writeFileSync(dbPath, 'not a database');
    const errors: unknown[] = [];
    const cache = new WebCache({ dbPath, onError: (error) => errors.push(error) });
    try {
      expect(cache.isSqliteBacked).toBe(false);
      expect(errors).toHaveLength(1);
      cache.put({ url: 'https://example.com/a', content: 'body', kind: 'extracted' });
      expect(cache.get('https://example.com/a')?.content).toBe('body');
    } finally {
      cache.close();
    }
  });

  it('falls back to memory when the database path is a directory', () => {
    const dbPath = join(tempDir(), 'cache-dir');
    mkdirSync(dbPath);
    const errors: unknown[] = [];
    const cache = new WebCache({ dbPath, onError: (error) => errors.push(error) });
    try {
      expect(cache.isSqliteBacked).toBe(false);
      expect(errors).toHaveLength(1);
      cache.put({ url: 'https://example.com/b', content: 'body b', kind: 'extracted' });
      expect(cache.get('https://example.com/b')?.content).toBe('body b');
    } finally {
      cache.close();
    }
  });

  it('reports sqlite operation failures without throwing', () => {
    const dbPath = join(tempDir(), 'cache.sqlite');
    const errors: unknown[] = [];
    const cache = new WebCache({ dbPath, onError: (error) => errors.push(error) });
    try {
      const db = new Database(dbPath);
      db.query('DROP TABLE pages').run();
      db.close();
      expect(cache.get('https://example.com/a')).toBeUndefined();
      expect(
        cache.put({ url: 'https://example.com/a', content: 'body', kind: 'extracted' }),
      ).toMatchObject({ content: 'body' });
      expect(cache.searchPassages('body')).toEqual([]);
      expect(errors.length).toBeGreaterThanOrEqual(3);
    } finally {
      cache.close();
    }
  });
});
