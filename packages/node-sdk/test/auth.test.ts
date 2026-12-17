import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { IOAuthService } from '@moonshot-ai/agent-core-v2';
import { KIMI_CODE_PROVIDER_NAME } from '@moonshot-ai/kimi-code-oauth';

import { KimiAuthFacade, type KimiAuthIdentityChange } from '#/auth';
import { SDKRpcClientV2 } from '#/sdk-rpc-client-v2';

import { waitForAssertion } from './helpers/waitFor';
import { TEST_IDENTITY } from './test-identity';

interface ToolkitStub {
  login: (...args: readonly unknown[]) => Promise<unknown>;
  logout: (...args: readonly unknown[]) => Promise<unknown>;
  switchWorkspace: (...args: readonly unknown[]) => Promise<unknown>;
}

describe('KimiAuthFacade identity notifications', () => {
  let homeDir: string;
  let configPath: string;
  let changes: KimiAuthIdentityChange[];
  let facade: KimiAuthFacade;
  let toolkit: ToolkitStub;

  beforeEach(async () => {
    homeDir = await mkdtemp(join(tmpdir(), 'kimi-auth-facade-'));
    configPath = join(homeDir, 'config.toml');
    await writeFile(configPath, '', 'utf8');
    changes = [];
    facade = new KimiAuthFacade({
      homeDir,
      configPath,
      onIdentityChanged: (change) => {
        changes.push(change);
      },
    });
    toolkit = Reflect.get(facade, 'toolkit') as ToolkitStub;
  });

  afterEach(async () => {
    mock.restore();
    await rm(homeDir, { recursive: true, force: true });
  });

  it('notifies after login provisions the managed config', async () => {
    spyOn(toolkit, 'login').mockImplementation((_provider, options) => {
      (options as { onTokenGranted?: () => void }).onTokenGranted?.();
      return Promise.resolve({
        providerName: KIMI_CODE_PROVIDER_NAME,
        ok: true,
        provision: {
          providerName: KIMI_CODE_PROVIDER_NAME,
          defaultModel: 'model',
          defaultThinking: false,
          models: [],
        },
      });
    });

    await facade.login();

    expect(changes).toEqual([
      { providerName: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' },
      { providerName: KIMI_CODE_PROVIDER_NAME, kind: 'authenticated' },
    ]);
  });

  it('clears the previous identity when login provisioning fails after token grant', async () => {
    spyOn(toolkit, 'login').mockImplementation((_provider, options) => {
      (options as { onTokenGranted?: () => void }).onTokenGranted?.();
      return Promise.reject(new Error('config is read-only'));
    });

    try {
      await facade.login();
      expect.unreachable();
    } catch (error) {
      expect(error).toBeInstanceOf(Error);
      expect((error as Error).message).toContain('config is read-only');
    }
    expect(changes).toEqual([{ providerName: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' }]);
  });

  it('keeps the previous identity when login fails before token grant', async () => {
    spyOn(toolkit, 'login').mockRejectedValue(new Error('device authorization expired'));

    try {
      await facade.login();
      expect.unreachable();
    } catch (error) {
      expect(error).toBeInstanceOf(Error);
      expect((error as Error).message).toContain('device authorization expired');
    }
    expect(changes).toEqual([]);
  });

  it('notifies after logout removes the managed token', async () => {
    spyOn(toolkit, 'logout').mockResolvedValue({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
    });

    await facade.logout();

    expect(changes).toEqual([{ providerName: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' }]);
  });

  it('logs out with a config.toml hook on an event the engine accepts', async () => {
    const text = '[[hooks]]\nevent = "TurnStarted"\ncommand = "echo hi"\n';
    await writeFile(configPath, text, 'utf8');

    await facade.logout();

    expect(await readFile(configPath, 'utf8')).toBe(text);
  });

  it('notifies after switching the managed workspace', async () => {
    const target = { kind: 'personal' } as const;
    spyOn(toolkit, 'switchWorkspace').mockResolvedValue({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      target,
    });

    await facade.switchWorkspace(target);

    expect(changes).toEqual([{ providerName: KIMI_CODE_PROVIDER_NAME, kind: 'authenticated' }]);
  });

  it('forwards facade changes into the engine after reloading config', async () => {
    const client = new SDKRpcClientV2({ homeDir, identity: TEST_IDENTITY });
    const clientToolkit = Reflect.get(client.auth, 'toolkit') as ToolkitStub;
    spyOn(clientToolkit, 'login').mockResolvedValue({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      provision: {
        providerName: KIMI_CODE_PROVIDER_NAME,
        defaultModel: 'model',
        defaultThinking: false,
        models: [],
      },
    });
    const changed: unknown[] = [];
    client.engineAccessor.get(IOAuthService).onDidChangeIdentity((change) => {
      changed.push(change);
    });
    try {
      await client.auth.login();

      await waitForAssertion(() => {
        expect(changed).toEqual([{ provider: KIMI_CODE_PROVIDER_NAME, kind: 'authenticated' }]);
      });
    } finally {
      await client.close();
    }
  });
});
