import { expect, test } from 'bun:test';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

import { LockFile } from '#/_base/lockfile/lockfile';

function tmpDir() {
  return fs.mkdtemp(path.join(os.tmpdir(), 'lockfile-'));
}

test(
  'two same-process contenders over a stale corpse: exactly one wins, zero double-wins',
  { timeout: 120_000 },
  async () => {
    const dir = await tmpDir();
    try {
      const lockPath = path.join(dir, 'db.lock');
      for (let i = 0; i < 100; i++) {
        await fs.writeFile(lockPath, JSON.stringify({ pid: 999999, ts: Date.now() }));
        const a = new LockFile(lockPath);
        const b = new LockFile(lockPath);
        const wins = await Promise.all([a.acquire(), b.acquire()]);
        expect(wins.filter(Boolean).length, `iteration ${i}: exactly one winner`).toBe(1);
        await a.release();
        await b.release();
        expect(
          await fs.stat(lockPath).then(
            () => true,
            () => false,
          ),
          `iteration ${i}: lock released`,
        ).toBe(false);
      }
    } finally {
      await fs.rm(dir, { recursive: true, force: true });
    }
  },
);

test(
  'a racing renew() never re-publishes a released lock (100 iterations)',
  { timeout: 60_000 },
  async () => {
    const dir = await tmpDir();
    try {
      for (let i = 0; i < 100; i++) {
        const lockPath = path.join(dir, `db-${i}.lock`);
        const lock = new LockFile(lockPath);
        expect(await lock.acquire()).toBe(true);
        await Promise.all([lock.renew(), lock.release()]);
        expect(lock.held).toBe(false);
        expect(
          await fs.stat(lockPath).then(
            () => true,
            () => false,
          ),
          `iteration ${i}: no ghost lock`,
        ).toBe(false);
      }
    } finally {
      await fs.rm(dir, { recursive: true, force: true });
    }
  },
);

test('renew() keeps the owner token, so release() still recognizes the lock', async () => {
  const dir = await tmpDir();
  try {
    const lockPath = path.join(dir, 'db.lock');
    const lock = new LockFile(lockPath);
    expect(await lock.acquire()).toBe(true);
    const before = JSON.parse(await fs.readFile(lockPath, 'utf8')) as { token?: string };
    await lock.renew();
    const after = JSON.parse(await fs.readFile(lockPath, 'utf8')) as { token?: string };
    expect(after.token, 'renew preserves the owner token').toBe(before.token);
    await lock.release();
    expect(
      await fs.stat(lockPath).then(
        () => true,
        () => false,
      ),
    ).toBe(false);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

test('acquire() on an already-held lock is an idempotent true and does not re-mint the token', async () => {
  const dir = await tmpDir();
  try {
    const lockPath = path.join(dir, 'db.lock');
    const lock = new LockFile(lockPath);
    expect(await lock.acquire()).toBe(true);
    const before = JSON.parse(await fs.readFile(lockPath, 'utf8')) as { token?: string };
    expect(await lock.acquire(), 're-entrant acquire reports the held lock').toBe(true);
    const after = JSON.parse(await fs.readFile(lockPath, 'utf8')) as { token?: string };
    expect(after.token, 'token is not re-minted').toBe(before.token);
    await lock.release();
    expect(
      await fs.stat(lockPath).then(
        () => true,
        () => false,
      ),
    ).toBe(false);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

test('a legacy tokenless lock file is respected while alive and taken over when dead', async () => {
  const dir = await tmpDir();
  try {
    const livePath = path.join(dir, 'live.lock');
    const legacyLive = JSON.stringify({ pid: process.pid, ts: Date.now() });
    await fs.writeFile(livePath, legacyLive);
    const contender = new LockFile(livePath);
    expect(await contender.acquire()).toBe(false);
    expect(await fs.readFile(livePath, 'utf8'), 'live legacy lock untouched').toBe(legacyLive);

    const deadPath = path.join(dir, 'dead.lock');
    await fs.writeFile(deadPath, JSON.stringify({ pid: 999999, ts: Date.now() }));
    const taker = new LockFile(deadPath);
    expect(await taker.acquire()).toBe(true);
    const taken = JSON.parse(await fs.readFile(deadPath, 'utf8')) as {
      pid: number;
      token?: string;
    };
    expect(taken.pid).toBe(process.pid);
    expect(typeof taken.token).toBe('string');
    expect(String(taken.token).startsWith(`${process.pid}:`)).toBe(true);
    await taker.release();
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
});
