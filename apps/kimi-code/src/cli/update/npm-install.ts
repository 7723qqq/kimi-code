import { existsSync, lstatSync, readFileSync, realpathSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';

import { t } from '#/i18n';
import { npmPackageDir } from '../../../scripts/postinstall/reach.mjs';
import { ensureKimiCommand } from '../../../scripts/postinstall/takeover.mjs';
import { getHostPackageRoot } from '../version';
import { npmGlobalPrefix } from './source';
import { NPM_PACKAGE_NAME } from './types';

export async function checkNpmUpdateTarget(
  npm: string,
  root = getHostPackageRoot(),
): Promise<void> {
  const prefix = await npmGlobalPrefix(process.platform, npm);
  const installed = npmPackageDir(prefix, NPM_PACKAGE_NAME);
  if (
    !isAbsolute(prefix) ||
    !existsSync(installed) ||
    realpathSync(installed) !== realpathSync(root)
  ) {
    throw new Error(t('tui.statusMessages.npmPrefixMismatch'));
  }
  const bin = join(prefix, 'bin', 'kimi');
  const current = lstatSync(bin, { throwIfNoEntry: false });
  if (!current) return;
  if (
    current.isSymbolicLink() &&
    existsSync(bin) &&
    realpathSync(bin) === realpathSync(join(root, 'dist', 'main.mjs'))
  ) {
    return;
  }
  throw new Error(t('tui.statusMessages.npmRefusingReplace', { bin }));
}

export function verifyNpmUpdate(version: string, root = getHostPackageRoot()): void {
  const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')) as {
    name?: string;
    version?: string;
  };
  if (pkg.name !== NPM_PACKAGE_NAME || pkg.version !== version) {
    throw new Error(
      t('tui.statusMessages.npmInstallVerifyFailed', {
        root,
        package: NPM_PACKAGE_NAME,
        version,
      }),
    );
  }
  ensureKimiCommand(join(root, 'dist', 'main.mjs'), process.env['PATH'] ?? '', { fix: false });
}
