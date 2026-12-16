import { randomUUID } from 'node:crypto';
import fsSync from 'node:fs';
import fs from 'node:fs/promises';
import { dirname } from 'node:path';

function pidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'EPERM';
  }
}

export class LockFile {
  readonly path: string;
  held = false;
  private token: string | null = null;
  private tail: Promise<void> = Promise.resolve();

  constructor(path: string) {
    this.path = path;
  }

  get heldToken(): string | undefined {
    return this.held && this.token !== null ? this.token : undefined;
  }

  private serialize<T>(operation: () => Promise<T>): Promise<T> {
    const previous = this.tail;
    let release!: () => void;
    this.tail = new Promise<void>((resolve) => {
      release = resolve;
    });
    return previous.then(operation).finally(release);
  }

  acquire(): Promise<boolean> {
    return this.serialize(() => this.acquireOnce());
  }

  private async acquireOnce(): Promise<boolean> {
    if (this.held) return true;
    this.token = `${process.pid}:${randomUUID()}`;
    await fs.mkdir(dirname(this.path), { recursive: true });
    for (let attempt = 0; attempt < 2; attempt += 1) {
      try {
        await fs.writeFile(
          this.path,
          JSON.stringify({ pid: process.pid, ts: Date.now(), token: this.token }),
          { flag: 'wx' },
        );
        this.held = true;
        return true;
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error;
      }
      if (!(await this.removeStale())) return false;
    }
    return false;
  }

  private async removeStale(): Promise<boolean> {
    try {
      const raw = await fs.readFile(this.path, 'utf8');
      const parsed = JSON.parse(raw) as { readonly pid?: unknown };
      if (typeof parsed.pid === 'number') {
        if (parsed.pid === process.pid || pidAlive(parsed.pid)) return false;
      }
    } catch {
      return false;
    }
    try {
      await fs.unlink(this.path);
      return true;
    } catch {
      return false;
    }
  }

  release(): Promise<void> {
    return this.serialize(async () => {
      if (!this.held) return;
      try {
        const raw = await fs.readFile(this.path, 'utf8');
        const parsed = JSON.parse(raw) as { readonly token?: unknown };
        if (parsed.token === this.token) await fs.unlink(this.path);
      } catch {
        return;
      } finally {
        this.held = false;
        this.token = null;
      }
    });
  }

  releaseSync(): void {
    if (!this.held) return;
    try {
      const raw = fsSync.readFileSync(this.path, 'utf8');
      const parsed = JSON.parse(raw) as { readonly token?: unknown };
      if (parsed.token === this.token) fsSync.unlinkSync(this.path);
    } catch {
      return;
    } finally {
      this.held = false;
      this.token = null;
    }
  }
}
