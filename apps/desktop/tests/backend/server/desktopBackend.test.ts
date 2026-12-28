import { afterAll, beforeAll, describe, expect, it } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
  parseWindowsBashEnv,
  resolveDesktopPluginNodeRunner,
  startDesktopBackend,
  type DesktopBackend,
} from '../../../src/backend/desktopBackend';

describe('desktop Bun backend', () => {
  let home: string;
  let backend: DesktopBackend;

  // Booting the backend loads the whole KAP server and binds a real socket, so
  // the suite carries its own bound instead of the Bun leg's 1000ms default,
  // like the other desktop suites that start a server.
  beforeAll(async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-desktop-backend-'));
    backend = await startDesktopBackend({
      homeDir: home,
      disableAuth: true,
      serverVersion: '0.0.0-test',
      identity: { productName: 'test-desktop', version: '0.0.0-test', platform: 'test' },
    });
  }, { timeout: 30_000 });

  afterAll(async () => {
    await backend.close();
    await rm(home, { recursive: true, force: true });
  }, { timeout: 30_000 });

  it('serves the KAP meta endpoint from the Bun process', async () => {
    const response = await fetch(`${backend.origin}/api/v1/meta`);
    expect(response.status).toBe(200);
    const body = (await response.json()) as { code: number; data?: unknown };
    expect(body.code).toBe(0);
    expect(body.data).toBeDefined();
  }, 30_000);

  it('parses the serialized Windows Bash runtime environment', () => {
    const runtime = {
      KIMI_SHELL_PATH: 'C:\\Kimi\\windows-bash\\usr\\bin\\bash.exe',
      PATH: 'C:\\Kimi\\windows-bash\\usr\\bin;C:\\Windows\\System32',
    };
    expect(parseWindowsBashEnv(JSON.stringify(runtime))).toEqual(runtime);
    expect(parseWindowsBashEnv(undefined)).toBeUndefined();
    expect(parseWindowsBashEnv('')).toBeUndefined();
    expect(parseWindowsBashEnv('{')).toBeUndefined();
    expect(parseWindowsBashEnv('[]')).toBeUndefined();
    expect(parseWindowsBashEnv('{"KIMI_SHELL_PATH":""}')).toBeUndefined();
    expect(parseWindowsBashEnv('{"KIMI_SHELL_PATH":"x","PATH":1}')).toBeUndefined();
  });

  it('resolves the plugin node fallback runner for dev entry, compiled binary, and Electron', () => {
    expect(
      resolveDesktopPluginNodeRunner({
        execPath: 'bun.exe',
        argv: ['bun.exe', 'D:/kimi/kimi-code/apps/desktop/src/backend/entry.ts'],
        execArgv: ['--smol'],
      }),
    ).toEqual({
      command: 'bun.exe',
      args: ['--smol', 'D:/kimi/kimi-code/apps/desktop/src/backend/entry.ts', '__plugin_run_node'],
    });

    expect(
      resolveDesktopPluginNodeRunner({
        execPath: 'C:/Program Files/Kimi/kimi-desktop-backend.exe',
        argv: ['kimi-desktop-backend.exe', 'B:/~BUN/root/entry.js'],
      }),
    ).toEqual({
      command: 'C:/Program Files/Kimi/kimi-desktop-backend.exe',
      args: ['__plugin_run_node'],
    });

    expect(
      resolveDesktopPluginNodeRunner({
        execPath: '/usr/local/bin/kimi-desktop-backend',
        argv: ['kimi-desktop-backend', '/$bunfs/root/entry.js'],
      }),
    ).toEqual({
      command: '/usr/local/bin/kimi-desktop-backend',
      args: ['__plugin_run_node'],
    });

    expect(
      resolveDesktopPluginNodeRunner({
        execPath: '/Applications/Kimi.app/Contents/MacOS/Kimi',
        argv: ['Kimi', 'main.js'],
        electronVersion: '35.0.0',
      }),
    ).toBeUndefined();
  });
});
