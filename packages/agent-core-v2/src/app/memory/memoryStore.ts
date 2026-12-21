import { mkdir, readdir, stat } from 'node:fs/promises';
import type { DatabaseSync } from 'node:sqlite';

import { join } from 'pathe';

import { createDecorator } from '#/_base/di/instantiation';
import { Disposable, toDisposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { tokenize } from '#/_base/textIndex/tokenize';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { LifecycleScope } from '#/app/scopes';

import type { MemoryEntry, MemoryScope, MemorySearchResult, MemoryType } from './memoryPaths';
import { buildSnippet, detectType, extractTitle, parseMemoryPath } from './memoryPaths';

const RECONCILE_INTERVAL_MS = 600_000;
const STORE_SUBDIR = 'memory';
const STORE_FILE = 'memory.sqlite';
const RECONCILED_META_KEY = 'reconciled';
const MIN_SEARCH_SCORE = 0.15;

export interface IMemoryStore {
  readonly _serviceBrand: undefined;

  readonly revision: number;

  readonly readOnly: boolean;

  setReadOnly(value: boolean): void;

  get(path: string): Promise<MemoryEntry | undefined>;

  put(entry: MemoryEntry): Promise<void>;

  delete(path: string): Promise<void>;

  list(): Promise<readonly string[]>;

  search(
    query: string,
    limit?: number,
    filter?: { readonly scope: MemoryScope; readonly scopeId: string },
  ): Promise<readonly MemorySearchResult[]>;

  reconcile(): Promise<void>;
}

export const IMemoryStore = createDecorator<IMemoryStore>('memoryStore');

interface EntryRow {
  readonly path: string;
  readonly scope: string;
  readonly scope_id: string;
  readonly type: string;
  readonly title: string;
  readonly body: string;
  readonly fingerprint: string;
  readonly updated_at: number;
}

interface PostingRow {
  readonly term: string;
  readonly path: string;
  readonly tf: number;
  readonly len: number;
}

function rowToEntry(row: EntryRow): MemoryEntry {
  return {
    path: row.path,
    scope: row.scope as MemoryScope,
    scopeId: row.scope_id,
    type: row.type as MemoryType,
    title: row.title,
    body: row.body,
    fingerprint: row.fingerprint,
    updatedAt: row.updated_at,
  };
}

function termFrequencies(text: string): {
  readonly len: number;
  readonly counts: Map<string, number>;
} {
  const tokens = tokenize(text);
  const counts = new Map<string, number>();
  for (const term of tokens) {
    counts.set(term, (counts.get(term) ?? 0) + 1);
  }
  return { len: tokens.length, counts };
}

function safeRollback(db: DatabaseSync): unknown {
  try {
    db.exec('ROLLBACK');
    return undefined;
  } catch (rollbackError) {
    return rollbackError;
  }
}

function inTransaction(db: DatabaseSync, fn: () => void): void {
  db.exec('BEGIN IMMEDIATE');
  try {
    fn();
    db.exec('COMMIT');
  } catch (error) {
    const rollbackError = safeRollback(db);
    if (rollbackError !== undefined) {
      const wrapped = new Error('sqlite transaction rollback failed', { cause: error });
      (wrapped as Error & { rollbackError?: unknown }).rollbackError = rollbackError;
      throw wrapped;
    }
    throw error;
  }
}

export class MemoryStore extends Disposable implements IMemoryStore {
  declare readonly _serviceBrand: undefined;

  private db: DatabaseSync | undefined;
  private dbPromise: Promise<DatabaseSync> | undefined;
  private closed = false;
  private contentRevision = 0;
  private readOnlyFlag = false;
  private seeded = false;
  private seedPromise: Promise<void> | undefined;
  private readonly dir: string;
  private readonly memoryBaseDir: string;

  constructor(
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @ILogService private readonly log: ILogService,
  ) {
    super();
    this.dir = join(this.bootstrap.storeDir, STORE_SUBDIR);
    this.memoryBaseDir = join(this.bootstrap.homeDir, 'memory');
    this._register(
      toDisposable(() => {
        this.closeSync();
      }),
    );
  }

  private openDb(): Promise<DatabaseSync> {
    if (this.db !== undefined) return Promise.resolve(this.db);
    if (this.dbPromise !== undefined) return this.dbPromise;
    this.dbPromise = this.openSqlite()
      .then((db) => {
        if (this.closed) {
          db.close();
          throw new Error('memory store is closed');
        }
        this.db = db;
        return db;
      })
      .catch((error) => {
        this.dbPromise = undefined;
        const wrapped = new Error(
          `memory store at ${this.dir} failed to open (${error instanceof Error ? error.message : String(error)}); user data was not touched and the memory feature stays unavailable until the store is repaired`,
          { cause: error },
        );
        this.log.error('memory.store.open.failed', { dir: this.dir, error: wrapped });
        throw wrapped;
      });
    return this.dbPromise;
  }

  private async openSqlite(): Promise<DatabaseSync> {
    await mkdir(this.dir, { recursive: true });
    const { DatabaseSync } = await import('node:sqlite');
    const db = new DatabaseSync(join(this.dir, STORE_FILE), { timeout: 5_000 });
    try {
      db.exec(
        'PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;',
      );
      const check = db.prepare('PRAGMA quick_check(1)').get() as
        | Record<string, unknown>
        | undefined;
      if (check === undefined || Object.values(check)[0] !== 'ok') {
        throw new Error('memory store integrity check failed');
      }
      db.exec(`
        CREATE TABLE IF NOT EXISTS memory_entries (
          path TEXT PRIMARY KEY,
          scope TEXT NOT NULL,
          scope_id TEXT NOT NULL,
          type TEXT NOT NULL,
          title TEXT NOT NULL,
          body TEXT NOT NULL,
          fingerprint TEXT NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS memory_meta (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS memory_postings (
          term TEXT NOT NULL,
          path TEXT NOT NULL,
          tf INTEGER NOT NULL,
          len INTEGER NOT NULL,
          PRIMARY KEY (term, path)
        );
        CREATE INDEX IF NOT EXISTS memory_postings_path ON memory_postings (path);
      `);
      return db;
    } catch (error) {
      try {
        db.close();
      } catch (closeError) {
        this.log.debug('memory.store.close.failed', { error: closeError });
      }
      throw error;
    }
  }

  private upsertEntry(db: DatabaseSync, entry: MemoryEntry): void {
    const { len, counts } = termFrequencies(entry.body);
    inTransaction(db, () => {
      db.prepare(
        `INSERT INTO memory_entries (path, scope, scope_id, type, title, body, fingerprint, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(path) DO UPDATE SET
           scope = excluded.scope,
           scope_id = excluded.scope_id,
           type = excluded.type,
           title = excluded.title,
           body = excluded.body,
           fingerprint = excluded.fingerprint,
           updated_at = excluded.updated_at`,
      ).run(
        entry.path,
        entry.scope,
        entry.scopeId,
        entry.type,
        entry.title,
        entry.body,
        entry.fingerprint,
        entry.updatedAt,
      );
      db.prepare('DELETE FROM memory_postings WHERE path = ?').run(entry.path);
      const insertPosting = db.prepare(
        'INSERT INTO memory_postings (term, path, tf, len) VALUES (?, ?, ?, ?)',
      );
      for (const [term, tf] of counts) {
        insertPosting.run(term, entry.path, tf, len);
      }
    });
  }

  private deleteEntry(db: DatabaseSync, path: string): void {
    inTransaction(db, () => {
      db.prepare('DELETE FROM memory_postings WHERE path = ?').run(path);
      db.prepare('DELETE FROM memory_entries WHERE path = ?').run(path);
    });
  }

  private async ensureFresh(): Promise<void> {
    if (this.seeded) return;
    this.seedPromise ??= this.seed().finally(() => {
      this.seedPromise = undefined;
    });
    await this.seedPromise;
  }

  private async seed(): Promise<void> {
    const db = await this.openDb();
    const row = db
      .prepare('SELECT value FROM memory_meta WHERE key = ?')
      .get(RECONCILED_META_KEY) as { value?: string } | undefined;
    let at = 0;
    if (typeof row?.value === 'string') {
      try {
        const parsed = JSON.parse(row.value) as { readonly at?: number };
        if (typeof parsed.at === 'number') at = parsed.at;
      } catch {
        at = 0;
      }
    }
    if (Date.now() - at >= RECONCILE_INTERVAL_MS) {
      await this.reconcile();
    }
    this.seeded = true;
  }

  async get(path: string): Promise<MemoryEntry | undefined> {
    await this.ensureFresh();
    const db = await this.openDb();
    const row = db
      .prepare(
        'SELECT path, scope, scope_id, type, title, body, fingerprint, updated_at FROM memory_entries WHERE path = ?',
      )
      .get(path) as EntryRow | undefined;
    return row === undefined ? undefined : rowToEntry(row);
  }

  get revision(): number {
    return this.contentRevision;
  }

  get readOnly(): boolean {
    return this.readOnlyFlag;
  }

  setReadOnly(value: boolean): void {
    this.readOnlyFlag = value;
  }

  async put(entry: MemoryEntry): Promise<void> {
    if (this.readOnlyFlag) {
      throw new Error('memory store is read-only: associative memory has absorbed it');
    }
    this.contentRevision += 1;
    const db = await this.openDb();
    this.upsertEntry(db, entry);
  }

  async delete(path: string): Promise<void> {
    if (this.readOnlyFlag) {
      throw new Error('memory store is read-only: associative memory has absorbed it');
    }
    this.contentRevision += 1;
    const db = await this.openDb();
    this.deleteEntry(db, path);
  }

  async list(): Promise<readonly string[]> {
    await this.ensureFresh();
    const db = await this.openDb();
    const rows = db.prepare('SELECT path FROM memory_entries ORDER BY path').all() as Array<{
      path: string;
    }>;
    return rows.map((row) => row.path);
  }

  async search(
    query: string,
    limit = 10,
    filter?: { readonly scope: MemoryScope; readonly scopeId: string },
  ): Promise<readonly MemorySearchResult[]> {
    await this.ensureFresh();
    const db = await this.openDb();
    const qtokens = [...new Set(tokenize(query))];
    if (qtokens.length === 0) return [];

    const countRow = db.prepare('SELECT COUNT(*) AS n FROM memory_entries').get() as
      | { n?: number }
      | undefined;
    const docCount = countRow?.n ?? 0;
    if (docCount === 0) return [];

    const placeholders = qtokens.map(() => '?').join(', ');
    const rows = (
      filter === undefined
        ? db
            .prepare(`SELECT term, path, tf, len FROM memory_postings WHERE term IN (${placeholders})`)
            .all(...qtokens)
        : db
            .prepare(
              `SELECT p.term, p.path, p.tf, p.len
               FROM memory_postings p
               JOIN memory_entries e ON e.path = p.path
               WHERE p.term IN (${placeholders}) AND e.scope = ? AND e.scope_id = ?`,
            )
            .all(...qtokens, filter.scope, filter.scopeId)
    ) as unknown as PostingRow[];
    if (rows.length === 0) return [];

    const termMaps = new Map<string, Map<string, { readonly tf: number; readonly len: number }>>();
    const candidatePaths = new Set<string>();
    for (const row of rows) {
      let map = termMaps.get(row.term);
      if (map === undefined) {
        map = new Map();
        termMaps.set(row.term, map);
      }
      map.set(row.path, { tf: row.tf, len: row.len });
      candidatePaths.add(row.path);
    }

    const scored: Array<{ readonly path: string; readonly score: number }> = [];
    for (const path of candidatePaths) {
      let score = 0;
      for (const term of qtokens) {
        const postings = termMaps.get(term);
        if (postings === undefined) continue;
        const hit = postings.get(path);
        if (hit === undefined) continue;
        const idf = Math.log(1 + docCount / (postings.size || 1));
        score += (hit.tf / Math.max(1, hit.len)) * idf;
      }
      if (score >= MIN_SEARCH_SCORE) {
        scored.push({ path, score });
      }
    }
    scored.sort((a, b) => b.score - a.score);

    const selectEntry = db.prepare(
      'SELECT path, scope, scope_id, type, title, body, fingerprint, updated_at FROM memory_entries WHERE path = ?',
    );
    const results: MemorySearchResult[] = [];
    for (const hit of scored) {
      const row = selectEntry.get(hit.path) as EntryRow | undefined;
      if (row === undefined) continue;
      const entry = rowToEntry(row);
      const parsed = parseMemoryPath(entry.path);
      if (parsed === undefined) continue;
      if (
        filter !== undefined &&
        (parsed.scope !== filter.scope || parsed.scopeId !== filter.scopeId)
      ) {
        continue;
      }

      results.push({
        path: entry.path,
        scope: entry.scope,
        scopeId: entry.scopeId,
        type: entry.type,
        title: entry.title,
        snippet: buildSnippet(entry.body, query),
        score: hit.score,
      });
      if (results.length >= limit) break;
    }

    return results;
  }

  async reconcile(): Promise<void> {
    this.contentRevision += 1;
    const db = await this.openDb();
    const diskFiles = await this.walkDir(this.memoryBaseDir, '');

    const existingRows = db.prepare('SELECT path, fingerprint FROM memory_entries').all() as Array<{
      path: string;
      fingerprint: string;
    }>;
    const existingFingerprints = new Map<string, string>();
    const indexedKeys = new Set<string>();
    for (const row of existingRows) {
      existingFingerprints.set(row.path, row.fingerprint);
      indexedKeys.add(row.path);
    }

    for (const [relPath, fingerprint] of diskFiles) {
      if (existingFingerprints.get(relPath) === fingerprint) {
        indexedKeys.delete(relPath);
        continue;
      }

      const parsed = parseMemoryPath(relPath);
      if (parsed === undefined) continue;

      const fullPath = join(this.memoryBaseDir, relPath);
      let body: string;
      let statInfo: Awaited<ReturnType<typeof stat>>;
      try {
        body = await readFile(fullPath);
        statInfo = await stat(fullPath);
      } catch (error) {
        const code =
          typeof error === 'object' && error !== null && 'code' in error
            ? (error as { readonly code?: unknown }).code
            : undefined;
        if (code !== 'ENOENT' && code !== 'ENOTDIR' && code !== 'EISDIR') {
          this.log.warn('memory.store.reconcile.readFailed', { path: relPath, error });
        }
        continue;
      }

      const entry: MemoryEntry = {
        path: relPath,
        scope: parsed.scope,
        scopeId: parsed.scopeId,
        type: detectType(body),
        title: extractTitle(body, parsed.fileName),
        body,
        fingerprint,
        updatedAt: statInfo.mtimeMs,
      };
      this.upsertEntry(db, entry);
      indexedKeys.delete(relPath);
    }

    for (const staleKey of indexedKeys) {
      this.deleteEntry(db, staleKey);
    }

    db.prepare(
      `INSERT INTO memory_meta (key, value) VALUES (?, ?)
       ON CONFLICT(key) DO UPDATE SET value = excluded.value`,
    ).run(RECONCILED_META_KEY, JSON.stringify({ at: Date.now() }));
    this.log.debug('memory.store.reconciled', {
      total: diskFiles.size,
      removed: indexedKeys.size,
    });
  }

  private async walkDir(base: string, relPrefix: string): Promise<Map<string, string>> {
    const result = new Map<string, string>();
    const statOrUndefined = async (
      path: string,
    ): Promise<Awaited<ReturnType<typeof stat>> | undefined> => {
      try {
        return await stat(path);
      } catch {
        return undefined;
      }
    };

    let entries: string[];
    try {
      entries = await readdir(join(base, relPrefix));
    } catch {
      return result;
    }

    for (const name of entries) {
      const rel = relPrefix ? `${relPrefix}/${name}` : name;
      const full = join(base, rel);
      const s = await statOrUndefined(full);
      if (s === undefined) continue;
      if (s.isDirectory()) {
        const sub = await this.walkDir(base, rel);
        for (const [k, v] of sub) result.set(k, v);
      } else if (s.isFile() && name.endsWith('.md')) {
        result.set(rel, `${s.size}-${s.mtimeMs}`);
      }
    }

    return result;
  }

  private closeSync(): void {
    this.closed = true;
    const db = this.db;
    this.db = undefined;
    this.dbPromise = undefined;
    db?.close();
  }

  async close(): Promise<void> {
    const pending = this.dbPromise;
    this.closeSync();
    if (pending !== undefined) {
      const db = await pending.catch(() => undefined);
      db?.close();
    }
  }
}

function readFile(path: string): Promise<string> {
  return Bun.file(path).text();
}

registerScopedService(
  LifecycleScope.App,
  IMemoryStore,
  MemoryStore,
  ScopeActivation.OnScopeCreated,
  'memory',
);
