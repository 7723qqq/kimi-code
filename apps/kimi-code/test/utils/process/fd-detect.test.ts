import { afterEach, describe, expect, it, mock } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
  detectFdPath,
  ensureFdPath,
  fdArchiveUrl,
  getFdAssetName,
  type FdDetectDeps,
  type FdExecFile,
  type FdSpawnSync,
} from '#/utils/process/fd-detect';

let tempDirs: string[] = [];

afterEach(() => {
  for (const dir of tempDirs) {
    rmSync(dir, { recursive: true, force: true });
  }
  tempDirs = [];
});

function makeTempDir(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function recordingSpawn(
  calls: { command: string; args: readonly string[]; stdio: string }[],
  status: number,
): FdSpawnSync {
  return (command, args, options) => {
    calls.push({ command, args, stdio: options.stdio });
    return { status };
  };
}

function resolveFdCommand(name: string): string | undefined {
  return name === 'fd' ? '/usr/bin/fd' : undefined;
}

function createExecFileMock() {
  return mock(
    (
      command: string,
      _args: readonly string[],
      _options: { readonly timeout: number },
      callback: (error: (Error & { readonly code?: string | number }) | null) => void,
    ) => {
      if (command === '/usr/bin/fd') callback(null);
      else if (command === '/missing/fd') {
        callback(Object.assign(new Error('EACCES'), { code: 'EACCES' }));
      } else callback(Object.assign(new Error('exit 2'), { code: 2 }));
    },
  );
}

describe('getFdAssetName', () => {
  it('returns the macOS arm64 asset name', () => {
    expect(getFdAssetName('darwin', 'arm64')).toBe('fd-v10.4.2-aarch64-apple-darwin.tar.gz');
  });

  it('returns the macOS x64 asset name pinned to the available upstream release', () => {
    expect(getFdAssetName('darwin', 'x64')).toBe('fd-v10.3.0-x86_64-apple-darwin.tar.gz');
  });

  it('returns the Linux x64 musl asset name', () => {
    expect(getFdAssetName('linux', 'x64')).toBe('fd-v10.4.2-x86_64-unknown-linux-musl.tar.gz');
  });

  it('returns the Windows x64 asset name', () => {
    expect(getFdAssetName('win32', 'x64')).toBe('fd-v10.4.2-x86_64-pc-windows-msvc.zip');
  });

  it('returns the OpenHarmony arm64 asset name and regional CDN URLs', () => {
    const asset = getFdAssetName('openharmony', 'arm64');
    expect(asset).toBe('fd-v10.4.2-aarch64-unknown-linux-ohos.tar.gz');
    expect(getFdAssetName('openharmony', 'x64')).toBeNull();
    expect(fdArchiveUrl(asset!, () => 'mainland-cn')).toBe(
      'https://code.kimi.com/kimi-code/fd/fd-v10.4.2-aarch64-unknown-linux-ohos.tar.gz',
    );
    expect(fdArchiveUrl(asset!, () => 'global')).toBe(
      'https://code.kimi.ai/kimi-code/fd/fd-v10.4.2-aarch64-unknown-linux-ohos.tar.gz',
    );
  });

  it('returns null for unsupported platforms or architectures', () => {
    expect(getFdAssetName('freebsd', 'x64')).toBeNull();
    expect(getFdAssetName('darwin', 'arm')).toBeNull();
  });
});

describe('detectFdPath', () => {
  it('returns the absolute resolved path for a system fd binary', () => {
    const binDir = makeTempDir('kimi-fd-bin-');
    const calls: { command: string; args: readonly string[]; stdio: string }[] = [];

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'linux',
      resolveCommandPath: (name) => (name === 'fd' ? '/usr/local/bin/fd' : undefined),
      spawnSync: recordingSpawn(calls, 0),
    });

    expect(detected).toBe('/usr/local/bin/fd');
    expect(calls).toEqual([{ command: '/usr/local/bin/fd', args: ['--version'], stdio: 'ignore' }]);
  });

  it('prefers the managed fd binary in the injected bin dir', () => {
    const binDir = makeTempDir('kimi-fd-bin-');
    writeFileSync(join(binDir, 'fd'), '#!/bin/sh\necho fd 10.4.2\n');
    const probed: string[] = [];

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'linux',
      resolveCommandPath: () => '/usr/local/bin/fd',
      spawnSync: (command) => {
        probed.push(command);
        return { status: 0 };
      },
    });

    expect(detected).toBe(join(binDir, 'fd'));
    expect(probed).toEqual([join(binDir, 'fd')]);
  });

  it('looks for fd.exe on a Windows platform', () => {
    const binDir = makeTempDir('kimi-fd-bin-');
    writeFileSync(join(binDir, 'fd.exe'), 'MZ');

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'win32',
      resolveCommandPath: () => undefined,
      spawnSync: () => ({ status: 0 }),
    });

    expect(detected).toBe(join(binDir, 'fd.exe'));
  });

  it('falls back to a system fd when the managed binary is not runnable', () => {
    const binDir = makeTempDir('kimi-fd-bin-');
    const managed = join(binDir, 'fd');
    writeFileSync(managed, '#!/bin/sh\nexit 1\n');
    const calls: { command: string; args: readonly string[]; stdio: string }[] = [];

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'linux',
      resolveCommandPath: (name) => (name === 'fdfind' ? '/usr/bin/fdfind' : undefined),
      spawnSync: (command, args, options) => {
        calls.push({ command, args, stdio: options.stdio });
        return { status: command === managed ? 1 : 0 };
      },
    });

    expect(detected).toBe('/usr/bin/fdfind');
    expect(calls.map((call) => call.command)).toEqual([managed, '/usr/bin/fdfind']);
  });

  it('returns null when neither a managed nor a system fd runs', () => {
    const binDir = makeTempDir('kimi-fd-bin-');

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'linux',
      resolveCommandPath: (name) => `/usr/bin/${name}`,
      spawnSync: () => ({ status: 1 }),
    });

    expect(detected).toBeNull();
  });

  it('skips a candidate whose version probe throws', () => {
    const binDir = makeTempDir('kimi-fd-bin-');

    const detected = detectFdPath({
      binDir: () => binDir,
      platform: 'linux',
      resolveCommandPath: (name) => (name === 'fd' ? '/usr/local/bin/fd' : undefined),
      spawnSync: () => {
        throw new Error('EACCES');
      },
    });

    expect(detected).toBeNull();
  });
});

describe('ensureFdPath', () => {
  it('delegates bootstrap to the shared locator with CLI region, cache preference and trusted PATH resolution', async () => {
    const binDir = makeTempDir('kimi-fd-home-');
    const dataDir = makeTempDir('kimi-fd-data-');
    const spawnSync = mock(() => ({ status: 1 }));
    const resolveCommandPath = resolveFdCommand;
    const resolveRegion = (): 'global' => 'global';
    const locateFdPath = mock(
      async (
        _probe: Parameters<FdDetectDeps['locateFdPath']>[0],
        _options?: Parameters<FdDetectDeps['locateFdPath']>[1],
      ) => ({ path: join(binDir, 'fd'), source: 'share-bin-downloaded' as const }),
    );

    expect(
      await ensureFdPath({
        binDir: () => binDir,
        dataDir: () => dataDir,
        spawnSync,
        resolveCommandPath,
        resolveRegion,
        locateFdPath: locateFdPath as unknown as FdDetectDeps['locateFdPath'],
      }),
    ).toBe(join(binDir, 'fd'));
    expect(locateFdPath).toHaveBeenCalledTimes(1);
    expect(spawnSync).not.toHaveBeenCalled();
    const [, options] = locateFdPath.mock.calls[0]!;
    expect(options).toMatchObject({
      shareDir: dataDir,
      preferCached: true,
      allowDownload: true,
      resolveRegion,
      resolveSystemCandidate: resolveCommandPath,
    });
  });

  it('probes binaries asynchronously with a timeout instead of blocking the event loop', async () => {
    const binDir = makeTempDir('kimi-fd-home-');
    const dataDir = makeTempDir('kimi-fd-data-');
    const execFileMock = createExecFileMock();
    const locateFdPath = mock(
      async (
        probe: Parameters<FdDetectDeps['locateFdPath']>[0],
      ): Promise<Awaited<ReturnType<FdDetectDeps['locateFdPath']>>> => {
        expect(await probe.exec(['/usr/bin/fd', '--version'])).toEqual({ exitCode: 0 });
        expect(execFileMock).toHaveBeenLastCalledWith(
          '/usr/bin/fd',
          ['--version'],
          { timeout: 10_000 },
          expect.any(Function),
        );
        expect(await probe.exec(['/missing/fd', '--version'])).toEqual({ exitCode: -1 });
        expect(await probe.exec(['/old/fd', '--version'])).toEqual({ exitCode: 2 });
        expect(await probe.exec([])).toEqual({ exitCode: -1 });
        return { path: '/usr/bin/fd', source: 'system-path' };
      },
    );
    const spawnSync = mock(() => ({ status: 1 }));

    expect(
      await ensureFdPath({
        binDir: () => binDir,
        dataDir: () => dataDir,
        spawnSync,
        execFile: execFileMock as unknown as FdExecFile,
        locateFdPath: locateFdPath as unknown as FdDetectDeps['locateFdPath'],
      }),
    ).toBe('/usr/bin/fd');
    expect(spawnSync).not.toHaveBeenCalled();
  });

  it('returns null when the shared locator fails', async () => {
    const binDir = makeTempDir('kimi-fd-home-');
    const dataDir = makeTempDir('kimi-fd-data-');
    const locateFdPath = mock(async () => {
      throw new Error('offline');
    });

    expect(
      await ensureFdPath({
        binDir: () => binDir,
        dataDir: () => dataDir,
        locateFdPath: locateFdPath as unknown as FdDetectDeps['locateFdPath'],
      }),
    ).toBeNull();
  });
});
