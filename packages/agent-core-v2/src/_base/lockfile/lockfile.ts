import { randomUUID } from 'node:crypto';
import fsSync from 'node:fs';
import fs from 'node:fs/promises';
import path from 'node:path';

import { renameReplace } from './renameReplace';
import { createSerializer } from './serialize';

export class LockError extends Error {
  readonly code = 'ELOCKED';
  constructor(message: string) {
    super(message);
    this.name = 'LockError';
  }
}

function pidAlive(pid: unknown): boolean {
  if (!pid || typeof pid !== 'number') return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'EPERM';
  }
}

const HELD = new Set<LockFile>();
let sidecarSeq = 0;
const nextSidecarSeq = (): number => ++sidecarSeq;
let exitHooked = false;

async function tryUnlink(targetPath: string): Promise<void> {
  try {
    await fs.unlink(targetPath);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return;
    void error;
  }
}
const TAKEOVER_SETTLE_BASE_MS = 60;
const TAKEOVER_SETTLE_MAX_MS = 2_000;

const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

function hookExit(): void {
  if (exitHooked) return;
  exitHooked = true;
  process.on('beforeExit', () => {
    for (const lock of HELD) lock.releaseSync();
  });
}

export class LockFile {
  readonly path: string;
  held = false;
  private token: string | null = null;

  get heldToken(): string | undefined {
    return this.held && this.token !== null ? this.token : undefined;
  }

  private readonly serialized = createSerializer();

  constructor(path: string) {
    this.path = path;
  }

  private payload(): string {
    return JSON.stringify({ pid: process.pid, ts: Date.now(), token: this.token });
  }

  acquire(): Promise<boolean> {
    return this.serialized(() => this.acquireOnce());
  }

  private async acquireOnce(): Promise<boolean> {
    if (this.held) return true;
    this.token = `${process.pid}:${randomUUID()}`;
    const watch = `${this.path}.watch-${process.pid}-${nextSidecarSeq()}`;
    await fs.writeFile(watch, this.payload());
    try {
      await this.reapDeadWatches();

      if (await this.tryCreate()) return true;

      const seen = await this.inspect();
      if (seen === null || seen.alive) return false;

      const bid = `${this.path}.bid-${process.pid}-${nextSidecarSeq()}`;
      const attemptStart = Date.now();
      try {
        await fs.writeFile(bid, this.payload());
        for (let attempt = 0; ; attempt++) {
          const gate = await this.inspect();
          if (gate === null || gate.alive || gate.mine) {
            await tryUnlink(bid);
            return false;
          }
          try {
            await fs.rename(bid, this.path);
            break;
          } catch (error) {
            const code = (error as NodeJS.ErrnoException).code;
            const epermRetryable = code === 'EPERM' && process.platform === 'win32' && attempt < 50;
            if (!epermRetryable) {
              await tryUnlink(bid);
              if (code === 'EEXIST' || code === 'EPERM') return false;
              throw error;
            }
            await sleep(20 + Math.floor(Math.random() * 30));
          }
        }
      } catch (error) {
        await tryUnlink(bid);
        throw error;
      }

      const elapsedMs = Date.now() - attemptStart;
      let settleMs = Math.min(
        TAKEOVER_SETTLE_MAX_MS,
        Math.max(TAKEOVER_SETTLE_BASE_MS, elapsedMs * 4),
      );
      for (;;) {
        await sleep(settleMs);
        const cur = await this.inspect();
        if (cur === null || !cur.mine) return false;
        if (await this.hasLiveForeignWatch(path.basename(watch))) {
          settleMs = Math.min(TAKEOVER_SETTLE_MAX_MS, settleMs * 2);
          continue;
        }
        const verify = await this.inspect();
        if (verify === null || !verify.mine) return false;
        break;
      }
      this.markHeld();
      return true;
    } finally {
      await tryUnlink(watch);
    }
  }

  private async reapDeadWatches(): Promise<void> {
    const dir = path.dirname(this.path);
    const prefix = `${path.basename(this.path)}.watch-`;
    for (const f of await fs.readdir(dir).catch(() => [] as string[])) {
      if (!f.startsWith(prefix)) continue;
      const pid = Number(f.slice(prefix.length).split('-')[0]);
      if (Number.isInteger(pid) && pid !== process.pid && !pidAlive(pid)) {
        await tryUnlink(path.join(dir, f));
      }
    }
  }

  private async hasLiveForeignWatch(ownWatch: string): Promise<boolean> {
    const dir = path.dirname(this.path);
    const prefix = `${path.basename(this.path)}.watch-`;
    for (const f of await fs.readdir(dir).catch(() => [] as string[])) {
      if (!f.startsWith(prefix) || f === ownWatch) continue;
      const pid = Number(f.slice(prefix.length).split('-')[0]);
      if (!Number.isInteger(pid)) continue;
      let token: string | undefined;
      try {
        token = (JSON.parse(await fs.readFile(path.join(dir, f), 'utf8')) as { token?: string })
          .token;
      } catch {
        return true;
      }
      if (token !== undefined ? token === this.token : pid === process.pid) continue;
      if (pidAlive(pid)) return true;
      await tryUnlink(path.join(dir, f));
    }
    return false;
  }

  private async tryCreate(): Promise<boolean> {
    const tmp = `${this.path}.tmp-${process.pid}-${nextSidecarSeq()}`;
    try {
      await fs.writeFile(tmp, this.payload());
      await fs.link(tmp, this.path);
      this.markHeld();
      return true;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error;
      return false;
    } finally {
      await tryUnlink(tmp);
    }
  }

  private async inspect(): Promise<{ ino: number | bigint; alive: boolean; mine: boolean } | null> {
    let raw: string;
    let st: { ino: number | bigint };
    try {
      [raw, st] = await Promise.all([fs.readFile(this.path, 'utf8'), fs.stat(this.path)]);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return null;
      throw error;
    }
    let pid: number | undefined;
    let token: string | undefined;
    try {
      const parsed = JSON.parse(raw) as { pid?: number; token?: string };
      pid = parsed.pid;
      token = parsed.token;
    } catch {
      pid = undefined;
    }
    return { ino: st.ino, alive: pidAlive(pid), mine: this.token !== null && token === this.token };
  }

  private inspectSync(): { ino: number | bigint; alive: boolean; mine: boolean } | null {
    let raw: string;
    let st: { ino: number | bigint };
    try {
      raw = fsSync.readFileSync(this.path, 'utf8');
      st = fsSync.statSync(this.path);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return null;
      throw error;
    }
    let pid: number | undefined;
    let token: string | undefined;
    try {
      const parsed = JSON.parse(raw) as { pid?: number; token?: string };
      pid = parsed.pid;
      token = parsed.token;
    } catch {
      pid = undefined;
    }
    return { ino: st.ino, alive: pidAlive(pid), mine: this.token !== null && token === this.token };
  }

  renew(): Promise<void> {
    return this.serialized(async () => {
      if (!this.held) return;
      const payload = this.payload();
      const stat = await fs.stat(this.path).catch(() => null);
      if (stat !== null && stat.size === Buffer.byteLength(payload, 'utf8')) {
        const handle = await fs.open(this.path, 'r+');
        try {
          await handle.write(payload, 0, 'utf8');
        } finally {
          await handle.close();
        }
        return;
      }
      const tmp = `${this.path}.tmp-${process.pid}-${nextSidecarSeq()}`;
      await fs.writeFile(tmp, payload);
      await renameReplace(tmp, this.path, { retries: 20 });
    });
  }

  private markHeld(): void {
    this.held = true;
    HELD.add(this);
    hookExit();
  }

  release(): Promise<void> {
    return this.serialized(async () => {
      if (!this.held) return;
      const cur = await this.inspect();
      if (cur?.mine) await tryUnlink(this.path);
      this.held = false;
      HELD.delete(this);
    });
  }

  releaseSync(): void {
    if (!this.held) return;
    try {
      const cur = this.inspectSync();
      if (cur?.mine) fsSync.unlinkSync(this.path);
    } catch {
      this.held = false;
      HELD.delete(this);
      return;
    }
    this.held = false;
    HELD.delete(this);
  }
}
