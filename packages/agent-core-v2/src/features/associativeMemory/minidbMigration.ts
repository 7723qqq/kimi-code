import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { DatabaseSync } from 'node:sqlite';

const LEGACY_SNAPSHOT_FILE = 'db.snapshot';
const LEGACY_WAL_FILE = 'db.wal';
const META_TABLE_SQL = `CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)`;
const MIGRATION_MARKER = 'minidb-migrated';
const MAGIC_0 = 0x4d;
const MAGIC_1 = 0x44;
const TYPE_SET = 1;
const TYPE_DEL = 2;
const TYPE_BATCH = 3;
const HEADER_SIZE = 22;
const CRC_SIZE = 4;
const BATCH_SUB_HEADER = 19;
const CRC_POLY = 0xedb88320;

let crcTable: Uint32Array | null = null;

function buildCrcTable(): Uint32Array {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) !== 0 ? CRC_POLY ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
}

function crc32(bytes: Uint8Array): number {
  crcTable ??= buildCrcTable();
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = crcTable[(c ^ bytes[i]!) & 0xff]! ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

interface FrameHeader {
  readonly type: number;
  readonly keyLen: number;
  readonly valLen: number;
  readonly metaLen: number;
  readonly expireAt: number;
  readonly end: number;
}

function readHeader(bytes: Buffer, pos: number): FrameHeader | null {
  if (pos + HEADER_SIZE + CRC_SIZE > bytes.length) return null;
  if (bytes[pos] !== MAGIC_0 || bytes[pos + 1] !== MAGIC_1) return null;
  const type = bytes[pos + 2]!;
  if (type !== TYPE_SET && type !== TYPE_DEL && type !== TYPE_BATCH) return null;
  const keyLen = bytes.readUInt16LE(pos + 4);
  const valLen = bytes.readUInt32LE(pos + 6);
  const metaLen = bytes.readUInt32LE(pos + 10);
  const end = pos + HEADER_SIZE + keyLen + valLen + metaLen + CRC_SIZE;
  if (end > bytes.length) return null;
  return {
    type,
    keyLen,
    valLen,
    metaLen,
    expireAt: Number(bytes.readBigInt64LE(pos + 14)),
    end,
  };
}

function validFrame(bytes: Buffer, pos: number, header: FrameHeader): boolean {
  const stored = bytes.readUInt32LE(header.end - CRC_SIZE);
  return crc32(bytes.subarray(pos + 2, header.end - CRC_SIZE)) === stored;
}

function applySet(
  entries: Map<string, string | null>,
  key: string,
  rawValue: string,
  expireAt: number,
  now: number,
): void {
  if (expireAt > 0 && expireAt <= now) {
    entries.delete(key);
    return;
  }
  try {
    entries.set(key, JSON.stringify(JSON.parse(rawValue)));
  } catch (error) {
    void error;
  }
}

function applyFrame(bytes: Buffer, pos: number, header: FrameHeader, entries: Map<string, string | null>, now: number): void {
  const keyStart = pos + HEADER_SIZE;
  const valueStart = keyStart + header.keyLen;
  const valueEnd = valueStart + header.valLen;
  if (header.type === TYPE_SET) {
    const key = bytes.toString('utf8', keyStart, valueStart);
    applySet(entries, key, bytes.toString('utf8', valueStart, valueEnd), header.expireAt, now);
    return;
  }
  if (header.type === TYPE_DEL) {
    entries.delete(bytes.toString('utf8', keyStart, valueStart));
    return;
  }
  const ops: Array<{ readonly type: number; readonly key: string; readonly value: string; readonly expireAt: number }> = [];
  if (header.valLen < 2) return;
  const count = bytes.readUInt16LE(valueStart);
  let offset = valueStart + 2;
  for (let i = 0; i < count; i++) {
    if (offset + BATCH_SUB_HEADER > valueEnd) return;
    const type = bytes[offset]!;
    if (type !== TYPE_SET && type !== TYPE_DEL) return;
    const keyLen = bytes.readUInt16LE(offset + 1);
    const valLen = bytes.readUInt32LE(offset + 3);
    const metaLen = bytes.readUInt32LE(offset + 7);
    const expireAt = Number(bytes.readBigInt64LE(offset + 11));
    offset += BATCH_SUB_HEADER;
    if (offset + keyLen + valLen + metaLen > valueEnd) return;
    const key = bytes.toString('utf8', offset, offset + keyLen);
    const value = bytes.toString('utf8', offset + keyLen, offset + keyLen + valLen);
    offset += keyLen + valLen + metaLen;
    ops.push({ type, key, value, expireAt });
  }
  for (const op of ops) {
    if (op.type === TYPE_DEL) entries.delete(op.key);
    else applySet(entries, op.key, op.value, op.expireAt, now);
  }
}

function applyFrames(bytes: Buffer, entries: Map<string, string | null>, now: number): void {
  let pos = 0;
  while (pos + HEADER_SIZE + CRC_SIZE <= bytes.length) {
    const header = readHeader(bytes, pos);
    if (header === null || !validFrame(bytes, pos, header)) {
      pos += 1;
      continue;
    }
    applyFrame(bytes, pos, header, entries, now);
    pos = header.end;
  }
}

function rollback(db: DatabaseSync): void {
  try {
    db.exec('ROLLBACK');
  } catch (error) {
    void error;
  }
}

export async function migrateLegacyMinidbStore(db: DatabaseSync, dir: string): Promise<boolean> {
  db.exec(META_TABLE_SQL);
  const marker = db.prepare('SELECT value FROM meta WHERE key = ?').get(MIGRATION_MARKER);
  if (marker !== undefined) return false;
  const snapshotPath = join(dir, LEGACY_SNAPSHOT_FILE);
  const walPath = join(dir, LEGACY_WAL_FILE);
  const hasSnapshot = existsSync(snapshotPath);
  const hasWal = existsSync(walPath);
  if (!hasSnapshot && !hasWal) return false;
  const now = Date.now();
  const entries = new Map<string, string | null>();
  if (hasSnapshot) applyFrames(await readFile(snapshotPath), entries, now);
  if (hasWal) applyFrames(await readFile(walPath), entries, now);
  db.exec('BEGIN IMMEDIATE');
  try {
    const insert = db.prepare('INSERT OR IGNORE INTO kv (key, value) VALUES (?, ?)');
    let imported = 0;
    for (const [key, value] of entries) {
      if (value === null) continue;
      imported += Number(insert.run(key, value).changes);
    }
    db.prepare(
      `INSERT INTO meta (key, value) VALUES (?, ?)
       ON CONFLICT(key) DO UPDATE SET value = excluded.value`,
    ).run(MIGRATION_MARKER, JSON.stringify({ at: now, imported }));
    db.exec('COMMIT');
    return true;
  } catch (error) {
    rollback(db);
    throw error;
  }
}
