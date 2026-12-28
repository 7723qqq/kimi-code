import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  startBrowserHostBridge: vi.fn(),
  startDesktopBackendProcess: vi.fn(),
  startDesktopSystemMetrics: vi.fn(),
  stopDesktopSystemMetrics: vi.fn(),
  createDesktopFeedbackProxyResolver: vi.fn<() => unknown>(),
  resolveWindowsBashEnv: vi.fn<() => Promise<Record<string, string> | undefined>>(),
  logWindowsBashSelection: vi.fn<(path: string) => Promise<void>>(),
  pruneUnusedWindowsBashRuntimes: vi.fn<(path: string) => Promise<void>>(),
}));

vi.mock('electron', () => ({ nativeTheme: { shouldUseDarkColors: false } }));
vi.mock('../../../src/main/home', () => ({ resolveKimiHome: () => '/tmp/kimi-test' }));
vi.mock('../../../src/main/app/identity', () => ({
  resolveDesktopHostIdentity: () => ({ deviceId: 'device-1' }),}));
vi.mock('../../../src/main/app/ui-state', () => ({
  shouldReportFirstLaunch: () => false,
  markFirstLaunchReported: vi.fn(),
}));
vi.mock('../../../src/main/browser/browser-host-bridge', () => ({
  startBrowserHostBridge: mocks.startBrowserHostBridge,
}));
vi.mock('../../../src/main/diagnostics/log', () => ({
  launchId: () => 'launch-id',
  launchChannel: () => 'stable',
  log: {
    info: vi.fn<(...args: unknown[]) => void>(),
    warn: vi.fn<(...args: unknown[]) => void>(),
    error: vi.fn<(...args: unknown[]) => void>(),
  },
}));
vi.mock('../../../src/main/diagnostics/track', () => ({ getRuntimeLocale: () => 'en' }));
vi.mock('../../../src/main/diagnostics/system-metrics', () => ({
  startDesktopSystemMetrics: mocks.startDesktopSystemMetrics,
  stopDesktopSystemMetrics: mocks.stopDesktopSystemMetrics,
}));
vi.mock('../../../src/main/server/backend-process', () => ({
  startDesktopBackendProcess: mocks.startDesktopBackendProcess,
}));
vi.mock('../../../src/main/server/feedback-proxy', () => ({
  createDesktopFeedbackProxyResolver: mocks.createDesktopFeedbackProxyResolver,
}));
vi.mock('../../../src/main/server/windows-bash-runtime', () => ({
  resolveWindowsBashEnv: mocks.resolveWindowsBashEnv,
  logWindowsBashSelection: mocks.logWindowsBashSelection,
  pruneUnusedWindowsBashRuntimes: mocks.pruneUnusedWindowsBashRuntimes,
}));

import { startDesktopServer } from '../../../src/main/server/embedded-server';

let exitListenersBefore: NodeJS.ExitListener[] = [];

function addedExitListeners(): NodeJS.ExitListener[] {
  return process.listeners('exit').filter((listener) => !exitListenersBefore.includes(listener));
}

afterEach(() => {
  for (const listener of addedExitListeners()) process.off('exit', listener);
});

beforeEach(() => {
  exitListenersBefore = process.listeners('exit');
  vi.clearAllMocks();
  mocks.createDesktopFeedbackProxyResolver.mockReturnValue(undefined);
  mocks.resolveWindowsBashEnv.mockResolvedValue(undefined);
  mocks.pruneUnusedWindowsBashRuntimes.mockResolvedValue(undefined);
  mocks.startBrowserHostBridge.mockResolvedValue({
    url: 'http://127.0.0.1:1',
    token: 'host-token',
    close: vi.fn(async () => undefined),  });
});

describe('startDesktopServer', () => {
  it('closes an already started backend when a later startup step fails', async () => {
    const close = vi.fn(async () => undefined);
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn(async () => undefined),
      killChildProcessesSync: vi.fn<() => void>(),
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close,
    });
    mocks.startDesktopSystemMetrics.mockImplementationOnce(() => {
      throw new Error('metrics failed');    });

    await expect(startDesktopServer({})).rejects.toThrow('metrics failed');
    expect(close).toHaveBeenCalledOnce();
  });

  it('leaves no backend to close when the bridge itself fails', async () => {
    mocks.startBrowserHostBridge.mockRejectedValueOnce(new Error('bridge failed'));

    await expect(startDesktopServer({})).rejects.toThrow('bridge failed');
    expect(mocks.startDesktopBackendProcess).not.toHaveBeenCalled();
  });

  it('passes the resolved feedbackProxy resolver to startDesktopBackendProcess', async () => {
    const close = vi.fn<() => Promise<void>>(() => Promise.resolve());
    const feedbackProxy = vi.fn<() => Promise<undefined>>(() => Promise.resolve(undefined));
    mocks.createDesktopFeedbackProxyResolver.mockReturnValue(feedbackProxy);
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync: vi.fn<() => void>(),
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close,
    });

    const handle = await startDesktopServer({});
    try {
      expect(mocks.startDesktopBackendProcess).toHaveBeenCalledWith(
        expect.objectContaining({ feedbackProxy }),
      );
    } finally {
      await handle.close();
    }
  });

  it('omits feedbackProxy when createDesktopFeedbackProxyResolver returns undefined', async () => {
    const close = vi.fn<() => Promise<void>>(() => Promise.resolve());
    mocks.createDesktopFeedbackProxyResolver.mockReturnValue(undefined);
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync: vi.fn<() => void>(),
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close,
    });

    const handle = await startDesktopServer({});
    try {
      const options = mocks.startDesktopBackendProcess.mock.calls[0]![0] as Record<string, unknown>;
      expect('feedbackProxy' in options).toBe(false);
    } finally {
      await handle.close();
    }
  });

  it('kills the tracked child processes on process exit while the server is open', async () => {
    const killChildProcessesSync = vi.fn<() => void>();
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync,
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close: vi.fn<() => Promise<void>>(() => Promise.resolve()),
    });

    const handle = await startDesktopServer({});
    const [onExit] = addedExitListeners();
    expect(addedExitListeners()).toHaveLength(1);
    expect(killChildProcessesSync).not.toHaveBeenCalled();

    onExit?.(0);
    expect(killChildProcessesSync).toHaveBeenCalledOnce();
    handle.killChildProcessesSync();
    expect(killChildProcessesSync).toHaveBeenCalledTimes(2);
  });

  it('sweeps the tracked child processes and drops the exit hook once close settles, even when the server close fails', async () => {
    const killChildProcessesSync = vi.fn<() => void>();
    const close = vi.fn<() => Promise<void>>().mockRejectedValue(new Error('close failure'));
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync,
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close,
    });

    const handle = await startDesktopServer({});
    await expect(handle.close()).rejects.toThrow('close failure');

    expect(killChildProcessesSync).toHaveBeenCalledOnce();
    expect(killChildProcessesSync.mock.invocationCallOrder[0]).toBeGreaterThan(close.mock.invocationCallOrder[0]!);
    expect(addedExitListeners()).toHaveLength(0);
  });

  it('keeps the exit hook while the server close is still running', async () => {
    const killChildProcessesSync = vi.fn<() => void>();
    const close = vi.fn<() => Promise<void>>(() => new Promise<void>(() => {}));
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync,
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close,
    });

    const handle = await startDesktopServer({});
    void handle.close();
    await vi.waitFor(() => {
      expect(close).toHaveBeenCalledOnce();
    });

    expect(killChildProcessesSync).not.toHaveBeenCalled();
    expect(addedExitListeners()).toHaveLength(1);
  });

  it('passes the resolved Windows Bash runtime to the backend', async () => {
    const windowsBashEnv = { KIMI_SHELL_PATH: 'C:\\Program Files\\Git\\bin\\bash.exe' };
    mocks.resolveWindowsBashEnv.mockResolvedValue(windowsBashEnv);
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync: vi.fn<() => void>(),
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close: vi.fn<() => Promise<void>>(() => Promise.resolve()),
    });

    const handle = await startDesktopServer({});
    try {
      expect(mocks.startDesktopBackendProcess).toHaveBeenCalledWith(
        expect.objectContaining({ windowsBashEnv }),
      );
      expect(mocks.resolveWindowsBashEnv).toHaveBeenCalledOnce();
    } finally {
      await handle.close();
    }
  });

  it.runIf(process.platform === 'win32')('reports the selected Windows Bash runtime after startup', async () => {
    const windowsBashEnv = { KIMI_SHELL_PATH: 'C:\\Program Files\\Git\\bin\\bash.exe' };
    mocks.resolveWindowsBashEnv.mockResolvedValue(windowsBashEnv);
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync: vi.fn<() => void>(),
      stopChildProcesses: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      close: vi.fn<() => Promise<void>>(() => Promise.resolve()),
    });

    const handle = await startDesktopServer({});
    try {
      expect(mocks.logWindowsBashSelection).toHaveBeenCalledWith(windowsBashEnv.KIMI_SHELL_PATH);
      expect(mocks.pruneUnusedWindowsBashRuntimes).toHaveBeenCalledWith(windowsBashEnv.KIMI_SHELL_PATH);
    } finally {
      await handle.close();
    }
  });

  it('stops the engine and kills its child processes through the bounded fallback', async () => {
    const killChildProcessesSync = vi.fn<() => void>();
    const stopChildProcesses = vi.fn<() => Promise<void>>(() => Promise.resolve());
    mocks.startDesktopBackendProcess.mockResolvedValue({
      origin: 'http://127.0.0.1:54321',
      port: 54321,
      shutdownTelemetry: vi.fn<() => Promise<void>>(() => Promise.resolve()),
      killChildProcessesSync,
      stopChildProcesses,
      close: vi.fn<() => Promise<void>>(() => Promise.resolve()),
    });

    const handle = await startDesktopServer({});
    await handle.stopChildProcesses?.();

    expect(stopChildProcesses).toHaveBeenCalledOnce();
    expect(killChildProcessesSync).not.toHaveBeenCalled();
    expect(addedExitListeners()).toHaveLength(1);
  });
});
