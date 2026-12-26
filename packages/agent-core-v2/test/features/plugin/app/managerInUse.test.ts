import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { PluginManager } from '#/features/plugin/app/manager';

describe.skipIf(process.platform !== 'win32')('PluginManager updating a plugin whose folder is in use', () => {
  let home: string;
  let source: string;

  beforeEach(async () => {
    home = await mkdtemp(join(tmpdir(), 'plugin-in-use-home-'));
    source = await mkdtemp(join(tmpdir(), 'plugin-in-use-source-'));
    await mkdir(source, { recursive: true });
  });

  afterEach(async () => {
    await rm(home, { recursive: true, force: true });
    await rm(source, { recursive: true, force: true });
  });

  async function installVersion(manager: PluginManager, version: string): Promise<string> {
    await writeFile(
      join(source, 'kimi.plugin.json'),
      JSON.stringify({ name: 'demo', version }),
      'utf8',
    );
    return (await manager.install(source)).root;
  }

  async function versionIn(folder: string): Promise<string> {
    const manifest = JSON.parse(await readFile(join(folder, 'kimi.plugin.json'), 'utf8')) as {
      version: string;
    };
    return manifest.version;
  }

  it('installs beside a running folder and returns to the normal folder once released', async () => {
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();
    const running = await installVersion(manager, '1.0.0');
    const program = spawn(process.execPath, ['-e', "process.stdin.resume(); console.log('ready')"], {
      cwd: running,
    });
    await once(program.stdout, 'data');
    try {
      const updated = await installVersion(manager, '2.0.0');

      expect(updated).not.toBe(running);
      expect(dirname(updated)).toBe(dirname(running));
      expect(await versionIn(updated)).toBe('2.0.0');
      expect(await versionIn(running)).toBe('1.0.0');
    } finally {
      program.stdin.end();
      await once(program, 'exit');
    }

    const restored = await installVersion(manager, '3.0.0');
    expect(restored).toBe(running);
    expect(await versionIn(restored)).toBe('3.0.0');
    expect(await readdir(join(home, 'plugins', 'managed'))).toEqual(['demo']);
  });
});
