import { waitForAssertion } from './helpers/waitFor';
import { setGlobal, restoreGlobals } from './helpers/stubs';
import { afterEach, describe, expect, it, mock, jest } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
  applyManagedKimiCodeConfig,
  KIMI_CODE_PROVIDER_NAME,
  KimiOAuthToolkit,
  resolveKimiCodeOAuthKey,
  resolveKimiTokenStorageName,
  type ManagedKimiConfigShape,
  type TokenInfo,
  type TokenStorage,
} from '../src';

class MemoryTokenStorage implements TokenStorage {
  readonly tokens = new Map<string, TokenInfo>();

  async load(name: string): Promise<TokenInfo | undefined> {
    return this.tokens.get(name);
  }

  async save(name: string, token: TokenInfo): Promise<void> {
    this.tokens.set(name, token);
  }

  async remove(name: string): Promise<void> {
    this.tokens.delete(name);
  }

  async list(): Promise<string[]> {
    return [...this.tokens.keys()];
  }
}

function token(accessToken: string): TokenInfo {
  return {
    accessToken,
    refreshToken: `refresh-${accessToken}`,
    expiresAt: 10_000,
    scope: '',
    tokenType: 'Bearer',
    expiresIn: 3600,
  };
}

function jwt(claims: Record<string, unknown>): string {
  const encode = (value: unknown): string => Buffer.from(JSON.stringify(value)).toString('base64url');
  return `${encode({ alg: 'ES256', typ: 'JWT' })}.${encode(claims)}.signature`;
}

function jsonResponse(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  });
}

function workspacesResponse(current: 'personal' | 'business' | 'none'): Response {
  return jsonResponse({
    workspaces: [
      { type: 'personal', current: current === 'personal', user: { nickname: 'Ada' } },
      {
        type: 'business',
        current: current === 'business',
        business: { id: 'biz_1', name: 'Acme', status: 'STATUS_ACTIVE' },
        roles: ['Member'],
      },
    ],
  });
}

const tempHomes: string[] = [];

function tempHome(): string {
  const dir = mkdtempSync(join(tmpdir(), 'kimi-token-identity-'));
  tempHomes.push(dir);
  return dir;
}

const TEST_IDENTITY = {
  productName: 'kimi-code-cli',
  version: '0.0.0-test',
  platform: 'kimi_code_cli',
} as const;

afterEach(() => {
  mock.restore();
  restoreGlobals();
  jest.restoreAllMocks();
  for (const dir of tempHomes.splice(0)) rmSync(dir, { recursive: true, force: true });
});

function managedModelsResponse(): Response {
  return new Response(
    JSON.stringify({
      data: [
        {
          id: 'kimi-for-coding',
          limit: { context: 262144 },
          reasoning: { type: 'both' },
        },
      ],
    }),
    { status: 200, headers: { 'Content-Type': 'application/json' } },
  );
}

function fetchInputUrl(input: unknown): string {
  if (typeof input === 'string') return input;
  if (input instanceof URL) return input.href;
  if (input instanceof Request) return input.url;
  throw new TypeError('expected fetch input to be a string, URL, or Request');
}

describe('resolveKimiTokenStorageName', () => {
  it('maps config oauth keys to the file storage token name', () => {
    expect(
      resolveKimiTokenStorageName({
        providerName: KIMI_CODE_PROVIDER_NAME,
        oauthKey: 'oauth/kimi-code',
      }),
    ).toBe('kimi-code');
    expect(resolveKimiTokenStorageName({ oauthKey: 'kimi-code' })).toBe('kimi-code');
    expect(resolveKimiTokenStorageName({ oauthKey: 'oauth/kimi-code-env-0123456789abcdef' })).toBe(
      'kimi-code-env-0123456789abcdef',
    );
  });

  it('accepts non-managed providers with a valid key and rejects unsafe token keys', () => {
    expect(
      resolveKimiTokenStorageName({
        providerName: 'custom',
        oauthKey: 'oauth/kimi-code',
      }),
    ).toBe('kimi-code');
    expect(
      resolveKimiTokenStorageName({
        providerName: 'kimi-code-anthropic',
        oauthKey: 'oauth/kimi-code',
      }),
    ).toBe('kimi-code');
    expect(() => resolveKimiTokenStorageName({ oauthKey: '../kimi-code' })).toThrow(/Invalid/);
  });
});

describe('KimiOAuthToolkit', () => {
  it('can be constructed without host identity', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      storage,
      now: () => 100,
    });

    await expect(toolkit.tokenProvider().getAccessToken()).resolves.toBe('access-1');
  });

  it('reports status and exposes a bearer token provider', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(toolkit.status()).resolves.toEqual({
      providers: [{ providerName: KIMI_CODE_PROVIDER_NAME, hasToken: true }],
    });
    await expect(toolkit.tokenProvider().getAccessToken()).resolves.toBe('access-1');
  });

  it('resolves bearer token providers using the configured oauth key', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('custom-kimi-code', token('custom-access'));
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(
      toolkit
        .tokenProvider(KIMI_CODE_PROVIDER_NAME, { key: 'oauth/custom-kimi-code' })
        .getAccessToken(),
    ).resolves.toBe('custom-access');
  });

  it('refreshes configured bearer token refs against their OAuth host', async () => {
    const storage = new MemoryTokenStorage();
    const oauthHost = 'https://auth.dev.example.test';
    const oauthKey = resolveKimiCodeOAuthKey({
      oauthHost,
      baseUrl: 'https://api.dev.example.test/coding/v1',
    });
    storage.tokens.set(resolveKimiTokenStorageName({ oauthKey }), {
      ...token('expired-dev-access'),
      expiresAt: 100,
    });
    const fetchImpl = mock(async (input: unknown, init?: RequestInit) => {
      expect(fetchInputUrl(input)).toBe(`${oauthHost}/api/oauth/token`);
      if (typeof init?.body !== 'string') throw new TypeError('expected form body');
      expect(new URLSearchParams(init.body).get('grant_type')).toBe('refresh_token');
      return new Response(
        JSON.stringify({
          access_token: 'rotated-dev-access',
          refresh_token: 'rotated-dev-refresh',
          expires_in: 3600,
          scope: '',
          token_type: 'Bearer',
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 1_000,
      flowConfig: {
        name: 'kimi-code',
        oauthHost: 'https://auth.kimi.com',
        clientId: 'test-client-id',
      },
    });

    await expect(
      toolkit.tokenProvider(KIMI_CODE_PROVIDER_NAME, { key: oauthKey, oauthHost }).getAccessToken(),
    ).resolves.toBe('rotated-dev-access');
  });

  it('does not reuse a cached OAuth manager across different hosts for the same token key', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('custom-kimi-code', {
      ...token('expired-custom-access'),
      expiresAt: 100,
    });
    const requests: string[] = [];
    const fetchImpl = mock(async (input: unknown) => {
      requests.push(fetchInputUrl(input));
      return new Response(
        JSON.stringify({
          access_token: `rotated-${String(requests.length)}`,
          refresh_token: `refresh-${String(requests.length)}`,
          expires_in: 3600,
          scope: '',
          token_type: 'Bearer',
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 1_000,
      flowConfig: {
        name: 'kimi-code',
        oauthHost: 'https://auth.kimi.com',
        clientId: 'test-client-id',
      },
    });

    await expect(
      toolkit
        .tokenProvider(KIMI_CODE_PROVIDER_NAME, {
          key: 'oauth/custom-kimi-code',
          oauthHost: 'https://auth.one.test/',
        })
        .getAccessToken({ force: true }),
    ).resolves.toBe('rotated-1');
    await expect(
      toolkit
        .tokenProvider(KIMI_CODE_PROVIDER_NAME, {
          key: 'oauth/custom-kimi-code',
          oauthHost: 'https://auth.two.test',
        })
        .getAccessToken({ force: true }),
    ).resolves.toBe('rotated-2');

    expect(requests).toEqual([
      'https://auth.one.test/api/oauth/token',
      'https://auth.two.test/api/oauth/token',
    ]);
  });

  it('returns the cached access token without refreshing it', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', {
      ...token('cached-access'),
      expiresAt: 1,
    });
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 10_000,
    });

    await expect(toolkit.getCachedAccessToken()).resolves.toBe('cached-access');
  });

  it('resolves cached access tokens using the configured oauth key', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('custom-kimi-code', token('custom-cached-access'));
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(
      toolkit.getCachedAccessToken(KIMI_CODE_PROVIDER_NAME, { key: 'oauth/custom-kimi-code' }),
    ).resolves.toBe('custom-cached-access');
  });

  it('returns undefined when no cached access token exists', async () => {
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage: new MemoryTokenStorage(),
      now: () => 100,
    });

    await expect(toolkit.getCachedAccessToken()).resolves.toBeUndefined();
  });

  it('derives user_id from the access token and caches business_id by that workspace-scoped id', async () => {
    const homeDir = tempHome();
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', { ...token(jwt({ user_id: 'u_biz_1' })), expiresAt: 5 });
    let now = 100;
    let workspaceLookups = 0;
    const fetchImpl = jest.fn(async (input: unknown, init?: RequestInit) => {
      const url = fetchInputUrl(input);
      if (url.endsWith('/workspaces')) {
        workspaceLookups += 1;
        return workspacesResponse('business');
      }
      if (url.endsWith('/api/oauth/token')) {
        const body = typeof init?.body === 'string' ? init.body : '';
        const userId = !body.includes('workspace_switch')
          ? 'u_biz_1'
          : body.includes('biz_2')
            ? 'u_biz_2'
            : 'u_personal';
        return jsonResponse({
          access_token: jwt({ user_id: userId, iat: now }),
          refresh_token: 'refresh-2',
          expires_in: 3600,
          token_type: 'Bearer',
        });
      }
      return new Response('not found', { status: 404 });
    });
    setGlobal('fetch', fetchImpl);
    const createToolkit = (): KimiOAuthToolkit =>
      new KimiOAuthToolkit({
        homeDir,
        identity: TEST_IDENTITY,
        storage,
        fetchImpl: fetchImpl as unknown as typeof fetch,
        now: () => now,
      });
    const toolkit = createToolkit();

    try {
      await expect(toolkit.getCachedIdentity()).resolves.toEqual({
        userId: 'u_biz_1',
        businessId: undefined,
      });
      await expect(toolkit.ensureIdentity()).resolves.toEqual({
        userId: 'u_biz_1',
        businessId: 'biz_1',
      });
      await expect(createToolkit().getCachedIdentity()).resolves.toEqual({
        userId: 'u_biz_1',
        businessId: 'biz_1',
      });

      now = 20_000;
      await toolkit.ensureFresh();
      await expect(toolkit.ensureIdentity()).resolves.toEqual({
        userId: 'u_biz_1',
        businessId: 'biz_1',
      });
      expect(workspaceLookups).toBe(1);

      await toolkit.switchWorkspace({ kind: 'personal' });
      await expect(toolkit.getCachedIdentity()).resolves.toEqual({
        userId: 'u_personal',
        businessId: '',
      });
      await toolkit.switchWorkspace({ kind: 'business', businessId: 'biz_2' });
      const lookupsAfterSwitch = workspaceLookups;
      await expect(toolkit.ensureIdentity()).resolves.toEqual({
        userId: 'u_biz_2',
        businessId: 'biz_2',
      });
      expect(workspaceLookups).toBe(lookupsAfterSwitch);
    } finally {
      restoreGlobals();
    }
  });

  it('shares one business_id lookup per user id and reports whichever token is current when it lands', async () => {
    const homeDir = tempHome();
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token(jwt({ user_id: 'u_1' })));
    let workspaces: () => Promise<Response> = async () => new Response('boom', { status: 500 });
    let workspaceLookups = 0;
    const fetchImpl = jest.fn(async (input: unknown) => {
      if (!fetchInputUrl(input).endsWith('/workspaces')) {
        return new Response('not found', { status: 404 });
      }
      workspaceLookups += 1;
      return workspaces();
    });
    const toolkit = new KimiOAuthToolkit({
      homeDir,
      identity: TEST_IDENTITY,
      storage,
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    await expect(toolkit.ensureIdentity()).resolves.toEqual({ userId: 'u_1', businessId: undefined });
    await expect(toolkit.ensureIdentity()).resolves.toEqual({ userId: 'u_1', businessId: undefined });
    expect(workspaceLookups).toBe(1);

    storage.tokens.set('kimi-code', token(jwt({ user_id: 'u_2' })));
    workspaces = async () => workspacesResponse('none');
    await expect(toolkit.ensureIdentity()).resolves.toEqual({ userId: 'u_2', businessId: undefined });

    storage.tokens.set('kimi-code', token(jwt({ user_id: 'u_3' })));
    let releaseWorkspaces!: (response: Response) => void;
    workspaces = () =>
      new Promise((resolve) => {
        releaseWorkspaces = resolve;
      });
    const lookup = toolkit.ensureIdentity();
    await waitForAssertion(() => expect(workspaceLookups).toBe(3));
    await toolkit.logout();
    releaseWorkspaces(workspacesResponse('business'));
    await expect(lookup).resolves.toBeNull();
    storage.tokens.set('kimi-code', token(jwt({ user_id: 'u_3' })));
    await expect(toolkit.getCachedIdentity()).resolves.toEqual({ userId: 'u_3', businessId: 'biz_1' });

    storage.tokens.set('kimi-code', token('opaque-access-token'));
    await expect(toolkit.ensureIdentity()).resolves.toEqual({});
    expect(workspaceLookups).toBe(3);
  });

  it('provisions managed config after login when an adapter is configured', async () => {
    const storage = new MemoryTokenStorage();
    const order: string[] = [];
    const write = mock(() => {
      order.push('write');
    });
    const onTokenGranted = mock(() => {
      order.push('token-granted');
    });
    const fetchImpl = mock(async () => managedModelsResponse()) as unknown as typeof fetch;
    const config: { providers: Record<string, unknown> } = { providers: {} };
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
      fetchImpl,
      configAdapter: {
        read: () => config,
        write,
        apply: (target, input) => {
          target.providers[KIMI_CODE_PROVIDER_NAME] = {
            type: 'kimi',
            apiKey: '',
          };
          return {
            defaultModel: `kimi-code/${input.models[0]?.id ?? 'unknown'}`,
            defaultThinking: true,
          };
        },
      },
    });

    storage.tokens.set('kimi-code', token('access-1'));
    await expect(toolkit.login(undefined, { onTokenGranted })).resolves.toMatchObject({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
      provision: {
        defaultModel: 'kimi-code/kimi-for-coding',
      },
    });
    expect(write).toHaveBeenCalledWith(config);
    expect(order).toEqual(['token-granted', 'write']);
  });

  it.each([401, 402])(
    'force-refreshes a stored token when managed model provisioning rejects cached auth with HTTP %i',
    async (status) => {
      const storage = new MemoryTokenStorage();
      const write = mock();
      const onDeviceCode = mock();
      const config = { providers: {} };
      const oauthHost = 'https://auth.test';
      const oauthKey = resolveKimiCodeOAuthKey({ oauthHost });
      storage.tokens.set(resolveKimiTokenStorageName({ oauthKey }), token('stale-access'));
      const fetchMock = mock()
        .mockResolvedValueOnce(
          new Response(
            JSON.stringify({
              error: { message: 'The API Key appears to be invalid or may have expired.' },
            }),
            { status, headers: { 'Content-Type': 'application/json' } },
          ),
        )
        .mockResolvedValueOnce(managedModelsResponse());
      const fetchImpl = fetchMock as unknown as typeof fetch;
      const oauthFetch = mock(async (_input: unknown, init?: RequestInit) => {
        if (typeof init?.body !== 'string') throw new TypeError('expected form body');
        const body = new URLSearchParams(init.body);
        if (body.get('grant_type') !== 'refresh_token') {
          throw new Error(`unexpected OAuth grant: ${body.get('grant_type') ?? '<missing>'}`);
        }
        return new Response(
          JSON.stringify({
            access_token: 'rotated-access',
            refresh_token: 'rotated-refresh',
            expires_in: 3600,
            scope: '',
            token_type: 'Bearer',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      });
      setGlobal('fetch', oauthFetch);
      const toolkit = new KimiOAuthToolkit({
        homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
        identity: TEST_IDENTITY,
        storage,
        now: () => 100,
        fetchImpl,
        flowConfig: {
          name: 'kimi-code',
          oauthHost,
          clientId: 'test-client-id',
        },
        configAdapter: {
          read: () => config,
          write,
          apply: (target, input) => {
            target.providers[KIMI_CODE_PROVIDER_NAME] = {
              type: 'kimi',
              apiKey: '',
            };
            return {
              defaultModel: `kimi-code/${input.models[0]?.id ?? 'unknown'}`,
              defaultThinking: true,
            };
          },
        },
      });

      await expect(toolkit.login(undefined, { onDeviceCode })).resolves.toMatchObject({
        providerName: KIMI_CODE_PROVIDER_NAME,
        ok: true,
        provision: {
          defaultModel: 'kimi-code/kimi-for-coding',
        },
      });
      expect(fetchMock).toHaveBeenCalledTimes(2);
      const firstModelRequest = fetchMock.mock.calls[0]?.[1] as RequestInit | undefined;
      const secondModelRequest = fetchMock.mock.calls[1]?.[1] as RequestInit | undefined;
      expect(new Headers(firstModelRequest?.headers).get('authorization')).toBe(
        'Bearer stale-access',
      );
      expect(new Headers(secondModelRequest?.headers).get('authorization')).toBe(
        'Bearer rotated-access',
      );
      expect(oauthFetch).toHaveBeenCalledTimes(1);
      expect(onDeviceCode).not.toHaveBeenCalled();
      expect(write).toHaveBeenCalledWith(config);
    },
  );

  it('uses a scoped credential slot for non-default OAuth login environments', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('prod-access'));
    const config: ManagedKimiConfigShape = { providers: {} };
    const devBaseUrl = 'https://api.dev.example.test/coding/v1';
    const devOauthHost = 'https://auth.dev.example.test';
    const devOauthKey = resolveKimiCodeOAuthKey({
      oauthHost: devOauthHost,
      baseUrl: devBaseUrl,
    });
    const devStorageName = resolveKimiTokenStorageName({ oauthKey: devOauthKey });
    const write = mock();
    const fetchMock = mock(async (_input: unknown, _init?: RequestInit) => managedModelsResponse());
    const oauthFetch = mock(async (_input: unknown, init?: RequestInit) => {
      if (typeof init?.body !== 'string') throw new TypeError('expected form body');
      const body = new URLSearchParams(init.body);
      if (body.get('grant_type') === 'urn:ietf:params:oauth:grant-type:device_code') {
        return new Response(
          JSON.stringify({
            access_token: 'dev-access',
            refresh_token: 'dev-refresh',
            expires_in: 3600,
            scope: '',
            token_type: 'Bearer',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response(
        JSON.stringify({
          user_code: 'WDJB-MJHT',
          device_code: 'device-code',
          verification_uri: `${devOauthHost}/verify`,
          verification_uri_complete: `${devOauthHost}/verify?user_code=WDJB-MJHT`,
          expires_in: 600,
          interval: 1,
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    });
    setGlobal('fetch', oauthFetch);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
      fetchImpl: fetchMock as unknown as typeof fetch,
      flowConfig: {
        name: 'kimi-code',
        oauthHost: devOauthHost,
        clientId: 'test-client-id',
      },
      configAdapter: {
        read: () => config,
        write,
        apply: applyManagedKimiCodeConfig,
      },
    });

    await expect(toolkit.login(undefined, { baseUrl: devBaseUrl })).resolves.toMatchObject({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
    });
    expect(oauthFetch).toHaveBeenCalledTimes(2);
    expect(storage.tokens.get('kimi-code')?.accessToken).toBe('prod-access');
    expect(storage.tokens.get(devStorageName)?.accessToken).toBe('dev-access');
    expect(config.providers[KIMI_CODE_PROVIDER_NAME]?.oauth).toEqual({
      storage: 'file',
      key: devOauthKey,
      oauthHost: devOauthHost,
    });
    const modelRequest = fetchMock.mock.calls[0]?.[1] as RequestInit | undefined;
    expect(new Headers(modelRequest?.headers).get('authorization')).toBe('Bearer dev-access');
    expect(write).toHaveBeenCalledWith(config);
  });

  it('starts a new device flow when the stored refresh token is invalid', async () => {
    const storage = new MemoryTokenStorage();
    const oauthHost = 'https://auth.test';
    const oauthKey = resolveKimiCodeOAuthKey({ oauthHost });
    const storageName = resolveKimiTokenStorageName({ oauthKey });
    storage.tokens.set(storageName, {
      ...token('stale-access'),
      refreshToken: 'revoked-refresh',
      expiresAt: 101,
    });
    const onDeviceCode = mock();
    const fetchImpl = mock(async (_input: unknown, init?: RequestInit) => {
      if (typeof init?.body !== 'string') throw new TypeError('expected form body');
      const body = new URLSearchParams(init.body);
      if (body.get('grant_type') === 'refresh_token') {
        return new Response(
          JSON.stringify({
            error: 'invalid_grant',
            error_description: 'The provided authorization grant is invalid',
          }),
          { status: 400, headers: { 'Content-Type': 'application/json' } },
        );
      }
      if (body.get('grant_type') === 'urn:ietf:params:oauth:grant-type:device_code') {
        return new Response(
          JSON.stringify({
            access_token: 'fresh-access',
            refresh_token: 'fresh-refresh',
            expires_in: 3600,
            scope: '',
            token_type: 'Bearer',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        );
      }
      return new Response(
        JSON.stringify({
          user_code: 'WDJB-MJHT',
          device_code: 'device-code',
          verification_uri: 'https://auth.test/verify',
          verification_uri_complete: 'https://auth.test/verify?user_code=WDJB-MJHT',
          expires_in: 600,
          interval: 1,
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      );
    }) as unknown as typeof fetch;
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
      flowConfig: {
        name: 'kimi-code',
        oauthHost,
        clientId: 'test-client-id',
      },
    });

    await expect(toolkit.login(undefined, { onDeviceCode })).resolves.toMatchObject({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
    });
    expect(onDeviceCode).toHaveBeenCalledTimes(1);
    expect((await storage.load(storageName))?.accessToken).toBe('fresh-access');
  });

  it('propagates the managed quota response', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const fetchImpl = mock(
      async (_input: unknown, _init?: RequestInit) =>
        new Response(
          JSON.stringify({
            goods_version: 1,
            usages: {
              limit_5h: { used_ratio: 0.5, reset_time: '2026-09-11T18:00:00Z' },
              limit_7d: { used_ratio: 0.1, reset_time: '2026-09-17T00:00:00Z' },
            },
            boosterWallet: {
              balance: {
                type: 'BOOSTER',
                amount: '20000000000',
                amountLeft: '10000000000',
              },
              monthlyChargeLimitEnabled: true,
              monthlyChargeLimit: { currency: 'USD', priceInCents: '20000' },
              monthlyUsed: { currency: 'USD', priceInCents: '5000' },
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
    ) as unknown as typeof fetch;
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(toolkit.getManagedUsage()).resolves.toMatchObject({
      kind: 'ok',
      quota: {
        usages: {
          limit5h: { usedRatio: 0.5, resetAt: '2026-09-11T18:00:00Z' },
          limit7d: { usedRatio: 0.1, resetAt: '2026-09-17T00:00:00Z' },
        },
        extraUsage: {
          balanceCents: 10000,
          totalCents: 20000,
          monthlyChargeLimitEnabled: true,
          monthlyChargeLimitCents: 20000,
          monthlyUsedCents: 5000,
          currency: 'USD',
        },
      },
    });
  });

  it('returns null extraUsage when the payload has no boosterWallet', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const fetchImpl = mock(
      async (_input: unknown, _init?: RequestInit) =>
        new Response(
          JSON.stringify({
            goods_version: 2,
            usages: {
              limit_month_total: { used_ratio: 0.4, reset_time: '2026-10-01T00:00:00Z' },
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
    ) as unknown as typeof fetch;
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(toolkit.getManagedUsage()).resolves.toMatchObject({
      kind: 'ok',
      quota: {
        usages: {
          monthTotal: { usedRatio: 0.4, resetAt: '2026-10-01T00:00:00Z' },
        },
        extraUsage: null,
      },
    });
  });

  it('propagates the managed profile response', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const fetchImpl = mock(
      async (_input: unknown, _init?: RequestInit) =>
        new Response(
          JSON.stringify({
            user_id: 'u_123',
            global_id: 'u_123',
            goods_version: 2,
            nickname: 'moonwalker',
            avatar: 'https://example.com/avatar.png',
            phone: { country_code: '86', number: '176****0000' },
            status: 'USER_STATUS_NORMAL',
            region: 'REGION_CN',
            created_time: '2026-06-11T13:26:47.561184Z',
            last_login_time: '2026-07-16T03:12:03.033412Z',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
    ) as unknown as typeof fetch;
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(toolkit.getManagedUserInfo()).resolves.toMatchObject({
      kind: 'ok',
      userInfo: {
        userId: 'u_123',
        globalId: 'u_123',
        goodsVersion: 2,
        nickname: 'moonwalker',
        avatar: 'https://example.com/avatar.png',
        phone: { countryCode: '86', number: '176****0000' },
        status: 'USER_STATUS_NORMAL',
        region: 'REGION_CN',
        createdTime: '2026-06-11T13:26:47.561184Z',
        lastLoginTime: '2026-07-16T03:12:03.033412Z',
      },
    });
  });

  it('normalizes managed profile fetch errors into the error result', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const fetchImpl = mock(
      async () => new Response('', { status: 401 }),
    ) as unknown as typeof fetch;
    setGlobal('fetch', fetchImpl);
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
    });

    await expect(toolkit.getManagedUserInfo()).resolves.toEqual({
      kind: 'error',
      status: 401,
      message: 'Authorization failed. Please check your API key (try /login).',
    });
  });

  it('removes managed config on logout when an adapter supports cleanup', async () => {
    const storage = new MemoryTokenStorage();
    storage.tokens.set('kimi-code', token('access-1'));
    const config = { providers: { [KIMI_CODE_PROVIDER_NAME]: { type: 'kimi' } } };
    const write = mock();
    const remove = mock();
    const toolkit = new KimiOAuthToolkit({
      homeDir: join('/tmp', 'kimi-oauth-toolkit-test'),
      identity: TEST_IDENTITY,
      storage,
      now: () => 100,
      configAdapter: {
        read: () => config,
        write,
        apply: () => ({ defaultModel: 'kimi-code/kimi-for-coding', defaultThinking: true }),
        remove,
      },
    });

    await expect(toolkit.logout()).resolves.toMatchObject({
      providerName: KIMI_CODE_PROVIDER_NAME,
      ok: true,
    });
    expect(remove).toHaveBeenCalledWith(config);
    expect(write).toHaveBeenCalledWith(config);
    await expect(storage.load('kimi-code')).resolves.toBeUndefined();
  });
});
