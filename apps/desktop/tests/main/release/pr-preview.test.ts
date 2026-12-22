import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { computeBackendSourceHash, computeNativeSourceHash } from '../../../scripts/pr-preview-compat.mjs';
import { stagePrPreviewPackage } from '../../../scripts/stage-pr-preview-package.mjs';
import {
  parsePrNumberInput,
  type HostCompatFingerprint,
  type PrPreviewActiveInfo,
  type PrPreviewManifest,
} from '../../../src/shared/pr-preview';
import { extractNpmTarballToDirectory } from '../../../src/main/release/pr-preview-tgz';
import {
  getPrPreviewRuntimeContext,
  resolvePrPreviewBackendExecutable,
  resolvePrPreviewNativeResource,
  resolvePrPreviewRendererDistRoot,
  setPrPreviewRuntimeContext,
} from '../../../src/main/release/pr-preview-runtime';
import {
  checkBundleCompatibility,
  prPreviewBundleDir,
  pruneCachedBundlesSync,
  readBundleManifestSync,
  readPersistedPrPreviewState,
  writePersistedPrPreviewState,
} from '../../../src/main/release/pr-preview-state';
import { bootActivePrPreview, logPrPreviewBootOutcome } from '../../../src/main/release/pr-preview-boot';
import { checkPrPreviewUpdate, exitPrPreview, getPrPreviewState, startPrPreview, startPrPreviewUpdateMonitor, stopPrPreviewUpdateMonitor } from '../../../src/main/release/pr-preview';

const { appMock, ipcMainMock, menuMock } = vi.hoisted(() => ({
  appMock: {
    isPackaged: true,
    getVersion: vi.fn<() => string>(() => '1.6.0-canary.42'),
    getPath: vi.fn<(name: string) => string>(() => '/tmp/unused'),
    getAppPath: vi.fn<() => string>(() => '/app/asar'),
    getLocale: vi.fn<() => string>(() => 'zh-CN'),
    whenReady: vi.fn<() => Promise<void>>(() => Promise.resolve()),
    relaunch: vi.fn<() => void>(),
    exit: vi.fn<() => void>(),
    requestSingleInstanceLock: vi.fn<() => boolean>(() => true),
    dock: { setMenu: vi.fn<(menu: unknown) => void>() },
  },
  ipcMainMock: { on: vi.fn<(channel: string, listener: unknown) => void>() },
  menuMock: {
    setApplicationMenu: vi.fn<(menu: unknown) => void>(),
    buildFromTemplate: vi.fn<(template: unknown) => { items: unknown[] }>(() => ({ items: [] })),
  },
}));

vi.mock('electron', () => ({
  app: appMock,
  ipcMain: ipcMainMock,
  Menu: menuMock,
  MenuItem: class {
    options: unknown;
    constructor(options: unknown) {
      this.options = options;
    }
  },
}));

const SHA_A = '90c8b741228f670ec739a902b9c2f4d7c094391c';
const SHA_B = 'abcdef0123456789abcdef0123456789abcdef01';
const SHA_C = '1111111111111111111111111111111111111111';
const SHA_D = '2222222222222222222222222222222222222222';

const HOST_BACKEND_TARGET = `${process.platform}-${process.arch}`;
const BACKEND_TARGETS = [...new Set([HOST_BACKEND_TARGET, 'darwin-arm64', 'darwin-x64', 'linux-x64', 'win32-x64'])];

function backendExecutableName(target: string): string {
  if (target.startsWith('win32-')) return 'kimi-desktop-backend.exe';
  return 'kimi-desktop-backend';
}

const BASE_COMPAT: HostCompatFingerprint = {
  desktopVersion: '1.6.0',
  electronVersion: '45.1.0',
  electronMajor: 45,
  nodePtyVersion: '1.1.0',
  nativeSourceHash: 'native-hash-base',
  windowsBashLockHash: 'win-bash-hash-base',
  backendSourceHash: 'backend-hash-base',
};

const requestUrl = (input: RequestInfo | URL): string =>
  typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;

const asFetch = (impl: (...args: Parameters<typeof fetch>) => Response | Promise<Response>): typeof fetch =>
  impl as unknown as typeof fetch;

const githubPullResponse = (sha: string, ref: string, repo: string): Response =>
  new Response(JSON.stringify({ number: 5970, head: { sha, ref, repo: { full_name: repo } } }), { status: 200 });

const fetchApiOrTarball = (api: () => Response, tarball: () => Response): typeof fetch =>
  asFetch((input) => {
    if (requestUrl(input).includes('api.github.com')) return api();
    return tarball();
  });

const fetchOnlyGithub = asFetch((input) => {
  if (requestUrl(input).includes('pkg.pr.new')) throw new Error('unexpected tarball download');
  return githubPullResponse(SHA_A, 'feat/a', 'MoonshotAI/kimi-code');
});

const treeMode = (path: string): number => {
  if (process.platform === 'win32') return 0o111;
  return statSync(path).mode & 0o111;
};

interface TarTestEntry {
  path: string;
  content?: Buffer | string;
  mode?: number;
  typeFlag?: string;
  usePax?: boolean;
}

function buildTarHeader(name: string, size: number, mode: number, typeFlag: string): Buffer {
  const header = Buffer.alloc(512, 0);
  const octal = (offset: number, length: number, value: number): void => {
    header.write(value.toString(8).padStart(length - 1, '0'), offset, length - 1, 'ascii');
  };
  header.write(name.slice(0, 100), 0, 'utf8');
  octal(100, 8, mode);
  octal(108, 8, 0);
  octal(116, 8, 0);
  octal(124, 12, size);
  octal(136, 12, 0);
  header.fill(0x20, 148, 156);
  header[156] = typeFlag.codePointAt(0) ?? 0;
  header.write('ustar', 257, 'ascii');
  header.write('00', 263, 'ascii');
  let checksum = 0;
  for (let i = 0; i < 512; i += 1) checksum += header[i]!;
  header.write(checksum.toString(8).padStart(6, '0'), 148, 6, 'ascii');
  header[154] = 0;
  header[155] = 0x20;
  return header;
}

function createTgzFromEntries(entries: TarTestEntry[]): Buffer {
  const blocks: Buffer[] = [];
  const pushPadded = (buf: Buffer): void => {
    blocks.push(buf);
    const rem = buf.length % 512;
    if (rem !== 0) blocks.push(Buffer.alloc(512 - rem, 0));
  };
  for (const entry of entries) {
    const data = Buffer.from(entry.content ?? '');
    if (entry.usePax || Buffer.byteLength(entry.path, 'utf8') > 99) {
      const suffix = ` path=${entry.path}\n`;
      let len = Buffer.byteLength(suffix, 'utf8') + 2;
      while (Buffer.byteLength(`${len}${suffix}`, 'utf8') !== len) len = Buffer.byteLength(`${len}${suffix}`, 'utf8');
      const pax = Buffer.from(`${len}${suffix}`, 'utf8');
      blocks.push(buildTarHeader('PaxHeader/entry', pax.length, 0o644, 'x'));
      pushPadded(pax);
    }
    blocks.push(buildTarHeader(entry.path.slice(0, 99), data.length, entry.mode ?? 0o644, entry.typeFlag ?? '0'));
    if (data.length > 0) pushPadded(data);
  }
  blocks.push(Buffer.alloc(1024, 0));
  return gzipSync(Buffer.concat(blocks));
}

function makeManifest(overrides: Partial<PrPreviewManifest> = {}): PrPreviewManifest {
  return {
    schemaVersion: 1,
    repo: 'MoonshotAI/kimi-code',
    headRepo: 'MoonshotAI/kimi-code',
    pr: 5970,
    commitSha: SHA_A,
    branch: 'feat/pr-preview',
    title: 'feat: preview desktop pull requests',
    builtAt: '2026-12-04T00:00:00.000Z',
    desktopVersion: '1.6.0',
    electronVersion: '45.1.0',
    electronMajor: 45,
    nodePtyVersion: '1.1.0',
    nativeSourceHash: BASE_COMPAT.nativeSourceHash,
    nativePlatforms: [],
    windowsBashLockHash: BASE_COMPAT.windowsBashLockHash,
    backendSourceHash: BASE_COMPAT.backendSourceHash,
    backendPlatforms: BACKEND_TARGETS,
    ...overrides,
  };
}

function buildValidBundleTarball(manifestOverrides: Partial<PrPreviewManifest> = {}, includeDarwinNative = false): Buffer {
  const manifest = makeManifest({
    ...(includeDarwinNative ? { nativePlatforms: ['darwin-arm64'], nativeSourceHash: 'changed-native-hash' } : {}),
    ...manifestOverrides,
  });
  const entries: TarTestEntry[] = [
    { path: 'package/manifest.json', content: JSON.stringify(manifest) },
    { path: 'package/out/main.cjs', content: 'module.exports = { booted: true };' },
    { path: 'package/out/preload.cjs', content: 'module.exports = {};' },
    { path: 'package/desktop-dist/index.html', content: '<!doctype html><html></html>' },
  ];
  for (const target of manifest.backendPlatforms) {
    entries.push({
      path: `package/backend/${target}/${backendExecutableName(target)}`,
      content: '#!/bin/sh\necho backend\n',
      mode: 0o755,
    });
  }
  if (includeDarwinNative) {
    entries.push({
      path: 'package/native/darwin-arm64/screenshot-window-list/screenshot-window-list',
      content: '#!/bin/sh\necho ok\n',
      mode: 0o755,
      usePax: true,
    });
  }
  return createTgzFromEntries(entries);
}

function writeBundleOnDisk(userDataDir: string, manifestOverrides: Partial<PrPreviewManifest> = {}): string {
  const manifest = makeManifest(manifestOverrides);
  const bundleDir = prPreviewBundleDir(userDataDir, manifest.commitSha);
  mkdirSync(join(bundleDir, 'out'), { recursive: true });
  mkdirSync(join(bundleDir, 'desktop-dist'), { recursive: true });
  writeFileSync(join(bundleDir, 'manifest.json'), JSON.stringify(manifest));
  writeFileSync(join(bundleDir, 'out', 'main.cjs'), 'module.exports = {};\n');
  writeFileSync(join(bundleDir, 'out', 'preload.cjs'), '');
  writeFileSync(join(bundleDir, 'desktop-dist', 'index.html'), '<html></html>');
  for (const target of manifest.backendPlatforms) {
    const backendDir = join(bundleDir, 'backend', target);
    mkdirSync(backendDir, { recursive: true });
    writeFileSync(join(backendDir, backendExecutableName(target)), '#!/bin/sh\necho backend\n', { mode: 0o755 });
  }
  return bundleDir;
}

function seedActiveState(userDataDir: string, bootFailures = 0, lastBootError?: string): PrPreviewActiveInfo {
  const active: PrPreviewActiveInfo = {
    pr: 5970,
    commitSha: SHA_A,
    shortSha: '90c8b74',
    branch: 'feat/pr-preview',
    builtAt: '2026-12-04T00:00:00Z',
    activatedAt: '2026-12-04T00:01:00Z',
    nativeIncluded: false,
    nativeFallback: false,
  };
  writePersistedPrPreviewState(userDataDir, {
    schemaVersion: 1,
    active,
    bootFailures,
    ...(lastBootError !== undefined ? { lastBootError } : {}),
    lastRollback: null,
  });
  return active;
}

let tempRoot = '';

beforeEach(() => {
  tempRoot = mkdtempSync(join(tmpdir(), 'kimi-pr-preview-test-'));
  appMock.isPackaged = true;
  appMock.getVersion.mockReturnValue('1.6.0-canary.42');
  appMock.getPath.mockReturnValue(tempRoot);
  setPrPreviewRuntimeContext(undefined);
});

afterEach(() => {
  stopPrPreviewUpdateMonitor();
  setPrPreviewRuntimeContext(undefined);
  if (tempRoot !== '') rmSync(tempRoot, { recursive: true, force: true });
});

describe('parsePrNumberInput and extractNpmTarballToDirectory', () => {
  it.each([
    ['5970', 5970],
    [' #5970 ', 5970],
    ['PR #42', 42],
    ['https://github.com/MoonshotAI/kimi-code/pull/5970', 5970],
    ['https://github.com/moonshotai/kimi-code/pull/5970/files#diff-1', 5970],
    ['', null],
    ['0', null],
    ['-5', null],
    ['https://github.com/other-org/kimi-code/pull/5970', null],
    ['https://example.com/MoonshotAI/kimi-code/pull/5970', null],
  ] as const)('parses %s -> %s', (raw, expected) => {
    expect(parsePrNumberInput(raw)).toBe(expected);
  });

  it('extracts PAX long paths with executable mode and rejects traversal, absolute paths, and symlinks', async () => {
    const dest = join(tempRoot, 'extracted');
    const longRel = `assets/${'a'.repeat(110)}.js`;
    const tgz = createTgzFromEntries([
      { path: 'package/manifest.json', content: '{"ok":true}' },
      { path: `package/desktop-dist/${longRel}`, content: 'console.log(1);', usePax: true },
      { path: 'package/native/darwin-arm64/tool', content: '#!/bin/sh\n', mode: 0o755 },
    ]);

    await extractNpmTarballToDirectory(tgz, dest);
    expect(readFileSync(join(dest, 'manifest.json'), 'utf8')).toBe('{"ok":true}');
    expect(readFileSync(join(dest, 'desktop-dist', longRel), 'utf8')).toBe('console.log(1);');
    expect(treeMode(join(dest, 'native/darwin-arm64/tool'))).not.toBe(0);

    const unsafe = join(tempRoot, 'unsafe');
    await expect(extractNpmTarballToDirectory(createTgzFromEntries([{ path: 'package/../../escape.txt', content: 'x' }]), unsafe)).rejects.toThrow(/traversal/i);
    await expect(extractNpmTarballToDirectory(createTgzFromEntries([{ path: '/etc/passwd', content: 'x' }]), unsafe)).rejects.toThrow(/absolute/i);
    await expect(extractNpmTarballToDirectory(createTgzFromEntries([{ path: 'package/link', typeFlag: '2' }]), unsafe)).rejects.toThrow(/unsupported tar entry type/i);
  });
});

describe('stagePrPreviewPackage and computeNativeSourceHash', () => {
  it('normalizes CRLF in source hashes, stages native and backend artifacts, and rejects fork headRepo', async () => {
    const rootLf = join(tempRoot, 'root-lf');
    const rootCrlf = join(tempRoot, 'root-crlf');
    mkdirSync(join(rootLf, 'native', 'tool', 'dist'), { recursive: true });
    mkdirSync(join(rootCrlf, 'native', 'tool'), { recursive: true });
    mkdirSync(join(rootLf, 'src', 'backend'), { recursive: true });
    mkdirSync(join(rootCrlf, 'src', 'backend'), { recursive: true });
    writeFileSync(join(rootLf, 'native', 'tool', 'main.c'), 'int main() {\n  return 0;\n}\n');
    writeFileSync(join(rootLf, 'native', 'tool', 'dist', 'compiled.node'), 'noise');
    writeFileSync(join(rootCrlf, 'native', 'tool', 'main.c'), 'int main() {\r\n  return 0;\r\n}\r\n');
    writeFileSync(join(rootLf, 'src', 'backend', 'entry.ts'), 'export const value = 1;\n');
    writeFileSync(join(rootCrlf, 'src', 'backend', 'entry.ts'), 'export const value = 1;\r\n');
    expect(computeNativeSourceHash(rootLf)).toBe(computeNativeSourceHash(rootCrlf));
    expect(computeBackendSourceHash(rootLf)).toBe(computeBackendSourceHash(rootCrlf));

    const fakeDesktop = join(tempRoot, 'fake-desktop');
    for (const sub of ['out', 'desktop-dist', 'native/clamshell-tool', 'build', 'src/backend']) {
      mkdirSync(join(fakeDesktop, sub), { recursive: true });
    }
    writeFileSync(
      join(fakeDesktop, 'package.json'),
      JSON.stringify({ name: 'kimi-code-app', version: '1.6.0', dependencies: { 'node-pty': '1.1.0' }, devDependencies: { electron: '45.1.0' } }),
    );
    writeFileSync(join(fakeDesktop, 'out/main.cjs'), 'module.exports = {};');
    writeFileSync(join(fakeDesktop, 'out/preload.cjs'), 'module.exports = {};');
    writeFileSync(join(fakeDesktop, 'desktop-dist/index.html'), '<html></html>');
    writeFileSync(join(fakeDesktop, 'native/clamshell-tool/main.c'), 'int x = 1;\n');
    writeFileSync(join(fakeDesktop, 'src/backend/entry.ts'), 'export const value = 1;\n');
    writeFileSync(join(fakeDesktop, 'build/windows-bash-packages.lock.json'), '{}\n');

    const nativeArtifacts = join(tempRoot, 'native-artifacts');
    mkdirSync(join(nativeArtifacts, 'darwin-arm64/clamshell-tool'), { recursive: true });
    writeFileSync(join(nativeArtifacts, 'darwin-arm64/clamshell-tool/clamshell-tool'), '#!/bin/sh\n');

    const backendArtifacts = join(tempRoot, 'backend-artifacts');
    mkdirSync(join(backendArtifacts, 'darwin-arm64'), { recursive: true });
    mkdirSync(join(backendArtifacts, 'darwin-x64'), { recursive: true });
    mkdirSync(join(backendArtifacts, 'linux-x64'), { recursive: true });
    mkdirSync(join(backendArtifacts, 'win32-x64'), { recursive: true });
    writeFileSync(join(backendArtifacts, 'darwin-arm64/kimi-desktop-backend'), '#!/bin/sh\n', { mode: 0o755 });
    writeFileSync(join(backendArtifacts, 'darwin-x64/kimi-desktop-backend'), 'MachO-x64\n', { mode: 0o644 });
    writeFileSync(join(backendArtifacts, 'linux-x64/kimi-desktop-backend'), 'ELF-x64\n', { mode: 0o644 });
    writeFileSync(join(backendArtifacts, 'win32-x64/kimi-desktop-backend.exe'), 'MZ');

    const stagedOut = join(tempRoot, 'staged-pkg');
    const staged = await stagePrPreviewPackage({
      desktopRoot: fakeDesktop,
      outDir: stagedOut,
      nativeArtifactsDir: nativeArtifacts,
      backendArtifactsDir: backendArtifacts,
      pr: 5970,
      commitSha: SHA_A,
      branch: 'feat/pr-preview',
      headRepo: 'MoonshotAI/kimi-code',
    });
    expect(staged.manifest.nativePlatforms).toEqual(['darwin-arm64']);
    expect(staged.manifest.backendPlatforms).toEqual(['darwin-arm64', 'darwin-x64', 'linux-x64', 'win32-x64']);
    expect(staged.manifest.backendSourceHash).toBe(computeBackendSourceHash(fakeDesktop));
    expect(staged.packageJson.files).toContain('native');
    expect(staged.packageJson.files).toContain('backend');
    expect(readFileSync(join(stagedOut, 'backend/darwin-arm64/kimi-desktop-backend'), 'utf8')).toBe('#!/bin/sh\n');
    expect(readFileSync(join(stagedOut, 'backend/darwin-x64/kimi-desktop-backend'), 'utf8')).toBe('MachO-x64\n');
    expect(readFileSync(join(stagedOut, 'backend/linux-x64/kimi-desktop-backend'), 'utf8')).toBe('ELF-x64\n');
    expect(readFileSync(join(stagedOut, 'backend/win32-x64/kimi-desktop-backend.exe'), 'utf8')).toBe('MZ');
    expect(treeMode(join(stagedOut, 'backend/darwin-arm64/kimi-desktop-backend'))).not.toBe(0);
    expect(treeMode(join(stagedOut, 'backend/darwin-x64/kimi-desktop-backend'))).not.toBe(0);
    expect(treeMode(join(stagedOut, 'backend/linux-x64/kimi-desktop-backend'))).not.toBe(0);

    await expect(
      stagePrPreviewPackage({ desktopRoot: fakeDesktop, outDir: stagedOut, pr: 5970, commitSha: SHA_A, branch: 'feat/pr-preview', headRepo: 'attacker/kimi-code' }),
    ).rejects.toThrow(/non-first-party/i);
    await expect(
      stagePrPreviewPackage({ desktopRoot: fakeDesktop, outDir: stagedOut, backendArtifactsDir: join(tempRoot, 'missing-backend'), pr: 5970, commitSha: SHA_A, branch: 'feat/pr-preview' }),
    ).rejects.toThrow(/backend artifacts/i);
  });
});

describe('bootActivePrPreview', () => {
  it('hands off to bundle main, prevents recursive re-entry, and keeps NODE_PATH clean', () => {
    const bundleDir = writeBundleOnDisk(tempRoot);
    seedActiveState(tempRoot);
    vi.stubEnv('NODE_PATH', undefined);

    let nestedResult: boolean | null = null;
    const booted = bootActivePrPreview({
      userDataDir: tempRoot,
      argv: ['electron'],
      env: process.env,
      hostVersion: '1.6.0-canary.42',
      isPackaged: true,
      hostAppPath: '/Applications/Kimi Code Canary.app/Contents/Resources/app.asar',
      hostResourcesPath: '/Applications/Kimi Code Canary.app/Contents/Resources',
      hostCompat: BASE_COMPAT,
      installHooks: () => undefined,
      loadBundleMain: (entryPath) => {
        expect(entryPath).toBe(join(bundleDir, 'out', 'main.cjs'));
        nestedResult = bootActivePrPreview({ userDataDir: tempRoot });
      },
    });

    expect(booted).toBe(true);
    expect(nestedResult).toBe(false);
    expect(process.env['NODE_PATH']).toBeUndefined();
    expect(getPrPreviewRuntimeContext()?.active.pr).toBe(5970);
    expect(resolvePrPreviewRendererDistRoot()).toBe(join(bundleDir, 'desktop-dist'));
    expect(resolvePrPreviewBackendExecutable()).toBe(
      join(bundleDir, 'backend', HOST_BACKEND_TARGET, backendExecutableName(HOST_BACKEND_TARGET)),
    );
    expect(readPersistedPrPreviewState(tempRoot).bootFailures).toBe(1);

    const logger = { info: vi.fn(), warn: vi.fn() };
    logPrPreviewBootOutcome(logger);
    expect(logger.info).toHaveBeenCalledExactlyOnceWith('[pr-preview] running PR #5970 (90c8b74) on host 1.6.0-canary.42');
    expect(logger.warn).not.toHaveBeenCalled();
  });

  it('leaves the boot counter and the active preview alone when another instance holds the single-instance lock', () => {
    writeBundleOnDisk(tempRoot);
    const active = seedActiveState(tempRoot, 1);
    const loadSpy = vi.fn();
    const deps = {
      userDataDir: tempRoot,
      argv: ['electron'],
      env: {},
      hostVersion: '1.6.0-canary.42',
      isPackaged: true,
      hostCompat: BASE_COMPAT,
      installHooks: () => undefined,
      loadBundleMain: loadSpy,
    };

    for (let attempt = 0; attempt < 3; attempt += 1) {
      expect(bootActivePrPreview({ ...deps, acquireSingleInstanceLock: () => false })).toBe(false);
    }
    expect(loadSpy).not.toHaveBeenCalled();
    expect(readPersistedPrPreviewState(tempRoot)).toMatchObject({ active, bootFailures: 1, lastRollback: null });
    const logger = { info: vi.fn(), warn: vi.fn() };
    logPrPreviewBootOutcome(logger);
    expect(logger.info).not.toHaveBeenCalled();
    expect(logger.warn).not.toHaveBeenCalled();

    expect(bootActivePrPreview({ ...deps, acquireSingleInstanceLock: () => true })).toBe(true);
    expect(loadSpy).toHaveBeenCalledOnce();
    expect(readPersistedPrPreviewState(tempRoot).bootFailures).toBe(2);
  });

  it('boots a screenshot-diagnostics launch without taking the single-instance lock', () => {
    writeBundleOnDisk(tempRoot);
    seedActiveState(tempRoot);
    const acquireLock = vi.fn(() => false);
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron', '--screenshot-diagnostics'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
        installHooks: () => undefined,
        loadBundleMain: () => undefined,
        acquireSingleInstanceLock: acquireLock,
      }),
    ).toBe(true);
    expect(acquireLock).not.toHaveBeenCalled();
  });

  it('rolls back on crash-loop threshold, synchronous boot-error, and --no-pr-preview', () => {
    const logger = { info: vi.fn(), warn: vi.fn() };
    writeBundleOnDisk(tempRoot);
    seedActiveState(tempRoot, 2, 'ReferenceError: boom');
    const loadSpy = vi.fn<(bundleMainPath: string) => void>();
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
        installHooks: () => undefined,
        loadBundleMain: loadSpy,
      }),
    ).toBe(false);
    expect(loadSpy).not.toHaveBeenCalled();
    expect(readPersistedPrPreviewState(tempRoot).lastRollback).toMatchObject({ reason: 'crash-loop', detail: 'ReferenceError: boom' });
    logPrPreviewBootOutcome(logger);
    expect(logger.warn).toHaveBeenLastCalledWith(
      '[pr-preview] rolled back PR #5970 (90c8b74) to the host build reason=crash-loop boot_failures=2 detail="ReferenceError: boom"',
    );

    seedActiveState(tempRoot);
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
        installHooks: () => undefined,
        loadBundleMain: () => {
          throw new Error('SyntaxError in bundle');
        },
      }),
    ).toBe(false);
    expect(readPersistedPrPreviewState(tempRoot).lastRollback).toMatchObject({ reason: 'boot-error', detail: 'SyntaxError in bundle' });
    logPrPreviewBootOutcome(logger);
    expect(logger.warn).toHaveBeenLastCalledWith(
      '[pr-preview] rolled back PR #5970 (90c8b74) to the host build reason=boot-error boot_failures=1 detail="SyntaxError in bundle"',
    );

    seedActiveState(tempRoot);
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron', '--no-pr-preview'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
      }),
    ).toBe(false);
    expect(readPersistedPrPreviewState(tempRoot).lastRollback?.reason).toBe('disabled-by-flag');
    logPrPreviewBootOutcome(logger);
    expect(logger.info).toHaveBeenCalledExactlyOnceWith(
      '[pr-preview] rolled back PR #5970 (90c8b74) to the host build reason=disabled-by-flag boot_failures=0',
    );
    expect(logger.warn).toHaveBeenCalledTimes(2);
  });

  it('rolls back an active preview when the bundle has no backend platform entry', () => {
    writeBundleOnDisk(tempRoot, { backendPlatforms: [] });
    seedActiveState(tempRoot);
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
        installHooks: () => undefined,
        loadBundleMain: () => undefined,
      }),
    ).toBe(false);
    const rollback = readPersistedPrPreviewState(tempRoot).lastRollback;
    expect(rollback).toMatchObject({ reason: 'incompatible-host' });
    expect(rollback?.detail).toContain('backend');
  });

  it('rolls back an active preview when its backend executable file is missing', () => {
    const bundleDir = writeBundleOnDisk(tempRoot);
    rmSync(join(bundleDir, 'backend'), { recursive: true, force: true });
    seedActiveState(tempRoot);
    expect(
      bootActivePrPreview({
        userDataDir: tempRoot,
        argv: ['electron'],
        env: {},
        hostVersion: '1.6.0-canary.42',
        isPackaged: true,
        hostCompat: BASE_COMPAT,
        installHooks: () => undefined,
        loadBundleMain: () => undefined,
      }),
    ).toBe(false);
    const rollback = readPersistedPrPreviewState(tempRoot).lastRollback;
    expect(rollback).toMatchObject({ reason: 'incompatible-host' });
    expect(rollback?.detail).toContain('backend executable');
  });

  it('keeps the host Exit PR Preview entry when a preview bundle replaces the macOS Dock menu', async () => {
    vi.resetModules();
    const platformDescriptor = Object.getOwnPropertyDescriptor(process, 'platform')!;
    Object.defineProperty(process, 'platform', { value: 'darwin', configurable: true });
    const makeMenu = (items: { options: Record<string, unknown> }[] = []) => ({
      items,
      append(item: { options: Record<string, unknown> }) {
        items.push(item);
      },
    });
    const setDockMenu = vi.fn();
    const dock = { setMenu: setDockMenu };
    vi.doMock('electron', () => ({
      app: { ...appMock, dock },
      ipcMain: ipcMainMock,
      Menu: { ...menuMock, buildFromTemplate: vi.fn(() => makeMenu()) },
      MenuItem: class {
        constructor(public options: Record<string, unknown>) {}
      },
    }));
    try {
      const { bootActivePrPreview: boot } = await import('../../../src/main/release/pr-preview-boot');
      writeBundleOnDisk(tempRoot);
      seedActiveState(tempRoot);
      expect(
        boot({
          userDataDir: tempRoot,
          argv: ['electron'],
          env: {},
          hostVersion: '1.6.0-canary.42',
          isPackaged: true,
          hostCompat: BASE_COMPAT,
          loadBundleMain: () => undefined,
        }),
      ).toBe(true);
      await Promise.resolve();

      const previewMenu = makeMenu([{ options: { label: 'New Session' } }]);
      dock.setMenu(previewMenu as never);
      expect(previewMenu.items.map((i) => i.options['label'] ?? i.options['type']).slice(0, 2)).toEqual([
        'New Session',
        'separator',
      ]);
      expect(previewMenu.items.at(-1)?.options['label']).toContain('退出 PR 预览并重启');
    } finally {
      vi.doUnmock('electron');
      Object.defineProperty(process, 'platform', platformDescriptor);
    }
  });
});

describe('checkBundleCompatibility backend resolution', () => {
  it('requires the bundled backend executable for the target platform', () => {
    const bundleDir = writeBundleOnDisk(tempRoot);
    const manifest = makeManifest();
    const expectedBackend = join(bundleDir, 'backend', HOST_BACKEND_TARGET, backendExecutableName(HOST_BACKEND_TARGET));
    expect(checkBundleCompatibility(bundleDir, manifest, BASE_COMPAT, process.platform, process.arch)).toMatchObject({
      ok: true,
      backendExecutable: expectedBackend,
    });

    rmSync(expectedBackend, { force: true });
    expect(checkBundleCompatibility(bundleDir, manifest, BASE_COMPAT, process.platform, process.arch)).toMatchObject({
      ok: false,
      code: 'corrupt-bundle',
    });

    expect(
      checkBundleCompatibility(bundleDir, makeManifest({ backendPlatforms: [] }), BASE_COMPAT, process.platform, process.arch),
    ).toMatchObject({ ok: false, code: 'incompatible-abi' });
  });

  it.each([
    ['linux', 'x64', 'kimi-desktop-backend'],
    ['darwin', 'x64', 'kimi-desktop-backend'],
    ['darwin', 'arm64', 'kimi-desktop-backend'],
    ['win32', 'x64', 'kimi-desktop-backend.exe'],
  ] as const)('accepts %s-%s bundles with a shipped-host backend executable', (platform, arch, executableName) => {
    const target = `${platform}-${arch}`;
    const bundleDir = writeBundleOnDisk(tempRoot, { backendPlatforms: [target] });
    expect(readBundleManifestSync(bundleDir)?.backendPlatforms).toEqual([target]);
    const manifest = makeManifest({ backendPlatforms: [target] });
    expect(checkBundleCompatibility(bundleDir, manifest, BASE_COMPAT, platform, arch)).toMatchObject({
      ok: true,
      backendExecutable: join(bundleDir, 'backend', target, executableName),
    });
  });

  it('rejects Linux and darwin-x64 hosts whose target backend is absent despite backendPlatforms', () => {
    const bundleDir = writeBundleOnDisk(tempRoot, { backendPlatforms: ['darwin-arm64'] });
    const manifest = makeManifest({ backendPlatforms: ['darwin-arm64'] });
    expect(checkBundleCompatibility(bundleDir, manifest, BASE_COMPAT, 'linux', 'x64')).toMatchObject({
      ok: false,
      code: 'incompatible-abi',
    });
    expect(checkBundleCompatibility(bundleDir, manifest, BASE_COMPAT, 'darwin', 'x64')).toMatchObject({
      ok: false,
      code: 'incompatible-abi',
    });
  });
});

describe('startPrPreview, exitPrPreview, and cache GC', () => {
  const baseDeps = () => ({
    userDataDir: tempRoot,
    hostVersion: '1.6.0-canary.42',
    isPackaged: true,
    hostCompat: BASE_COMPAT,
  });

  it('blocks external forks, activates 3A native binaries, handles rate-limit fallback, and rejects ABI mismatch', async () => {
    const forkRes = await startPrPreview('5970', {
      ...baseDeps(),
      fetchImpl: asFetch(() => githubPullResponse(SHA_A, 'p', 'external-user/kimi-code')),
    });
    expect(forkRes).toMatchObject({ status: 'error', code: 'fork-not-allowed' });

    const nativeTgz = buildValidBundleTarball({ commitSha: SHA_A }, true);
    const relaunchSpy = vi.fn<() => void>();
    const phases: string[] = [];
    const nativeRes = await startPrPreview('#5970', {
      ...baseDeps(),
      platform: 'darwin',
      arch: 'arm64',
      onProgress: (p) => phases.push(p.phase),
      triggerRelaunch: relaunchSpy,
      fetchImpl: fetchApiOrTarball(
        () => githubPullResponse(SHA_A, 'feat/native-shot', 'MoonshotAI/kimi-code'),
        () => new Response(new Uint8Array(nativeTgz), { status: 200 }),
      ),
    });
    expect(nativeRes).toMatchObject({ status: 'relaunching', info: { pr: 5970, nativeIncluded: true, nativeFallback: false } });
    expect(phases).toEqual(expect.arrayContaining(['resolving', 'downloading', 'extracting', 'ready']));
    expect(relaunchSpy).toHaveBeenCalledOnce();

    expect(
      bootActivePrPreview({
        ...baseDeps(),
        argv: ['electron'],
        env: {},
        platform: 'darwin',
        arch: 'arm64',
        installHooks: () => undefined,
        loadBundleMain: () => undefined,
      }),
    ).toBe(true);
    expect(resolvePrPreviewNativeResource('screenshot-window-list', 'screenshot-window-list')).toBe(
      join(prPreviewBundleDir(tempRoot, SHA_A), 'native/darwin-arm64/screenshot-window-list/screenshot-window-list'),
    );
    setPrPreviewRuntimeContext(undefined);

    const rateLimitTgz = buildValidBundleTarball({ pr: 5970, commitSha: SHA_B });
    const fallbackRes = await startPrPreview('5970', {
      ...baseDeps(),
      triggerRelaunch: relaunchSpy,
      fetchImpl: fetchApiOrTarball(
        () => new Response('rate limit', { status: 403 }),
        () => new Response(new Uint8Array(rateLimitTgz), { status: 200 }),
      ),
    });
    expect(fallbackRes).toMatchObject({ status: 'relaunching', info: { pr: 5970, commitSha: SHA_B } });

    const incompatibleTgz = buildValidBundleTarball({ pr: 5971, commitSha: SHA_C, electronVersion: '46.0.0', electronMajor: 46 });
    const abiRes = await startPrPreview('5971', {
      ...baseDeps(),
      triggerRelaunch: relaunchSpy,
      fetchImpl: fetchApiOrTarball(
        () => new Response('rate limit', { status: 429 }),
        () => new Response(new Uint8Array(incompatibleTgz), { status: 200 }),
      ),
    });
    expect(abiRes).toMatchObject({ status: 'error', code: 'incompatible-abi' });
  });

  it('rejects preview bundles without a backend executable for the target platform', async () => {
    const tgz = buildValidBundleTarball({ pr: 5970, commitSha: SHA_A, backendPlatforms: ['win32-x64'] });
    const res = await startPrPreview('5970', {
      ...baseDeps(),
      platform: 'darwin',
      arch: 'arm64',
      triggerRelaunch: vi.fn<() => void>(),
      fetchImpl: fetchApiOrTarball(
        () => githubPullResponse(SHA_A, 'feat/backend', 'MoonshotAI/kimi-code'),
        () => new Response(new Uint8Array(tgz), { status: 200 }),
      ),
    });
    expect(res).toMatchObject({
      status: 'error',
      code: 'incompatible-abi',
      message: expect.stringContaining('backend'),
    });
  });

  it('reuses cached bundle without downloading, respects busy-session cancel, prunes cache, and exits', async () => {
    writeBundleOnDisk(tempRoot, { pr: 5970, commitSha: SHA_A });
    writeBundleOnDisk(tempRoot, { pr: 5972, commitSha: SHA_D });

    expect(await startPrPreview('5970', { ...baseDeps(), fetchImpl: fetchOnlyGithub, shouldBlockRelaunch: () => Promise.resolve(true) })).toEqual({ status: 'cancelled' });
    expect(readPersistedPrPreviewState(tempRoot).active).toBeNull();

    const relaunchSpy = vi.fn<() => void>();
    expect(await startPrPreview('5970', { ...baseDeps(), fetchImpl: fetchOnlyGithub, triggerRelaunch: relaunchSpy })).toMatchObject({ status: 'relaunching' });
    expect(getPrPreviewState(baseDeps()).active?.pr).toBe(5970);
    expect(pruneCachedBundlesSync(tempRoot, new Set([SHA_A]), 1).removedCount).toBe(1);
    expect(await exitPrPreview({ ...baseDeps(), triggerRelaunch: relaunchSpy })).toEqual({ status: 'relaunching' });
    expect(readPersistedPrPreviewState(tempRoot).active).toBeNull();
  });

  it('falls back to the previous published or cached PR preview bundle when the latest commit is not built yet', async () => {
    const olderPublishedTgz = buildValidBundleTarball({ pr: 5970, commitSha: SHA_A });
    const relaunchSpy = vi.fn();

    const fallbackToPublished = await startPrPreview('5970', {
      ...baseDeps(),
      triggerRelaunch: relaunchSpy,
      fetchImpl: asFetch(async (input) => {
        const url = requestUrl(input);
        if (url.includes('api.github.com')) {
          return new Response(
            JSON.stringify({
              number: 5970,
              head: { sha: SHA_B, ref: 'feat/pr-preview', repo: { full_name: 'MoonshotAI/kimi-code' } },
            }),
            { status: 200 },
          );
        }
        if (url.endsWith(`@${SHA_B}`)) {
          return new Response('not ready', { status: 404 });
        }
        if (url.endsWith('@5970')) {
          return new Response(new Uint8Array(olderPublishedTgz), { status: 200 });
        }
        return new Response('unexpected', { status: 500 });
      }),
    });

    expect(fallbackToPublished).toMatchObject({
      status: 'relaunching',
      info: { pr: 5970, commitSha: SHA_A, shortSha: SHA_A.slice(0, 7) },
    });
    expect(relaunchSpy).toHaveBeenCalledOnce();
    expect(getPrPreviewState(baseDeps()).update).toEqual({
      latestCommitSha: SHA_B,
      latestShortSha: SHA_B.slice(0, 7),
      phase: 'pending',
    });

    expect(
      bootActivePrPreview({
        ...baseDeps(),
        argv: ['electron'],
        env: {},
        installHooks: () => undefined,
        loadBundleMain: () => undefined,
      }),
    ).toBe(true);
    expect(getPrPreviewState(baseDeps()).update).toEqual({
      latestCommitSha: SHA_B,
      latestShortSha: SHA_B.slice(0, 7),
      phase: 'pending',
    });
    setPrPreviewRuntimeContext(undefined);

    const reusedCachedWhenCursor = await startPrPreview('5970', {
      ...baseDeps(),
      triggerRelaunch: relaunchSpy,
      fetchImpl: asFetch(async (input, init) => {
        const url = requestUrl(input);
        if (url.includes('api.github.com')) {
          return new Response(
            JSON.stringify({
              number: 5970,
              head: { sha: SHA_C, ref: 'feat/pr-preview', repo: { full_name: 'MoonshotAI/kimi-code' } },
            }),
            { status: 200 },
          );
        }
        if (url.endsWith(`@${SHA_C}`)) return new Response('not ready', { status: 404 });
        if (url.endsWith('@5970') && init?.method === 'HEAD') {
          return new Response(null, { status: 200, headers: { 'x-commit-key': `MoonshotAI:kimi-code:${SHA_A}` } });
        }
        throw new Error(`unexpected tarball download: ${url}`);
      }),
    });
    expect(reusedCachedWhenCursor).toMatchObject({ status: 'relaunching', info: { pr: 5970, commitSha: SHA_A } });
    expect(getPrPreviewState(baseDeps()).update).toMatchObject({ latestCommitSha: SHA_C, phase: 'pending' });

    const brandNewPrRes = await startPrPreview('6001', {
      ...baseDeps(),
      triggerRelaunch: relaunchSpy,
      fetchImpl: asFetch(async (input) =>
        requestUrl(input).includes('api.github.com')
          ? new Response(JSON.stringify({ number: 6001, head: { sha: SHA_D, ref: 'feat/new-pr', repo: { full_name: 'MoonshotAI/kimi-code' } } }), { status: 200 })
          : new Response('not ready', { status: 404 })),
    });
    expect(brandNewPrRes).toMatchObject({ status: 'error', code: 'artifact-not-ready', detail: SHA_D.slice(0, 7) });
  });

  it('tracks active PR updates from up-to-date -> pending (not latest) -> ready (update available)', async () => {
    vi.useFakeTimers();
    try {
      writeBundleOnDisk(tempRoot, { pr: 5970, commitSha: SHA_A });
      seedActiveState(tempRoot);

      let githubHeadSha = SHA_A;
      let githubEtag = '"etag-1"';
      let newBundlePublished = false;
      const emittedStates: string[] = [];

      const fetchImpl: typeof fetch = asFetch(async (input, init) => {
        const url = requestUrl(input);
        if (url.includes('api.github.com')) {
          if (new Headers(init?.headers).get('if-none-match') === githubEtag) {
            return new Response(null, { status: 304, headers: { etag: githubEtag } });
          }
          return new Response(
            JSON.stringify({ number: 5970, head: { sha: githubHeadSha, ref: 'feat/pr-preview', repo: { full_name: 'MoonshotAI/kimi-code' } } }),
            { status: 200, headers: { etag: githubEtag } },
          );
        }
        if (url.endsWith(`@${SHA_B}`) && init?.method === 'HEAD') {
          return new Response(null, { status: newBundlePublished ? 200 : 404 });
        }
        return new Response('not found', { status: 404 });
      });

      const monitorDeps = {
        ...baseDeps(),
        fetchImpl,
        initialDelayMs: 100,
        pendingIntervalMs: 200,
        idleIntervalMs: 1000,
        onStateChanged: (s: { update?: { phase: string } | null }) => emittedStates.push(s.update?.phase ?? 'none'),
      };

      const stop = startPrPreviewUpdateMonitor(monitorDeps);
      await vi.advanceTimersByTimeAsync(100);
      expect(getPrPreviewState(baseDeps()).update).toBeNull();
      expect(emittedStates).toEqual([]);

      githubHeadSha = SHA_B;
      githubEtag = '"etag-2"';
      await vi.advanceTimersByTimeAsync(1000);
      expect(getPrPreviewState(baseDeps()).update).toMatchObject({ latestCommitSha: SHA_B, phase: 'pending' });
      expect(emittedStates).toEqual(['pending']);

      newBundlePublished = true;
      await vi.advanceTimersByTimeAsync(200);
      expect(getPrPreviewState(baseDeps()).update).toMatchObject({ latestCommitSha: SHA_B, phase: 'ready' });
      expect(emittedStates).toEqual(['pending', 'ready']);

      githubHeadSha = SHA_A;
      githubEtag = '"etag-3"';
      expect((await checkPrPreviewUpdate(monitorDeps)).update).toBeNull();
      expect(emittedStates).toEqual(['pending', 'ready', 'none']);
      stop();
    } finally {
      vi.useRealTimers();
    }
  });
});
