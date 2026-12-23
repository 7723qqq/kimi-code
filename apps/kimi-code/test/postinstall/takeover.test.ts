import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { existsSync } from 'node:fs';
import {
  chmod,
  mkdir,
  mkdtemp,
  readFile,
  readlink,
  realpath,
  rm,
  symlink,
  writeFile,
} from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';

import {
  isPythonLauncher,
  isSystemOwnedDir,
  renameTargetFor,
} from '../../scripts/postinstall/migrate.mjs';
import { executableCandidates } from '../../scripts/postinstall/platform.mjs';
import {
  detectPackageManager,
  isGlobalInstall,
  ownPackageRoot,
} from '../../scripts/postinstall/reach.mjs';
import { ensureKimiCommand } from '../../scripts/postinstall/takeover.mjs';

let root: string;
const savedEnv = new Map<string, string | undefined>();

function setEnv(key: string, value: string | undefined): void {
  if (!savedEnv.has(key)) savedEnv.set(key, process.env[key]);
  if (value === undefined) delete process.env[key];
  else process.env[key] = value;
}

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), 'postinstall-'));
  for (const key of [
    'npm_config_global',
    'pnpm_config_global',
    'npm_config_location',
    'npm_config_user_agent',
    'npm_config_argv',
  ]) {
    setEnv(key, undefined);
  }
});

afterEach(async () => {
  for (const [key, value] of savedEnv) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
  savedEnv.clear();
  await rm(root, { recursive: true, force: true });
});

const python =
  '#!/usr/bin/python3\nimport sys\nfrom kimi_cli.__main__ import main\nsys.exit(main())\n';

describe.skipIf(process.platform === 'win32')('global CLI takeover', () => {
  let entry: string;
  let bin: string;
  let uv: string;
  let old: string;
  let backup: string;
  let env: {
    UV_TOOL_BIN_DIR: string;
    PIPX_BIN_DIR: string;
    VIRTUAL_ENV?: string;
    CONDA_PREFIX?: string;
  };

  beforeEach(async () => {
    root = await realpath(root);
    const dist = join(root, 'lib', 'node_modules', '@moonshot-ai', 'kimi-code', 'dist');
    bin = join(root, 'bin');
    uv = join(root, 'uv');
    const pipx = join(root, 'pipx');
    old = join(uv, 'kimi');
    backup = join(uv, 'kimi-legacy');
    env = { UV_TOOL_BIN_DIR: uv, PIPX_BIN_DIR: pipx };
    await mkdir(dist, { recursive: true });
    await mkdir(bin);
    await mkdir(uv);
    await mkdir(pipx);
    entry = join(dist, 'main.mjs');
    await writeFile(entry, '#!/usr/bin/env node\n', { mode: 0o755 });
    await symlink(entry, join(bin, 'kimi'));
    await writeFile(old, python, { mode: 0o755 });
  });

  const install = (...dirs: string[]) =>
    ensureKimiCommand(entry, dirs.join(delimiter), { fix: true, env });

  async function pnpmInstall() {
    const home = join(root, 'pnpm');
    const pkg = join(home, 'global', '5', 'node_modules', '@moonshot-ai', 'kimi-code');
    const target = join(pkg, 'dist', 'main.mjs');
    const local = join(pkg, 'node_modules', '.bin');
    const global = join(home, 'kimi');
    await mkdir(join(pkg, 'dist'), { recursive: true });
    await mkdir(local, { recursive: true });
    await writeFile(target, '#!/usr/bin/env node\n', { mode: 0o755 });
    await symlink(target, join(local, 'kimi'));
    const pnpmEnv = {
      ...env,
      PNPM_HOME: home,
      npm_config_global: 'true',
      npm_config_user_agent: 'pnpm/10.11.0 npm/? node/v22.0.0',
    };
    return {
      home,
      local,
      global,
      target,
      run: (dirs = [local, uv, home], extra: Record<string, string | undefined> = {}) =>
        ensureKimiCommand(target, dirs.join(delimiter), {
          fix: true,
          pm: 'pnpm',
          env: { ...pnpmEnv, ...extra },
        }),
    };
  }

  it('rejects edited or spoofed pnpm launchers before moving the old command', async () => {
    const { global, run } = await pnpmInstall();
    const pnpmShim =
      '#!/bin/sh\n' +
      'basedir=$(dirname "$(echo "$0" | sed -e \'s,\\\\,/,g\')")\n' +
      'if [ -x "$basedir/node" ]; then\n' +
      '  exec "$basedir/node" "$basedir/global/5/node_modules/@moonshot-ai/kimi-code/dist/main.mjs" "$@"\n' +
      'else\n' +
      '  exec node "$basedir/global/5/node_modules/@moonshot-ai/kimi-code/dist/main.mjs" "$@"\n' +
      'fi\n';
    for (const wrapper of [
      pnpmShim.replace('dist/main.mjs', 'dist/other.mjs'),
      pnpmShim.replace('  exec node ', '  export KIMI_SHARE_DIR=/mine\n  exec node '),
      pnpmShim.replace('if [ -x', 'exit 0\nif [ -x'),
      '#!/bin/sh\n# @moonshot-ai/kimi-code/dist/main.mjs\nexit 0\n',
    ]) {
      await writeFile(global, wrapper, { mode: 0o755 });
      expect(() => run()).toThrow('PATH');
      expect(await readFile(global, 'utf8')).toBe(wrapper);
      expect(await readFile(old, 'utf8')).toBe(python);
      expect(existsSync(backup)).toBe(false);
    }
  });

  it('does not create a pnpm link for a custom launcher, a taken backup or a non-executable entry', async () => {
    const { global, run, target } = await pnpmInstall();
    await writeFile(old, '#!/bin/sh\necho user\n');
    expect(() => run()).toThrow(old);
    expect(existsSync(global)).toBe(false);
    await writeFile(old, python);
    await writeFile(backup, 'user backup');
    expect(() => run()).toThrow('existing kimi-legacy');
    expect(existsSync(global)).toBe(false);
    await rm(backup);
    await chmod(target, 0o644);
    expect(() => run()).toThrow();
    expect(existsSync(global)).toBe(false);
    expect(await readFile(old, 'utf8')).toBe(python);
  });

  it('keeps a global launcher ahead of a project link even when that link runs the same pnpm package', async () => {
    const { global, local, run, target } = await pnpmInstall();
    const project = join(root, 'project-bin');
    await mkdir(project);
    await symlink(target, join(project, 'kimi'));
    expect(() => run([local, uv, project])).toThrow('PATH');
    expect(existsSync(global)).toBe(false);
    expect(await readFile(old, 'utf8')).toBe(python);
  });

  it('makes the registered pnpm package reachable before moving the old command when bin linking runs last', async () => {
    const { global, run, target } = await pnpmInstall();
    expect(run()).toMatchObject({ command: global, backup });
    expect(await realpath(global)).toBe(target);
    expect(await readFile(backup, 'utf8')).toBe(python);
  });

  it('never relies on a lifecycle .bin or fills an occupied, unreachable or redirected pnpm bin', async () => {
    const { global, home, local, run } = await pnpmInstall();
    expect(() => run([local, uv])).toThrow();
    expect(() => run([uv, home])).toThrow();
    expect(() => run([local, uv, home], { npm_config_global_bin_dir: root })).toThrow();
    expect(() => run([local, uv, home], { npm_config_bin_links: '' })).toThrow();
    expect(existsSync(global)).toBe(false);
    await symlink('missing', global);
    expect(() => run()).toThrow();
    expect(await readlink(global)).toBe('missing');
    expect(await readFile(old, 'utf8')).toBe(python);
    expect(existsSync(backup)).toBe(false);
  });

  it('backs up only the launcher ahead of this installation and checks the new winner', async () => {
    const behind = join(env.PIPX_BIN_DIR, 'kimi');
    await writeFile(behind, python, { mode: 0o755 });
    const result = install(uv, bin, env.PIPX_BIN_DIR);
    expect(result.command).toBe(join(bin, 'kimi'));
    expect(result.backup).toBe(backup);
    expect(existsSync(old)).toBe(false);
    expect(await readFile(backup, 'utf8')).toBe(python);
    expect(await readFile(behind, 'utf8')).toBe(python);
    expect(install(uv, bin, env.PIPX_BIN_DIR).backup).toBeUndefined();
  });

  it('does nothing when two old launchers precede the new command', async () => {
    const second = join(env.PIPX_BIN_DIR, 'kimi');
    await writeFile(second, python, { mode: 0o755 });
    expect(() => install(uv, env.PIPX_BIN_DIR, bin)).toThrow('PATH');
    for (const file of [old, second]) expect(await readFile(file, 'utf8')).toBe(python);
    expect(existsSync(backup)).toBe(false);
  });

  it.each([
    ['a Python launcher', python],
    ['a custom wrapper', 'user-managed wrapper'],
  ])('leaves both files alone when %s already occupies kimi-legacy', async (_, contents) => {
    await writeFile(backup, contents);
    expect(() => install(uv, bin)).toThrow('existing kimi-legacy');
    expect(await readFile(backup, 'utf8')).toBe(contents);
    expect(await readFile(old, 'utf8')).toBe(python);
  });

  it('never falls through to another old launcher when a backup cannot be created', async () => {
    if (process.getuid?.() === 0) return;
    const second = join(env.PIPX_BIN_DIR, 'kimi');
    await writeFile(second, python, { mode: 0o755 });
    await chmod(uv, 0o555);
    try {
      expect(() => install(uv, bin, env.PIPX_BIN_DIR)).toThrow('Could not switch');
      for (const file of [old, second]) expect(await readFile(file, 'utf8')).toBe(python);
      expect(existsSync(backup)).toBe(false);
    } finally {
      await chmod(uv, 0o755);
    }
  });

  it('preserves an unrelated program and never touches a later Python launcher', async () => {
    const other = join(env.PIPX_BIN_DIR, 'kimi');
    const wrapper = '#!/bin/sh\n# uses kimi_cli\necho mine\n';
    await writeFile(other, wrapper, { mode: 0o755 });
    expect(() => install(env.PIPX_BIN_DIR, uv, bin)).toThrow(other);
    expect(() => install(env.PIPX_BIN_DIR, bin)).toThrow(other);
    expect(await readFile(other, 'utf8')).toBe(wrapper);
    expect(await readFile(old, 'utf8')).toBe(python);
  });

  it('leaves the only working command when npm is not on PATH', async () => {
    expect(() => install(uv)).toThrow('Run this installation directly');
    expect(await readFile(old, 'utf8')).toBe(python);
    expect(() => install(env.PIPX_BIN_DIR)).toThrow('No kimi command');
    expect(install(bin, uv).backup).toBeUndefined();
    expect(existsSync(old)).toBe(true);
  });

  it.each(['VIRTUAL_ENV', 'CONDA_PREFIX', 'pyvenv.cfg', 'conda-meta', 'unconfigured'] as const)(
    'does not move project or environment launchers (%s)',
    async (marker) => {
      const prefix = join(root, 'project');
      const dir = join(prefix, 'bin');
      await mkdir(dir, { recursive: true });
      const local = join(dir, 'kimi');
      await writeFile(local, python, { mode: 0o755 });
      if (marker !== 'unconfigured') env.UV_TOOL_BIN_DIR = dir;
      if (marker === 'VIRTUAL_ENV' || marker === 'CONDA_PREFIX') env[marker] = prefix;
      if (marker === 'pyvenv.cfg') await writeFile(join(prefix, marker), '');
      if (marker === 'conda-meta') await mkdir(join(prefix, marker));
      expect(() => install(dir, bin)).toThrow(local);
      expect(await readFile(local, 'utf8')).toBe(python);
      expect(existsSync(join(dir, 'kimi-legacy'))).toBe(false);
    },
  );
});

describe('package-manager and own-root detection', () => {
  it('requires a console entry in a Windows launcher, even if the executable mentions kimi_cli', async () => {
    const exe = join(root, 'kimi.exe');
    await writeFile(exe, 'MZ...kimi_cli');
    expect(isPythonLauncher(exe, 'win32')).toBe(false);
    const header = 'MZ...PK\x03\x04' + '\0'.repeat(26) + '__main__.py';
    const body = python.slice(python.indexOf('\n') + 1);
    await writeFile(exe, header + body + 'PK\x01\x02');
    expect(isPythonLauncher(exe, 'win32')).toBe(true);
    await writeFile(exe, header + 'import os\n' + body + 'PK\x01\x02');
    expect(isPythonLauncher(exe, 'win32')).toBe(false);
  });

  it('detects the package manager from npm_config_user_agent', () => {
    setEnv('npm_config_user_agent', 'pnpm/9.1.0 npm/? node/v22.0.0 darwin arm64');
    expect(detectPackageManager()).toBe('pnpm');
    setEnv('npm_config_user_agent', 'yarn/1.22.22 npm/? node/v22.0.0 darwin arm64');
    expect(detectPackageManager()).toBe('yarn');
    setEnv('npm_config_user_agent', 'npm/11.0.0 node/v22.0.0 darwin arm64');
    expect(detectPackageManager()).toBe('npm');
  });

  it('gates on the documented global-install signals', () => {
    expect(isGlobalInstall()).toBe(false);
    setEnv('npm_config_global', 'true');
    expect(isGlobalInstall()).toBe(true);
    setEnv('npm_config_global', undefined);
    setEnv('npm_config_location', 'global');
    expect(isGlobalInstall()).toBe(true);
    setEnv('npm_config_location', undefined);
    setEnv('pnpm_config_global', 'true');
    expect(isGlobalInstall()).toBe(true);
  });

  it('locates the own package root from a nested start dir', async () => {
    const pkg = join(root, 'pkgroot');
    await mkdir(join(pkg, 'scripts', 'postinstall'), { recursive: true });
    await writeFile(join(pkg, 'package.json'), '{}', 'utf-8');
    expect(await ownPackageRoot(join(pkg, 'scripts', 'postinstall'))).toBe(await realpath(pkg));
  });
});

describe('windows forms (platform injection, host-agnostic)', () => {
  it('expands PATHEXT candidates for kimi', () => {
    const candidates = executableCandidates('kimi', 'win32');
    expect(candidates).toContain('kimi');
    expect(candidates).toContain('kimi.exe');
    expect(candidates).toContain('kimi.cmd');
    expect(executableCandidates('kimi', 'linux')).toEqual(['kimi']);
  });

  it('preserves the extension in the rename target', () => {
    expect(renameTargetFor('C:\\Users\\me\\.local\\bin\\kimi.exe', 'win32')).toBe(
      'C:\\Users\\me\\.local\\bin\\kimi-legacy.exe',
    );
    expect(renameTargetFor('C:\\Users\\me\\.local\\bin\\kimi', 'win32')).toBe(
      'C:\\Users\\me\\.local\\bin\\kimi-legacy',
    );
    expect(renameTargetFor('/home/me/.local/bin/kimi', 'linux')).toBe(
      '/home/me/.local/bin/kimi-legacy',
    );
  });

  it('classifies system-owned dirs from drive-letter and UNC forms', () => {
    expect(isSystemOwnedDir('C:\\Program Files\\kimi\\kimi.exe', 'win32')).toBe(true);
    expect(isSystemOwnedDir('c:\\programdata\\uv\\kimi.exe', 'win32')).toBe(true);
    expect(isSystemOwnedDir('C:\\Users\\me\\.local\\bin\\kimi.exe', 'win32')).toBe(false);
    expect(isSystemOwnedDir('D:\\tools\\kimi.exe', 'win32')).toBe(false);
    expect(isSystemOwnedDir('\\\\server\\share\\tools\\kimi.exe', 'win32')).toBe(false);
  });
});
