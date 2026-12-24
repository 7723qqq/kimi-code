import { mkdirSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

import { join } from 'pathe';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { projectDirAt } from '#/app/project/projectWorkDir';
import { HostFileSystem } from '#/os/backends/node-local/hostFsService';
import { linkedWorktree, mainCheckout } from '../git/checkoutLayouts';

describe('projectDirAt', () => {
  const fs = new HostFileSystem();
  let base: string;
  let homeDirs: readonly string[];

  beforeEach(() => {
    base = realpathSync(mkdtempSync(join(tmpdir(), 'project-work-dir-')));
    const home = join(base, 'home');
    mkdirSync(home, { recursive: true });
    homeDirs = [home, realpathSync(home)];
  });

  afterEach(() => {
    rmSync(base, { recursive: true, force: true });
  });

  function dirAt(root: string, dir: string): Promise<string | undefined> {
    return projectDirAt(join(base, root), join(base, dir), { fs, homeDirs });
  }

  it('maps a linked worktree and its subdirectories to the worktree root and keeps the main checkout at its root', async () => {
    const app = mainCheckout(join(realpathSync.native(base), 'app'));
    mkdirSync(join(app, 'src'), { recursive: true });
    const fix = linkedWorktree(`${app}/.git`, join(base, 'app-fix'));
    mkdirSync(join(fix, 'src'), { recursive: true });

    await expect(realpathSync.native((await dirAt('app', 'app/src'))!)).toBe(realpathSync.native(join(base, 'app')));
    await expect(realpathSync.native((await dirAt('app', 'app-fix'))!)).toBe(realpathSync.native(fix));
    await expect(realpathSync.native((await dirAt('app', 'app-fix/src'))!)).toBe(realpathSync.native(fix));
    await expect(realpathSync.native((await dirAt('app-fix', 'app/src'))!)).toBe(realpathSync.native(join(base, 'app')));
  });

  it('leaves a directory outside any repository unresolved', async () => {
    const plain = join(base, 'plain');
    mkdirSync(join(plain, 'sub'), { recursive: true });
    await expect(dirAt('plain', 'plain/sub')).resolves.toBeUndefined();
  });
});
