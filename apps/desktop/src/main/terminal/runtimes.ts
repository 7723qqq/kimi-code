import { execFile } from 'node:child_process';
import { statSync } from 'node:fs';
import { posix, win32 } from 'node:path';
import { promisify } from 'node:util';
import {
  standardWindowsGitRoots,
  windowsGitExecutablesOnPath,
} from '@moonshot-ai/agent-core-v2/_base/execEnv/environmentProbe';
import { shellPayloadExePath, shellPayloadPinOf } from '@moonshot-ai/agent-core-v2/_base/execEnv/shellPayload';
import {
  selectTerminalRuntime,
  type TerminalProfile,
  type TerminalRuntime,
  type TerminalRuntimeCatalog,
} from '../../shared/terminal-activity';
import { resolveKimiHome } from '../home';
import { bundledRoot, resolveWindowsBashEnv } from '../server/windows-bash-runtime';
import { MSYS2_BASH_CANDIDATES } from '../system/msys2';

interface RuntimePaths {
  windows: boolean;
  env: NodeJS.ProcessEnv;
  defaultShell: string;
  bundledBash?: string;
  managedPowerShell?: string;
  managedBash?: string;
  isFile: (path: string) => boolean;
}

function systemPaths(defaultShell: string): RuntimePaths {
  const windows = process.platform === 'win32';
  const managed = (kind: 'pwsh' | 'bash'): string | undefined => windows
    ? shellPayloadExePath(resolveKimiHome(), shellPayloadPinOf(kind))
    : undefined;
  return {
    windows,
    defaultShell,
    env: process.env,
    bundledBash: windows ? win32.join(bundledRoot(), 'usr', 'bin', 'bash.exe') : undefined,
    managedPowerShell: managed('pwsh'),
    managedBash: managed('bash'),
    isFile: path => {
      try { return statSync(path).isFile(); } catch { return false; }
    },
  };
}

/** Only the main process maps profile IDs to executable paths. Never accept a renderer path. */
export function terminalRuntimePaths(paths: RuntimePaths): TerminalRuntimeCatalog {
  const { windows, env, defaultShell, isFile } = paths;
  const path = windows ? win32 : posix;
  const dirs = (env['PATH'] ?? env['Path'] ?? '').split(path.delimiter)
    .map(dir => dir.trim().replaceAll(/^"|"$/g, '')).filter(dir => path.isAbsolute(dir));
  const runtimes: TerminalRuntime[] = [];
  function add(shell: TerminalRuntime['shell'], source: TerminalRuntime['source'], name: string, file?: string): void {
    if (file) runtimes.push({ shell, source, name, path: file, version: null });
  }
  const first = (candidates: Array<string | undefined>): string | undefined =>
    candidates.find(file => file !== undefined && path.isAbsolute(file) && isFile(file));
  if (windows) {
    add('pwsh', 'internal', 'PowerShell 7', first([paths.managedPowerShell]));
    const bundled = first([paths.bundledBash]);
    if (bundled) add('bash', 'internal', 'MSYS2 Bash', bundled);
    else add('bash', 'internal', 'Portable Git Bash', first([paths.managedBash]));
    const programFiles = env['ProgramFiles'] ?? 'C:\\Program Files';
    add('pwsh', 'system', 'PowerShell 7', first([
      win32.join(programFiles, 'PowerShell', '7', 'pwsh.exe'),
      ...dirs.map(dir => win32.join(dir, 'pwsh.exe')),
    ]));
    // Do not pick the WSL launcher in System32 or a relative executable in a workspace.
    const gitRoots = windowsGitExecutablesOnPath(dirs.join(';'))
      .filter(isFile)
      .map(file => win32.dirname(file).replace(/\\(?:(?:mingw64|usr)\\)?(?:bin|cmd)$/i, ''));
    const git = first([...gitRoots, ...standardWindowsGitRoots(env)].flatMap(root => [
      win32.join(root, 'usr', 'bin', 'bash.exe'), win32.join(root, 'bin', 'bash.exe'),
    ]));
    if (git) add('bash', 'system', 'Git Bash', git);
    else add('bash', 'system', 'MSYS2 Bash', first([
      ...MSYS2_BASH_CANDIDATES,
      ...dirs.filter(dir => /\\msys\d*\\usr\\bin$/i.test(dir)).map(dir => win32.join(dir, 'bash.exe')),
    ]));
  } else {
    add('pwsh', 'system', 'PowerShell 7', first(dirs.map(dir => posix.join(dir, 'pwsh'))));
    add('bash', 'system', 'Bash', first([...dirs.map(dir => posix.join(dir, 'bash')), '/bin/bash']));
  }
  add('default', 'system', path.basename(defaultShell).replace(/\.exe$/i, ''), defaultShell);
  return { windows, runtimes };
}

export function parseTerminalVersion(shell: TerminalRuntime['shell'], output: string): string | null {
  if (shell === 'pwsh') return /^PowerShell\s+(7\.\d+\.\d+(?:-[\w.-]+)?)/im.exec(output)?.[1] ?? null;
  if (shell === 'bash') return /^GNU bash,\s+version\s+(\d+\.\d+(?:\.\d+)?)/im.exec(output)?.[1] ?? null;
  return null;
}

async function probe(runtime: TerminalRuntime): Promise<TerminalRuntime> {
  if (runtime.shell === 'default') return runtime;
  try {
    const { stdout } = await promisify(execFile)(runtime.path, ['--version'], {
      windowsHide: true, timeout: 2000, maxBuffer: 64 * 1024,
      env: { ...process.env, LC_ALL: 'C', BASH_ENV: '/dev/null', POWERSHELL_UPDATECHECK: 'Off' },
    });
    return { ...runtime, version: parseTerminalVersion(runtime.shell, stdout) };
  } catch {
    return runtime;
  }
}

/** Listing is read-only: in particular, don't prepare the per-TEMP MSYS2 cache here. */
export async function listTerminalRuntimes(defaultShell: string): Promise<TerminalRuntimeCatalog> {
  const catalog = terminalRuntimePaths(systemPaths(defaultShell));
  return { windows: catalog.windows, runtimes: await Promise.all(catalog.runtimes.map(probe)) };
}

/** Resolve again at launch so a removed runtime or a newly installed preference takes effect. */
export async function resolveTerminalRuntime(
  profile: TerminalProfile | undefined,
  defaultShell: string,
): Promise<{ runtime: TerminalRuntime; env: NodeJS.ProcessEnv }> {
  const paths = systemPaths(defaultShell);
  const selected = selectTerminalRuntime(terminalRuntimePaths(paths), profile);
  if (!selected) throw new Error(`Requested terminal is not installed: ${profile?.shell} (${profile?.source})`);
  const env = { ...paths.env };
  if (paths.windows && selected.shell === 'bash') {
    const key = Object.keys(env).find(name => name.toUpperCase() === 'PATH') ?? 'PATH';
    if (selected.path === paths.bundledBash) {
      const overrides = await resolveWindowsBashEnv({ env: { ...env, KIMI_SHELL_PATH: selected.path } });
      if (!overrides) throw new Error('Bundled Windows Bash unavailable');
      Object.assign(env, overrides);
      selected.path = overrides.KIMI_SHELL_PATH;
    } else {
      const bin = win32.dirname(selected.path);
      const root = bin.replace(/\\(?:usr\\)?bin$/i, '');
      env[key] = [win32.join(root, 'usr', 'bin'), win32.join(root, 'mingw64', 'bin'), bin, env[key]]
        .filter(Boolean).join(';');
      env['KIMI_SHELL_PATH'] = selected.path;
      env['HOME'] ??= env['USERPROFILE'];
    }
    env['CHERE_INVOKING'] = '1';
  }
  return { runtime: await probe(selected), env };
}
