import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { platform } from 'node:os';
import { join } from 'node:path';

import { ensureFdPath as locateFdPath } from '@moonshot-ai/agent-core-v2/os/backends/host/tools/fdLocator';
import type { KimiRegion } from '@moonshot-ai/kimi-code-oauth';

import { getBinDir, getDataDir } from '#/utils/paths';
import { resolveCommandPath } from '#/utils/process/resolve-command';
import { currentKimiRegion } from '#/utils/region';

export {
  fdArchiveUrl,
  getFdAssetName,
} from '@moonshot-ai/agent-core-v2/os/backends/host/tools/fdLocator';

const CANDIDATES = ['fd', 'fdfind'];
const PROBE_TIMEOUT_MS = 10_000;

export interface FdSpawnResult {
  readonly status: number | null;
  readonly error?: { readonly message: string } | undefined;
  readonly stderr?: { toString(): string } | undefined;
}

export type FdSpawnSync = (
  command: string,
  args: readonly string[],
  options: { readonly stdio: 'ignore' | 'pipe' },
) => FdSpawnResult;

export type FdExecFileCallbackError = Error & { readonly code?: string | number | null };

export type FdExecFile = (
  command: string,
  args: readonly string[],
  options: { readonly timeout: number },
  callback: (error: FdExecFileCallbackError | null) => void,
) => void;

export interface FdDetectDeps {
  readonly spawnSync: FdSpawnSync;
  readonly execFile: FdExecFile;
  readonly resolveCommandPath: (command: string) => string | undefined;
  readonly platform: NodeJS.Platform;
  readonly binDir: () => string;
  readonly dataDir: () => string;
  readonly locateFdPath: typeof locateFdPath;
  readonly resolveRegion: () => KimiRegion | undefined;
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
        const stderrBytes = result.stderr;
        return {
          status: result.exitCode,
          error: undefined,
          stderr:
            stderrBytes === undefined || stderrBytes.length === 0
              ? undefined
              : { toString: () => new TextDecoder().decode(stderrBytes) },
        };
      } catch (error) {
        return {
          status: null,
          error: { message: error instanceof Error ? error.message : String(error) },
          stderr: undefined,
        };
      }
    },
    execFile: (command, args, options, callback) => {
      execFile(command, [...args], options, (error) => {
        callback(error);
      });
    },
    resolveCommandPath: (command) => resolveCommandPath(command),
    platform: platform(),
    binDir: () => getBinDir(),
    dataDir: () => getDataDir(),
    locateFdPath: (probe, options) => locateFdPath(probe, options),
    resolveRegion: () => currentKimiRegion(),
    ...overrides,
  };
}

export function detectFdPath(overrides: Partial<FdDetectDeps> = {}): string | null {
  const deps = createFdDetectDeps(overrides);
  const managed = getManagedFdPath(deps);
  if (managed !== null) return managed;
  return detectSystemFdPath(deps);
}

export async function ensureFdPath(overrides: Partial<FdDetectDeps> = {}): Promise<string | null> {
  const deps = createFdDetectDeps(overrides);
  try {
    const resolution = await deps.locateFdPath(
      {
        exec: (args) =>
          new Promise((resolvePromise) => {
            const [command, ...rest] = args;
            if (command === undefined) {
              resolvePromise({ exitCode: -1 });
              return;
            }
            deps.execFile(command, rest, { timeout: PROBE_TIMEOUT_MS }, (error) => {
              if (error === null) {
                resolvePromise({ exitCode: 0 });
                return;
              }
              const { code } = error;
              resolvePromise({ exitCode: typeof code === 'number' ? code : -1 });
            });
          }),
      },
      {
        shareDir: deps.dataDir(),
        preferCached: true,
        allowDownload: true,
        resolveRegion: deps.resolveRegion,
        resolveSystemCandidate: deps.resolveCommandPath,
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
