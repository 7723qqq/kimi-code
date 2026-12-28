import { randomBytes } from 'node:crypto';
import { basename } from 'node:path';

import { IEnvironmentService, IImageLimitsService, ISessionManager } from '@moonshot-ai/agent-core-v2';
import { windowsBashRuntimeSeed, type WindowsBashRuntimeEnv } from '@moonshot-ai/agent-core-v2/os/backends/node-local/hostServices';
import { startServer, type RunningServer, type ServerHostIdentity } from '@moonshot-ai/kap-server';
import { createDesktopAuthTokenService } from './auth';
import { installGlobalProxyDispatcher, resolveKimiHome, type PluginNodeRunner } from '@moonshot-ai/kimi-code-sdk';
import { KIMI_NODE_FALLBACK_SUBCOMMAND } from '@moonshot-ai/kimi-code-sdk/runtime';

import { registerBrowserDialogCleanup } from '../main/browser/browser-dialog-reminder';
import { HostBrowserFeature } from '../main/browser/browser-feature';
import { createDesktopBrowserHost, type DesktopBrowserHost as NativeDesktopBrowserHost } from '../main/browser/browser-host';
import { IHostBrowser } from '../main/browser/browser-host-contract';
import { startBrowserTestEndpoint, type BrowserTestEndpoint } from '../main/browser/browser-test-endpoint';
import type { DesktopBrowserHostClient } from '../main/browser/host-client';
import { startTelemetryInbox, type TelemetryInbox } from './diagnostics/inbox';
import { wireDesktopTelemetry, type DesktopTelemetryIdentity } from './diagnostics/telemetry';
import { DESKTOP_CLIENT_KIND } from '../shared/identity';
import type { FeedbackProxyResolver } from '../shared/feedback-proxy';

export interface DesktopBackendAuth {
  readonly _serviceBrand: undefined;
  getToken(): string;
  isValid(candidate: string): Promise<boolean>;
}

export function parseWindowsBashEnv(raw: string | undefined): WindowsBashRuntimeEnv | undefined {
  if (raw === undefined || raw.trim() === '') return undefined;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return undefined;
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return undefined;
  const env: Record<string, string> = {};
  for (const [key, entry] of Object.entries(value)) {
    if (typeof entry !== 'string') return undefined;
    env[key] = entry;
  }
  if ((env['KIMI_SHELL_PATH'] ?? '').trim().length === 0) return undefined;
  return env as WindowsBashRuntimeEnv;
}

export interface DesktopBackendOptions {
  readonly homeDir?: string;
  readonly webAssetsDir?: string;
  readonly corsOrigins?: readonly string[];
  readonly debugEndpoints?: boolean;
  readonly serverVersion?: string;
  readonly identity?: ServerHostIdentity;
  readonly token?: string;
  readonly authTokenService?: DesktopBackendAuth;
  readonly disableAuth?: boolean;
  readonly logLevel?: 'silent' | 'error' | 'warn' | 'info' | 'debug';
  readonly browserHost?: DesktopBrowserHostClient;
  readonly telemetry?: DesktopTelemetryIdentity;
  readonly feedbackProxy?: FeedbackProxyResolver;
  readonly windowsBashEnv?: WindowsBashRuntimeEnv;
  readonly env?: Record<string, string | undefined>;
}

export interface DesktopBackend {
  readonly origin: string;
  readonly port: number;
  readonly token: string;
  readonly telemetry?: { readonly url: string; readonly token: string };
  readonly browserTestEndpoint?: { readonly url: string };
  close(): Promise<void>;
  killChildProcessesSync(): void;
  stopEngine(): Promise<void>;
  recoverHosts(): void;
}

function tokenService(token: string): DesktopBackendAuth {
  return {
    _serviceBrand: undefined,
    getToken: () => token,
    isValid: (candidate) => Promise.resolve(candidate === token),
  };
}

export interface DesktopPluginNodeRunnerProbe {
  readonly execPath?: string;
  readonly argv?: readonly string[];
  readonly execArgv?: readonly string[];
  readonly electronVersion?: string;
}

function isVirtualBunfsEntry(entry: string): boolean {
  return entry.startsWith('/$bunfs/') || /^[A-Za-z]:[\\/]~BUN[\\/]/i.test(entry);
}

export function resolveDesktopPluginNodeRunner(
  probe: DesktopPluginNodeRunnerProbe = {},
): PluginNodeRunner | undefined {
  const electronVersion = probe.electronVersion ?? process.versions['electron'];
  if (typeof electronVersion === 'string') return undefined;
  const execPath = probe.execPath ?? process.execPath;
  const argv = probe.argv ?? process.argv;
  const execArgv = probe.execArgv ?? process.execArgv;
  const entry = argv[1];
  if (
    entry !== undefined &&
    !isVirtualBunfsEntry(entry) &&
    /(^|[\\/])entry\.(ts|mjs|js)$/.test(entry)
  ) {
    return {
      command: execPath,
      args: [...execArgv, entry, KIMI_NODE_FALLBACK_SUBCOMMAND],
    };
  }
  const execName = basename(execPath).toLowerCase();
  if (!execName.startsWith('node')) {
    return {
      command: execPath,
      args: [KIMI_NODE_FALLBACK_SUBCOMMAND],
    };
  }
  return undefined;
}

export async function startDesktopBackend(options: DesktopBackendOptions = {}): Promise<DesktopBackend> {
  const envProxyInstalled = installGlobalProxyDispatcher();
  const token = options.token ?? randomBytes(32).toString('base64url');
  const auth = options.authTokenService
    ?? (options.token === undefined ? tokenService(token) : createDesktopAuthTokenService(options.homeDir ?? resolveKimiHome(), options.token));
  const identity = options.identity ?? {
    productName: 'kimi-code-desktop',
    version: options.serverVersion ?? '0.0.0',
    platform: `desktop-${process.platform}`,
  };
  const env = options.env ?? { ...process.env };
  const host = options.browserHost;
  const runtimeSeeds = options.windowsBashEnv === undefined ? [] : windowsBashRuntimeSeed(options.windowsBashEnv);
  let nativeHost: NativeDesktopBrowserHost | undefined;
  let server: RunningServer | undefined;
  let browserTestEndpoint: BrowserTestEndpoint | undefined;
  let dialogCleanup: ReturnType<typeof registerBrowserDialogCleanup> | undefined;
  let telemetry: Awaited<ReturnType<typeof wireDesktopTelemetry>> = null;
  let inbox: TelemetryInbox | undefined;
  let closePromise: Promise<void> | undefined;
  const closeImpl = async (): Promise<void> => {
    const results = await Promise.allSettled([
      Promise.resolve().then(() => dialogCleanup?.dispose()),
      Promise.resolve().then(() => telemetry?.shutdown()),
      Promise.resolve().then(() => inbox?.close()),
      Promise.resolve().then(() => browserTestEndpoint?.close()),
      Promise.resolve().then(() => server?.close()),
      Promise.resolve().then(() => nativeHost?.dispose()),
    ]);
    const failures = results.filter(result => result.status === 'rejected');
    if (failures.length > 0) throw new AggregateError(failures.map(result => result.reason), 'Server cleanup failed');
  };
  const close = (): Promise<void> => (closePromise ??= closeImpl());
  try {
    if (host !== undefined) {
      await host.refresh();
      nativeHost = createDesktopBrowserHost(host, host.agentControl, host.subagentControl);
    }
    server = await startServer({
      host: '127.0.0.1',
      port: 0,
      homeDir: options.homeDir ?? resolveKimiHome(),
      webAssetsDir: options.webAssetsDir,
      serverVersion: options.serverVersion,
      clientKind: DESKTOP_CLIENT_KIND,
      env,
      logLevel: options.logLevel ?? 'silent',
      hostIdentity: {
        ...identity,
        displayName: identity.displayName ?? 'Kimi Code Desktop',
      },
      corsOrigins: ['app://renderer', ...(options.corsOrigins ?? [])],
      authTokenService: auth,
      disableAuth: options.disableAuth,
      pluginNodeRunner: resolveDesktopPluginNodeRunner(),
      ...(envProxyInstalled || options.feedbackProxy === undefined ? {} : { feedbackProxy: options.feedbackProxy }),
      ...((nativeHost === undefined && runtimeSeeds.length === 0) ? {} : {
        seeds: [
          ...(nativeHost === undefined ? [] : [[IHostBrowser, nativeHost] as const]),
          ...runtimeSeeds,
        ],
      }),
      ...(nativeHost === undefined ? {} : { features: [HostBrowserFeature] }),
    });
    telemetry = options.telemetry === undefined ? null : await wireDesktopTelemetry(server.core, options.telemetry);
    inbox = telemetry === null ? undefined : await startTelemetryInbox();
    if (host !== undefined && nativeHost !== undefined) {
      dialogCleanup = registerBrowserDialogCleanup(server.core, (sessionId) => host.forgetSession(sessionId));
      const testToken = options.debugEndpoints === true ? env['KIMI_BROWSER_TEST_TOKEN'] : undefined;
      if (testToken !== undefined && testToken !== '') {
        browserTestEndpoint = await startBrowserTestEndpoint(nativeHost, testToken, server.core.accessor.get(IImageLimitsService));
      }
    }
  } catch (error) {
    await close().catch(() => {});
    throw error;
  }
  const handle = server;
  const environments = handle.core.accessor.get(IEnvironmentService);
  const killChildProcessesSync = (): void => {
    handle.core.dispose();
    environments.killTrackedProcessesSync();
  };
  const stopEngine = async (): Promise<void> => {
    const failures: unknown[] = [];
    try {
      const sessionManager = handle.core.accessor.get(ISessionManager);
      const results = await Promise.allSettled(
        sessionManager.list().map((session) => sessionManager.close(session.id)),
      );
      for (const result of results) {
        if (result.status === 'rejected') failures.push(result.reason);
      }
    } finally {
      killChildProcessesSync();
    }
    if (failures.length > 0) {
      throw new AggregateError(
        failures,
        'Desktop engine stop failed to close sessions',
      );
    }
  };
  return {
    origin: `http://${handle.host}:${handle.port}`,
    port: handle.port,
    token: auth.getToken(),
    ...(inbox === undefined ? {} : { telemetry: { url: inbox.url, token: inbox.token } }),
    ...(browserTestEndpoint === undefined ? {} : { browserTestEndpoint: { url: browserTestEndpoint.url } }),
    close,
    killChildProcessesSync,
    stopEngine,
    recoverHosts: () => {
      handle.hostBridges.recover();
    },
  };
}
