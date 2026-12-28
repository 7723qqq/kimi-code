import { constants as fsConstants } from 'node:fs';
import { access } from 'node:fs/promises';
import * as nodeOs from 'node:os';
import * as nodePath from 'node:path';

import { findShellPayloadPin, resolveShellPayloadHome, shellPayloadExePath } from './shellPayload';

export type OsKind = string;
export type ShellName = 'bash' | 'sh';
export type PathClass = 'posix' | 'win32';

export class ProbeShellNotFoundError extends Error {
  readonly checked: readonly string[];

  constructor(message: string, checked: readonly string[]) {
    super(message);
    this.name = 'ProbeShellNotFoundError';
    this.checked = checked;
  }
}

export interface JsRuntimeInfo {
  readonly name: 'bun' | 'node';
  readonly version: string;
  readonly path: string;
}

export interface HostEnvironmentInfo {
  readonly osKind: OsKind;
  readonly osArch: string;
  readonly osVersion: string;
  readonly shellName: ShellName;
  readonly shellPath: string;
  readonly pathClass: PathClass;
  readonly homeDir: string;
  readonly cwd?: string;
  readonly tempDir?: string;
  readonly jsRuntimes?: ReadonlyArray<JsRuntimeInfo>;}

export interface HostEnvironmentProbeDeps {
  readonly platform: string;
  readonly arch: string;
  readonly release: string;
  readonly homeDir: string;
  readonly env: Record<string, string | undefined>;
  readonly windowsShellPath?: string;
  readonly isFile: (path: string) => Promise<boolean>;
  readonly execFileText: (
    file: string,
    args: readonly string[],
    timeoutMs: number,
  ) => Promise<string | undefined>;
}

const GIT_EXEC_PATH_TIMEOUT_MS = 5_000;

const MINGW_PREFIX_SET: ReadonlySet<string> = new Set([
  'mingw32',
  'mingw64',
  'ucrt64',
  'clang64',
  'clangarm64',
]);

function resolveOsKind(platform: string): OsKind {
  switch (platform) {
    case 'darwin':
      return 'macOS';
    case 'linux':
      return 'Linux';
    case 'win32':
      return 'Windows';
    default:
      return platform;
  }
}

export async function probeHostEnvironment(
  deps: HostEnvironmentProbeDeps,
): Promise<HostEnvironmentInfo> {
  const osKind = resolveOsKind(deps.platform);
  const [base, jsRuntimes] = await Promise.all([
    probeBaseEnvironment(deps, osKind),
    probeJsRuntimes(deps),
  ]);
  return jsRuntimes.length > 0 ? { ...base, jsRuntimes } : base;
}

async function probeBaseEnvironment(
  deps: HostEnvironmentProbeDeps,
  osKind: OsKind,
): Promise<HostEnvironmentInfo> {
  const osArch = deps.arch;
  const osVersion = deps.release;
  const pathClass: PathClass = deps.platform === 'win32' ? 'win32' : 'posix';

  if (deps.platform === 'win32') {
    const shellPath = await locateWindowsGitBash({
      env: deps.env,
      windowsShellPath: deps.windowsShellPath,
      homeDir: deps.homeDir,
      isFile: deps.isFile,
      execFileText: deps.execFileText,
    });
    return {
      osKind,
      osArch,
      osVersion,
      shellName: 'bash',
      shellPath,
      pathClass,
      homeDir: deps.homeDir,
    };
  }

  const candidates: readonly string[] = ['/bin/bash', '/usr/bin/bash', '/usr/local/bin/bash'];
  let found: string | undefined;
  for (const p of candidates) {
    if (await deps.isFile(p)) {
      found = p;
      break;
    }
  }
  if (found !== undefined) {
    return {
      osKind,
      osArch,
      osVersion,
      shellName: 'bash',
      shellPath: found,
      pathClass,
      homeDir: deps.homeDir,
    };
  }
  return {
    osKind,
    osArch,
    osVersion,
    shellName: 'sh',
    shellPath: '/bin/sh',
    pathClass,
    homeDir: deps.homeDir,
  };
}

type WindowsGitProbe = Pick<
  HostEnvironmentProbeDeps,
  'env' | 'windowsShellPath' | 'isFile' | 'execFileText'
> & {
  readonly homeDir?: string;
};

export async function locateWindowsGitBash(
  deps: WindowsGitProbe,
  accept?: (shell: string) => Promise<boolean>,
): Promise<string> {
  const checked: string[] = [];
  const seen = new Set<string>();
  for await (const candidate of windowsGitBashCandidates(deps)) {
    const key = nodePath.win32.normalize(candidate).toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    checked.push(candidate);
    if (await deps.isFile(candidate) && (!accept || await accept(candidate))) return candidate;
  }

  throw new ProbeShellNotFoundError(
    'Git Bash was not found on this Windows host. Run `kimi shells provision --bash` to install the bundled bash payload, install Git for Windows from https://gitforwindows.org/, or set KIMI_SHELL_PATH to a bash.exe.',
    checked,
  );
}

async function* windowsGitBashCandidates(deps: WindowsGitProbe): AsyncGenerator<string> {
  const override = (deps.windowsShellPath ?? deps.env['KIMI_SHELL_PATH'])?.trim();
  if (override) yield override;

  for (const candidate of provisionedBashCandidates(deps)) yield candidate;

  for (const gitExe of windowsGitExecutablesOnPath(deps.env['PATH'])) {
    if (!await deps.isFile(gitExe)) continue;
    const inferred = gitBashCandidatesFromGitExe(gitExe);
    if (inferred !== undefined) yield* inferred;

    const gitExecPath = await readGitExecPath(deps, gitExe);
    if (gitExecPath !== undefined) yield* gitBashCandidatesFromGitExecPath(gitExecPath);
  }

  for (const root of standardWindowsGitRoots(deps.env)) yield* gitBashCandidatesFromGitRoot(root);
}

export function standardWindowsGitRoots(env: NodeJS.ProcessEnv): string[] {
  const roots = ['C:\\Program Files\\Git', 'C:\\Program Files (x86)\\Git'];
  const localAppData = env['LOCALAPPDATA']?.trim();
  if (localAppData) roots.push(nodePath.win32.join(localAppData, 'Programs', 'Git'));
  return roots;
}

function provisionedBashCandidates(deps: Pick<WindowsGitProbe, 'env' | 'homeDir'>): readonly string[] {
  const pin = findShellPayloadPin('bash');
  if (pin === undefined) return [];
  const kimiHome = resolveShellPayloadHome(deps.env, deps.homeDir ?? nodeOs.homedir());
  return [shellPayloadExePath(kimiHome, pin)];
}

async function readGitExecPath(
  deps: WindowsGitProbe,
  gitExe: string,
): Promise<string | undefined> {
  const stdout = await deps.execFileText(gitExe, ['--exec-path'], GIT_EXEC_PATH_TIMEOUT_MS);
  if (stdout === undefined) return undefined;

  for (const line of stdout.split(/\r?\n/)) {
    const execPath = line.trim();
    if (execPath.length > 0) {
      return execPath;
    }
  }
  return undefined;
}

function gitBashCandidatesFromGitExe(gitExe: string): readonly string[] | undefined {
  const normalizedGitExe = nodePath.win32.normalize(normalizeWindowsPath(gitExe));
  const gitDir = nodePath.win32.dirname(normalizedGitExe);
  const gitDirName = nodePath.win32.basename(gitDir).toLowerCase();
  if (gitDirName !== 'cmd' && gitDirName !== 'bin') {
    return undefined;
  }
  return gitBashCandidatesFromGitRoot(nodePath.win32.dirname(gitDir));
}

function gitBashCandidatesFromGitExecPath(execPath: string): readonly string[] {
  const normalized = nodePath.win32.normalize(normalizeWindowsPath(execPath));
  const parts = normalized.split('\\');
  for (let i = parts.length - 1; i >= 0; i -= 1) {
    const segment = parts[i]?.toLowerCase();
    if (segment !== undefined && MINGW_PREFIX_SET.has(segment)) {
      const root = parts.slice(0, i).join('\\');
      if (root.length > 0) {
        return gitBashCandidatesFromGitRoot(root);
      }
    }
  }

  return gitBashCandidatesFromGitRoot(nodePath.win32.join(normalized, '..', '..'));
}

function gitBashCandidatesFromGitRoot(root: string): readonly string[] {
  return [
    nodePath.win32.normalize(nodePath.win32.join(root, 'bin', 'bash.exe')),
    nodePath.win32.normalize(nodePath.win32.join(root, 'usr', 'bin', 'bash.exe')),
  ];
}

function normalizeWindowsPath(path: string): string {
  return path.replaceAll('/', '\\');
}

function isAbsoluteWindowsPath(path: string): boolean {
  return nodePath.win32.isAbsolute(normalizeWindowsPath(path));
}

function dedupeWindowsPaths(paths: readonly string[]): readonly string[] {
  const deduped: string[] = [];
  const seen = new Set<string>();
  for (const path of paths) {
    const key = normalizeWindowsPath(path).toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    deduped.push(path);
  }
  return deduped;
}

let cachedProbe: Promise<HostEnvironmentInfo> | undefined;

export function probeHostEnvironmentFromNode(windowsShellPath?: string): Promise<HostEnvironmentInfo> {
  if (windowsShellPath === undefined && cachedProbe !== undefined) return cachedProbe;
  const platform = process.platform;
  const env = process.env as Record<string, string | undefined>;
  const isFile = async (path: string): Promise<boolean> => {
    try {
      await access(path, fsConstants.F_OK);
      return true;
    } catch {
      return false;
    }
  };
  const probe = probeHostEnvironment({
    platform,
    arch: process.arch,
    release: nodeOs.release(),
    homeDir: nodeOs.homedir(),
    env,
    windowsShellPath,
    isFile,
    execFileText,
  });
  if (windowsShellPath === undefined) cachedProbe = probe;
  return probe;
}

export function windowsGitExecutablesOnPath(pathEnv: string | undefined): readonly string[] {
  const directories = (pathEnv ?? '').split(';').map((entry) => entry.trim());
  return dedupeWindowsPaths(
    directories.filter(isAbsoluteWindowsPath).map((dir) => nodePath.win32.join(dir, 'git.exe')),
  );
}

async function findExecutablesOnPath(
  name: string,
  pathEnv: string | undefined,
  platform: string,
  isFile: (p: string) => Promise<boolean>,
): Promise<readonly string[]> {
  if (pathEnv === undefined || pathEnv.length === 0) return [];
  const listSep = platform === 'win32' ? ';' : ':';
  const dirSep = platform === 'win32' ? '\\' : '/';
  const paths: string[] = [];
  for (const rawDir of pathEnv.split(listSep)) {
    const dir = rawDir.trim();
    if (dir.length === 0) continue;
    if (platform === 'win32' && !isAbsoluteWindowsPath(dir)) continue;
    const candidate = dir.endsWith(dirSep) ? `${dir}${name}` : `${dir}${dirSep}${name}`;
    if (await isFile(candidate)) {
      paths.push(candidate);
    }
  }
  return platform === 'win32' ? dedupeWindowsPaths(paths) : paths;
}

const JS_RUNTIME_PROBE_TIMEOUT_MS = 3_000;

async function probeJsRuntimes(
  deps: HostEnvironmentProbeDeps,
): Promise<ReadonlyArray<JsRuntimeInfo>> {
  const runtimes = await Promise.all(
    [
      { name: 'bun' as const, binary: deps.platform === 'win32' ? 'bun.exe' : 'bun' },
      { name: 'node' as const, binary: deps.platform === 'win32' ? 'node.exe' : 'node' },
    ].map(async ({ name, binary }) => {
      const executable = (
        await findExecutablesOnPath(binary, deps.env['PATH'], deps.platform, deps.isFile)
      )[0];
      if (executable === undefined) return;
      const version = parseRuntimeVersion(
        await deps.execFileText(executable, ['--version'], JS_RUNTIME_PROBE_TIMEOUT_MS),
      );
      if (version === undefined) return;
      return { name, version, path: executable };
    }),
  );
  return runtimes.filter((runtime) => runtime !== undefined);
}

function parseRuntimeVersion(stdout: string | undefined): string | undefined {
  if (stdout === undefined) return undefined;
  for (const line of stdout.split(/\r?\n/)) {
    const match = /^v?(\d+\.\d+\.\d+(?:[-+][^\s]+)?)/.exec(line.trim());
    if (match?.[1] !== undefined) return match[1];
  }
  return undefined;
}

export async function execFileText(
  file: string,
  args: readonly string[],
  timeoutMs: number,
): Promise<string | undefined> {
  try {
    const proc = Bun.spawn([file, ...args], {
      stdout: 'pipe',
      stderr: 'ignore',
      timeout: timeoutMs,
      windowsHide: true,
    });
    const stdout = await new Response(proc.stdout).text();
    const code = await proc.exited;
    if (code !== 0) return undefined;
    return stdout;
  } catch {
    return undefined;
  }
}
