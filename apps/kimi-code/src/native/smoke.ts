import { mkdtempSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

import { t } from '#/i18n';

import { getEmbeddedNativeAssetManifest, getNativePackageRoot } from './native-assets';
import { nativeAssetSmokeRequested } from './smoke-gate';

const smokePackages = ['@mariozechner/clipboard', '@moonshot-ai/pi-tui'];

function smokePiTuiNativeLoad(): void {
  const platform = process.platform;
  const arch = process.arch;
  let rel: string | undefined;
  if (platform === 'darwin' && (arch === 'x64' || arch === 'arm64')) {
    rel = join('native', 'darwin', 'prebuilds', `darwin-${arch}`, 'darwin-platform.node');
  } else if (platform === 'linux' && (arch === 'x64' || arch === 'arm64')) {
    rel = join('native', 'linux', 'prebuilds', `linux-${arch}`, 'linux-platform-x11.node');
  } else if (platform === 'win32' && (arch === 'x64' || arch === 'arm64')) {
    rel = join('native', 'win32', 'prebuilds', `win32-${arch}`, 'win32-platform.node');
  }
  if (rel === undefined) return;

  const req = createRequire(import.meta.url);
  const helper = req(join(dirname(process.execPath), rel)) as {
    getText?: unknown;
    getImage?: unknown;
  };
  if (typeof helper.getText !== 'function' || typeof helper.getImage !== 'function') {
    throw new TypeError(t('tui.statusMessages.nativePiTuiUnexpectedExports', { path: rel }));
  }
}

function smokeSqlite(): string {
  const dir = mkdtempSync(join(tmpdir(), 'kimi-sqlite-smoke-'));
  let db: DatabaseSync | null = null;
  try {
    db = new DatabaseSync(join(dir, 'smoke.sqlite'));
    db.exec('PRAGMA journal_mode = WAL; CREATE TABLE t (id TEXT PRIMARY KEY, body TEXT);');
    db.prepare('INSERT INTO t (id, body) VALUES (?, ?)').run('row-1', 'sqlite-ok');
    const row = db.prepare('SELECT body FROM t WHERE id = ?').get('row-1') as
      | { body?: string }
      | undefined;
    if (row?.body !== 'sqlite-ok') {
      throw new Error(
        t('tui.statusMessages.nativeSqliteSmokeUnexpected', { row: JSON.stringify(row) }),
      );
    }
    const versionRow = db.prepare('SELECT sqlite_version() AS v').get() as { v?: string };
    return versionRow.v ?? 'unknown';
  } finally {
    db?.close();
    rmSync(dir, { recursive: true, force: true });
  }
}

function runSmoke(): void {
  const manifest = getEmbeddedNativeAssetManifest();
  if (manifest === null) throw new Error(t('tui.statusMessages.nativeManifestNotAvailable'));
  for (const packageName of smokePackages) {
    if (getNativePackageRoot(packageName, { manifest }) === null) {
      throw new Error(
        t('tui.statusMessages.nativePackageUnavailable', { packageName }),
      );
    }
  }
  smokePiTuiNativeLoad();
  const sqliteVersion = smokeSqlite();
  process.stdout.write(
    `${t('tui.statusMessages.nativeAssetSmokePassed', {
      target: manifest.target,
      version: sqliteVersion,
    })}\n`,
  );
}

export function runNativeAssetSmokeIfRequested(): boolean {
  if (!nativeAssetSmokeRequested()) return false;
  try {
    runSmoke();
    process.exit(0);
  } catch (error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    process.stderr.write(
      `${t('tui.statusMessages.nativeAssetSmokeFailed', { message })}\n`,
    );
    process.exit(1);
  }
}
