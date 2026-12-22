import { afterEach, beforeEach, describe, expect, it, jest, mock, spyOn } from 'bun:test';

import { KIMI_CODE_PROVIDER_NAME, OAuthUnauthorizedError } from '@moonshot-ai/kimi-code-account';

import { DisposableStore } from '#/_base/di/lifecycle';
import { createServices, type TestInstantiationService } from '#/_base/di/test';
import { Emitter } from '#/_base/event';
import { ILogService } from '#/_base/log/log';
import { IOAuthService, type OAuthIdentityChange } from '#/features/auth/auth';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import {
  BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
  fetchBusinessSystemPrompt,
  parseBusinessSystemPromptResponse,
} from '#/app/businessSystemPrompt/businessSystemPrompt';
import { BusinessSystemPromptService } from '#/app/businessSystemPrompt/businessSystemPromptService';
import { IConfigService } from '#/app/config/config';
import type { ProviderConfig } from '#/features/providerCatalog/catalog/provider/provider';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { waitForAssertion } from '#test/helpers/waitFor';

const BASE_URL = 'https://coding.example.test/coding/v1';
const OAUTH_HOST = 'https://oauth.example.test';

function response(prompt: string, enabled = true): Response {
  return new Response(JSON.stringify({
    name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
    config: { enabled, system_prompt: prompt },
  }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
}

function deferred<T>(): {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
} {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

async function advanceFakeTimers(ms: number): Promise<void> {
  jest.advanceTimersByTime(ms);
  for (let i = 0; i < 50; i += 1) await Promise.resolve();
}

describe('business system prompt response', () => {
  it('normalizes a valid prompt', () => {
    expect(parseBusinessSystemPromptResponse({
      name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
      config: { enabled: true, system_prompt: '  organization rule  ' },
    })).toEqual({ kind: 'success', value: 'organization rule' });
  });

  it.each([
    { enabled: false, system_prompt: 'disabled' },
    { enabled: true, system_prompt: ' \n\t ' },
  ])('treats disabled or blank config as a successful empty value', (config) => {
    expect(parseBusinessSystemPromptResponse({
      name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME,
      config,
    })).toEqual({ kind: 'success', value: undefined });
  });

  it.each([
    null,
    {},
    { name: 'other', config: { enabled: true, system_prompt: 'rule' } },
    { name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, config: { enabled: 'yes', system_prompt: 'rule' } },
    { name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, config: { enabled: true, system_prompt: 1 } },
    { name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME, config: { enabled: true, system_prompt: 'x'.repeat(3_001) } },
  ])('rejects malformed response %#', (value) => {
    expect(parseBusinessSystemPromptResponse(value)).toEqual({ kind: 'failure' });
  });

  it('posts OAuth identity and the exact config name', async () => {
    const fetchImpl = mock(async (_input: unknown, _init?: RequestInit) =>
      response('rule'));
    await expect(fetchBusinessSystemPrompt({
      baseUrl: `${BASE_URL}/`,
      accessToken: 'access-token',
      headers: { 'x-host': 'test' },
      signal: new AbortController().signal,
      fetchImpl: fetchImpl as unknown as typeof fetch,
    })).resolves.toEqual({ kind: 'success', value: 'rule' });

    expect(fetchImpl).toHaveBeenCalledTimes(1);
    const [url, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(url).toBe(`${BASE_URL}/client_configs`);
    expect(init.method).toBe('POST');
    expect(init.headers).toMatchObject({
      accept: 'application/json',
      'content-type': 'application/json',
      authorization: 'Bearer access-token',
      'x-host': 'test',
    });
    expect(init.body).toBe(JSON.stringify({ name: BUSINESS_SYSTEM_PROMPT_CONFIG_NAME }));
    expect(init.signal).toBeInstanceOf(AbortSignal);
  });

  it('fails after the five second timeout', async () => {
    jest.useFakeTimers();
    const timeout = spyOn(AbortSignal, 'timeout').mockImplementation((ms) => {
      const controller = new AbortController();
      setTimeout(() =>{  controller.abort(new DOMException('timed out', 'TimeoutError')); }, ms);
      return controller.signal;
    });
    const fetchImpl = mock().mockImplementation((_input, init) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener('abort', () =>{  reject(new DOMException('aborted', 'AbortError')); });
      }),
    );
    try {
      const pending = fetchBusinessSystemPrompt({
        baseUrl: BASE_URL,
        accessToken: 'token',
        fetchImpl: fetchImpl as unknown as typeof fetch,
      });
      await advanceFakeTimers(5_000);
      await expect(pending).resolves.toEqual({ kind: 'failure' });
    } finally {
      timeout.mockRestore();
      jest.useRealTimers();
    }
  });

  it('distinguishes transport and HTTP failures from an empty config', async () => {
    const fetchImpl = mock()
      .mockResolvedValueOnce(new Response('', { status: 503 }))
      .mockRejectedValueOnce(new Error('offline'));

    await expect(fetchBusinessSystemPrompt({
      baseUrl: BASE_URL,
      accessToken: 'token',
      fetchImpl: fetchImpl as unknown as typeof fetch,
    })).resolves.toEqual({ kind: 'failure' });
    await expect(fetchBusinessSystemPrompt({
      baseUrl: BASE_URL,
      accessToken: 'token',
      fetchImpl: fetchImpl as unknown as typeof fetch,
    })).resolves.toEqual({ kind: 'failure' });
  });
});

describe('BusinessSystemPromptService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let identityEvents: Emitter<OAuthIdentityChange>;
  let provider: ProviderConfig | undefined;
  let getAccessToken: ReturnType<typeof mock>;
  let fetchImpl: ReturnType<typeof mock>;
  let warn: ReturnType<typeof mock>;
  let originalFetch: typeof fetch;

  beforeEach(() => {
    disposables = new DisposableStore();
    identityEvents = disposables.add(new Emitter<OAuthIdentityChange>());
    getAccessToken = mock(async () => 'access-token');
    provider = {
      type: 'kimi',
      baseUrl: BASE_URL,
      oauth: { storage: 'file', key: 'business-prompt-test', oauthHost: OAUTH_HOST },
    };
    fetchImpl = mock();
    warn = mock();
    originalFetch = globalThis.fetch;
    globalThis.fetch = fetchImpl as unknown as typeof fetch;
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.definePartialInstance(IConfigService, { ready: Promise.resolve() });
        reg.definePartialInstance(IProviderCatalogService, {
          ready: Promise.resolve(),
          getProviderConfig: (name) => name === KIMI_CODE_PROVIDER_NAME ? provider : undefined,
        });
        reg.definePartialInstance(IOAuthService, {
          onDidChangeIdentity: identityEvents.event,
          resolveTokenProvider: () => ({ getAccessToken }),
          getRegion: () => 'global',
        });
        reg.definePartialInstance(IBootstrapService, {
          clientIdentity: {
            productName: 'kimi-code-cli',
            version: 'test',
            platform: 'kimi_code_cli',
          },
          args: { requestHeaders: { 'x-host': 'test' } },
          getEnv: () => {},
        });
        reg.definePartialInstance(ILogService, { warn });
      },
    });
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    jest.useRealTimers();
    disposables.dispose();
  });

  function createService(): BusinessSystemPromptService {
    return disposables.add(ix.createInstance(BusinessSystemPromptService));
  }

  it('waits for startup only, captures before refresh, and applies V2 to the next session', async () => {
    const startup = deferred<Response>();
    const background = deferred<Response>();
    fetchImpl
      .mockReturnValueOnce(startup.promise)
      .mockReturnValueOnce(background.promise)
      .mockResolvedValue(response('V2'));
    const service = createService();
    let captureSettled = false;
    const firstCapture = service.captureForNewSession().then((value) => {
      captureSettled = true;
      return value;
    });

    await waitForAssertion(() =>{  expect(fetchImpl).toHaveBeenCalledTimes(1); });
    expect(captureSettled).toBe(false);
    startup.resolve(response('V1'));
    await expect(firstCapture).resolves.toBe('V1');
    await waitForAssertion(() =>{  expect(fetchImpl).toHaveBeenCalledTimes(2); });

    background.resolve(response('V2'));
    await waitForAssertion(async () => {
      await expect(service.captureForNewSession()).resolves.toBe('V2');
    });
  });

  it('shares one background refresh across concurrent session captures', async () => {
    const background = deferred<Response>();
    fetchImpl
      .mockResolvedValueOnce(response('V1'))
      .mockReturnValueOnce(background.promise)
      .mockResolvedValue(response('V2'));
    const service = createService();
    await service.startupReady;

    await expect(Promise.all([
      service.captureForNewSession(),
      service.captureForNewSession(),
    ])).resolves.toEqual(['V1', 'V1']);
    expect(fetchImpl).toHaveBeenCalledTimes(2);

    background.resolve(response('V2'));
    await waitForAssertion(async () => {
      await expect(service.captureForNewSession()).resolves.toBe('V2');
    });
  });

  it('settles startupReady with an empty value after startup failure', async () => {
    fetchImpl.mockRejectedValue(new Error('offline'));
    const service = createService();

    await expect(service.startupReady).resolves.toBeUndefined();
    await expect(service.captureForNewSession()).resolves.toBeUndefined();
  });

  it('bounds a hanging token lookup by the five second refresh timeout', async () => {
    jest.useFakeTimers();
    const timeout = spyOn(AbortSignal, 'timeout').mockImplementation((ms) => {
      const controller = new AbortController();
      setTimeout(() =>{  controller.abort(new DOMException('timed out', 'TimeoutError')); }, ms);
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

      await advanceFakeTimers(4_999);
      expect(settled).toBe(false);
      await advanceFakeTimers(1);
      await expect(capture).resolves.toBeUndefined();
      expect(fetchImpl).not.toHaveBeenCalled();
      expect(warn).toHaveBeenCalledTimes(1);
    } finally {
      timeout.mockRestore();
      jest.useRealTimers();
    }
  });

  it('stops waiting for a hanging token lookup when identity changes', async () => {
    const hanging = deferred<string>();
    getAccessToken.mockReturnValueOnce(hanging.promise);
    const service = createService();
    let startupSettled = false;
    void service.startupReady.then(() => {
      startupSettled = true;
    });
    await waitForAssertion(() =>{  expect(getAccessToken).toHaveBeenCalledTimes(1); });
    expect(startupSettled).toBe(false);

    identityEvents.fire({ provider: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' });

    await expect(service.startupReady).resolves.toBeUndefined();
    expect(startupSettled).toBe(true);
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it('keeps the committed value when a background refresh fails', async () => {
    fetchImpl
      .mockResolvedValueOnce(response('V1'))
      .mockResolvedValueOnce(new Response('', { status: 503 }))
      .mockResolvedValue(response('V1'));
    const service = createService();
    await service.startupReady;

    await expect(service.captureForNewSession()).resolves.toBe('V1');
    await waitForAssertion(() =>{  expect(warn).toHaveBeenCalledTimes(1); });
    await expect(service.captureForNewSession()).resolves.toBe('V1');
  });

  it('commits a successful empty background config for the next session', async () => {
    fetchImpl
      .mockResolvedValueOnce(response('V1'))
      .mockResolvedValueOnce(response('', true))
      .mockResolvedValue(response('', true));
    const service = createService();
    await service.startupReady;

    await expect(service.captureForNewSession()).resolves.toBe('V1');
    await waitForAssertion(async () => {
      await expect(service.captureForNewSession()).resolves.toBeUndefined();
    });
  });

  it('invalidates an old response when identity changes', async () => {
    const stale = deferred<Response>();
    fetchImpl
      .mockResolvedValueOnce(response('old identity'))
      .mockReturnValueOnce(stale.promise)
      .mockResolvedValueOnce(response('new identity'))
      .mockResolvedValue(response('new identity'));
    const service = createService();
    await service.startupReady;
    await expect(service.captureForNewSession()).resolves.toBe('old identity');
    await waitForAssertion(() =>{  expect(fetchImpl).toHaveBeenCalledTimes(2); });

    identityEvents.fire({ provider: KIMI_CODE_PROVIDER_NAME, kind: 'authenticated' });
    await waitForAssertion(() =>{  expect(fetchImpl).toHaveBeenCalledTimes(3); });
    stale.resolve(response('stale value'));

    await waitForAssertion(async () => {
      await expect(service.captureForNewSession()).resolves.toBe('new identity');
    });
  });

  it('clears immediately on logout', async () => {
    fetchImpl
      .mockResolvedValueOnce(response('V1'))
      .mockResolvedValue(response('', false));
    const service = createService();
    await service.startupReady;

    identityEvents.fire({ provider: KIMI_CODE_PROVIDER_NAME, kind: 'logged_out' });

    await expect(service.captureForNewSession()).resolves.toBeUndefined();
  });

  it('does not fetch or warn without a managed OAuth provider', async () => {
    provider = undefined;
    const service = createService();

    await service.startupReady;
    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(fetchImpl).not.toHaveBeenCalled();
    expect(warn).not.toHaveBeenCalled();
  });

  it('does not warn when logged out or re-login is required, but warns on real failures', async () => {
    getAccessToken.mockRejectedValue(
      new OAuthUnauthorizedError('No token for "managed:kimi-code". Run /login to authenticate.'),
    );
    const loggedOut = createService();
    await loggedOut.startupReady;
    await expect(loggedOut.captureForNewSession()).resolves.toBeUndefined();
    expect(fetchImpl).not.toHaveBeenCalled();
    expect(warn).not.toHaveBeenCalled();
    loggedOut.dispose();

    getAccessToken.mockRejectedValue(new Error('oauth endpoint unreachable'));
    const failing = createService();
    await failing.startupReady;
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it('enables the startup request for the desktop host', async () => {
    const desktop = {
      _serviceBrand: undefined,
      clientIdentity: {
        productName: 'kimi-code-desktop',
        version: 'test',
        platform: 'kimi_code_desktop',
      },
      args: { requestHeaders: {} },
      getEnv: () => {},
    } as unknown as IBootstrapService;
    ix.stub(IBootstrapService, desktop);
    fetchImpl.mockResolvedValue(response('V1'));
    const service = createService();

    await service.startupReady;

    expect(fetchImpl).toHaveBeenCalledTimes(1);
  });

  it('does not enable managed requests for unrelated hosts', async () => {
    const unrelated = {
      _serviceBrand: undefined,
      clientIdentity: {
        productName: 'other-host',
        version: 'test',
        platform: 'other_platform',
      },
      args: { requestHeaders: {} },
      getEnv: () => {},
    } as unknown as IBootstrapService;
    ix.stub(IBootstrapService, unrelated);
    const service = createService();

    await service.startupReady;
    await expect(service.captureForNewSession()).resolves.toBeUndefined();
    expect(fetchImpl).not.toHaveBeenCalled();
  });
});
