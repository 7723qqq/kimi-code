import { describe, expect, it } from 'bun:test';

import {
  locateWindowsGitBash,
  probeHostEnvironment,
  probeHostEnvironmentFromNode,
  ProbeShellNotFoundError,
  type HostEnvironmentProbeDeps,
} from '#/_base/execEnv/environmentProbe';
import { shellPayloadExePath, shellPayloadPinOf } from '#/_base/execEnv/shellPayload';

interface StubOpts {
  readonly platform: string;
  readonly env?: Record<string, string | undefined>;
  readonly existingPaths?: readonly string[];
  readonly execFileResults?: Readonly<Record<string, string>>;
}

function stubDeps(opts: StubOpts): HostEnvironmentProbeDeps {
  const existing = new Set(opts.existingPaths ?? []);
  return {
    platform: opts.platform,
    arch: 'x86_64',
    release: '1.2.3',
    homeDir: 'C:\\Users\\me',
    env: opts.env ?? {},
    isFile: async (path: string) => existing.has(path),
    execFileText: async (file: string, args: readonly string[]) =>
      opts.execFileResults?.[execFileKey(file, args)],
  };
}

function execFileKey(file: string, args: readonly string[]): string {
  return [file, ...args].join('\0');
}

function expectedScopedShellPath(defaultHost: { readonly shellPath: string } | undefined): string {
  if (process.platform === 'win32') return process.execPath;
  return defaultHost?.shellPath ?? '';
}

function swallowDefaultProbeError(error: unknown): undefined {
  if (process.platform === 'win32' && error instanceof ProbeShellNotFoundError) return undefined;
  throw error;
}

describe('probeHostEnvironment', () => {
  it('continues to another Git installation when the host rejects the first shell', async () => {
    const portableGit = 'D:\\PortableGit\\cmd\\git.exe';
    const portableBash = 'D:\\PortableGit\\bin\\bash.exe';
    const installedBash = 'C:\\Program Files\\Git\\bin\\bash.exe';
    const host = stubDeps({
      platform: 'win32',
      env: { PATH: 'D:\\PortableGit\\cmd' },
      existingPaths: [portableGit, portableBash, installedBash],
      execFileResults: { [execFileKey(portableGit, ['--exec-path'])]: 'D:/PortableGit/mingw64/libexec/git-core' },
    });
    const probed: string[] = [];
    const selected = await locateWindowsGitBash(host, shell => {
      probed.push(shell);
      return Promise.resolve(shell === installedBash);
    });
    expect(selected).toBe(installedBash);
    expect(probed).toEqual([portableBash, installedBash]);
    await expect(probeHostEnvironment(host)).resolves.toMatchObject({ shellPath: portableBash });
  });

  it('can select Bash for a single Windows host without changing user shell discovery', async () => {
    const system = 'C:\\Program Files\\Git\\bin\\bash.exe';
    const bundled = 'D:\\Desktop\\usr\\bin\\bash.exe';
    const host = stubDeps({ platform: 'win32', env: { PATH: 'C:\\Windows\\System32' }, existingPaths: [system, bundled] });
    await expect(probeHostEnvironment({ ...host, windowsShellPath: bundled })).resolves.toMatchObject({ shellPath: bundled });
    await expect(probeHostEnvironment(host)).resolves.toMatchObject({ shellPath: system });
    expect(host.env).toEqual({ PATH: 'C:\\Windows\\System32' });
  });

  it('does not reuse or replace the default Node probe for a scoped Windows shell', async () => {
    const parent = probeHostEnvironmentFromNode();
    const explicit = probeHostEnvironmentFromNode(process.execPath);
    expect(explicit).not.toBe(parent);
    const [defaultHost, scoped] = await Promise.all([parent.catch(swallowDefaultProbeError), explicit]);
    expect(scoped.shellPath).toBe(expectedScopedShellPath(defaultHost));
    expect(probeHostEnvironmentFromNode()).toBe(parent);
  });

  it('resolves MSYS2 ucrt64 native git through git --exec-path', async () => {
    const gitExe = 'C:\\msys64\\ucrt64\\bin\\git.exe';
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\msys64\\ucrt64\\bin' },
        execFileResults: {
          [execFileKey(gitExe, ['--exec-path'])]: 'C:/msys64/ucrt64/libexec/git-core\n',
        },
        existingPaths: [gitExe, 'C:\\msys64\\usr\\bin\\bash.exe'],
      }),
    );
    expect(env.shellName).toBe('bash');
    expect(env.shellPath).toBe('C:\\msys64\\usr\\bin\\bash.exe');
  });

  it('resolves MSYS2 clang64 native git through git --exec-path', async () => {
    const gitExe = 'C:\\msys64\\clang64\\bin\\git.exe';
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\msys64\\clang64\\bin' },
        execFileResults: {
          [execFileKey(gitExe, ['--exec-path'])]: 'C:/msys64/clang64/libexec/git-core\n',
        },
        existingPaths: [gitExe, 'C:\\msys64\\usr\\bin\\bash.exe'],
      }),
    );
    expect(env.shellName).toBe('bash');
    expect(env.shellPath).toBe('C:\\msys64\\usr\\bin\\bash.exe');
  });

  it('resolves MSYS2 clangarm64 native git through git --exec-path', async () => {
    const gitExe = 'C:\\msys64\\clangarm64\\bin\\git.exe';
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\msys64\\clangarm64\\bin' },
        execFileResults: {
          [execFileKey(gitExe, ['--exec-path'])]: 'C:/msys64/clangarm64/libexec/git-core\n',
        },
        existingPaths: [gitExe, 'C:\\msys64\\usr\\bin\\bash.exe'],
      }),
    );
    expect(env.shellName).toBe('bash');
    expect(env.shellPath).toBe('C:\\msys64\\usr\\bin\\bash.exe');
  });

  it('throws ProbeShellNotFoundError when Git Bash is missing on Windows', async () => {
    const rejected: unknown = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\Windows\\System32' },
        existingPaths: [],
      }),
    ).catch((error: unknown) => error);

    expect(rejected).toBeInstanceOf(ProbeShellNotFoundError);
    const probeError = rejected as ProbeShellNotFoundError;
    expect(probeError.message).toContain('https://gitforwindows.org/');
    expect(probeError.message).toContain('kimi shells provision --bash');
    expect(probeError.message).not.toContain('Checked:');
    expect(probeError.checked.length).toBeGreaterThan(0);
    expect(probeError.checked.some((path) => path.includes('shells'))).toBe(true);
  });

  it('falls back to the provisioned bash payload when no system Git Bash exists', async () => {
    const kimiHome = 'D:\\kimi-home';
    const payloadExe = shellPayloadExePath(kimiHome, shellPayloadPinOf('bash'));
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\Windows\\System32', KIMI_CODE_HOME: kimiHome },
        existingPaths: [payloadExe],
      }),
    );
    expect(env.shellName).toBe('bash');
    expect(env.shellPath).toBe(payloadExe);
  });

  it('prefers the provisioned bash payload over system Git Bash', async () => {
    const kimiHome = 'D:\\kimi-home';
    const payloadExe = shellPayloadExePath(kimiHome, shellPayloadPinOf('bash'));
    const systemBash = 'C:\\Program Files\\Git\\bin\\bash.exe';
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\Windows\\System32', KIMI_CODE_HOME: kimiHome },
        existingPaths: [systemBash, payloadExe],
      }),
    );
    expect(env.shellPath).toBe(payloadExe);
  });
});

describe('probeHostEnvironment jsRuntimes', () => {
  it('detects bun and node on PATH with normalized versions, bun first', async () => {
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'linux',
        env: { PATH: '/usr/local/bin:/usr/bin' },
        existingPaths: ['/usr/local/bin/bun', '/usr/bin/node'],
        execFileResults: {
          [execFileKey('/usr/local/bin/bun', ['--version'])]: '1.4.0\n',
          [execFileKey('/usr/bin/node', ['--version'])]: 'v24.15.0\n',
        },
      }),
    );
    expect(env.jsRuntimes).toEqual([
      { name: 'bun', version: '1.4.0', path: '/usr/local/bin/bun' },
      { name: 'node', version: '24.15.0', path: '/usr/bin/node' },
    ]);
  });

  it('drops runtimes whose --version call fails', async () => {
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'linux',
        env: { PATH: '/usr/bin' },
        existingPaths: ['/usr/bin/bun'],
      }),
    );
    expect(env.jsRuntimes).toBeUndefined();
  });

  it('drops runtimes with unparsable --version output', async () => {
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'linux',
        env: { PATH: '/usr/bin' },
        existingPaths: ['/usr/bin/node'],
        execFileResults: {
          [execFileKey('/usr/bin/node', ['--version'])]: 'not-a-version\n',
        },
      }),
    );
    expect(env.jsRuntimes).toBeUndefined();
  });

  it('leaves jsRuntimes unset when no runtime is on PATH', async () => {
    const env = await probeHostEnvironment(
      stubDeps({ platform: 'linux', env: { PATH: '/bin' }, existingPaths: [] }),
    );
    expect(env.jsRuntimes).toBeUndefined();
  });

  it('resolves .exe binaries on Windows', async () => {
    const gitExe = 'C:\\Git\\cmd\\git.exe';
    const bashExe = 'C:\\Git\\bin\\bash.exe';
    const env = await probeHostEnvironment(
      stubDeps({
        platform: 'win32',
        env: { PATH: 'C:\\Tools;C:\\Git\\cmd' },
        execFileResults: {
          [execFileKey(gitExe, ['--exec-path'])]: 'C:/Git/libexec/git-core\n',
          [execFileKey('C:\\Tools\\bun.exe', ['--version'])]: '1.4.0\n',
        },
        existingPaths: [gitExe, bashExe, 'C:\\Tools\\bun.exe'],
      }),
    );
    expect(env.shellPath).toBe(bashExe);
    expect(env.jsRuntimes).toEqual([{ name: 'bun', version: '1.4.0', path: 'C:\\Tools\\bun.exe' }]);
  });
});
