import { mkdirSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';

import { join } from 'pathe';

export interface SqliteKvEntry {
  readonly key: string;
  readonly value: unknown;
}

export interface SqliteKvFilter {
  readonly key?: { readonly prefix?: string };
}

export class SqliteKv {
  private closed = false;

  private constructor(private readonly filePath: string) {}

  static open(dir: string, file = 'store.sqlite'): Promise<SqliteKv> {
    mkdirSync(dir, { recursive: true });
    const filePath = join(dir, file);
    const db = new DatabaseSync(filePath);
    try {
      db.exec('PRAGMA journal_mode = WAL');
      db.exec('PRAGMA synchronous = NORMAL');
      db.exec('CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)');
    } finally {
      db.close();
    }
    return Promise.resolve(new SqliteKv(filePath));
  }

  private withDb<T>(operation: (db: DatabaseSync) => T): T {
    if (this.closed) throw new Error('store is closed');
    const db = new DatabaseSync(this.filePath);
    try {
      return operation(db);
    } finally {
      db.close();
    }
  }

  get(key: string): unknown {
    const row = this.withDb(
      (db) =>
        db.prepare('SELECT value FROM kv WHERE key = ?').get(key) as
          | { readonly value: string }
          | undefined,
    );
    return row === undefined ? undefined : JSON.parse(row.value);
  }

  set(key: string, value: unknown): Promise<void> {
    this.withDb((db) => {
      db.prepare(
        'INSERT INTO kv (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
      ).run(key, JSON.stringify(value));
    });
    return Promise.resolve();
  }

  del(key: string): Promise<void> {
    this.withDb((db) => {
      db.prepare('DELETE FROM kv WHERE key = ?').run(key);
    });
    return Promise.resolve();
  }

  query(filter: SqliteKvFilter = {}): SqliteKvEntry[] {
    const prefix = filter.key?.prefix;
    return this.withDb((db) => {
      const rows =
        prefix === undefined
          ? (db.prepare('SELECT key, value FROM kv ORDER BY rowid').all() as unknown as ReadonlyArray<{
              readonly key: string;
              readonly value: string;
            }>)
          : (db
              .prepare("SELECT key, value FROM kv WHERE key LIKE ? ESCAPE '\\' ORDER BY rowid")
              .all(`${prefix.replaceAll(/[\\%_]/g, (match) => `\\${match}`)}%`) as unknown as ReadonlyArray<{
              readonly key: string;
              readonly value: string;
            }>);
      return rows.map((row) => ({ key: row.key, value: JSON.parse(row.value) as unknown }));
    });
  }

  closeSync(): void {
    this.closed = true;
  }

  close(): Promise<void> {
    this.closeSync();
    return Promise.resolve();
  }
}
