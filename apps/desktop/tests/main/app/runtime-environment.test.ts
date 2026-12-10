import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { relaunchDesktop } from '../../../src/main/app/relaunch';
import { applyRuntimeEnvironmentOverrides, restoreRuntimeEnvironmentForRelaunch } from '../../../src/main/app/runtime-environment';

const { userDataDir, relaunchEnv } = vi.hoisted(() => ({
  userDataDir: { value: '' },
  relaunchEnv: [] as Array<string | undefined>,
}));

vi.mock('electron', () => ({
  app: {
    getVersion: () => '1.0.0-canary.1',
    isPackaged: true,
    getPath: () => userDataDir.value,
    relaunch: () => {
      relaunchEnv.push(process.env['KIMI_CODE_HOME']);
    },
  },
}));

const KEYS = ['KIMI_CODE_HOME', 'KIMI_CODE_OAUTH_HOST', 'KIMI_CODE_BASE_URL', 'KIMI_CODE_REMOTE_CONTROL_RELAY_URL'] as const;

let root = '';

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'kimi-runtime-env-'));
  userDataDir.value = root;
  relaunchEnv.length = 0;
  for (const key of KEYS) delete process.env[key];
});

afterEach(() => {
  restoreRuntimeEnvironmentForRelaunch();
  for (const key of KEYS) delete process.env[key];
  rmSync(root, { recursive: true, force: true });
});

describe('applyRuntimeEnvironmentOverrides', () => {
  it('applies a valid overrides file', () => {
    writeFileSync(join(root, 'runtime-environment.json'), JSON.stringify({ KIMI_CODE_BASE_URL: 'https://example.com' }));
    expect(applyRuntimeEnvironmentOverrides()).toBeNull();
    expect(process.env['KIMI_CODE_BASE_URL']).toBe('https://example.com');
  });

  it('still boots when the overrides file is unreadable', () => {
    writeFileSync(join(root, 'runtime-environment.json'), '{ not json');
    expect(() => applyRuntimeEnvironmentOverrides()).not.toThrow();
    expect(process.env['KIMI_CODE_BASE_URL']).toBeUndefined();
  });

  it('reports the unreadable overrides file instead of failing silently', () => {
    writeFileSync(join(root, 'runtime-environment.json'), '{ not json');
    expect(applyRuntimeEnvironmentOverrides()).toContain('ignoring unreadable runtime environment overrides');
  });

  it('keeps the launcher-provided KIMI_CODE_HOME when no override names it', () => {
    const launcherHome = join(root, '.kimi-code-launcher');
    process.env['KIMI_CODE_HOME'] = launcherHome;
    expect(applyRuntimeEnvironmentOverrides()).toBeNull();
    expect(process.env['KIMI_CODE_HOME']).toBe(launcherHome);
  });

  it('keeps the original env snapshot out of process.env and restores it before relaunch', () => {
    const launcherHome = join(root, '.kimi-code-launcher');
    process.env['KIMI_CODE_HOME'] = launcherHome;
    writeFileSync(
      join(root, 'runtime-environment.json'),
      JSON.stringify({ KIMI_CODE_HOME: join(root, '.kimi-code-test') }),
    );
    expect(applyRuntimeEnvironmentOverrides()).toBeNull();
    expect(process.env['KIMI_CODE_HOME']).toBe(join(root, '.kimi-code-test'));
    expect(process.env['KIMI_DESKTOP_ORIGINAL_ENV']).toBeUndefined();

    relaunchDesktop();
    expect(relaunchEnv).toEqual([launcherHome]);
  });

  it('still boots when an override names an endpoint that is not http(s)', () => {
    writeFileSync(join(root, 'runtime-environment.json'), JSON.stringify({ KIMI_CODE_BASE_URL: 'file:///etc/passwd' }));
    expect(applyRuntimeEnvironmentOverrides()).toContain('ignoring unreadable runtime environment overrides');
    expect(process.env['KIMI_CODE_BASE_URL']).toBeUndefined();
  });
});
