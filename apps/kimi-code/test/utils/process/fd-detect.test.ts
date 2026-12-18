import { afterEach, describe, expect, it, mock } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { getDataDir } from '#/utils/paths';
import {
  detectFdPath,
  ensureFdPath,
  fdArchiveUrl,
  getFdAssetName,
  type FdEnsureDeps,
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
  it('delegates bootstrap to the shared locator with CLI defaults and cache preference', async () => {
    const shareDir = makeTempDir('kimi-fd-home-');
    const resolveRegion = mock(() => 'global' as const);
    const resolveSystemCandidate = mock(() => undefined);
    const locateFdPath = mock(async () => ({
      path: join(shareDir, 'bin', 'fd'),
      source: 'share-bin-downloaded' as const,
    }));

    const resolved = await ensureFdPath({
      locateFdPath,
      shareDir: () => shareDir,
      resolveRegion,
      resolveSystemCandidate,
    });

    expect(resolved).toBe(join(shareDir, 'bin', 'fd'));
    expect(locateFdPath).toHaveBeenCalledTimes(1);
    const call = locateFdPath.mock.calls[0] as unknown as [unknown, Record<string, unknown>];
    expect(call[1]).toMatchObject({
      shareDir,
      preferCached: true,
      allowDownload: true,
      resolveRegion,
      resolveSystemCandidate,
    });
    expect(getDataDir()).toBeTruthy();
  });

  it('probes binaries asynchronously with a 10s timeout', async () => {
    const execCalls: { command: string; args: readonly string[]; timeout?: number }[] = [];
    const execFileStub = ((
      command: string,
      args: readonly string[],
      options: { timeout?: number },
      callback: (error: Error | null) => void,
    ) => {
      execCalls.push({ command, args, timeout: options.timeout });
      if (command === '/usr/bin/fd') {
        callback(null);
      } else if (command === '/old/fd') {
        callback(Object.assign(new Error('bad arg'), { code: 2 }));
      } else {
        callback(Object.assign(new Error('not found'), { code: 'ENOENT' }));
      }
    }) as unknown as FdEnsureDeps['execFile'];

    const locateFdPath = (async (probe: {
      exec(args: readonly string[]): Promise<{ exitCode: number }>;
    }) => {
      expect(await probe.exec(['/usr/bin/fd', '--version'])).toEqual({ exitCode: 0 });
      expect(await probe.exec(['/missing/fd', '--version'])).toEqual({ exitCode: -1 });
      expect(await probe.exec(['/old/fd', '--version'])).toEqual({ exitCode: 2 });
      expect(await probe.exec([])).toEqual({ exitCode: -1 });
      return { path: '/usr/bin/fd', source: 'system-path' as const };
    }) as unknown as FdEnsureDeps['locateFdPath'];

    await expect(
      ensureFdPath({ locateFdPath, execFile: execFileStub, shareDir: () => '/tmp/kimi' }),
    ).resolves.toBe('/usr/bin/fd');
    expect(execCalls[0]).toEqual({
      command: '/usr/bin/fd',
      args: ['--version'],
      timeout: 10_000,
    });
  });

  it('returns null when the shared locator fails', async () => {
    const locateFdPath = mock(async () => {
      throw new Error('offline');
    });

    await expect(
      ensureFdPath({ locateFdPath, shareDir: () => '/tmp/kimi' }),
    ).resolves.toBeNull();
  });
});
