import { nativeTheme } from 'electron';

import { resolveKimiHome } from '../home';

import { resolveDesktopHostIdentity } from '../app/identity';
import { markFirstLaunchReported, shouldReportFirstLaunch } from '../app/ui-state';
import { startBrowserHostBridge, type BrowserHostBridgeHandle } from '../browser/browser-host-bridge';
import { launchChannel, launchId, log } from '../diagnostics/log';
import { getRuntimeLocale } from '../diagnostics/track';
import { startDesktopSystemMetrics, stopDesktopSystemMetrics } from '../diagnostics/system-metrics';
import { createDesktopFeedbackProxyResolver } from './feedback-proxy';
import { startDesktopBackendProcess, type DesktopBackendProcessHandle } from './backend-process';
import { logWindowsBashSelection, pruneUnusedWindowsBashRuntimes, resolveWindowsBashEnv } from './windows-bash-runtime';
export interface DesktopServerHandle {
  readonly origin: string;
  readonly port: number;
  readonly recoverHosts?: () => void;
  readonly shutdownTelemetry: () => Promise<void>;
  readonly killChildProcessesSync: () => void;
  readonly stopChildProcesses?: () => Promise<void>;
  readonly close: () => Promise<void>;
}

export interface StartDesktopServerOptions {
  readonly webAssetsDir?: string;
  readonly extraCorsOrigins?: readonly string[];
  readonly debugEndpoints?: boolean;
}

export async function startDesktopServer(opts: StartDesktopServerOptions): Promise<DesktopServerHandle> {
  const windowsBashEnv = await resolveWindowsBashEnv();
  const feedbackProxy = createDesktopFeedbackProxyResolver();
  let bridge: BrowserHostBridgeHandle | undefined;
  let backend: DesktopBackendProcessHandle | undefined;
  try {
    bridge = await startBrowserHostBridge();
    const identity = resolveDesktopHostIdentity(resolveKimiHome());
    const firstLaunch = shouldReportFirstLaunch();
    if (firstLaunch) markFirstLaunchReported();
    backend = await startDesktopBackendProcess({
      webAssetsDir: opts.webAssetsDir,
      extraCorsOrigins: opts.extraCorsOrigins,
      debugEndpoints: opts.debugEndpoints,
      browserHost: bridge,
      telemetry: {
        deviceId: identity.deviceId,
        theme: nativeTheme.shouldUseDarkColors ? 'dark' : 'light',
        launchId: launchId(),
        releaseChannel: launchChannel(),
        locale: getRuntimeLocale(),
        firstLaunch,
      },
      ...(feedbackProxy === undefined ? {} : { feedbackProxy }),
      ...(windowsBashEnv === undefined ? {} : { windowsBashEnv }),
    });
    if (process.platform === 'win32' && windowsBashEnv !== undefined) {
      const shellPath = windowsBashEnv.KIMI_SHELL_PATH;
      void Promise.all([
        logWindowsBashSelection(shellPath),
        pruneUnusedWindowsBashRuntimes(shellPath),
      ]).catch((error: unknown) => {
        log.warn(`[kimi-desktop] Could not determine Windows Bash selection: ${error instanceof Error ? error.message : String(error)}`);
      });
    }
    startDesktopSystemMetrics();
    const started = backend;
    const killChildProcessesSync = (): void => {
      started.killChildProcessesSync();
    };
    const stopChildProcesses = (): Promise<void> => started.stopChildProcesses();
    process.on('exit', killChildProcessesSync);
    return {
      origin: started.origin,
      port: started.port,
      recoverHosts: started.recoverHosts,
      shutdownTelemetry: started.shutdownTelemetry,
      killChildProcessesSync,
      stopChildProcesses,
      async close() {
        try {
          stopDesktopSystemMetrics();
          await started.close();
        } finally {
          try {
            await bridge?.close();
          } finally {
            killChildProcessesSync();
            process.off('exit', killChildProcessesSync);
          }
        }
      },
    };
  } catch (error) {
    await backend?.close().catch(() => {});
    await bridge?.close().catch(() => {});
    throw error;
  }
}
