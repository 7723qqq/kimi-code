import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { IOAuthService } from '@moonshot-ai/agent-core-v2';
import {
  BUSINESS_WORKSPACE_DISABLED_ERROR_CODE,
  BUSINESS_WORKSPACE_DISABLED_MESSAGE,
  BusinessMembershipRevokedError,
  KIMI_CODE_PROVIDER_NAME,
  OAuthWorkspaceSwitchError,
  type DeviceAuthorization,
} from '@moonshot-ai/kimi-code-account';

import { KimiAuthFacade, type KimiAuthIdentityChange } from '#/auth';
import { SDKRpcClientV2 } from '#/sdk-rpc-client-v2';

import { waitForAssertion } from './helpers/waitFor';
import { TEST_IDENTITY } from './test-identity';

interface ToolkitStub {
  login: (...args: readonly unknown[]) => Promise<unknown>;
  logout: (...args: readonly unknown[]) => Promise<unknown>;
  switchWorkspace: (...args: readonly unknown[]) => Promise<unknown>;
  getCachedAccessToken: (...args: readonly unknown[]) => Promise<string | undefined>;
  getCachedIdentity: (
    ...args: readonly unknown[]
  ) => Promise<{ userId?: string; businessId?: string } | null>;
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

describe('KimiAuthFacade telemetry', () => {
  let homeDir: string;
  let configPath: string;
  let telemetry: {
    track: ReturnType<typeof mock>;
    flush: ReturnType<typeof mock>;
  };
  let facade: KimiAuthFacade;
  let toolkit: ToolkitStub;

  beforeEach(async () => {
    homeDir = await mkdtemp(join(tmpdir(), 'kimi-auth-facade-telemetry-'));
    configPath = join(homeDir, 'config.toml');
    await writeFile(configPath, '', 'utf8');
    telemetry = { track: mock(), flush: mock(() => Promise.resolve()) };
    facade = new KimiAuthFacade({ homeDir, configPath, telemetry });
    toolkit = Reflect.get(facade, 'toolkit') as ToolkitStub;
  });

  afterEach(async () => {
    mock.restore();
    await rm(homeDir, { recursive: true, force: true });
  });

  it('distinguishes device-code login from cached credential refresh', async () => {
    const deviceAuth: DeviceAuthorization = {
      userCode: 'ABCD-EFGH',
      deviceCode: 'device-code',
      verificationUri: 'https://example.com/device',
      verificationUriComplete: 'https://example.com/device?code=ABCD-EFGH',
      expiresIn: 900,
      interval: 5,
    };
    spyOn(toolkit, 'login').mockImplementation(async (_provider, options) => {
      await (options as { onDeviceCode?: (auth: DeviceAuthorization) => void | Promise<void> }).onDeviceCode?.(deviceAuth);
      return {
        providerName: KIMI_CODE_PROVIDER_NAME,
        ok: true,
        provision: { providerName: KIMI_CODE_PROVIDER_NAME, defaultModel: 'model', defaultThinking: false, models: [] },
      };
    });

    await facade.login(KIMI_CODE_PROVIDER_NAME);
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_login_finished', expect.objectContaining({
      provider: KIMI_CODE_PROVIDER_NAME,
      status: 'authenticated',
      already_logged_in: false,
    }));

    spyOn(toolkit, 'login').mockResolvedValue({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      provision: { providerName: KIMI_CODE_PROVIDER_NAME, defaultModel: 'model', defaultThinking: false, models: [] },
    });
    await facade.login();
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_login_finished', expect.objectContaining({
      provider: KIMI_CODE_PROVIDER_NAME,
      status: 'authenticated',
      already_logged_in: true,
    }));
  });

  it('classifies denied and cancelled login telemetry separately', async () => {
    spyOn(toolkit, 'login').mockRejectedValueOnce(new BusinessMembershipRevokedError('REASON_BUSINESS_MEMBER_REMOVED'));
    await expect(facade.login()).rejects.toThrow();
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_login_finished', expect.objectContaining({
      status: 'denied',
      error_type: 'REASON_BUSINESS_MEMBER_REMOVED',
    }));

    const controller = new AbortController();
    spyOn(toolkit, 'login').mockImplementationOnce(async () => {
      controller.abort();
      throw new Error('aborted');
    });
    await expect(facade.login(KIMI_CODE_PROVIDER_NAME, { signal: controller.signal })).rejects.toThrow('aborted');
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_login_finished', expect.objectContaining({
      status: 'cancelled',
    }));
  });

  it('flushes logout telemetry before removing managed credentials', async () => {
    const order: string[] = [];
    spyOn(toolkit, 'getCachedAccessToken').mockResolvedValue('cached-token');
    spyOn(toolkit, 'logout').mockImplementation(async () => {
      order.push('logout');
      return { providerName: KIMI_CODE_PROVIDER_NAME, ok: true };
    });
    telemetry.flush.mockImplementation(async () => {
      order.push('flush');
    });

    await facade.logout();
    expect(order).toEqual(['flush', 'logout']);
    expect(telemetry.track).toHaveBeenCalledWith('logout', {
      provider: KIMI_CODE_PROVIDER_NAME,
      trigger: 'user',
    });
  });

  it('reports workspace switch success and OAuth failures', async () => {
    spyOn(toolkit, 'switchWorkspace').mockResolvedValueOnce({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      target: { kind: 'business', businessId: 'biz-1' },
    });
    await facade.switchWorkspace({ kind: 'business', businessId: 'biz-1' });
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_workspace_switch_finished', expect.objectContaining({
      outcome: 'ok',
      target_type: 'business',
      business_id: 'biz-1',
    }));

    spyOn(toolkit, 'switchWorkspace').mockRejectedValueOnce(new OAuthWorkspaceSwitchError(
      BUSINESS_WORKSPACE_DISABLED_MESSAGE,
      { status: 403, oauthError: BUSINESS_WORKSPACE_DISABLED_ERROR_CODE, committed: false },
    ));
    await expect(facade.switchWorkspace({ kind: 'business', businessId: 'biz-disabled' })).rejects.toThrow(
      BUSINESS_WORKSPACE_DISABLED_MESSAGE,
    );
    expect(telemetry.track).toHaveBeenLastCalledWith('oauth_workspace_switch_finished', expect.objectContaining({
      outcome: 'error',
      error_type: BUSINESS_WORKSPACE_DISABLED_ERROR_CODE,
    }));
  });

  it('syncs telemetry business identity before login and switch events and clears it after logout flush', async () => {
    const steps: string[] = [];
    const trackedTelemetry = {
      track: mock((event: string) => {
        steps.push(`track:${event}`);
      }),
      setIdentity: (identity: { businessId?: string } | null) => {
        steps.push(`identity:${identity === null ? 'null' : (identity.businessId ?? '')}`);
      },
      flush: mock(async () => {
        steps.push('flush');
      }),
    };
    const trackedFacade = new KimiAuthFacade({
      homeDir,
      configPath,
      telemetry: trackedTelemetry,
    });
    const trackedToolkit = Reflect.get(trackedFacade, 'toolkit') as ToolkitStub;
    let identity: { userId: string; businessId?: string } = { userId: 'u_biz_1', businessId: 'biz_1' };
    spyOn(trackedToolkit, 'getCachedIdentity').mockImplementation(async () => identity);
    spyOn(trackedToolkit, 'login').mockImplementation(async () => ({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      provision: { providerName: KIMI_CODE_PROVIDER_NAME, defaultModel: 'model', models: [] },
    }));
    spyOn(trackedToolkit, 'switchWorkspace').mockImplementation(async (target: unknown) => {
      const next = target as { kind: 'personal' } | { kind: 'business'; businessId: string };
      identity = next.kind === 'business'
        ? { userId: `u_${next.businessId}`, businessId: next.businessId }
        : { userId: 'u_personal', businessId: '' };
      return { providerName: KIMI_CODE_PROVIDER_NAME, ok: true, target: next };
    });
    spyOn(trackedToolkit, 'logout').mockImplementation(async () => ({ providerName: KIMI_CODE_PROVIDER_NAME, ok: true }));
    spyOn(trackedToolkit, 'getCachedAccessToken').mockResolvedValue('cached-token');

    await trackedFacade.login();
    await trackedFacade.switchWorkspace({ kind: 'business', businessId: 'biz_2' });
    await trackedFacade.switchWorkspace({ kind: 'personal' });
    await trackedFacade.logout();

    const idSteps = steps.filter((entry) => entry.startsWith('identity:'));
    expect(idSteps).toEqual(['identity:biz_1', 'identity:biz_2', 'identity:', 'identity:null']);
    const loginTrack = steps.indexOf('track:oauth_login_finished');
    expect(steps.indexOf('identity:biz_1')).toBeLessThan(loginTrack);
    expect(steps.indexOf('track:logout')).toBeLessThan(steps.indexOf('flush'));
    expect(steps.indexOf('flush')).toBeLessThan(steps.lastIndexOf('identity:null'));
  });
});
