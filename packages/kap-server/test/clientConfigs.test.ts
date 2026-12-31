import { afterEach, beforeEach, describe, expect, it, jest } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { IOAuthService } from '@moonshot-ai/agent-core-v2';
import { IProviderCatalogService } from '@moonshot-ai/agent-core-v2/features/providerCatalog/catalog/providerCatalogService';
import { KIMI_CODE_PROVIDER_NAME, resolveKimiCodeOAuthRef } from '@moonshot-ai/kimi-code-account';
import { serviceError, startKimiServices, type KimiServices } from '@moonshot-ai/testkit/services';

import { FEEDBACK_FORM_CONFIG_NAME, feedbackFormSchema } from '../src/protocol/feedback-reasons';
import {
  EFFORT_SWITCH_CONFIG_NAME,
  isRegisteredClientConfig,
  MODEL_SWITCH_CONFIRM_CONFIG_NAME,
} from '../src/services/clientConfigs';
import { type RunningServer, startServer } from '../src/start';
import { authHeaders } from './helpers/auth';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';

interface Envelope<T> {
  code: number;
  msg: string;
  data: T;
  request_id: string;
}

describe('server-v2 GET /api/v1/client-configs/{name} and POST /batch', () => {
  let server: RunningServer | undefined;
  let cloud: KimiServices;
  let home: string | undefined;
  let base: string;

  beforeEach(async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-client-configs-'));
    cloud = await startKimiServices();
  });

  afterEach(async () => {
    if (server !== undefined) {
      await server.close();
      server = undefined;
    }
    await cloud.close();
    if (home !== undefined) {
      await rm(home, { recursive: true, force: true });
      home = undefined;
    }
  });

  async function boot(env: NodeJS.ProcessEnv = { KIMI_CODE_BASE_URL: cloud.baseUrl }): Promise<void> {
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      env: { ...process.env, ...env },
    });
    base = `http://127.0.0.1:${server.port}`;
  }

  async function getClientConfig(
    name: string,
  ): Promise<Envelope<{ name: string; config: unknown }>> {
    const res = await fetch(`${base}/api/v1/client-configs/${encodeURIComponent(name)}`, {
      headers: authHeaders(server as RunningServer),
    });
    expect(res.status).toBe(200);
    return (await res.json()) as Envelope<{ name: string; config: unknown }>;
  }

  async function postBatch(names: string[]): Promise<Envelope<{ configs: Record<string, unknown> }>> {
    const res = await fetch(`${base}/api/v1/client-configs/batch`, {
      method: 'POST',
      headers: { ...authHeaders(server as RunningServer), 'content-type': 'application/json' },
      body: JSON.stringify({ names }),
    });
    expect(res.status).toBe(200);
    return (await res.json()) as Envelope<{ configs: Record<string, unknown> }>;
  }

  it('returns the parsed config inside the ok envelope and preserves warning text', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, {
      enable: true,
      rules: [
        {
          session_type: 'new',
          from: 'a',
          to: 'b',
          model_id: 'k2',
          hint: { en: 'hi' },
          warning: { en: 'warning', zh: '警告' },
        },
      ],
    });
    await boot();
    const body = await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
    expect(body.code).toBe(0);
    expect(body.msg).toBe('success');
    expect(typeof body.request_id).toBe('string');
    expect(body.data).toEqual({
      name: MODEL_SWITCH_CONFIRM_CONFIG_NAME,
      config: {
        enable: true,
        rules: [
          {
            session_type: 'new',
            from: 'a',
            to: 'b',
            model_id: 'k2',
            hint: { en: 'hi' },
            warning: { en: 'warning', zh: '警告' },
          },
        ],
      },
    });
    cloud.verify();
  });

  it('fetches the cloud on every request, so config changes are picked up immediately', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, {
      enable: true,
      rules: [{ session_type: 'old', from: 'a', to: 'b' }],
    });
    await boot();
    const first = await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
    expect(first.data.config).toEqual({ enable: true, rules: [{ session_type: 'old', from: 'a', to: 'b' }] });

    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, {
      enable: true,
      rules: [{ session_type: 'old', from: ['a', 'c'], to: 'b' }],
    });
    const second = await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
    expect(second.data.config).toEqual({ enable: true, rules: [{ session_type: 'old', from: ['a', 'c'], to: 'b' }] });
    cloud.verify();
  });

  it('returns null config for an unregistered name', async () => {
    await boot();
    const body = await getClientConfig('no_such_config');
    expect(body.code).toBe(0);
    expect(body.data).toEqual({ name: 'no_such_config', config: null });
    expect(cloud.requests()).toHaveLength(0);
    cloud.verify();
  });

  it('returns null config when the cloud fetch keeps failing', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, serviceError(500, 'down'));
    await boot();
    const body = await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
    expect(body.code).toBe(0);
    expect(body.data).toEqual({ name: MODEL_SWITCH_CONFIRM_CONFIG_NAME, config: null });
    cloud.verify();
  });

  it('registers feedback_form and validates reply reasons and HTTPS guide URLs', async () => {
    const reason = { id: 'other', label: { en: 'Other', zh: '其他' } };
    const form = {
      version: 1,
      reply_reasons: { negative: [reason], positive: [] },
      learn_more_url: { en: 'https://example.com/en/feedback', zh: '/relative' },
    };
    expect(isRegisteredClientConfig(FEEDBACK_FORM_CONFIG_NAME)).toBe(true);
    expect(feedbackFormSchema.safeParse(form).success).toBe(true);
    cloud.clientConfig(FEEDBACK_FORM_CONFIG_NAME, form);
    await boot();

    const body = await getClientConfig(FEEDBACK_FORM_CONFIG_NAME);
    expect(body.data).toEqual({
      name: FEEDBACK_FORM_CONFIG_NAME,
      config: {
        version: 1,
        reply_reasons: { negative: [reason], positive: [] },
        learn_more_url: { en: 'https://example.com/en/feedback', zh: undefined },
      },
    });
    cloud.verify();
  });

  it('rejects invalid feedback_form payloads', async () => {
    const missingZh = {
      version: 1,
      reply_reasons: {
        negative: [{ id: 'broken', label: { en: 'Broken' } }],
        positive: [],
      },
    };
    cloud.clientConfig(FEEDBACK_FORM_CONFIG_NAME, missingZh);
    await boot();

    const body = await getClientConfig(FEEDBACK_FORM_CONFIG_NAME);
    expect(body.data).toEqual({ name: FEEDBACK_FORM_CONFIG_NAME, config: null });
    cloud.verify();
  });

  it('registers client_upgrade_policy and normalizes the cloud payload', async () => {
    expect(isRegisteredClientConfig('client_upgrade_policy')).toBe(true);
    cloud.clientConfig('client_upgrade_policy', {
      cli_min_version: '0.6.0',
      desktop_min_version: '1.2.0',
    });
    await boot();

    const body = await getClientConfig('client_upgrade_policy');
    expect(body.data).toEqual({
      name: 'client_upgrade_policy',
      config: {
        cliMinVersion: '0.6.0',
        desktopMinVersion: '1.2.0',
        channels: {},
      },
    });
    cloud.verify();
  });

  it('strips trailing slashes from KIMI_CODE_BASE_URL', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, { enable: true, rules: [] });
    await boot({ KIMI_CODE_BASE_URL: `${cloud.baseUrl}//` });

    const body = await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
    expect(body.data).toEqual({ name: MODEL_SWITCH_CONFIRM_CONFIG_NAME, config: { enable: true, rules: [] } });
    cloud.verify();
  });

  it('POST /client-configs/batch fetches several registered configs in one cloud request', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, {
      enable: true,
      rules: [{ session_type: 'old', from: 'a', to: 'b' }],
    });
    cloud.clientConfig(EFFORT_SWITCH_CONFIG_NAME, {
      descriptions: { enable: true, items: { high: { en: 'Deep' } } },
      confirm: { enable: false, rules: [] },
    });
    await boot();

    const body = await postBatch([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME, 'nope']);

    expect(body.code).toBe(0);
    expect(body.data).toEqual({
      configs: {
        [MODEL_SWITCH_CONFIRM_CONFIG_NAME]: {
          enable: true,
          rules: [{ session_type: 'old', from: 'a', to: 'b' }],
        },
        [EFFORT_SWITCH_CONFIG_NAME]: {
          descriptions: { enable: true, items: { high: { en: 'Deep' } } },
          confirm: { enable: false, rules: [] },
        },
        nope: null,
      },
    });
    expect(cloud.requests('client-configs').map((request) => request.json)).toEqual([
      { names: [MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME] },
    ]);
    cloud.verify();
  });

  it('POST /client-configs/batch skips the cloud when no name is registered', async () => {
    await boot();
    const body = await postBatch(['nope']);
    expect(body.data).toEqual({ configs: { nope: null } });
    expect(cloud.requests()).toHaveLength(0);
    cloud.verify();
  });

  it('POST /client-configs/batch returns null for unconfigured registered names, matching GET /client-configs/{name}', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, { enable: true, rules: [] });
    await boot();

    const single = await getClientConfig(EFFORT_SWITCH_CONFIG_NAME);
    const batch = await postBatch([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME]);

    expect(single.data).toEqual({ name: EFFORT_SWITCH_CONFIG_NAME, config: null });
    expect(batch.data).toEqual({
      configs: {
        [MODEL_SWITCH_CONFIRM_CONFIG_NAME]: { enable: true, rules: [] },
        [EFFORT_SWITCH_CONFIG_NAME]: null,
      },
    });
    cloud.verify();
  });

  it('uses the saved provider URL and its OAuth token without an environment override', async () => {
    const oauth = resolveKimiCodeOAuthRef({ baseUrl: cloud.baseUrl });
    await writeFile(join(home!, 'config.toml'), `
[providers."${KIMI_CODE_PROVIDER_NAME}"]
type = "kimi"
base_url = "${cloud.baseUrl}"
oauth = { storage = "file", key = "${oauth.key}" }
`);
    await boot({});
    const auth = server!.core.accessor.get(IOAuthService);
    const spy = jest.spyOn(auth, 'resolveTokenProvider').mockReturnValue({
      getAccessToken: async () => 'saved-provider-token',
    });
    try {
      await postBatch([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME]);
      expect(spy).toHaveBeenCalledWith(KIMI_CODE_PROVIDER_NAME, oauth);
      expect(cloud.requests('client-configs')[0]?.headers['authorization']).toBe('Bearer saved-provider-token');
      cloud.verify();
    } finally {
      spy.mockRestore();
    }
  });

  it('forwards the managed OAuth bearer token when signed in', async () => {
    cloud.clientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME, { enable: true, rules: [] });
    await boot();
    const providers = server!.core.accessor.get(IProviderCatalogService);
    const providerSpy = jest.spyOn(providers, 'getProviderConfig').mockImplementation((name) =>
      name === KIMI_CODE_PROVIDER_NAME
        ? { type: 'kimi', apiKey: '', oauth: { storage: 'file', key: 'oauth/kimi-code' } }
        : undefined,
    );
    const oauth = server!.core.accessor.get(IOAuthService);
    const spy = jest.spyOn(oauth, 'resolveTokenProvider').mockReturnValue({
      getAccessToken: async () => 'desktop-oauth-token',
    });
    try {
      await getClientConfig(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
      expect(cloud.requests('client-configs')[0]?.headers['authorization']).toBe(
        'Bearer desktop-oauth-token',
      );
    } finally {
      spy.mockRestore();
      providerSpy.mockRestore();
    }
    cloud.verify();
  });
});
