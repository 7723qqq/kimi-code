import { mkdir, mkdtemp, readFile, readdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, it, vi } from 'vitest';
import { removeDirectory, until, writeKimiConfig } from '@moonshot-ai/testkit/fixtures';
import { KapClient } from '@moonshot-ai/testkit/kap';
import { bash, fakeModelConfig, say, startFakeModel } from '@moonshot-ai/testkit/model';

import { startDesktopServer } from '../../../src/main/server/embedded-server';
import { desktopServerSecret } from '../../../src/main/server/server-auth';

const appRoot = fileURLToPath(new URL('../../..', import.meta.url));

vi.mock('electron', () => ({
  app: { getVersion: () => '1.2.3', isPackaged: false, getAppPath: () => appRoot },
  nativeTheme: { shouldUseDarkColors: false },
  session: { defaultSession: { resolveProxy: () => Promise.resolve('DIRECT') } },
}));
vi.mock('../../../src/main/app/identity', () => ({
  resolveDesktopHostIdentity: () => ({ deviceId: 'device-1' }),
}));
vi.mock('../../../src/main/app/ui-state', () => ({
  shouldReportFirstLaunch: () => false,
  markFirstLaunchReported: vi.fn<() => void>(),
}));
vi.mock('../../../src/main/browser/browser-host-bridge', () => ({
  startBrowserHostBridge: () => Promise.resolve(undefined),
}));
vi.mock('../../../src/main/diagnostics/log', () => ({
  log: {
    info: (...args: unknown[]) => {
      console.log('[log.info]', ...args);
    },
    warn: (...args: unknown[]) => {
      console.error('[log.warn]', ...args);
    },
    error: (...args: unknown[]) => {
      console.error('[log.error]', ...args);
    },
  },
  launchId: () => 'launch-id',
  launchChannel: () => 'stable',
}));
vi.mock('../../../src/main/diagnostics/track', () => ({
  getRuntimeLocale: () => 'en',
  setDesktopTrackImpl: vi.fn<(impl: unknown) => void>(),
}));
vi.mock('../../../src/main/diagnostics/system-metrics', () => ({
  startDesktopSystemMetrics: vi.fn<() => void>(),
  stopDesktopSystemMetrics: vi.fn<() => void>(),
}));
vi.mock('../../../src/main/server/feedback-proxy', () => ({
  createDesktopFeedbackProxyResolver: () => undefined,
}));
vi.mock('../../../src/main/server/windows-bash-runtime', () => ({
  resolveWindowsBashEnv: () => Promise.resolve(undefined),
  logWindowsBashSelection: () => Promise.resolve(),
  pruneUnusedWindowsBashRuntimes: () => Promise.resolve(),
}));

interface WireRecord {
  readonly type: string;
  readonly info?: { readonly taskId: string; readonly status: string };
}

async function wireOf(home: string, sessionId: string): Promise<readonly WireRecord[]> {
  const files = await readdir(join(home, 'sessions'), { recursive: true });
  const wire = files.find((file) => file.includes(sessionId) && file.endsWith(join('agents', 'main', 'wire.jsonl')));
  if (wire === undefined) return [];
  const text = await readFile(join(home, 'sessions', wire), 'utf8');
  return text.split('\n').filter((line) => line.trim() !== '').map((line) => JSON.parse(line) as WireRecord);
}

it('stops the engine before it kills child processes, so a command it kills is not reported to the model as a failure', async () => {
  const root = await mkdtemp(join(tmpdir(), 'desktop-kill-children-'));
  const home = join(root, 'home');
  const workspace = join(root, 'workspace');
  await Promise.all([mkdir(home), mkdir(workspace)]);
  vi.stubEnv('KIMI_CODE_HOME', home);
  const model = await startFakeModel();
  let handle: Awaited<ReturnType<typeof startDesktopServer>> | undefined;
  try {
    await writeKimiConfig(home, fakeModelConfig(model));
    handle = await startDesktopServer({});
    const server = handle;
    const kap = new KapClient({ origin: () => server.origin, token: () => desktopServerSecret() });
    model.script(bash({ command: 'sleep 300', description: 'Run the long build', run_in_background: true }), say('The build is running.'));
    const session = await kap.createSession({ cwd: workspace });
    await kap.prompt(session.id, 'Start the long build in the background.', { permissionMode: 'yolo' });
    await until('the turn to end with the build still running', async () => {
      const current = await kap.session(session.id);
      return `${current.activity}/${String(current.last_turn_outcome)}` === 'background/completed';
    });

    await server.stopChildProcesses?.();

    const ended = await until('the killed build to be recorded', async () =>
      (await wireOf(home, session.id)).find((record) => record.type === 'task.terminated'),
    { timeoutMs: 3_000 });
    expect(ended.info?.status).toBe('killed');
    await server.close();
    handle = undefined;
    model.verify();
  } finally {
    await handle?.close();
    await model.close();
    await removeDirectory(root);
  }
}, 30_000);
