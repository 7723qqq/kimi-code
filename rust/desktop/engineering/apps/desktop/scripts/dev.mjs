#!/usr/bin/env bun
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

import electron from 'electron';
import { createServer } from 'vite';

import { startPluginMarketplaceServer } from '../../kimi-code/scripts/dev-plugin-marketplace-server.mjs';
import { closeDevServer } from './dev-shutdown.mjs';

const desktopDir = fileURLToPath(new URL('..', import.meta.url));
const DEV_RELAUNCH_EXIT_CODE = 75;
const MARKETPLACE_ENV = 'KIMI_CODE_PLUGIN_MARKETPLACE_URL';
const EXTERNAL_MARKETPLACE_ENV = 'KIMI_CODE_DEV_MARKETPLACE_URL';

function run(cmd, args, extraEnv) {
  return new Promise((resolvePromise, reject) => {
    const env = { ...process.env, ...extraEnv };
    const child =
      process.platform === 'win32'
        ? spawn(`${cmd} ${args.join(' ')}`, { cwd: desktopDir, stdio: 'inherit', shell: true, env })
        : spawn(cmd, args, { cwd: desktopDir, stdio: 'inherit', env });
    child.on('error', reject);
    child.on('exit', (code) => {
      if (code === 0) resolvePromise();
      else reject(new Error(`${cmd} ${args.join(' ')} exited with code ${code}`));
    });
  });
}

let marketplaceServer;
const childEnv = { ...process.env };
const externalUrl = process.env[EXTERNAL_MARKETPLACE_ENV]?.trim();
if (externalUrl !== undefined && externalUrl.length > 0) {
  childEnv[MARKETPLACE_ENV] = externalUrl;
  process.stdout.write(`[dev] using external plugin marketplace: ${externalUrl}\n`);
} else if (process.env['KIMI_CODE_DEV_MARKETPLACE'] !== '0' && !process.env[MARKETPLACE_ENV]?.trim()) {
  marketplaceServer = await startPluginMarketplaceServer();
  childEnv[MARKETPLACE_ENV] = marketplaceServer.marketplaceUrl;
  childEnv['KIMI_CODE_PLUGIN_MARKETPLACE_FROM_DEV_SERVER'] = '1';
  process.stdout.write(`[dev] plugin marketplace dev server: ${marketplaceServer.marketplaceUrl}\n`);
}

const server = await createServer({
  configFile: fileURLToPath(new URL('../vite.renderer.config.ts', import.meta.url)),
});
await server.listen();
const address = server.httpServer?.address();
const port =
  typeof address === 'object' && address !== null ? address.port : server.config.server.port;
const devUrl = `http://127.0.0.1:${port}/`;
process.stdout.write(`[dev] renderer dev server: ${devUrl}\n`);

let stopping = false;
let shuttingDown = false;
let activeElectronChild = null;

async function shutdown(code) {
  if (shuttingDown) return;
  shuttingDown = true;
  await Promise.allSettled([closeDevServer(server), marketplaceServer?.close()]);
  process.exit(code);
}

try {
  await run('bun', ['x', '--bun', 'tsdown'], { KIMI_DESKTOP_DEV: '1' });
} catch (error) {
  process.stderr.write(`[dev] tsdown build failed: ${String(error)}\n`);
  await shutdown(1);
}

const extraArgs = process.argv.slice(2);
if (extraArgs[0] === '--') extraArgs.shift();
const electronArgs = [...extraArgs, '.'];

function launchElectron() {
  const child = spawn(electron, electronArgs, {
    cwd: desktopDir,
    stdio: 'inherit',
    env: {
      ...childEnv,
      KIMI_RENDERER_DEV_URL: devUrl,
      KIMI_DESKTOP_DEV_SUPERVISOR: '1',
    },
  });
  activeElectronChild = child;
  child.on('exit', (code) => {
    if (!stopping && code === DEV_RELAUNCH_EXIT_CODE) {
      process.stdout.write('[dev] relaunching Electron...\n');
      launchElectron();
      return;
    }
    void shutdown(code ?? 0);
  });
}

launchElectron();

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    stopping = true;
    if (activeElectronChild === null || activeElectronChild.exitCode !== null) {
      void shutdown(0);
      return;
    }
    activeElectronChild.kill(signal);
  });
}
