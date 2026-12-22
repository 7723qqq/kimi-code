import { describe, expect, it } from 'bun:test';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import {
  cleanupStaleWebCache,
  cleanupStaleWebCacheForCurrent,
  getNativeWebAssetsDir,
  getWebAssetCacheRoot,
  WEB_ASSET_MANIFEST_VERSION,
  type WebAssetManifest,
  type WebAssetSource,
} from '#/native/web-assets';

function sha256(bytes: Buffer | string): string {
  return createHash('sha256').update(bytes).digest('hex');
}

function fakeWebAssets(files: Record<string, string>): {
  manifest: WebAssetManifest;
  source: WebAssetSource;
} {
  const manifest: WebAssetManifest = {
    version: WEB_ASSET_MANIFEST_VERSION,
    target: 'test-target',
    root: 'dist-web',
    files: Object.entries(files).map(([relativePath, content]) => ({
      assetKey: `web/test-target/dist-web/${relativePath}`,
      relativePath,
      sha256: sha256(content),
    })),
  };
  const assets = new Map<string, Buffer>([
    ['web/test-target/manifest.json', Buffer.from(JSON.stringify(manifest))],
    ...Object.entries(files).map(
      ([relativePath, content]) =>
        [`web/test-target/dist-web/${relativePath}`, Buffer.from(content)] as const,
    ),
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

describe('web assets', () => {
  it('extracts embedded web assets into a dist-web cache directory', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-web-assets-runtime-'));
    try {
      const { manifest, source } = fakeWebAssets({
        'index.html': '<div id="app"></div>\n',
        'assets/app.js': 'console.log("ok");\n',
      });

      const webDir = getNativeWebAssetsDir({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });

      expect(webDir).toBe(getWebAssetCacheRoot(manifest, { cacheBase: dir, version: 'test' }));
      expect(readFileSync(join(webDir ?? '', 'index.html'), 'utf-8')).toBe(
        '<div id="app"></div>\n',
      );
      expect(readFileSync(join(webDir ?? '', 'assets', 'app.js'), 'utf-8')).toBe(
        'console.log("ok");\n',
      );
      expect(existsSync(join(dir, 'web', 'test', 'test-target'))).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('repairs corrupted extracted files on the next lookup', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-web-assets-repair-'));
    try {
      const { manifest, source } = fakeWebAssets({
        'index.html': '<html></html>',
      });

      const webDir = getNativeWebAssetsDir({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });
      writeFileSync(join(webDir ?? '', 'index.html'), 'broken');

      const repairedDir = getNativeWebAssetsDir({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });

      expect(repairedDir).toBe(webDir);
      expect(readFileSync(join(repairedDir ?? '', 'index.html'), 'utf-8')).toBe('<html></html>');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('returns null when no SEA web asset source is available', () => {
    expect(getNativeWebAssetsDir({ source: null })).toBeNull();
  });

  function requireWebRoot(
    options: NonNullable<Parameters<typeof getNativeWebAssetsDir>[0]>,
  ): string {
    const root = getNativeWebAssetsDir(options);
    if (root === null) throw new Error('expected active web root');
    return root;
  }

  it('keeps the active dist-web generation even when another sibling is newer', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-web-assets-gc-'));
    try {
      const { manifest, source } = fakeWebAssets({ 'index.html': '<div id="app"></div>\n' });
      const activeRoot = requireWebRoot({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });
      const targetDir = dirname(dirname(activeRoot));
      const activeGeneration = dirname(activeRoot);
      const newestOther = join(targetDir, 'newest-hash');
      const staleOther = join(targetDir, 'stale-hash');
      mkdirSync(join(newestOther, 'dist-web'), { recursive: true });
      mkdirSync(join(staleOther, 'dist-web'), { recursive: true });
      const now = Math.floor(Date.now() / 1000);
      utimesSync(activeGeneration, now - 300, now - 300);
      utimesSync(staleOther, now - 200, now - 200);
      utimesSync(newestOther, now - 100, now - 100);

      const result = cleanupStaleWebCache({
        cacheBase: dir,
        version: 'test',
        target: 'test-target',
        currentRoot: activeRoot,
      });

      expect(result.removed).toEqual([staleOther]);
      expect(result.kept.toSorted()).toEqual([activeGeneration, newestOther].toSorted());
      expect(statSync(activeGeneration).isDirectory()).toBe(true);
      expect(readFileSync(join(activeRoot, 'index.html'), 'utf-8')).toBe('<div id="app"></div>\n');
      expect(existsSync(staleOther)).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('prunes stale web version directories and keeps the active one', () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-web-assets-versions-'));
    try {
      const { manifest, source } = fakeWebAssets({ 'index.html': '<div id="app"></div>\n' });
      const activeRoot = requireWebRoot({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });
      const oldTarget = join(dir, 'web', '0.0.1', 'test-target');
      mkdirSync(join(oldTarget, 'old-hash', 'dist-web'), { recursive: true });
      const old = Math.floor(Date.now() / 1000) - 40 * 24 * 60 * 60;
      utimesSync(oldTarget, old, old);

      const result = cleanupStaleWebCacheForCurrent({
        cacheBase: dir,
        manifest,
        source,
        version: 'test',
      });

      expect(result?.removed).toContain(oldTarget);
      expect(existsSync(join(dir, 'web', '0.0.1'))).toBe(false);
      expect(readFileSync(join(activeRoot, 'index.html'), 'utf-8')).toBe('<div id="app"></div>\n');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
