import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { chmod, mkdir, mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { type Readable } from 'node:stream';

import { DisposableStore } from '#/_base/di/lifecycle';
import { createServices, type TestInstantiationService } from '#/_base/di/test';
import { HostProcessService } from '#/os/backends/node-local/hostProcessService';
import { nativeOwnedSpawn, NATIVE_PROCESS_OWNER_ENV } from '#/os/backends/node-local/nativeProcessOwnership';
import {
  HostProcessError,
  HostProcessErrorCode,
  IHostProcessService,
} from '#/os/interface/hostProcess';
import type { IHostTimerHandle, IHostTimers } from '#/os/interface/hostTimers';
import { expectRejection } from '#test/helpers/assertions';
import { waitForAssertion } from '#test/helpers/waitFor';

interface FakeTimerHandle extends IHostTimerHandle {
  readonly id: number;
}

interface FakeTimers extends IHostTimers {
  advance(byMs: number): void;
  readonly pending: number;
}

function createFakeTimers(): FakeTimers {
  let nowMs = 0;
  let nextId = 1;
  const scheduled: Array<{
    readonly id: number;
    readonly due: number;
    readonly callback: () => void;
    cancelled: boolean;
  }> = [];

  const schedule = (callback: () => void, timeoutMs: number): FakeTimerHandle => {
    const timer = { id: nextId, due: nowMs + timeoutMs, callback, cancelled: false };
    nextId += 1;
    scheduled.push(timer);
    return { id: timer.id, unref: () => {} };
  };

  return {
    _serviceBrand: undefined,
    setClampedTimeout: (callback, timeoutMs) => schedule(callback, timeoutMs),
    setTimeout: (callback, timeoutMs) => schedule(callback, timeoutMs),
    clearTimeout: (handle) => {
      const id = (handle as FakeTimerHandle).id;
      const timer = scheduled.find((candidate) => candidate.id === id);
      if (timer !== undefined) timer.cancelled = true;
    },
    advance: (byMs) => {
      const limit = nowMs + byMs;
      for (;;) {
        const next = scheduled
          .filter((timer) => !timer.cancelled && timer.due <= limit)
          .toSorted((a, b) => a.due - b.due || a.id - b.id)[0];
        if (next === undefined) break;
        next.cancelled = true;
        nowMs = next.due;
        next.callback();
      }
      nowMs = limit;
    },
    get pending() {
      return scheduled.filter((timer) => !timer.cancelled).length;
    },
  };
}

async function flushAsyncWork(): Promise<void> {
  for (let i = 0; i < 4; i += 1) {
    await Promise.resolve();
    await new Promise<void>((resolve) => {
      setImmediate(resolve);
    });
  }
}

async function collect(stream: Readable): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of stream) {
    chunks.push(chunk as Buffer);
  }
  return Buffer.concat(chunks).toString('utf8');
}

async function waitForBufferedBytes(stream: Readable, minBytes: number): Promise<void> {
  const deadline = Date.now() + 10_000;
  while (stream.readableLength < minBytes) {
    if (Date.now() >= deadline) return;
    await new Promise((resolve) => {
      setTimeout(resolve, 10);
    });
  }
}

function raceWithDeadline<T>(work: Promise<T>, timeoutMs: number, onTimeout: T): Promise<T> {
  return Promise.race([
    work,
    new Promise<T>((resolve) => {
      setTimeout(() => {
        resolve(onTimeout);
      }, timeoutMs);
    }),
  ]);
}

describe('native detached process ownership', () => {
  it('wraps Unix detached commands with the authenticated original host and preserves argv', () => {
    const executable = process.platform === 'win32' ? 'D:\\native\\host.exe' : '/native/host';
    const env = { [NATIVE_PROCESS_OWNER_ENV]: JSON.stringify({ protocol: 1, executable, address: '127.0.0.1:43210', token: 'a'.repeat(64) }) };
    expect(nativeOwnedSpawn(['sh', '-c', 'printf "%s" "quoted value"'], true, env, 'linux')).toEqual({ cmd: [executable, '--native-owned-process', '--', 'sh', '-c', 'printf "%s" "quoted value"'], detached: true });
    expect(nativeOwnedSpawn(['sh'], false, env, 'linux')).toEqual({ cmd: ['sh'], detached: false });
    expect(nativeOwnedSpawn(['cmd.exe'], true, env, 'win32')).toEqual({ cmd: ['cmd.exe'], detached: true });
    expect(nativeOwnedSpawn(['sh'], true, {}, 'linux')).toEqual({ cmd: ['sh'], detached: true });
  });
  it('rejects malformed owner credentials before spawning a command', () => {
    for (const value of ['{}', 'null', 'broken', JSON.stringify({ protocol: 1, executable: process.execPath, address: '192.0.2.1:4000', token: 'a'.repeat(64) })]) {
      expect(() => nativeOwnedSpawn(['sh'], true, { [NATIVE_PROCESS_OWNER_ENV]: value }, 'linux')).toThrow();
    }
  });
});

describe('HostProcessService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.define(IHostProcessService, HostProcessService);
      },
    });
  });

  afterEach(() => {
    disposables.dispose();
  });

  it('terminates a process that outlives its timeout', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)'], {
      timeout: 200,
    });
    const code = await proc.wait();
    expect(code).not.toBe(0);
  });

  it.skipIf(process.platform === 'win32')(
    'force-kills the whole process group synchronously, including children that ignore SIGTERM',
    async () => {
      const svc = ix.get(IHostProcessService);
      const grandchild = "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)";
      const proc = await svc.spawn('node', [
        '-e',
        `const child = require('node:child_process').spawn(process.execPath, ['-e', ${JSON.stringify(grandchild)}], { stdio: 'ignore' }); console.log(child.pid); process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)`,
      ]);
      let firstLine = '';
      for await (const chunk of proc.stdout) {
        firstLine += String(chunk);
        if (firstLine.includes('\n')) break;
      }
      const grandchildPid = Number(firstLine.trim());
      expect(grandchildPid).toBeGreaterThan(0);
      const isAlive = (pid: number): boolean => {
        try {
          process.kill(pid, 0);
          return true;
        } catch {
          return false;
        }
      };
      expect(isAlive(grandchildPid)).toBe(true);

      proc.forceKillSync?.();

      expect(await proc.wait()).not.toBe(0);
      await waitForAssertion(
        () => {
          expect(isAlive(grandchildPid)).toBe(false);
        },
        { timeout: 5_000 },
      );
      proc.forceKillSync?.();
      await proc.dispose();
    },
  );

  it('spawns a process and captures stdout + exit code', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, ['-e', 'process.stdout.write("ok")']);
    const out = await collect(proc.stdout);
    expect(out).toBe('ok');
    expect(await proc.wait()).toBe(0);
    expect(proc.exitCode).toBe(0);
  });

  it('passes env overrides to the child', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(
      process.execPath,
      ['-e', 'process.stdout.write(process.env.FOO ?? "")'],
      {
        env: { FOO: 'bar' },
      },
    );
    const out = await collect(proc.stdout);
    expect(out).toBe('bar');
    expect(await proc.wait()).toBe(0);
  });

  it('throws a coded error when the command does not exist', async () => {
    const svc = ix.get(IHostProcessService);
    await expectRejection(svc.spawn('definitely-not-a-real-command-42'), (err: unknown) => {
      expect(err).toBeInstanceOf(HostProcessError);
      const error = err as HostProcessError;
      expect(error.code).toBe(HostProcessErrorCode.SpawnFailed);
      expect(error.code).toBe('os.process.spawn_failed');
      expect(error.details).toMatchObject({
        command: 'definitely-not-a-real-command-42',
        errno: 'ENOENT',
      });
      expect(error.cause).toBeInstanceOf(Error);
      return true;
    });
  });

  it('terminates a running process with kill()', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)']);
    expect(proc.pid).toBeGreaterThan(0);
    await proc.kill('SIGTERM');
    const code = await proc.wait();
    expect(code).not.toBe(0);
  });

  it('reports the process group as alive only while the process runs', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)']);
    try {
      expect(proc.isProcessGroupAlive?.()).toBe(true);
      await proc.kill('SIGKILL');
      await proc.wait();
      expect(proc.isProcessGroupAlive?.()).toBe(false);
    } finally {
      await proc.kill('SIGKILL');
      await proc.dispose();
    }
  });

  it.skipIf(process.platform === 'win32')(
    'still reaches the processes its group left behind after it exits',
    async () => {
      const svc = ix.get(IHostProcessService);
      const proc = await svc.spawn(process.execPath, [
        '-e',
        "require('node:child_process').spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)'], { stdio: 'ignore' }).unref()",
      ]);
      try {
        expect(await proc.wait()).toBe(0);
        expect(proc.isProcessGroupAlive?.()).toBe(true);
        await proc.kill('SIGKILL');
        await waitForAssertion(
          () => {
            expect(proc.isProcessGroupAlive?.()).toBe(false);
          },
          { timeout: 5_000 },
        );
      } finally {
        await proc.kill('SIGKILL');
        await proc.dispose();
      }
    },
  );

  it('terminates a process that outlives its timeout', async () => {
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)'], {
      timeout: 200,
    });
    const code = await proc.wait();
    expect(code).not.toBe(0);
  });

  it('keeps streaming stdout after backpressure pauses the source', async () => {
    const total = 4 * 1024 * 1024;
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(process.execPath, [
      '-e',
      `process.stdout.write(Buffer.alloc(${total}, 65))`,
    ]);
    try {
      await waitForBufferedBytes(proc.stdout, 128 * 1024);
      expect(proc.stdout.readableLength).toBeGreaterThanOrEqual(128 * 1024);
      const drained = (async () => {
        let bytes = 0;
        for await (const chunk of proc.stdout) {
          bytes += (chunk as Buffer).length;
        }
        return bytes;
      })();
      const bytes = await raceWithDeadline(drained, 10_000, -1);
      expect(bytes).toBe(total);
    } finally {
      await proc.kill('SIGKILL').catch(() => {});
      await proc.dispose();
    }
  }, 30_000);

  it('redirects child stdout and stderr directly to outputFile without parent pipes', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'host-proc-out-'));
    try {
      const outputFile = join(dir, 'tasks', 'bash-test0000', 'output.log');
      const probe =
        'const fs=require("node:fs");console.log("out");console.error("err");console.log(JSON.stringify({file:fs.fstatSync(1).isFile(),fifo:Boolean(fs.fstatSync(1).isFIFO?.())}))';
      const proc = await ix.get(IHostProcessService).spawn(process.execPath, ['-e', probe], {
        outputFile,
      });
      expect(proc.outputFile).toBe(outputFile);
      expect(await collect(proc.stdout)).toBe('');
      expect(await proc.wait()).toBe(0);
      await proc.dispose();

      const content = await readFile(outputFile, 'utf8');
      expect(content).toContain('out\n');
      expect(content).toContain('err\n');
      expect(content).toContain('{"file":true,"fifo":false}');
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it.skipIf(process.platform === 'win32')(
    'sets restrictive permissions on outputFile and its parent directories',
    async () => {
      const dir = await mkdtemp(join(tmpdir(), 'host-proc-mode-'));
      try {
        const outputFile = join(dir, 'tasks', 'bash-mode0000', 'output.log');
        const proc = await ix.get(IHostProcessService).spawn(process.execPath, ['-e', ''], {
          outputFile,
        });
        proc.stdin.end();
        await proc.wait();
        await proc.dispose();

        expect((await stat(outputFile)).mode & 0o777).toBe(0o600);
        expect((await stat(join(dir, 'tasks'))).mode & 0o777).toBe(0o700);
      } finally {
        await rm(dir, { recursive: true, force: true });
      }
    },
  );

  it.skipIf(process.platform === 'win32')(
    'does not chmod existing ancestor directories of outputFile',
    async () => {
      const dir = await mkdtemp(join(tmpdir(), 'host-proc-anc-'));
      const parent = join(dir, 'shared');
      await mkdir(parent, { mode: 0o755 });
      await chmod(parent, 0o755);
      try {
        const outputFile = join(parent, 'nested', 'output.log');
        const proc = await ix.get(IHostProcessService).spawn(process.execPath, ['-e', ''], {
          outputFile,
        });
        proc.stdin.end();
        await proc.wait();
        await proc.dispose();
        expect((await stat(parent)).mode & 0o777).toBe(0o755);
        expect((await stat(join(parent, 'nested'))).mode & 0o777).toBe(0o700);
      } finally {
        await chmod(parent, 0o700).catch(() => {});
        await rm(dir, { recursive: true, force: true });
      }
    },
  );

  it.skipIf(process.platform === 'win32')(
    'rejects a missing command with outputFile without an unhandled rejection',
    async () => {
      const dir = await mkdtemp(join(tmpdir(), 'host-proc-enoent-'));
      const unhandled: unknown[] = [];
      const onUnhandled = (reason: unknown): void => {
        unhandled.push(reason);
      };
      process.on('unhandledRejection', onUnhandled);
      try {
        const outputFile = join(dir, 'tasks', 'bash-enoent00', 'output.log');
        await expectRejection(
          ix
            .get(IHostProcessService)
            .spawn('definitely-not-a-real-command-outputfile-42', [], { outputFile }),
          (err: unknown) => {
            expect(err).toBeInstanceOf(HostProcessError);
            expect((err as HostProcessError).code).toBe(HostProcessErrorCode.SpawnFailed);
            return true;
          },
        );
        expect(unhandled).toEqual([]);
      } finally {
        process.off('unhandledRejection', onUnhandled);
        await rm(dir, { recursive: true, force: true });
      }
    },
  );

  it('keeps a detached background writer alive without SIGPIPE after the parent disposes the process handle', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'host-proc-detach-'));
    try {
      const outputFile = join(dir, 'output.log');
      const doneFile = join(dir, 'done');
      const script = `setTimeout(() => { process.stdout.write("after-parent-dispose\\n"); require("node:fs").writeFileSync(${JSON.stringify(doneFile)}, "ok"); process.exit(0); }, 150)`;
      const proc = await ix.get(IHostProcessService).spawn(process.execPath, ['-e', script], {
        outputFile,
      });
      proc.stdin.end();
      await proc.dispose();
      await waitForAssertion(
        async () => {
          expect(await readFile(doneFile, 'utf8').catch(() => '')).toBe('ok');
        },
        { timeout: 5_000 },
      );
      expect(await readFile(outputFile, 'utf8')).toBe('after-parent-dispose\n');
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe.skipIf(process.platform !== 'win32')('HostProcessService (Windows)', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let tempDir: string;

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.define(IHostProcessService, HostProcessService);
      },
    });
    tempDir = mkdtempSync(join(tmpdir(), 'kimi-hostproc-'));
  });

  afterEach(() => {
    disposables.dispose();
    rmSync(tempDir, { recursive: true, force: true });
  });

  it('runs extensionless .cmd shims found via PATHEXT through cmd.exe', async () => {
    writeFileSync(join(tempDir, 'fakecmd.cmd'), '@echo fake-ok\r\n');
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn('fakecmd', [], {
      env: { PATH: `${tempDir};${process.env['PATH'] ?? ''}` },
    });
    const out = await collect(proc.stdout);
    expect(out.trim()).toBe('fake-ok');
    expect(await proc.wait()).toBe(0);
  });

  it('preserves argument boundaries through the cmd.exe wrapper', async () => {
    writeFileSync(join(tempDir, 'argcmd.cmd'), '@echo off\r\necho [%1][%2]\r\n');
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn('argcmd', ['hello world', 'x"y'], {
      env: { PATH: `${tempDir};${process.env['PATH'] ?? ''}` },
    });
    const out = await collect(proc.stdout);
    expect(out).toContain('["hello world"]');
    expect(out).toContain('["x""y"]');
    expect(await proc.wait()).toBe(0);
  });

  it('preserves a trailing backslash inside a quoted argument', async () => {
    writeFileSync(join(tempDir, 'argcmd.cmd'), '@echo off\r\necho [%1][%2]\r\n');
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn('argcmd', ['C:\\Program Files\\', 'plain'], {
      env: { PATH: `${tempDir};${process.env['PATH'] ?? ''}` },
    });
    const out = await collect(proc.stdout);
    expect(out).toContain('["C:\\Program Files\\\\"]');
    expect(await proc.wait()).toBe(0);
  });

  it('preserves a quote followed by a trailing backslash', async () => {
    writeFileSync(join(tempDir, 'argcmd.cmd'), '@echo off\r\necho [%1][%2]\r\n');
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn('argcmd', ['a"b\\', 'plain'], {
      env: { PATH: `${tempDir};${process.env['PATH'] ?? ''}` },
    });
    const out = await collect(proc.stdout);
    expect(out).toContain('["a""b\\\\"]');
    expect(await proc.wait()).toBe(0);
  });

  it('runs an explicitly named .cmd file through cmd.exe', async () => {
    writeFileSync(join(tempDir, 'explicit.cmd'), '@echo explicit-ok\r\n');
    const svc = ix.get(IHostProcessService);
    const proc = await svc.spawn(join(tempDir, 'explicit.cmd'), []);
    const out = await collect(proc.stdout);
    expect(out.trim()).toBe('explicit-ok');
    expect(await proc.wait()).toBe(0);
  });
});

describe.skipIf(process.platform !== 'win32')('HostProcessService on Windows', () => {
  let savedPlatform: string;
  let spawnedCommands: string[];
  let taskkills: Array<{ kill: ReturnType<typeof mock>; unref: ReturnType<typeof mock> }>;

  let spawnSpy: ReturnType<typeof spyOn> | undefined;
  let resolveExit: ((code: number) => void) | undefined;

  beforeEach(() => {
    savedPlatform = process.platform;
    Object.defineProperty(process, 'platform', { value: 'win32' });
    spawnedCommands = [];
    taskkills = [];
    resolveExit = undefined;
    spawnSpy = spyOn(Bun, 'spawn').mockImplementation(((options: { cmd: readonly string[] }) => {
      const [command, ...args] = options.cmd;
      spawnedCommands.push([command, ...args].join(' '));
      const killed = mock(() => true);
      const unref = mock();
      const fake = {
        pid: 4242,
        stdin: { write: mock(), flush: mock(), end: mock() },
        stdout: new ReadableStream<Uint8Array>({
          start(controller) {
            controller.close();
          },
        }),
        stderr: new ReadableStream<Uint8Array>({
          start(controller) {
            controller.close();
          },
        }),
        exited: new Promise<number>((resolve) => {
          resolveExit = resolve;
        }),
        signalCode: null,
        kill: killed,
        unref,
      };
      if (command === 'taskkill') taskkills.push({ kill: killed, unref });
      return fake;
    }) as never);
  });

  afterEach(() => {
    spawnSpy?.mockRestore();
    spawnSpy = undefined;
    Object.defineProperty(process, 'platform', { value: savedPlatform });
  });

  it('starts absolute .exe and .EXE binaries with direct native spawn without cmd.exe wrapping', async () => {
    const { HostProcessService: WindowsHostProcessService } =
      await import('#/os/backends/node-local/hostProcessService');
    const svc = new WindowsHostProcessService(createFakeTimers());
    for (const exePath of [process.execPath, process.execPath.toUpperCase()]) {
      const proc = await svc.spawn(exePath, ['-e', '0'], { shell: undefined });
      expect(spawnedCommands).toContain(`${exePath} -e 0`);
      expect(
        spawnedCommands.some(
          (c) =>
            c.startsWith('ComSpec') ||
            c.toLowerCase().startsWith('c:\\windows\\system32\\cmd.exe /d /s /c'),
        ),
      ).toBe(false);
      resolveExit?.(0);
      expect(await proc.wait()).toBe(0);
    }
  });

  it('stops waiting for a taskkill that never exits and terminates it', async () => {
    const { HostProcessService: WindowsHostProcessService } =
      await import('#/os/backends/node-local/hostProcessService');
    const timers = createFakeTimers();
    const proc = await new WindowsHostProcessService(timers).spawn(process.execPath, [
      '-e',
      'setTimeout(() => {}, 30000)',
    ]);
    let killed = false;
    const kill = proc.kill('SIGTERM').then(() => {
      killed = true;
    });

    await flushAsyncWork();
    expect(timers.pending).toBe(1);
    timers.advance(5_000);
    await flushAsyncWork();

    expect(spawnedCommands).toContain('taskkill /T /F /PID 4242');
    expect(killed).toBe(true);
    expect(taskkills).toHaveLength(1);
    expect(taskkills[0]?.kill).toHaveBeenCalled();
    expect(taskkills[0]?.unref).toHaveBeenCalled();
    await kill;
  });

  it('force-kills the process tree with a bounded synchronous taskkill until the process exits', async () => {
    const syncSpawns: Array<{
      cmd: readonly string[];
      stdin?: string;
      stdout?: string;
      stderr?: string;
      windowsHide?: boolean;
      timeout?: number;
    }> = [];
    const spawnSyncSpy = spyOn(Bun, 'spawnSync').mockImplementation(((options: {
      cmd: readonly string[];
      stdin?: string;
      stdout?: string;
      stderr?: string;
      windowsHide?: boolean;
      timeout?: number;
    }) => {
      syncSpawns.push(options);
      return { exitCode: 0 };
    }) as never);
    try {
      const { HostProcessService: WindowsHostProcessService } =
        await import('#/os/backends/node-local/hostProcessService');
      const proc = await new WindowsHostProcessService().spawn(process.execPath, [
        '-e',
        'setTimeout(() => {}, 30000)',
      ]);

      proc.forceKillSync?.();

      expect(syncSpawns).toEqual([
        {
          cmd: ['taskkill', '/T', '/F', '/PID', '4242'],
          stdin: 'ignore',
          stdout: 'ignore',
          stderr: 'ignore',
          windowsHide: true,
          timeout: 5_000,
        },
      ]);
      resolveExit?.(1);
      expect(await proc.wait()).toBe(1);
      proc.forceKillSync?.();
      expect(syncSpawns).toHaveLength(1);
    } finally {
      spawnSyncSpy.mockRestore();
    }
  });
});
