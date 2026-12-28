import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';

import { app } from 'electron';

import { log } from '../diagnostics/log';
import { setDesktopTrackImpl } from '../diagnostics/track';
import { isPrPreviewActive, resolvePrPreviewBackendExecutable } from '../release/pr-preview-runtime';
import { descendantsOf, parseUnixProcessMemory } from '../terminal/processes';
import type { WindowsBashRuntimeEnv } from '@moonshot-ai/agent-core-v2/os/backends/node-local/hostServices';

import { desktopServerSecret } from './server-auth';
import type { DesktopFeedbackProxyResolver } from './feedback-proxy';

const READY_TIMEOUT_MS = 60_000;
const EXIT_TIMEOUT_MS = 5_000;
const ENGINE_STOP_TIMEOUT_MS = 2_000;
const TASKKILL_TIMEOUT_MS = 5_000;
const ENGINE_STOP_COMMAND = `${JSON.stringify({ type: 'engine.stop' })}\n`;
const HOSTS_RECOVER_COMMAND = `${JSON.stringify({ type: 'hosts.recover' })}\n`;

export interface DesktopBackendProcessOptions {
  readonly webAssetsDir?: string;
  readonly extraCorsOrigins?: readonly string[];
  readonly debugEndpoints?: boolean;
  readonly browserHost?: { readonly url: string; readonly token: string };
  readonly feedbackProxy?: DesktopFeedbackProxyResolver;
  readonly windowsBashEnv?: WindowsBashRuntimeEnv;
  readonly telemetry?: {
    readonly deviceId: string;
    readonly theme: 'dark' | 'light';
    readonly launchId: string;
    readonly releaseChannel: string;
    readonly locale?: string;
    readonly firstLaunch?: boolean;
  };
}

export interface DesktopBackendProcessHandle {
  readonly origin: string;
  readonly port: number;
  readonly shutdownTelemetry: () => Promise<void>;
  readonly recoverHosts: () => void;
  readonly killChildProcessesSync: () => void;
  readonly stopChildProcesses: () => Promise<void>;
  readonly close: () => Promise<void>;
}

interface ReadyMessage {
  readonly type: 'ready';
  readonly origin: string;
  readonly port: number;
  readonly telemetry?: { readonly url: string; readonly token: string };
  readonly browserTestEndpoint?: { readonly url: string };
}

interface ProxyResolveMessage {
  readonly id: number;
  readonly url: string;
}

function parseProxyResolveMessage(line: string): ProxyResolveMessage | undefined {
  let value: unknown;
  try {
    value = JSON.parse(line);
  } catch {
    return undefined;
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return undefined;
  const fields = value as Record<string, unknown>;
  if (fields['type'] !== 'proxy.resolve') return undefined;
  const id = fields['id'];
  const url = fields['url'];
  if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0 || typeof url !== 'string' || url.length === 0) {
    return undefined;
  }
  return { id, url };
}

function proxyResolutionError(error: unknown): Record<string, unknown> {
  if (!(error instanceof Error)) return { message: String(error) };
  const code = (error as Error & { readonly code?: unknown }).code;
  return {
    name: error.name,
    message: error.message,
    ...(typeof code === 'string' ? { code } : {}),
  };
}

export function parseBackendReady(line: string): ReadyMessage | null {
  let value: unknown;
  try {
    value = JSON.parse(line);
  } catch {
    return null;
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const fields = value as Record<string, unknown>;
  if (fields['type'] !== 'ready') return null;
  const origin = fields['origin'];
  const port = fields['port'];
  if (typeof origin !== 'string' || typeof port !== 'number' || !Number.isInteger(port) || port <= 0) return null;
  const browserEndpointValue = fields['browserTestEndpoint'];
  const browserTestEndpoint = typeof browserEndpointValue === 'object' && browserEndpointValue !== null
    && typeof (browserEndpointValue as Record<string, unknown>)['url'] === 'string'
    ? { url: (browserEndpointValue as Record<string, string>)['url']! }
    : undefined;
  const telemetry = fields['telemetry'];
  if (
    typeof telemetry === 'object' && telemetry !== null
    && typeof (telemetry as Record<string, unknown>)['url'] === 'string'
    && typeof (telemetry as Record<string, unknown>)['token'] === 'string'
  ) {
    return {
      type: 'ready', origin, port,
      telemetry: {
        url: (telemetry as Record<string, string>)['url']!,
        token: (telemetry as Record<string, string>)['token']!,
      },
      ...(browserTestEndpoint === undefined ? {} : { browserTestEndpoint }),
    };
  }
  return { type: 'ready', origin, port, ...(browserTestEndpoint === undefined ? {} : { browserTestEndpoint }) };
}

export function backendExecutable(): { command: string; args: string[]; cwd: string } {
  if (isPrPreviewActive()) {
    const command = resolvePrPreviewBackendExecutable();
    if (command === null) {
      throw new Error('PR preview backend executable is missing; refusing to fall back to the host backend');
    }
    return { command, args: [], cwd: dirname(command) };
  }
  if (app.isPackaged) {
    const name = process.platform === 'win32' ? 'kimi-desktop-backend.exe' : 'kimi-desktop-backend';
    const command = join(process.resourcesPath, 'backend', name);
    if (!existsSync(command)) throw new Error(`Bun backend executable missing at ${command}`);
    return { command, args: [], cwd: process.resourcesPath };
  }
  const entry = join(app.getAppPath(), 'src', 'backend', 'entry.ts');
  if (!existsSync(entry)) throw new Error(`Bun backend entry missing at ${entry}`);
  return {
    command: process.env['KIMI_BUN_BINARY'] ?? 'bun',
    args: [entry],
    cwd: app.getAppPath(),
  };
}

function descendantPidsOf(rootPid: number): number[] {
  try {
    const result = spawnSync('/bin/ps', ['-axo', 'pid=,ppid=,stat=,rss=,ucomm='], {
      encoding: 'utf8',
      timeout: TASKKILL_TIMEOUT_MS,
      windowsHide: true,
    });
    const output = typeof result.stdout === 'string' ? result.stdout : '';
    return descendantsOf(parseUnixProcessMemory(output), rootPid).map((entry) => entry.pid);
  } catch {
    return [];
  }
}

function killProcessTreeSync(pid: number): boolean {
  if (pid <= 0) return false;
  if (process.platform === 'win32') {
    try {
      const result = spawnSync('taskkill', ['/T', '/F', '/PID', String(pid)], {
        stdio: 'ignore',
        windowsHide: true,
        timeout: TASKKILL_TIMEOUT_MS,
      });
      return result.status === 0;
    } catch {
      return false;
    }
  }
  for (const descendant of descendantPidsOf(pid).toReversed()) {
    try {
      process.kill(descendant, 'SIGKILL');
    } catch (error) {
      log.warn(`[kimi-desktop-backend] SIGKILL of descendant ${descendant} failed: ${String(error)}`);
    }
  }
  try {
    process.kill(pid, 'SIGKILL');
    return true;
  } catch (error) {
    log.warn(`[kimi-desktop-backend] SIGKILL failed: ${String(error)}`);
    return false;
  }
}

export async function startDesktopBackendProcess(
  options: DesktopBackendProcessOptions = {},
): Promise<DesktopBackendProcessHandle> {
  const executable = backendExecutable();
  const token = desktopServerSecret();
  const child: ChildProcess = spawn(executable.command, executable.args, {
    cwd: executable.cwd,
    env: {
      ...process.env,
      KIMI_DESKTOP_TOKEN: token,
      KIMI_DESKTOP_VERSION: app.getVersion(),
      KIMI_DESKTOP_DEBUG_ENDPOINTS: options.debugEndpoints === true ? '1' : '0',
      KIMI_DESKTOP_WINDOWS_BASH_ENV: options.windowsBashEnv === undefined ? '' : JSON.stringify(options.windowsBashEnv),
      ...(options.webAssetsDir === undefined ? {} : { KIMI_DESKTOP_WEB_ASSETS: options.webAssetsDir }),
      ...(options.extraCorsOrigins === undefined || options.extraCorsOrigins.length === 0
        ? {}
        : { KIMI_DESKTOP_CORS_ORIGINS: options.extraCorsOrigins.join(',') }),
      ...(options.browserHost === undefined
        ? {}
        : {
            KIMI_DESKTOP_BROWSER_HOST_URL: options.browserHost.url,
            KIMI_DESKTOP_BROWSER_HOST_TOKEN: options.browserHost.token,
          }),
      ...(options.feedbackProxy === undefined ? {} : { KIMI_DESKTOP_FEEDBACK_PROXY: '1' }),
      ...(options.telemetry === undefined
        ? {}
        : {
            KIMI_DESKTOP_DEVICE_ID: options.telemetry.deviceId,
            KIMI_DESKTOP_THEME: options.telemetry.theme,
            KIMI_DESKTOP_LAUNCH_ID: options.telemetry.launchId,
            KIMI_DESKTOP_RELEASE_CHANNEL: options.telemetry.releaseChannel,
            ...(options.telemetry.locale === undefined ? {} : { KIMI_DESKTOP_LOCALE: options.telemetry.locale }),
            KIMI_DESKTOP_FIRST_LAUNCH: options.telemetry.firstLaunch === true ? '1' : '0',
          }),
    },
    stdio: ['pipe', 'pipe', 'pipe'],
    windowsHide: true,
  });

  let exited = false;
  child.stdin?.on('error', (error: Error) => {
    log.warn(`[kimi-desktop-backend] control pipe error: ${String(error)}`);
  });
  const exitPromise = new Promise<void>((resolve) => {
    child.once('exit', () => {
      exited = true;
      resolve();
    });
  });

  const waitOrTimeout = (timeoutMs: number): Promise<void> =>
    new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, timeoutMs);
      timer.unref?.();
      void exitPromise.then(() => {
        clearTimeout(timer);
        resolve();
      });
    });

  const killChildProcessesSync = (): void => {
    if (exited || child.pid === undefined) return;
    if (killProcessTreeSync(child.pid)) return;
    try {
      child.kill('SIGKILL');
    } catch (error) {
      log.warn(`[kimi-desktop-backend] SIGKILL failed: ${String(error)}`);
    }
  };

  const sendEngineStop = (): void => {
    if (exited) return;
    try {
      child.stdin?.write(ENGINE_STOP_COMMAND);
    } catch (error) {
      log.warn(`[kimi-desktop-backend] engine-stop command failed: ${String(error)}`);
    }
  };

  const recoverHosts = (): void => {
    if (exited) return;
    try {
      child.stdin?.write(HOSTS_RECOVER_COMMAND);
    } catch (error) {
      log.warn(`[kimi-desktop-backend] hosts-recover command failed: ${String(error)}`);
    }
  };

  const stopChildProcessesImpl = async (): Promise<void> => {
    if (exited || child.pid === undefined) return;
    sendEngineStop();
    await waitOrTimeout(ENGINE_STOP_TIMEOUT_MS);
    if (exited) return;
    killChildProcessesSync();
    await waitOrTimeout(EXIT_TIMEOUT_MS);
  };
  let stopChildProcessesPromise: Promise<void> | undefined;
  const stopChildProcesses = (): Promise<void> => (stopChildProcessesPromise ??= stopChildProcessesImpl());

  const stopChild = async (): Promise<void> => {
    if (exited || child.pid === undefined) return;
    if (process.platform === 'win32') {
      await stopChildProcesses();
      return;
    }
    try {
      child.kill('SIGTERM');
    } catch (error) {
      log.warn(`[kimi-desktop-backend] SIGTERM failed: ${String(error)}`);
    }
    await waitOrTimeout(EXIT_TIMEOUT_MS);
    if (exited) return;
    await stopChildProcesses();
  };

  child.stderr?.setEncoding('utf8');
  child.stderr?.on('data', (chunk: string) => {
    for (const line of chunk.split(/\r?\n/)) {
      if (line.trim() !== '') log.warn(`[kimi-desktop-backend] ${line}`);
    }
  });

  const writeControlMessage = (message: unknown): void => {
    if (exited) return;
    try {
      child.stdin?.write(`${JSON.stringify(message)}\n`);
    } catch (error) {
      log.warn(`[kimi-desktop-backend] control message failed: ${String(error)}`);
    }
  };

  const handleProxyResolve = async (request: ProxyResolveMessage): Promise<void> => {
    const resolver = options.feedbackProxy;
    if (resolver === undefined || typeof resolver.resolvePac !== 'function') {
      writeControlMessage({
        type: 'proxy.resolve.result',
        id: request.id,
        error: { name: 'Error', message: 'Feedback proxy resolver is unavailable' },
      });
      return;
    }
    try {
      const pac = await resolver.resolvePac(request.url);
      writeControlMessage({ type: 'proxy.resolve.result', id: request.id, pac });
    } catch (error) {
      writeControlMessage({
        type: 'proxy.resolve.result',
        id: request.id,
        error: proxyResolutionError(error),
      });
    }
  };

  const ready = await new Promise<ReadyMessage>((resolve, reject) => {
    let buffer = '';
    let settled = false;
    const timer = setTimeout(() => {
      fail(new Error(`Bun backend did not report ready within ${READY_TIMEOUT_MS}ms`));
    }, READY_TIMEOUT_MS);
    const cleanup = (): void => {
      clearTimeout(timer);
      child.removeListener('exit', onExit);
      child.removeListener('error', onError);
    };
    const fail = (error: Error): void => {
      if (settled) return;
      settled = true;
      cleanup();
      child.stdout?.removeListener('data', onData);
      void stopChild().then(
        () => reject(error),
        () => reject(error),
      );
    };
    const onData = (chunk: string): void => {
      buffer += chunk;
      let newline = buffer.indexOf('\n');
      while (newline !== -1) {
        const line = buffer.slice(0, newline).trim();
        buffer = buffer.slice(newline + 1);
        if (line !== '') {
          const message = settled ? null : parseBackendReady(line);
          if (message !== null) {
            settled = true;
            cleanup();
            resolve(message);
          } else {
            const proxyRequest = parseProxyResolveMessage(line);
            if (proxyRequest === undefined) {
              log.info(`[kimi-desktop-backend] ${line}`);
            } else {
              void handleProxyResolve(proxyRequest);
            }
          }
        }
        newline = buffer.indexOf('\n');
      }
    };
    const onExit = (code: number | null, signal: NodeJS.Signals | null): void => {
      fail(new Error(`Bun backend exited before ready (code=${String(code)}, signal=${String(signal)})`));
    };
    const onError = (error: Error): void => {
      fail(error);
    };
    child.stdout?.setEncoding('utf8');
    child.stdout?.on('data', onData);
    child.once('exit', onExit);
    child.once('error', onError);
  });

  let closePromise: Promise<void> | undefined;
  const closeImpl = async (): Promise<void> => {
    await stopChild();
    setDesktopTrackImpl(null);
  };
  const close = (): Promise<void> => (closePromise ??= closeImpl());

  if (ready.telemetry !== undefined) {
    const target = `${ready.telemetry.url}/track`;
    const token = ready.telemetry.token;
    setDesktopTrackImpl((event, properties) => {
      void fetch(target, {
        method: 'POST',
        headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
        body: JSON.stringify({ event, properties }),
      }).catch(() => {});
    });
  }
  console.log(`[kimi-desktop] embedded server listening on ${ready.origin}`);
  if (ready.browserTestEndpoint !== undefined) console.log(`[kimi-desktop] Browser test endpoint listening on ${ready.browserTestEndpoint.url}`);
  log.info(`[kimi-desktop-backend] listening on ${ready.origin}`);
  return {
    origin: ready.origin,
    port: ready.port,
    shutdownTelemetry: close,
    recoverHosts,
    killChildProcessesSync,
    stopChildProcesses,
    close,
  };
}
