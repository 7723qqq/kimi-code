import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it, jest, mock, spyOn } from 'bun:test';

import {
  KIMI_CODE_PROVIDER_NAME,
  KimiOAuthToolkit,
  resolveKimiCodeRuntimeAuth,
  resolveKimiTokenStorageName,
  type TokenInfo,
  type TokenStorage,
} from '@moonshot-ai/kimi-code-account';
import { createKimiServices, serviceError, type KimiServices } from '@moonshot-ai/testkit/services';

import { DisposableStore } from '#/_base/di/lifecycle';
import { createServices, type TestInstantiationService } from '#/_base/di/test';
import { Emitter } from '#/_base/event';
import { ILogService } from '#/_base/log/log';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import {
  BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
  BUSINESS_SYSTEM_PROMPT_MAX_LENGTH,
  businessSystemPromptConfigSchema,
} from '#/app/businessSystemPrompt/businessSystemPrompt';
import { BusinessSystemPromptService } from '#/app/businessSystemPrompt/businessSystemPromptService';
import { IConfigService } from '#/app/config/config';
import { IKimiCodeClientConfigService } from '#/app/kimiCodeClientConfig/kimiCodeClientConfig';
import { KimiCodeClientConfigService } from '#/app/kimiCodeClientConfig/kimiCodeClientConfigService';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IOAuthService, IOAuthToolkit, type OAuthIdentityChange } from '#/features/auth/auth';
import type { ProviderConfig } from '#/features/providerCatalog/catalog/provider/provider';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { advanceTimersByTimeAsync, waitForAssertion } from '../../helpers/waitFor';

const originalFetch = globalThis.fetch;

function host(platform: string): IBootstrapService {
  return {
    _serviceBrand: undefined,
    clientIdentity: { productName: platform, version: 'test', platform },
    args: { requestHeaders: { 'x-host': 'test' } },
    getEnv: () => undefined,
  } as unknown as IBootstrapService;
}

describe('business_system_prompt config', () => {
  it('trims a valid prompt', () => {
    expect(
      businessSystemPromptConfigSchema.parse({
        enabled: true,
        system_prompt: '  organization rule  ',
      }),
    ).toBe('organization rule');
  });

  it.each([
    { enabled: false, system_prompt: 'disabled' },
    { enabled: true, system_prompt: ' \n\t ' },
  ])('parses a disabled or blank prompt to undefined (enabled=$enabled)', (config) => {
    expect(businessSystemPromptConfigSchema.parse(config)).toBeUndefined();
  });

  it.each([
    null,
    {},
    { enabled: 'yes', system_prompt: 'rule' },
    { enabled: true, system_prompt: 1 },
    { enabled: true, system_prompt: 'x'.repeat(BUSINESS_SYSTEM_PROMPT_MAX_LENGTH + 1) },
  ])('rejects malformed config %#', (config) => {
    expect(businessSystemPromptConfigSchema.safeParse(config).success).toBe(false);
  });
});

const BUSINESS_WORKSPACES = {
  workspaces: [
    {
      type: 'business',
      current: true,
      business: { id: 'biz-1', name: 'Acme', status: 'STATUS_ACTIVE' },
      roles: [],
    },
  ],
};

function jwt(claims: Record<string, unknown>): string {
  const encode = (value: unknown): string => Buffer.from(JSON.stringify(value)).toString('base64url');
  return `${encode({ alg: 'ES256', typ: 'JWT' })}.${encode(claims)}.signature`;
}

describe('BusinessSystemPromptService', () => {
  let services: KimiServices;
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let identityEvents: Emitter<OAuthIdentityChange>;
  let provider: ProviderConfig | undefined;
  let getAccessToken: ReturnType<typeof mock<() => Promise<string>>>;
  let warn: ReturnType<typeof mock<(message: string, payload?: unknown) => void>>;
  let homeDir: string;
  let tokens: Map<string, TokenInfo>;

  function seedToken(userId: string): string {
    const accessToken = jwt({ user_id: userId });
    const { oauthRef } = resolveKimiCodeRuntimeAuth({
      configuredBaseUrl: services.baseUrl,
      configuredOAuthRef: { storage: 'file', key: 'business-prompt-test' },
      env: {},
    });
    tokens.set(resolveKimiTokenStorageName({ oauthKey: oauthRef.key }), {
      accessToken,
      refreshToken: `refresh-${userId}`,
      expiresAt: Math.floor(Date.now() / 1000) + 3600,
      scope: '',
      tokenType: 'Bearer',
      expiresIn: 3600,
    });
    return accessToken;
  }

  beforeEach(() => {
    services = createKimiServices();
    globalThis.fetch = services.fetch;
    disposables = new DisposableStore();
    identityEvents = disposables.add(new Emitter<OAuthIdentityChange>());
    homeDir = mkdtempSync(join(tmpdir(), 'kimi-business-prompt-'));
    tokens = new Map();
    const defaultToken = seedToken('u_business');
    getAccessToken = mock(async () => defaultToken);
    provider = {
      type: 'kimi',
      baseUrl: services.baseUrl,
      oauth: { storage: 'file', key: 'business-prompt-test' },
    };
    warn = mock<(message: string, payload?: unknown) => void>();
    const storage: TokenStorage = {
      load: async (name) => tokens.get(name),
      save: async (name, token) => {
        tokens.set(name, token);
      },
      remove: async (name) => {
        tokens.delete(name);
      },
      list: async () => [...tokens.keys()],
    };
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.define(IKimiCodeClientConfigService, KimiCodeClientConfigService);
        reg.definePartialInstance(IConfigService, { ready: Promise.resolve() });
        reg.definePartialInstance(IProviderCatalogService, {
          ready: Promise.resolve(),
          getProviderConfig: (name) => (name === KIMI_CODE_PROVIDER_NAME ? provider : undefined),
        });
        reg.definePartialInstance(IOAuthService, {
          onDidChangeIdentity: identityEvents.event,
          resolveTokenProvider: () => ({ getAccessToken }),
          getRegion: () => 'global',
        });
        reg.defineInstance(
          IOAuthToolkit,
          new KimiOAuthToolkit({ homeDir, storage }) as unknown as IOAuthToolkit,
        );
        reg.defineInstance(IBootstrapService, host('kimi_code_cli'));
        reg.definePartialInstance(ILogService, { warn });
        reg.definePartialInstance(ITelemetryService, {
          track2: (() => {}) as ITelemetryService['track2'],
        });
      },
    });
  });

  afterEach(async () => {
    disposables.dispose();
    globalThis.fetch = originalFetch;
    await services.close();
    rmSync(homeDir, { recursive: true, force: true });
  });

  function createService(userId?: string): BusinessSystemPromptService {
    if (userId !== undefined) {
      const token = seedToken(userId);
      getAccessToken.mockResolvedValue(token);
    } else {
      services.accountReply('workspaces', { status: 200, body: BUSINESS_WORKSPACES });
    }
    return disposables.add(ix.createInstance(BusinessSystemPromptService));
  }

  it('captures the organization prompt from the business_system_prompt client config in a business workspace', async () => {
    services.accountReply('workspaces', { status: 200, body: BUSINESS_WORKSPACES });
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
      enabled: true,
      system_prompt: ' organization rule ',
    });
    const service = createService('u_business');

    await expect(service.captureForNewSession()).resolves.toBe('organization rule');
    expect(services.requests('client-configs')[0]?.json).toEqual({
      name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
    });
  });

  it('refreshes on the first new session after five minutes and serves the update to later sessions', async () => {
    jest.useFakeTimers();
    try {
      services.accountReply('workspaces', { status: 200, body: BUSINESS_WORKSPACES });
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, { enabled: true, system_prompt: 'V1' });
      const service = createService('u_business');
      await expect(service.captureForNewSession()).resolves.toBe('V1');

      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, { enabled: true, system_prompt: 'V2' });
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 5 * 60_000 - 1);
      await expect(service.captureForNewSession()).resolves.toBe('V1');
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 1);
      expect(services.requests('client-configs')).toHaveLength(1);

      await expect(service.captureForNewSession()).resolves.toBe('V1');
      await waitForAssertion(async () => {
        await expect(service.captureForNewSession()).resolves.toBe('V2');
      });
      expect(services.requests('client-configs')).toHaveLength(2);
    } finally {
      jest.useRealTimers();
    }
  });

  it('skips the business_system_prompt request in a personal workspace', async () => {
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
      enabled: true,
      system_prompt: 'organization rule',
    });
    const service = createService('u_personal');

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(services.requests('client-configs')).toHaveLength(0);
  });

  it.each([
    { enabled: false, system_prompt: 'disabled' },
    { enabled: true, system_prompt: ' \n\t ' },
  ])('captures undefined for a disabled or blank config (enabled=$enabled)', async (config) => {
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, config);
    const service = createService();

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
  });

  it.each([
    ['invalid_schema', { enabled: 'yes', system_prompt: 'rule' }],
    ['http_error', serviceError(503)],
  ] as const)('serves undefined and warns when the client config refresh reports %s', async (outcome, reply) => {
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, reply);
    const service = createService();

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(warn.mock.calls.length).toBeGreaterThanOrEqual(1);
    expect(warn).toHaveBeenCalledWith('client config refresh failed', {
      name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
      reason: outcome,
    });
  });

  it('applies a shared client config background refresh to the next new session', async () => {
    jest.useFakeTimers();
    try {
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
        enabled: true,
        system_prompt: 'V1',
      });
      const startup = services.holdNext('client-configs');
      const service = createService();
      const first = service.captureForNewSession();

      await startup.reached();
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
        enabled: true,
        system_prompt: 'V2',
      });
      const background = services.holdNext('client-configs');
      startup.release();

      await expect(first).resolves.toBe('V1');
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 5 * 60_000);
      await expect(service.captureForNewSession()).resolves.toBe('V1');
      await background.reached();
      expect(services.requests('client-configs')).toHaveLength(2);
      background.release();
      await waitForAssertion(async () => {
        await expect(service.captureForNewSession()).resolves.toBe('V2');
      });
    } finally {
      jest.useRealTimers();
    }
  });

  it('shares one background refresh across concurrent session captures', async () => {
    jest.useFakeTimers();
    try {
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
        enabled: true,
        system_prompt: 'V1',
      });
      const startup = services.holdNext('client-configs');
      const background = services.holdNext('client-configs');
      const service = createService();
      const first = service.captureForNewSession();
      startup.release();
      await expect(first).resolves.toBe('V1');
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 5 * 60_000);

      await expect(
        Promise.all([service.captureForNewSession(), service.captureForNewSession()]),
      ).resolves.toEqual(['V1', 'V1']);
      await background.reached();
      expect(services.requests('client-configs')).toHaveLength(2);
      background.release();
    } finally {
      jest.useRealTimers();
    }
  });

  it('keeps the committed value when a background refresh fails', async () => {
    jest.useFakeTimers();
    try {
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
        enabled: true,
        system_prompt: 'V1',
      });
      const startup = services.holdNext('client-configs');
      const service = createService();
      const first = service.captureForNewSession();
      await startup.reached();
      services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, serviceError(503));
      const background = services.holdNext('client-configs');
      startup.release();

      await expect(first).resolves.toBe('V1');
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 5 * 60_000);
      await expect(service.captureForNewSession()).resolves.toBe('V1');
      await background.reached();
      background.release();
      await waitForAssertion(() => {
        expect(warn).toHaveBeenCalledTimes(1);
      });
      await expect(service.captureForNewSession()).resolves.toBe('V1');
    } finally {
      jest.useRealTimers();
    }
  });

  it('bounds a hanging token lookup by the five second refresh timeout', async () => {
    jest.useFakeTimers();
    const timeout = spyOn(AbortSignal, 'timeout').mockImplementation((ms) => {
      const controller = new AbortController();
      setTimeout(() => controller.abort(new DOMException('timed out', 'TimeoutError')), ms);
      return controller.signal;
    });
    try {
      getAccessToken.mockReturnValue(new Promise<string>(() => {}));
      const service = createService();
      let settled = false;
      const capture = service.captureForNewSession().then((value) => {
        settled = true;
        return value;
      });

      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 4_999);
      expect(settled).toBe(false);
      await advanceTimersByTimeAsync((ms) => {
        jest.advanceTimersByTime(ms);
      }, 1);
      await expect(capture).resolves.toBeUndefined();
      expect(services.requests('client-configs')).toHaveLength(0);
      expect(warn).toHaveBeenCalledTimes(1);
    } finally {
      timeout.mockRestore();
      jest.useRealTimers();
    }
  });

  it('clears immediately on Kimi Code logout', async () => {
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
      enabled: true,
      system_prompt: 'V1',
    });
    const service = createService();
    await expect(service.captureForNewSession()).resolves.toBe('V1');

    identityEvents.fire({ provider: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' });
    await expect(service.captureForNewSession()).resolves.toBeUndefined();
  });

  it('does not fetch or warn without a managed OAuth provider', async () => {
    provider = undefined;
    const service = createService();

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(services.requests('client-configs')).toHaveLength(0);
    expect(warn).not.toHaveBeenCalled();
  });

  it('enables the client config request for the desktop host', async () => {
    ix.stub(IBootstrapService, host('kimi_code_desktop'));
    services.clientConfig(BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, {
      enabled: true,
      system_prompt: 'V1',
    });
    const service = createService();

    await expect(service.captureForNewSession()).resolves.toBe('V1');
    expect(services.requests('client-configs').length).toBeGreaterThanOrEqual(1);
  });

  it('does not enable the client config request for unrelated hosts', async () => {
    ix.stub(IBootstrapService, host('other_platform'));
    const service = createService();

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(services.requests('client-configs')).toHaveLength(0);
  });
});
