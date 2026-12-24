import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, existsSync } from 'node:fs';
import { cp, link, mkdir, mkdtemp, open, readdir, realpath, rename, rm, stat, symlink, utimes } from 'node:fs/promises';
import { userInfo } from 'node:os';
import { win32 } from 'node:path';
import { promisify } from 'node:util';
import { app } from 'electron';
import { ProbeShellNotFoundError } from '@moonshot-ai/agent-core-v2/_base/execEnv/environmentProbe';
import { log } from '../diagnostics/log';

interface WindowsBashRuntimeEnv extends Readonly<Record<string, string>> {
  readonly KIMI_SHELL_PATH: string;
}

const GIT_EXEC_PATH_TIMEOUT_MS = 5_000;

const MINGW_PREFIX_SET: ReadonlySet<string> = new Set([
  'mingw32',
  'mingw64',
  'ucrt64',
  'clang64',
  'clangarm64',
]);

type WindowsGitProbe = {
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly isFile: (path: string) => Promise<boolean>;
  readonly execFileText: (
    file: string,
    args: readonly string[],
    timeoutMs: number,
  ) => Promise<string | undefined>;
};

function normalizeWindowsPath(path: string): string {
  return path.replaceAll('/', '\\');
}

function isAbsoluteWindowsPath(path: string): boolean {
  return win32.isAbsolute(normalizeWindowsPath(path));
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

function windowsGitExecutablesOnPath(pathEnv: string | undefined): readonly string[] {
  const directories = (pathEnv ?? '').split(';').map(entry => entry.trim());
  return dedupeWindowsPaths(directories.filter(isAbsoluteWindowsPath).map(dir => win32.join(dir, 'git.exe')));
}

function standardWindowsGitRoots(env: Readonly<Record<string, string | undefined>>): string[] {
  const roots = ['C:\\Program Files\\Git', 'C:\\Program Files (x86)\\Git'];
  const localAppData = env['LOCALAPPDATA']?.trim();
  if (localAppData) roots.push(win32.join(localAppData, 'Programs', 'Git'));
  return roots;
}

function gitBashCandidatesFromGitRoot(root: string): readonly string[] {
  return [
    win32.normalize(win32.join(root, 'bin', 'bash.exe')),
    win32.normalize(win32.join(root, 'usr', 'bin', 'bash.exe')),
  ];
}

function gitBashCandidatesFromGitExe(gitExe: string): readonly string[] | undefined {
  const normalizedGitExe = win32.normalize(normalizeWindowsPath(gitExe));
  const gitDir = win32.dirname(normalizedGitExe);
  const gitDirName = win32.basename(gitDir).toLowerCase();
  if (gitDirName !== 'cmd' && gitDirName !== 'bin') {
    return undefined;
  }
  return gitBashCandidatesFromGitRoot(win32.dirname(gitDir));
}

function gitBashCandidatesFromGitExecPath(execPath: string): readonly string[] {
  const normalized = win32.normalize(normalizeWindowsPath(execPath));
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

  return gitBashCandidatesFromGitRoot(win32.join(normalized, '..', '..'));
}

async function execFileText(
  file: string,
  args: readonly string[],
  timeoutMs: number,
): Promise<string | undefined> {
  return new Promise((resolve) => {
    execFile(
      file,
      [...args],
      { encoding: 'utf8', timeout: timeoutMs, windowsHide: true },
      (error, stdout) => {
        if (error !== null) {
          resolve(undefined);
          return;
        }
        resolve(stdout);
      },
    );
  });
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

async function* windowsGitBashCandidates(deps: WindowsGitProbe): AsyncGenerator<string> {
  const override = deps.env['KIMI_SHELL_PATH']?.trim();
  if (override) yield override;

  for (const gitExe of windowsGitExecutablesOnPath(deps.env['PATH'])) {
    if (!await deps.isFile(gitExe)) continue;
    const inferred = gitBashCandidatesFromGitExe(gitExe);
    if (inferred !== undefined) yield* inferred;

    const gitExecPath = await readGitExecPath(deps, gitExe);
    if (gitExecPath !== undefined) yield* gitBashCandidatesFromGitExecPath(gitExecPath);
  }

  for (const root of standardWindowsGitRoots(deps.env)) yield* gitBashCandidatesFromGitRoot(root);
}

async function locateWindowsGitBash(
  deps: WindowsGitProbe,
  accept?: (shell: string) => Promise<boolean>,
): Promise<string> {
  const checked: string[] = [];
  const seen = new Set<string>();
  for await (const candidate of windowsGitBashCandidates(deps)) {
    const key = win32.normalize(candidate).toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    checked.push(candidate);
    if (await deps.isFile(candidate) && (!accept || await accept(candidate))) return candidate;
  }

  throw new ProbeShellNotFoundError(
    'Git Bash was not found on this Windows host. Install Git for Windows from https://gitforwindows.org/ or set KIMI_SHELL_PATH to a bash.exe.',
    checked,
  );
}

interface WindowsBashRuntimeOptions {
  readonly platform?: string;
  readonly env?: Readonly<Record<string, string | undefined>>;
  readonly runtimeRoot?: string;
  readonly packaged?: boolean;
  readonly appPath?: string;
  readonly resourcesPath?: string;
  readonly fileExists?: (path: string) => boolean;
  readonly checkSystemBash?: typeof checkSystemBash;
}

const requiredFiles = [
  'usr\\bin\\bash.exe',
  'usr\\bin\\sh.exe',
  'usr\\bin\\cygpath.exe',
  'usr\\bin\\msys-2.0.dll',
];

function normalizedPath(path: string): string {
  return win32.normalize(path).replace(/[\\/]+$/, '').toLowerCase();
}

function bundledRoot(options: WindowsBashRuntimeOptions = {}): string {
  return options.runtimeRoot ?? ((options.packaged ?? app.isPackaged)
    ? win32.join(options.resourcesPath ?? process.resourcesPath, 'windows-bash')
    : win32.join(options.appPath ?? app.getAppPath(), 'resources-stage', 'windows-bash'));
}

function runtimeCache(): string {
  return win32.join(app.getPath('userData'), 'windows-bash');
}

async function canonicalPath(path: string): Promise<string> {
  return normalizedPath(await realpath(path).catch(() => path));
}

async function sameDirectory(left: string, right: string): Promise<boolean> {
  if (normalizedPath(left) === normalizedPath(right)) return true;
  const [canonicalLeft, canonicalRight] = await Promise.all([canonicalPath(left), canonicalPath(right)]);
  return canonicalLeft === canonicalRight;
}

async function bundledShellName(shellPath: string, options?: WindowsBashRuntimeOptions): Promise<string | undefined> {
  const shell = await canonicalPath(shellPath);
  const root = shell.replace(/\\(?:usr\\)?bin\\(?:bash|sh)\.exe$/, '');
  if (root === shell) return undefined;
  if (root === await canonicalPath(bundledRoot(options))) return win32.basename(shell);
  const cache = await canonicalPath(runtimeCache());
  return /^[a-f0-9]{64}$/.test(win32.relative(cache, root)) ? win32.basename(shell) : undefined;
}

export async function logWindowsBashSelection(shellPath: string): Promise<void> {
  const override = process.env['KIMI_SHELL_PATH']?.trim();
  const bundled = (await bundledShellName(shellPath)) !== undefined;
  const usedOverride = override && (normalizedPath(shellPath) === normalizedPath(override) || (bundled && await bundledShellName(override)));
  const source = usedOverride ? 'override' : bundled ? 'fallback' : 'system';
  log.info(`[kimi-desktop] Windows Bash selected bundled=${bundled} source=${source} path="${shellPath}"`);
}

function checkRuntime(root: string, fileExists: (path: string) => boolean): void {
  for (const relative of requiredFiles) {
    if (!fileExists(win32.join(root, relative))) {
      throw new Error(`Windows Bash runtime is incomplete at ${root}: missing ${relative}`);
    }
  }
}

async function checkSystemBash(shell: string, env: NodeJS.ProcessEnv, temp: string): Promise<boolean> {
  const probe = [
    'set -e -o pipefail',
    'find . -maxdepth 0 -print >/dev/null',
    'printf "ok\\nok\\n" | sort -u | sed -n "1p" | awk \'{print}\' | grep -qx ok',
    'mktemp --version >/dev/null',
    'cygpath -aw -C UTF8 /tmp',
  ].join('\n');
  try {
    const { stdout } = await promisify(execFile)(shell, ['--noprofile', '--norc', '-c', probe], {
      env: { ...env, BASH_ENV: '/dev/null' }, windowsHide: true, timeout: 4_000, maxBuffer: 64 * 1024,
    });
    return await sameDirectory(stdout.trim(), temp);
  } catch {
    return false;
  }
}

async function rootForTemp(root: string, temp: string): Promise<string> {
  const manifest = await stat(win32.join(root, 'source-manifest.json'), { bigint: true });
  const key = createHash('sha256').update(JSON.stringify([
    root, temp, app.getVersion(), String(manifest.ino), String(manifest.ctimeNs),
  ])).digest('hex');
  const cache = runtimeCache();
  const destination = win32.join(cache, key);
  if (existsSync(destination)) {
    const now = new Date();
    await utimes(destination, now, now).catch(() => {});
    return destination;
  }
  await mkdir(cache, { recursive: true });
  const staging = await mkdtemp(win32.join(cache, '.prepare-'));
  try {
    const sharedDirectories = new Set([win32.join(root, 'usr', 'share'), win32.join(root, 'usr', 'lib')]);
    await cp(root, staging, {
      recursive: true,
      mode: constants.COPYFILE_FICLONE,
      filter: async (from, to) => {
        if (!sharedDirectories.has(from)) return true;
        try {
          await symlink(from, to, 'junction');
        } catch {
          return true;
        }
        return false;
      },
    });
    try {
      await rename(staging, destination);
    } catch (error) {
      if (!existsSync(destination)) throw error;
    }
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
  return destination;
}

let cacheCleanup: Promise<void> | undefined;

export function pruneUnusedWindowsBashRuntimes(shellPath: string): Promise<void> {
  if (!app.isPackaged || !app.hasSingleInstanceLock()) return Promise.resolve();
  return cacheCleanup ??= canonicalPath(shellPath).then(pruneRuntimeCache);
}

async function pruneRuntimeCache(shell: string): Promise<void> {
  const cache = runtimeCache();
  const guard = win32.join(cache, '.prune-msys.dll');
  await rm(guard, { force: true }).catch(() => {});
  const oldest = Date.now() - 7 * 24 * 60 * 60 * 1_000;
  for (const entry of await readdir(cache, { withFileTypes: true }).catch(() => [])) {
    if (!entry.isDirectory() || !/^(?:\.retired-)?[a-f0-9]{64}$/.test(entry.name)) continue;
    const dir = win32.join(cache, entry.name);
    if (shell.startsWith((await canonicalPath(dir)) + '\\')) continue;
    try {
      if (entry.name.startsWith('.retired-')) {
        await rm(dir, { recursive: true, force: true });
        continue;
      }
      if ((await stat(dir)).mtimeMs > oldest || !existsSync(win32.join(dir, 'source-manifest.json'))) continue;
      const retired = win32.join(cache, '.retired-' + entry.name);
      await link(win32.join(dir, 'usr', 'bin', 'msys-2.0.dll'), guard);
      try {
        const dll = await open(guard, 'r+');
        try {
          await rename(dir, retired);
        } finally {
          await dll.close();
        }
      } finally {
        await rm(guard);
      }
      await rm(retired, { recursive: true, force: true });
    } catch { continue; }
  }
}

export async function resolveWindowsBashEnv(options: WindowsBashRuntimeOptions = {}): Promise<WindowsBashRuntimeEnv | undefined> {
  if ((options.platform ?? process.platform) !== 'win32') return undefined;
  const env = options.env ?? process.env;
  const shellKey = Object.keys(env).find((name) => name.toUpperCase() === 'KIMI_SHELL_PATH');
  const override = shellKey && env[shellKey]?.trim();
  const shellName = override ? await bundledShellName(override, options) : undefined;
  const fileExists = options.fileExists ?? existsSync;
  if (!shellName && override && fileExists(override)) return { KIMI_SHELL_PATH: override };
  const pathKey = Object.keys(env).find((name) => name.toUpperCase() === 'PATH') ?? 'PATH';
  const standardTemp = win32.join(userInfo().homedir, 'AppData', 'Local', 'Temp');
  const temp = win32.resolve(env['TMP'] || env['TEMP'] || env['USERPROFILE'] || env['SystemRoot'] || standardTemp);
  const redirected = !await sameDirectory(temp, win32.resolve(standardTemp));
  if (!shellName && !redirected) {
    try {
      const shellPath = await locateWindowsGitBash({
        env: { ...env, PATH: env[pathKey] },
        isFile: async path => fileExists(path),
        execFileText,
      }, shell => (options.checkSystemBash ?? checkSystemBash)(shell, env, temp));
      return { KIMI_SHELL_PATH: shellPath };
    } catch (error) {
      if (!(error instanceof ProbeShellNotFoundError)) throw error;
    }
  }
  const root = bundledRoot(options);
  checkRuntime(root, fileExists);
  const runtimeRoot = redirected ? await rootForTemp(root, temp) : root;
  if (runtimeRoot !== root) checkRuntime(runtimeRoot, fileExists);
  const binDir = win32.join(runtimeRoot, 'usr', 'bin');
  const entries = env[pathKey]?.split(';').filter(Boolean) ?? [];
  if (!windowsGitExecutablesOnPath(env[pathKey]).some(fileExists)) {
    const gitCmd = standardWindowsGitRoots(env).map(dir => win32.join(dir, 'cmd'))
      .find(dir => fileExists(win32.join(dir, 'git.exe')));
    if (gitCmd) entries.push(gitCmd);
  }
  const normalizedBin = normalizedPath(binDir);
  const bundled = (entry: string) => normalizedPath(entry) === normalizedBin;
  const runtime = {
    KIMI_SHELL_PATH: win32.join(binDir, shellName ?? 'bash.exe'),
    [pathKey]: [entries.find(bundled) ?? binDir, ...entries.filter(entry => !bundled(entry))].join(';'),
  };
  const home = env['HOMEDRIVE'] && env['HOMEPATH']
    ? win32.join(env['HOMEDRIVE'], env['HOMEPATH'])
    : env['USERPROFILE'];
  if (!env['HOME'] && home) runtime['HOME'] = home;
  return runtime;
}
