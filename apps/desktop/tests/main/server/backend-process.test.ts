import { EventEmitter } from 'node:events';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  spawn: vi.fn(),
  spawnSync: vi.fn<(command: string, args?: readonly string[], options?: unknown) => { status: number | null; stdout?: string }>(),
  setDesktopTrackImpl: vi.fn(),
  exitActiveChild: undefined as (() => void) | undefined,
}));

vi.mock('electron', () => ({
  app: { isPackaged: false, getAppPath: () => '/app', getVersion: () => '1.2.3' },
}));
vi.mock('node:child_process', () => ({ spawn: mocks.spawn, spawnSync: mocks.spawnSync, execFile: vi.fn<() => unknown>() }));
vi.mock('node:fs', async (importOriginal) => ({
  ...(await importOriginal<typeof import('node:fs')>()),
  existsSync: () => true,
}));
vi.mock('../../../src/main/diagnostics/log', () => ({
  log: { info: vi.fn(), warn: vi.fn(), error: vi.fn() },
}));
vi.mock('../../../src/main/diagnostics/track', () => ({
  setDesktopTrackImpl: mocks.setDesktopTrackImpl,
}));
vi.mock('../../../src/main/server/server-auth', () => ({ desktopServerSecret: () => 'launch-secret' }));

import { startDesktopBackendProcess } from '../../../src/main/server/backend-process';

class FakeChild extends EventEmitter {
  stdout = Object.assign(new EventEmitter(), { setEncoding: vi.fn() });
  stderr = Object.assign(new EventEmitter(), { setEncoding: vi.fn() });
  pid: number | undefined = 4242;
  constructor(private readonly exitOnSignals: readonly string[] = ['SIGTERM', 'SIGKILL']) {
    super();
  }
  kill = vi.fn((signal: string): boolean => {
    if (this.exitOnSignals.includes(signal)) process.nextTick(() => this.emit('exit', null, signal));
    return true;
  });
  exit(code: number | null = null, signal: NodeJS.Signals | null = 'SIGKILL'): void {
    this.emit('exit', code, signal);
  }
}

function spawnFakeChild(exitOnSignals?: readonly string[]): FakeChild {
  const child = new FakeChild(exitOnSignals);
  mocks.spawn.mockReturnValue(child);
  mocks.exitActiveChild = () => {
    child.exit();
  };
  return child;
}

function emitReady(child: FakeChild): void {
  child.stdout.emit('data', `${JSON.stringify({ type: 'ready', origin: 'http://127.0.0.1:1234', port: 1234 })}\n`);
}

function stopEvidence(child: FakeChild): string {
  if (process.platform === 'win32') {
    const taskkill = mocks.spawnSync.mock.calls.find((call) => call[0] === 'taskkill');
    return taskkill === undefined ? 'none' : `${taskkill[0]} ${(taskkill[1] as readonly string[]).join(' ')}`;
  }
  return `signal ${String(child.kill.mock.calls[0]?.[0])}`;
}

function expectedStopEvidence(): string {
  if (process.platform === 'win32') return 'taskkill /T /F /PID 4242';
  return 'signal SIGTERM';
}

function psProcessTable(command: string): { status: number; stdout?: string } {
  if (command !== '/bin/ps') return { status: 0 };
  return {
    status: 0,
    stdout: [
      '1 0 S 100 init',
      '4242 1 S 100 bun',
      '5001 4242 S 100 node',
      '5002 5001 S 100 node',
      '6000 5002 S 100 sh',
    ].join('\n'),
  };
}

async function withPlatform(platform: NodeJS.Platform, run: () => Promise<void>): Promise<void> {
  const realPlatform = Object.getOwnPropertyDescriptor(process, 'platform')!;
  Object.defineProperty(process, 'platform', { ...realPlatform, value: platform });
  try {
    await run();
  } finally {
    Object.defineProperty(process, 'platform', realPlatform);
  }
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.exitActiveChild = undefined;
  mocks.spawnSync.mockImplementation(() => {
    mocks.exitActiveChild?.();
    return { status: 0 };
  });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('startDesktopBackendProcess', () => {
  it('kills the child and waits for its exit when the ready handshake times out', async () => {
    const child = spawnFakeChild();
    vi.useFakeTimers();
    try {
      const pending = startDesktopBackendProcess({}).then(
        () => 'resolved',
        (error: Error) => error.message,
      );
      await vi.advanceTimersByTimeAsync(60_001);
      expect(await pending).toContain('did not report ready');
      expect(stopEvidence(child)).toBe(expectedStopEvidence());
    } finally {
      vi.useRealTimers();
    }
  });

  it('rejects without leaving a child behind when the backend exits before ready', async () => {
    const child = spawnFakeChild();
    const pending = startDesktopBackendProcess({}).then(
      () => 'resolved',
      (error: Error) => error.message,
    );
    process.nextTick(() => {
      child.exit(1, null);
    });
    expect(await pending).toContain('exited before ready');
    expect(child.kill).not.toHaveBeenCalled();
    expect(mocks.spawnSync).not.toHaveBeenCalled();
  });

  it('kills a spawned child when the spawn emits an error', async () => {
    const child = spawnFakeChild();
    const pending = startDesktopBackendProcess({}).then(
      () => 'resolved',
      (error: Error) => error.message,
    );
    process.nextTick(() => {
      child.emit('error', new Error('spawn failed'));
    });
    expect(await pending).toContain('spawn failed');
    expect(stopEvidence(child)).toBe(expectedStopEvidence());
  });

  it('leaves no exit timer behind once the child exits on close', async () => {
    const child = spawnFakeChild();
    vi.useFakeTimers();
    try {
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;
      await handle.close();
      expect(stopEvidence(child)).toBe(expectedStopEvidence());
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('shares one close across concurrent callers', async () => {
    const child = spawnFakeChild();
    vi.useFakeTimers();
    try {
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;
      const first = handle.close();
      const second = handle.close();
      expect(second).toBe(first);
      await vi.advanceTimersByTimeAsync(0);
      await first;
    } finally {
      vi.useRealTimers();
    }
  });

  it('force-kills the backend process tree synchronously with a bounded taskkill on Windows', async () => {
    await withPlatform('win32', async () => {
      const child = spawnFakeChild();
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;

      handle.killChildProcessesSync();
      expect(mocks.spawnSync).toHaveBeenCalledWith(
        'taskkill',
        ['/T', '/F', '/PID', '4242'],
        expect.objectContaining({ stdio: 'ignore', windowsHide: true, timeout: 5_000 }),
      );
      expect(child.kill).not.toHaveBeenCalled();
      handle.killChildProcessesSync();
      expect(mocks.spawnSync).toHaveBeenCalledTimes(1);
    });
  });

  it('falls back to killing the backend directly when taskkill fails', async () => {
    await withPlatform('win32', async () => {
      const child = spawnFakeChild();
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;
      mocks.spawnSync.mockReturnValue({ status: 1 });

      handle.killChildProcessesSync();

      expect(child.kill).toHaveBeenCalledWith('SIGKILL');
    });
  });

  it('kills the backend descendant processes and the backend when a graceful stop stalls on POSIX', async () => {
    await withPlatform('linux', async () => {
      const kills: Array<{ pid: number; signal: string | number | undefined }> = [];
      vi.spyOn(process, 'kill').mockImplementation(((pid: number, signal?: string | number) => {
        kills.push({ pid, signal });
        return true;
      }) as typeof process.kill);
      const child = spawnFakeChild([]);
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;
      mocks.spawnSync.mockImplementation(psProcessTable);
      vi.useFakeTimers();
      try {
        const closing = handle.close();
        await vi.advanceTimersByTimeAsync(4_999);
        expect(kills).toEqual([]);
        expect(mocks.spawnSync).not.toHaveBeenCalled();

        await vi.advanceTimersByTimeAsync(1);
        expect(kills).toEqual([
          { pid: 6000, signal: 'SIGKILL' },
          { pid: 5002, signal: 'SIGKILL' },
          { pid: 5001, signal: 'SIGKILL' },
          { pid: 4242, signal: 'SIGKILL' },
        ]);
        expect(mocks.spawnSync).toHaveBeenCalledWith(
          '/bin/ps',
          ['-axo', 'pid=,ppid=,stat=,rss=,ucomm='],
          expect.objectContaining({ encoding: 'utf8', timeout: 5_000, windowsHide: true }),
        );

        await vi.advanceTimersByTimeAsync(5_000);
        await closing;
        expect(child.kill).toHaveBeenCalledWith('SIGTERM');
      } finally {
        vi.useRealTimers();
      }
    });
  });

  it('falls back to killing the backend directly when the POSIX process tree kill fails', async () => {
    await withPlatform('linux', async () => {
      const child = spawnFakeChild();
      const pending = startDesktopBackendProcess({});
      emitReady(child);
      const handle = await pending;
      mocks.spawnSync.mockImplementation(() => ({ status: 0, stdout: '' }));
      vi.spyOn(process, 'kill').mockImplementation(() => {
        throw new Error('EPERM');
      });

      handle.killChildProcessesSync();

      expect(child.kill).toHaveBeenCalledWith('SIGKILL');
    });
  });
});
