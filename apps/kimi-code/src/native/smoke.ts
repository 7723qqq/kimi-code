import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';

import { t } from '#/i18n';

import {
  getEmbeddedNativeAssetManifest,
  getNativePackageRoot,
} from './native-assets';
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
    throw new TypeError(`pi-tui native helper exports are unexpected: ${rel}`);
  }
}

async function runSmoke(): Promise<void> {
  const manifest = getEmbeddedNativeAssetManifest();
  if (manifest === null) throw new Error(t('tui.statusMessages.nativeManifestNotAvailable'));
  for (const packageName of smokePackages) {
    if (getNativePackageRoot(packageName, { manifest }) === null) {
      throw new Error(`Native package is not available: ${packageName}`);
    }
  }
  smokePiTuiNativeLoad();
  await Promise.resolve();
  process.stdout.write(`Native asset smoke passed: ${manifest.target}\n`);
}

export function runNativeAssetSmokeIfRequested(): boolean {
  if (!nativeAssetSmokeRequested()) return false;
  void runSmoke().then(
    () => process.exit(0),
    (error: unknown) => {
      const message = error instanceof Error ? error.message : String(error);
      process.stderr.write(`Native asset smoke failed: ${message}\n`);
      process.exit(1);
    },
  );
  return true;
}
