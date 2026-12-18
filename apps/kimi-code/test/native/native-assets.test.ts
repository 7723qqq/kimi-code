import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { getBunEmbeddedAssetSource } from '#/native/bun-assets';
import {
  getEmbeddedNativeAssetManifest,
  getNativeCacheBase,
  getNativePackageRoot,
  getNativeRuntimeFile,
  NATIVE_ASSET_MANIFEST_VERSION,
  validateNativeAssetManifest,
  type NativeAssetManifest,
  type NativeAssetSource,
} from '#/native/native-assets';
import { loadNativePackage } from '#/native/native-require';

function sha256(bytes: Buffer | string): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function fakeManifest(
  files: Record<string, string>,
  workerContent?: string,
): {
  manifest: NativeAssetManifest;
  source: NativeAssetSource;
} {
  const assetEntries = Object.entries(files).map(([relativePath, content]) => {
    const assetKey = `native/test-target/${relativePath}`;
    return {
      assetKey,
      relativePath,
      sha256: sha256(content),
    };
  });
  const manifestKey = 'native/test-target/manifest.json';
  const runtimeAssetKey = 'native/test-target/runtime/superagent-host';
  const manifest: NativeAssetManifest = {
    version: NATIVE_ASSET_MANIFEST_VERSION,
    target: 'test-target',
    packages: [
      {
        name: 'fake-native',
        root: 'node_modules/fake-native',
        files: assetEntries,
      },
    ],
    runtimeFiles:
      workerContent === undefined
        ? []
        : [
            {
              key: 'superagent-host',
              assetKey: runtimeAssetKey,
              relativePath: 'runtime/superagent-host/kimi-superagent-host',
              sha256: sha256(workerContent),
              mode: 0o755,
            },
          ],
  };
  const assets = new Map<string, Buffer>([
    [manifestKey, Buffer.from(JSON.stringify(manifest))],
    ...Object.entries(files).map(
      ([relativePath, content]) =>
        [`native/test-target/${relativePath}`, Buffer.from(content)] as const,
    ),
    ...(workerContent === undefined
      ? []
      : [[runtimeAssetKey, Buffer.from(workerContent)] as const]),
  ]);
  return {
    manifest,
    source: {
      getAssetKeys: () => [...assets.keys()],
      getRawAsset: (assetKey) => {
        const asset = assets.get(assetKey);
        if (asset === undefined) throw new Error(`missing test asset: ${assetKey}`);
        return asset;
      },
    },
  };
}

function sourceForManifest(manifest: unknown): NativeAssetSource {
  const key = 'native/test-target/manifest.json';
  return {
    getAssetKeys: () => [key],
    getRawAsset: (assetKey) => {
      if (assetKey !== key) throw new Error(`missing test asset: ${assetKey}`);
      return Buffer.from(JSON.stringify(manifest));
    },
  };
}

describe('native assets', () => {
  it('uses KIMI_CODE_CACHE_DIR as the native cache base when present', () => {
    expect(
      getNativeCacheBase({
        env: { KIMI_CODE_CACHE_DIR: '/tmp/kimi-cache' },
        homeDir: '/home/kimi',
        platform: 'linux',
      }),
    ).toBe('/tmp/kimi-cache');
  });

  it('extracts package assets and repairs corrupted cache files', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-native-assets-'));
    try {
      const { manifest, source } = fakeManifest({
        'node_modules/fake-native/package.json': '{"main":"index.js"}',
        'node_modules/fake-native/index.js': "module.exports = { value: 'ok' };\n",
      });

      const packageRoot = getNativePackageRoot('fake-native', {
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });
      expect(packageRoot).toBe(
        join(
          dir,
          'native',
          'test',
          'test-target',
          sha256(JSON.stringify(validateNativeAssetManifest(manifest))),
          'node_modules',
          'fake-native',
        ),
      );
      expect(readFileSync(join(packageRoot ?? '', 'index.js'), 'utf-8')).toContain("value: 'ok'");

      writeFileSync(join(packageRoot ?? '', 'index.js'), 'broken');
      const repairedRoot = getNativePackageRoot('fake-native', {
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });
      expect(repairedRoot).toBe(packageRoot);
      expect(readFileSync(join(repairedRoot ?? '', 'index.js'), 'utf-8')).toContain("value: 'ok'");
      expect(existsSync(join(dir, 'native', 'test', 'test-target'))).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('loads a package from extracted native assets', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-native-require-'));
    try {
      const { manifest, source } = fakeManifest({
        'node_modules/fake-native/package.json': '{"main":"index.js"}',
        'node_modules/fake-native/index.js': "module.exports = { value: 'ok' };\n",
      });

      const pkg = loadNativePackage<{ value: string }>('fake-native', {
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });

      expect(pkg).toEqual({ value: 'ok' });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('extracts, reuses, and repairs a runtime file in the unified cache tree', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-native-runtime-'));
    try {
      const runtimeBytes = '#!/bin/sh\necho ok\n';
      const { manifest, source } = fakeManifest(
        { 'node_modules/fake-native/package.json': '{"main":"index.js"}' },
        runtimeBytes,
      );
      const options = { cacheBase: dir, manifest, source, version: 'test' };
      const first = getNativeRuntimeFile('superagent-host', options);
      const packageRoot = getNativePackageRoot('fake-native', options);
      expect(first).toBe(
        join(
          dir,
          'native',
          'test',
          'test-target',
          sha256(JSON.stringify(validateNativeAssetManifest(manifest))),
          'runtime',
          'superagent-host',
          'kimi-superagent-host',
        ),
      );
      expect(packageRoot?.startsWith(join(dir, 'native', 'test', 'test-target'))).toBe(true);
      expect(getNativeRuntimeFile('superagent-host', options)).toBe(first);

      writeFileSync(first!, 'corrupt');
      expect(getNativeRuntimeFile('superagent-host', options)).toBe(first);
      expect(readFileSync(first!, 'utf-8')).toBe(runtimeBytes);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('throws on corrupt runtime file assets without returning stale paths', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-native-runtime-fail-'));
    try {
      const missing = fakeManifest({});
      expect(
        getNativeRuntimeFile('superagent-host', {
          cacheBase: dir,
          manifest: missing.manifest,
          source: missing.source,
          version: 'test',
        }),
      ).toBeNull();

      const corrupt = fakeManifest({}, 'runtime');
      const corruptSource: NativeAssetSource = {
        getAssetKeys: () => corrupt.source.getAssetKeys(),
        getRawAsset: (key) =>
          key.endsWith('/runtime/superagent-host')
            ? Buffer.from('wrong')
            : corrupt.source.getRawAsset(key),
      };
      expect(() =>
        getNativeRuntimeFile('superagent-host', {
          cacheBase: dir,
          manifest: corrupt.manifest,
          source: corruptSource,
          version: 'test',
        }),
      ).toThrow();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('only verifies the requested runtime file instead of the whole asset tree', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-native-targeted-'));
    try {
      const { manifest, source } = fakeManifest(
        {
          'node_modules/fake-native/package.json': '{"main":"index.js"}',
          'node_modules/fake-native/index.js': "module.exports = { value: 'ok' };\n",
        },
        'export const worker = true;\n',
      );
      const reads: string[] = [];
      const counting: NativeAssetSource = {
        getAssetKeys: () => source.getAssetKeys(),
        getRawAsset: (assetKey) => {
          reads.push(assetKey);
          return source.getRawAsset(assetKey);
        },
      };

      const workerPath = getNativeRuntimeFile('superagent-host', {
        cacheBase: dir,
        manifest,
        source: counting,
        version: 'test',
      });
      expect(workerPath).not.toBeNull();
      expect(reads).toEqual(['native/test-target/runtime/superagent-host']);

      reads.length = 0;
      const packageRoot = getNativePackageRoot('fake-native', {
        cacheBase: dir,
        manifest,
        source: counting,
        version: 'test',
      });
      expect(packageRoot).not.toBeNull();
      expect(reads).toEqual([
        'native/test-target/node_modules/fake-native/package.json',
        'native/test-target/node_modules/fake-native/index.js',
      ]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('rejects unsupported or structurally incomplete native manifest versions', () => {
    const valid = fakeManifest({}, 'worker').manifest;
    const cases: Array<{ manifest: unknown; error: RegExp }> = [
      { manifest: { ...valid, version: 1 }, error: /Unsupported native asset manifest version: 1/ },
      {
        manifest: {
          version: NATIVE_ASSET_MANIFEST_VERSION,
          target: 'test-target',
          runtimeFiles: [],
        },
        error: /packages must be an array/,
      },
      {
        manifest: { version: NATIVE_ASSET_MANIFEST_VERSION, target: 'test-target', packages: [] },
        error: /runtimeFiles must be an array/,
      },
      { manifest: { ...valid, packages: {} }, error: /packages must be an array/ },
      { manifest: { ...valid, runtimeFiles: {} }, error: /runtimeFiles must be an array/ },
    ];

    for (const item of cases) {
      expect(() =>
        getEmbeddedNativeAssetManifest(sourceForManifest(item.manifest), 'test-target'),
      ).toThrow(item.error);
    }
  });

  it('rejects unsafe paths, invalid file metadata, and duplicate manifest keys', () => {
    const valid = fakeManifest({}, 'worker').manifest;
    const worker = valid.runtimeFiles[0]!;
    const invalidRuntimeFiles: Array<{ file: Record<string, unknown>; error: RegExp }> = [
      { file: { ...worker, relativePath: '/tmp/worker.mjs' }, error: /safe relative path/ },
      { file: { ...worker, relativePath: '../worker.mjs' }, error: /safe relative path/ },
      { file: { ...worker, relativePath: 'runtime\\..\\worker.mjs' }, error: /safe relative path/ },
      { file: { ...worker, sha256: 'not-a-sha' }, error: /64 lowercase hex/ },
      { file: { ...worker, mode: 0o1000 }, error: /mode must be an integer/ },
      { file: { ...worker, assetKey: 42 }, error: /assetKey must be a non-empty string/ },
    ];
    for (const item of invalidRuntimeFiles) {
      expect(() =>
        getEmbeddedNativeAssetManifest(
          sourceForManifest({ ...valid, runtimeFiles: [item.file] }),
          'test-target',
        ),
      ).toThrow(item.error);
    }

    const validPackage = valid.packages[0]!;
    expect(() =>
      getEmbeddedNativeAssetManifest(
        sourceForManifest({
          ...valid,
          packages: [{ ...validPackage, root: '../node_modules/fake-native' }],
        }),
        'test-target',
      ),
    ).toThrow(/safe relative path/);
    expect(() =>
      getEmbeddedNativeAssetManifest(
        sourceForManifest({
          ...valid,
          packages: [{ ...validPackage, files: {} }],
        }),
        'test-target',
      ),
    ).toThrow(/files must be an array/);

    expect(() =>
      getEmbeddedNativeAssetManifest(
        sourceForManifest({
          ...valid,
          runtimeFiles: [
            worker,
            {
              ...worker,
              assetKey: 'native/test-target/runtime/other',
              relativePath: 'runtime/other.mjs',
            },
          ],
        }),
        'test-target',
      ),
    ).toThrow(/duplicate runtime key/);

    expect(() =>
      getEmbeddedNativeAssetManifest(
        sourceForManifest({
          ...valid,
          runtimeFiles: [
            worker,
            {
              ...worker,
              key: 'other',
              relativePath: 'runtime/other.mjs',
            },
          ],
        }),
        'test-target',
      ),
    ).toThrow(/duplicate assetKey/);
  });
});

describe('bun embedded assets', () => {
  const bunGlobal = globalThis as unknown as { __KIMI_BUN_ASSETS__?: Record<string, string> };

  beforeEach(() => {
    delete bunGlobal.__KIMI_BUN_ASSETS__;
  });

  afterEach(() => {
    delete bunGlobal.__KIMI_BUN_ASSETS__;
  });

  it('returns null when the Bun asset global is missing or empty', () => {
    expect(getBunEmbeddedAssetSource()).toBeNull();
    bunGlobal.__KIMI_BUN_ASSETS__ = {};
    expect(getBunEmbeddedAssetSource()).toBeNull();
  });

  it('exposes asset keys and raw file contents from mapped paths', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-bun-assets-'));
    try {
      const textPath = join(dir, 'worker.mjs');
      const binaryPath = join(dir, 'native.bin');
      const worker = 'export const worker = true;\n';
      const binary = Buffer.from([0x00, 0xff, 0x10, 0xfe]);
      writeFileSync(textPath, worker, 'utf-8');
      writeFileSync(binaryPath, binary);

      bunGlobal.__KIMI_BUN_ASSETS__ = {
        'native/test-target/runtime/worker': textPath,
        'native/test-target/native.bin': binaryPath,
      };

      const source = getBunEmbeddedAssetSource();
      expect(source).not.toBeNull();
      expect(source!.getAssetKeys()).toEqual([
        'native/test-target/runtime/worker',
        'native/test-target/native.bin',
      ]);
      expect(source!.getRawAsset('native/test-target/runtime/worker')).toEqual(
        Buffer.from(worker, 'utf-8'),
      );
      expect(source!.getRawAsset('native/test-target/native.bin')).toEqual(binary);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('throws when looking up an unknown asset key', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-bun-assets-unknown-'));
    try {
      const path = join(dir, 'asset.txt');
      writeFileSync(path, 'ok');
      bunGlobal.__KIMI_BUN_ASSETS__ = { 'native/known': path };

      const source = getBunEmbeddedAssetSource()!;
      expect(() => source.getRawAsset('native/missing')).toThrow(/Unknown Bun embedded asset/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
