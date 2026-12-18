import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { platform } from 'node:os';
import { join } from 'node:path';

import {
  ensureFdPath as locateFdPath,
  fdArchiveUrl,
  getFdAssetName,
} from '@moonshot-ai/agent-core-v2';

import { getBinDir, getDataDir } from '#/utils/paths';
import { resolveCommandPath } from '#/utils/process/resolve-command';
import { currentKimiRegion } from '#/utils/region';

export { fdArchiveUrl, getFdAssetName };

const CANDIDATES = ['fd', 'fdfind'];
const PROBE_TIMEOUT_MS = 10_000;

export interface FdSpawnResult {
  readonly status: number | null;
}

export type FdSpawnSync = (
  command: string,
  args: readonly string[],
  options: { readonly stdio: 'ignore' | 'pipe' },
) => FdSpawnResult;

export interface FdDetectDeps {
  readonly spawnSync: FdSpawnSync;
  readonly resolveCommandPath: (command: string) => string | undefined;
  readonly platform: NodeJS.Platform;
  readonly binDir: () => string;
}

export interface FdEnsureDeps {
  readonly locateFdPath: typeof locateFdPath;
  readonly execFile: typeof execFile;
  readonly shareDir: () => string;
  readonly resolveRegion: typeof currentKimiRegion;
  readonly resolveSystemCandidate: typeof resolveCommandPath;
}

export function createFdDetectDeps(overrides: Partial<FdDetectDeps> = {}): FdDetectDeps {
  return {
    spawnSync: (command, args, options) => {
      try {
        const result = Bun.spawnSync({
          cmd: [command, ...args],
          stdout: options.stdio === 'pipe' ? 'pipe' : 'ignore',
          stderr: options.stdio === 'pipe' ? 'pipe' : 'ignore',
          windowsHide: true,
        });
        return { status: result.exitCode };
      } catch {
        return { status: null };
      }
    },
    resolveCommandPath: (command) => resolveCommandPath(command),
    platform: platform(),
    binDir: () => getBinDir(),
    ...overrides,
  };
}

export function detectFdPath(overrides: Partial<FdDetectDeps> = {}): string | null {
  const deps = createFdDetectDeps(overrides);
  const managed = getManagedFdPath(deps);
  if (managed !== null) return managed;
  return detectSystemFdPath(deps);
}

export async function ensureFdPath(overrides: Partial<FdEnsureDeps> = {}): Promise<string | null> {
  const locate = overrides.locateFdPath ?? locateFdPath;
  const runExecFile = overrides.execFile ?? execFile;
  const shareDir = overrides.shareDir ?? getDataDir;
  const resolveRegion = overrides.resolveRegion ?? currentKimiRegion;
  const resolveSystemCandidate = overrides.resolveSystemCandidate ?? resolveCommandPath;
  try {
    const resolution = await locate(
      {
        exec: (args) =>
          new Promise((resolvePromise) => {
            const [command, ...rest] = args;
            if (command === undefined) {
              resolvePromise({ exitCode: -1 });
              return;
            }
            runExecFile(command, [...rest], { timeout: PROBE_TIMEOUT_MS }, (error) => {
              if (error === null) {
                resolvePromise({ exitCode: 0 });
                return;
              }
              const { code } = error as NodeJS.ErrnoException & { code?: string | number };
              resolvePromise({ exitCode: typeof code === 'number' ? code : -1 });
            });
          }),
      },
      {
        shareDir: shareDir(),
        preferCached: true,
        allowDownload: true,
        resolveRegion,
        resolveSystemCandidate,
      },
    );
    return resolution.path;
  } catch {
    return null;
  }
}

function detectSystemFdPath(deps: FdDetectDeps): string | null {
  for (const name of CANDIDATES) {
    const commandPath = deps.resolveCommandPath(name);
    if (commandPath === undefined) continue;
    try {
      const result = deps.spawnSync(commandPath, ['--version'], { stdio: 'ignore' });
      if (result.status === 0) return commandPath;
    } catch {}
  }
  return null;
}

function getManagedFdPath(deps: FdDetectDeps): string | null {
  const binaryPath = getManagedFdBinaryPath(deps);
  if (!existsSync(binaryPath)) return null;
  try {
    const result = deps.spawnSync(binaryPath, ['--version'], { stdio: 'ignore' });
    return result.status === 0 ? binaryPath : null;
  } catch {
    return null;
  }
}

function getManagedFdBinaryPath(deps: FdDetectDeps): string {
  return join(deps.binDir(), deps.platform === 'win32' ? 'fd.exe' : 'fd');
}
