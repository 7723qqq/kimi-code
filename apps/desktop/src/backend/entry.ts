import { realpath } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

import { loadOrCreateServerToken } from '@moonshot-ai/kap-server';

import { DESKTOP_DISPLAY_NAME, DESKTOP_MSH_PLATFORM, DESKTOP_PRODUCT_NAME, DESKTOP_REPLY_RENDERING } from '../shared/identity';
import { resolveKimiHome } from '@moonshot-ai/kimi-code-sdk';
import { KIMI_NODE_FALLBACK_SUBCOMMAND } from '@moonshot-ai/kimi-code-sdk/runtime';

import { parseWindowsBashEnv, startDesktopBackend } from './desktopBackend';
import { createDesktopBrowserHostClient } from '../main/browser/host-client';
import { createPacFeedbackProxyResolver } from '../shared/feedback-proxy';

function isWithinPluginRoot(candidate: string, root: string): boolean {
  const relative = path.relative(root, candidate);
  return relative === '' || (!relative.startsWith('..') && !path.isAbsolute(relative));
}

async function runPluginNodeEntry(entry: string, args: readonly string[]): Promise<void> {
  const pluginRoot = process.env['KIMI_PLUGIN_ROOT'];
  if (pluginRoot === undefined || pluginRoot.trim().length === 0) {
    throw new Error('KIMI_PLUGIN_ROOT is required to execute plugin Node entrypoints');
  }
  const [rootReal, entryReal] = await Promise.all([realpath(pluginRoot), realpath(entry)]);
  if (!isWithinPluginRoot(entryReal, rootReal)) {
    throw new Error(`Plugin entrypoint "${entry}" escapes KIMI_PLUGIN_ROOT`);
  }
  process.argv = [process.argv[0] ?? process.execPath, entryReal, ...args];
  await import(pathToFileURL(entryReal).href);
}

if (process.argv[2] === KIMI_NODE_FALLBACK_SUBCOMMAND) {
  const entry = process.argv[3];
  if (entry === undefined || entry.trim().length === 0) {
    throw new Error(`${KIMI_NODE_FALLBACK_SUBCOMMAND} requires a script path`);
  }
  await runPluginNodeEntry(entry, process.argv.slice(4));
} else {
  process.env['KIMI_CODE_REGION_MARKER'] = 'off';
  const homeDir = resolveKimiHome();
  const token = process.env['KIMI_DESKTOP_TOKEN'] ?? (await loadOrCreateServerToken(homeDir));
  const serverVersion = process.env['KIMI_DESKTOP_VERSION'] ?? '0.0.0';
  const webAssetsDir = process.env['KIMI_DESKTOP_WEB_ASSETS'];
  const debugEndpoints = process.env['KIMI_DESKTOP_DEBUG_ENDPOINTS'] === '1';
  const browserHostUrl = process.env['KIMI_DESKTOP_BROWSER_HOST_URL'];
  const browserHostToken = process.env['KIMI_DESKTOP_BROWSER_HOST_TOKEN'];
  const browserHost = browserHostUrl !== undefined && browserHostToken !== undefined
    ? createDesktopBrowserHostClient(browserHostUrl, browserHostToken)
    : undefined;
  const windowsBashEnv = parseWindowsBashEnv(process.env['KIMI_DESKTOP_WINDOWS_BASH_ENV']);
  const corsOrigins = (process.env['KIMI_DESKTOP_CORS_ORIGINS'] ?? '')
    .split(',')
    .map((origin) => origin.trim())
    .filter((origin) => origin.length > 0);
  const proxyResolutionEnabled = process.env['KIMI_DESKTOP_FEEDBACK_PROXY'] === '1';
  const proxyRequests = new Map<number, { resolve: (pac: string) => void; reject: (error: Error) => void }>();
  let nextProxyRequestId = 1;
  const requestProxyResolution = (url: string): Promise<string> =>
    new Promise<string>((resolve, reject) => {
      const id = nextProxyRequestId;
      nextProxyRequestId += 1;
      proxyRequests.set(id, { resolve, reject });
      process.stdout.write(`${JSON.stringify({ type: 'proxy.resolve', id, url })}\n`);
    });
  const feedbackProxy = proxyResolutionEnabled
    ? createPacFeedbackProxyResolver(requestProxyResolution)
    : undefined;

  const backend = await startDesktopBackend({
    homeDir,
    token,
    webAssetsDir,
    debugEndpoints,
    serverVersion,
    corsOrigins,
    browserHost,
    feedbackProxy,
    ...(windowsBashEnv === undefined ? {} : { windowsBashEnv }),
    telemetry: process.env['KIMI_DESKTOP_DEVICE_ID'] === undefined ? undefined : {
      deviceId: process.env['KIMI_DESKTOP_DEVICE_ID'],
      theme: process.env['KIMI_DESKTOP_THEME'] === 'dark' ? 'dark' : 'light',
      launchId: process.env['KIMI_DESKTOP_LAUNCH_ID'] ?? '',
      releaseChannel: process.env['KIMI_DESKTOP_RELEASE_CHANNEL'] ?? '',
      locale: process.env['KIMI_DESKTOP_LOCALE'],
      firstLaunch: process.env['KIMI_DESKTOP_FIRST_LAUNCH'] === '1',
    },
    identity: {
      productName: DESKTOP_PRODUCT_NAME,
      version: serverVersion,
      platform: DESKTOP_MSH_PLATFORM,
      displayName: DESKTOP_DISPLAY_NAME,
      replyRendering: DESKTOP_REPLY_RENDERING,
    },
  });

  process.stdout.write(`${JSON.stringify({ type: 'ready', origin: backend.origin, port: backend.port, ...(backend.telemetry === undefined ? {} : { telemetry: backend.telemetry }), ...(backend.browserTestEndpoint === undefined ? {} : { browserTestEndpoint: backend.browserTestEndpoint }) })}\n`);

  let closing = false;
  let stopEnginePromise: Promise<void> | undefined;
  const stopEngineSafely = async (): Promise<void> => {
    stopEnginePromise ??= backend.stopEngine();
    try {
      await stopEnginePromise;
    } catch (error) {
      process.stderr.write(`[kimi-desktop-backend] engine stop failed: ${String(error)}\n`);
    }
  };
  async function shutdown(code: number, disposeEngine = false): Promise<void> {
    if (closing) {
      if (disposeEngine) await stopEngineSafely();
      return;
    }
    closing = true;
    try {
      if (disposeEngine) await stopEngineSafely();
      await backend.close();
      browserHost?.close();
    } finally {
      process.exit(code);
    }
  }

  const handleControlLine = (line: string): void => {
    let message: unknown;
    try {
      message = JSON.parse(line);
    } catch {
      return;
    }
    if (typeof message !== 'object' || message === null) return;
    const record = message as Record<string, unknown>;
    const type = record['type'];
    if (type === 'proxy.resolve.result') {
      const id = record['id'];
      if (typeof id !== 'number') return;
      const pending = proxyRequests.get(id);
      if (pending === undefined) return;
      proxyRequests.delete(id);
      const pac = record['pac'];
      if (typeof pac === 'string') {
        pending.resolve(pac);
        return;
      }
      const rawError = record['error'];
      const fields = typeof rawError === 'object' && rawError !== null
        ? rawError as Record<string, unknown>
        : {};
      const error = new Error(
        typeof fields['message'] === 'string' ? fields['message'] : 'Feedback proxy resolution failed',
      );
      if (typeof fields['name'] === 'string') error.name = fields['name'];
      if (typeof fields['code'] === 'string') Object.assign(error, { code: fields['code'] });
      pending.reject(error);
    } else if (type === 'engine.stop') {
      void shutdown(0, true);
    } else if (type === 'hosts.recover') {
      backend.recoverHosts();
    }
  };
  process.stdin.setEncoding('utf8');
  let controlBuffer = '';
  process.stdin.on('data', (chunk: string | Buffer) => {
    controlBuffer += String(chunk);
    let newline = controlBuffer.indexOf('\n');
    while (newline !== -1) {
      const line = controlBuffer.slice(0, newline).trim();
      controlBuffer = controlBuffer.slice(newline + 1);
      if (line !== '') handleControlLine(line);
      newline = controlBuffer.indexOf('\n');
    }
  });

  for (const signal of ['SIGINT', 'SIGTERM'] as const) {
    process.on(signal, () => void shutdown(0));
  }
}
