import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, realpath, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { TestkitError } from '#/errors';

export const UNUSUAL_PATH_PART = ' 测';

export function shortPathOf(longPath: string): string {
  if (process.platform !== 'win32') throw new TestkitError(`8.3 short names exist only on Windows, so ${longPath} has none here`);
  const result = spawnSync('cmd.exe', ['/d', '/u', '/v:off', '/s', '/c', '"for %I in ("%TESTKIT_LONG_PATH%") do @echo %~sI"'], {
    env: { ...process.env, TESTKIT_LONG_PATH: longPath },
    windowsVerbatimArguments: true,
  });
  const stderr = result.stderr.toString('utf16le').trim();
  if (result.status !== 0 || stderr !== '') {
    throw new TestkitError(`cmd.exe could not give the 8.3 short name of ${longPath} (exit ${result.status}): ${stderr}`, { cause: result.error });
  }
  const shortPath = result.stdout.toString('utf16le').trim();
  if (shortPath === longPath) {
    throw new TestkitError(`${longPath} has no 8.3 short name: every part already fits 8.3, or the volume does not create short names`);
  }
  return shortPath;
}


export interface TestHome {
  readonly root: string;
  readonly home: string;
  readonly dataDir: string;
  readonly workspace: string;
  remove(): Promise<void>;
}

export async function createTestHome(prefix = 'testkit'): Promise<TestHome> {
  const root = await mkdtemp(join(await realpath(tmpdir()), `${prefix}-`));
  const home = join(root, 'home');
  const dataDir = join(root, 'kimi-code-home');
  const workspace = join(root, 'workspace');
  await Promise.all([mkdir(home), mkdir(dataDir), mkdir(workspace)]);
  return {
    root,
    home,
    dataDir,
    workspace,
    remove: () => removeDirectory(root),
  };
}

export async function removeDirectory(path: string): Promise<void> {
  await rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
}

export function osHomeEnv(home: string): Record<string, string> {
  return {
    HOME: home,
    USERPROFILE: home,
    XDG_CONFIG_HOME: join(home, '.config'),
    XDG_CACHE_HOME: join(home, '.cache'),
    XDG_DATA_HOME: join(home, '.local', 'share'),
    APPDATA: join(home, 'AppData', 'Roaming'),
    LOCALAPPDATA: join(home, 'AppData', 'Local'),
  };
}
