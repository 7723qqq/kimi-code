import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it, jest } from 'bun:test';

import {
  EFFORT_SWITCH_CONFIG_NAME,
  needsEffortSwitchConfigRefresh,
  peekEffortSwitchConfig,
  resetEffortSwitchConfigCache,
} from '#/utils/effort-switch-config';
import {
  matchModelSwitchRule,
  MODEL_SWITCH_CONFIRM_CONFIG_NAME,
  needsModelSwitchConfirmConfigRefresh,
  peekModelSwitchConfirmConfig,
  refreshModelSwitchConfirmConfig,
  resetModelSwitchConfirmConfigCache,
  resolveModelSwitchHint,
  type ModelSwitchRule,
} from '#/utils/model-switch-confirm-config';
import { currentKimiRegion, resetKimiRegionCache } from '#/utils/region';
import { refreshClientConfigs, resetSwitchConfirmConfigs } from '#/utils/switch-confirm-configs';

const EFFORT_CLOUD_CONFIG = {
  descriptions: { enable: false, items: {} },
  confirm: { enable: true, rules: [{ session_type: 'old' as const, from: 'low', to: 'high' }] },
};

const CLOUD_CONFIG = {
  enable: true,
  rules: [
    { from: 'kimi-k2.5', to: 'kimi-k2-turbo-preview' },
    { from: 'kimi-k2-turbo-preview', to: 'kimi-k2.5' },
  ],
};

const ENVELOPE = { name: 'model_switch_confirm', config: CLOUD_CONFIG };

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

afterEach(() => {
  resetModelSwitchConfirmConfigCache();
  resetEffortSwitchConfigCache();
});

describe('refreshModelSwitchConfirmConfig', () => {
  it('POSTs the model_switch_confirm name, returns the parsed config, and warms peek', async () => {
    const fetchImpl = jest.fn(async () => jsonResponse(ENVELOPE));

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toEqual(CLOUD_CONFIG);
    expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);
    expect(fetchImpl).toHaveBeenCalledWith(
      expect.stringContaining('/client_configs'),
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ name: 'model_switch_confirm' }),
      }),
    );
  });

  it('drops invalid rules and keeps the valid ones', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: {
          enable: true,
          rules: [
            { from: 'a', to: 'b' },
            { from: 'a' },
            { to: 'b' },
            { from: 1, to: 'b' },
            'not-an-object',
            { from: 'c', to: 'd', extra: 'ignored' },
          ],
        },
      }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toEqual({
      enable: true,
      rules: [
        { from: 'a', to: 'b' },
        { from: 'c', to: 'd' },
      ],
    });
  });

  it('keeps id lists and drops rules with empty or mixed lists', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: {
          enable: true,
          rules: [
            { from: ['a', 'b'], to: 'c' },
            { from: 'd', to: ['e', 'f'] },
            { from: [], to: 'g' },
            { from: ['a', 2], to: 'c' },
            { from: 'h', to: [1] },
          ],
        },
      }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toEqual({
      enable: true,
      rules: [
        { from: ['a', 'b'], to: 'c' },
        { from: 'd', to: ['e', 'f'] },
      ],
    });
  });

  it('falls back to the disabled default when enable is invalid or missing', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: { enable: 'yes', rules: [{ from: 'a', to: 'b' }] },
      }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toEqual({ enable: false, rules: [{ from: 'a', to: 'b' }] });
  });

  it('falls back to the disabled default when the payload is not an object', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({ name: 'model_switch_confirm', config: 'nope' }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toEqual({ enable: false, rules: [] });
  });

  it('returns undefined when the envelope name does not match', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({ name: 'survey_popup', config: CLOUD_CONFIG }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result).toBeUndefined();
    expect(peekModelSwitchConfirmConfig()).toBeUndefined();
  });

  it('returns undefined and clears the memory copy when the fetch fails or the response is not ok', async () => {
    await refreshModelSwitchConfirmConfig({
      fetchImpl: jest.fn(async () => jsonResponse(ENVELOPE)) as unknown as typeof fetch,
    });
    expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);

    const failing = jest.fn(async () => {
      throw new Error('offline');
    });
    await expect(
      refreshModelSwitchConfirmConfig({ fetchImpl: failing as unknown as typeof fetch }),
    ).resolves.toBeUndefined();
    expect(peekModelSwitchConfirmConfig()).toBeUndefined();

    const notOk = jest.fn(async () => jsonResponse('no', 503));
    await expect(
      refreshModelSwitchConfirmConfig({ fetchImpl: notOk as unknown as typeof fetch }),
    ).resolves.toBeUndefined();
  });

  it('always refetches — there is no cache TTL', async () => {
    const fetchImpl = jest.fn(async () => jsonResponse(ENVELOPE));

    await refreshModelSwitchConfirmConfig({ fetchImpl: fetchImpl as unknown as typeof fetch });
    await refreshModelSwitchConfirmConfig({ fetchImpl: fetchImpl as unknown as typeof fetch });

    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });

  it('still needs a refresh after the caller aborts the request', async () => {
    const controller = new AbortController();
    const fetchImpl = jest.fn(async () => {
      controller.abort();
      return jsonResponse(ENVELOPE);
    });

    await refreshModelSwitchConfirmConfig({
      signal: controller.signal,
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(peekModelSwitchConfirmConfig()).toBeUndefined();
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
  });

  it('keeps a sibling config from the same batch when one config is refreshed with a new token', async () => {
    const resolvers: ((response: Response) => void)[] = [];
    const fetchImpl = jest.fn(
      () => new Promise<Response>((resolve) => { resolvers.push(resolve); }),
    );

    const batch = refreshClientConfigs([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME], {
      accessToken: 'old-token',
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const single = refreshModelSwitchConfirmConfig({
      accessToken: 'new-token',
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    expect(fetchImpl).toHaveBeenCalledTimes(2);

    resolvers[1]!(jsonResponse(ENVELOPE));
    await single;
    resolvers[0]!(jsonResponse({
      model_switch_confirm: { enable: false, rules: [] },
      effort_switch_confirm: EFFORT_CLOUD_CONFIG,
    }));
    await batch;

    expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);
    expect(peekEffortSwitchConfig()).toEqual(EFFORT_CLOUD_CONFIG);
    expect(needsEffortSwitchConfigRefresh()).toBe(false);
  });

  it('completes a concurrent unaborted refresh when an earlier caller sharing the request aborts', async () => {
    let release!: (response: Response) => void;
    const fetchImpl = jest.fn(
      (_input: unknown, init?: RequestInit) =>
        new Promise<Response>((resolve, reject) => {
          init?.signal?.addEventListener('abort', () => {
            reject(new DOMException('aborted', 'AbortError'));
          });
          release = resolve;
        }),
    );
    const controller = new AbortController();

    const first = refreshModelSwitchConfirmConfig({
      signal: controller.signal,
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    const second = refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    expect(fetchImpl).toHaveBeenCalledTimes(1);

    controller.abort();
    await expect(first).resolves.toBeUndefined();

    release(jsonResponse(ENVELOPE));
    await expect(second).resolves.toEqual(CLOUD_CONFIG);
    expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(false);
  });

  it('needs a refresh again after the active region switches', async () => {
    const home = mkdtempSync(join(tmpdir(), 'model-switch-region-'));
    const prevHome = process.env['KIMI_CODE_HOME'];
    const prevOAuth = process.env['KIMI_CODE_OAUTH_HOST'];
    const prevLegacy = process.env['KIMI_OAUTH_HOST'];
    const prevMarker = process.env['KIMI_CODE_REGION_MARKER'];
    try {
      process.env['KIMI_CODE_HOME'] = home;
      delete process.env['KIMI_CODE_OAUTH_HOST'];
      delete process.env['KIMI_OAUTH_HOST'];
      delete process.env['KIMI_CODE_REGION_MARKER'];
      writeFileSync(join(home, 'region'), 'mainland-cn\n');
      resetKimiRegionCache();
      resetSwitchConfirmConfigs();

      expect(currentKimiRegion()).toBe('mainland-cn');
      const missing = jest.fn(async () => jsonResponse({ name: 'survey_popup', config: CLOUD_CONFIG }));
      await refreshModelSwitchConfirmConfig({ fetchImpl: missing as unknown as typeof fetch });
      expect(needsModelSwitchConfirmConfigRefresh()).toBe(false);

      writeFileSync(join(home, 'region'), 'global\n');
      resetKimiRegionCache();
      expect(currentKimiRegion()).toBe('global');
      expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);

      const midSwitch = jest.fn(async () => {
        writeFileSync(join(home, 'region'), 'mainland-cn\n');
        resetKimiRegionCache();
        return jsonResponse({ name: 'survey_popup', config: CLOUD_CONFIG });
      });
      writeFileSync(join(home, 'region'), 'global\n');
      resetKimiRegionCache();
      await refreshModelSwitchConfirmConfig({ fetchImpl: midSwitch as unknown as typeof fetch });
      writeFileSync(join(home, 'region'), 'global\n');
      resetKimiRegionCache();
      expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
    } finally {
      if (prevHome === undefined) delete process.env['KIMI_CODE_HOME'];
      else process.env['KIMI_CODE_HOME'] = prevHome;
      if (prevOAuth === undefined) delete process.env['KIMI_CODE_OAUTH_HOST'];
      else process.env['KIMI_CODE_OAUTH_HOST'] = prevOAuth;
      if (prevLegacy === undefined) delete process.env['KIMI_OAUTH_HOST'];
      else process.env['KIMI_OAUTH_HOST'] = prevLegacy;
      if (prevMarker === undefined) delete process.env['KIMI_CODE_REGION_MARKER'];
      else process.env['KIMI_CODE_REGION_MARKER'] = prevMarker;
      resetKimiRegionCache();
      resetSwitchConfirmConfigs();
      rmSync(home, { recursive: true, force: true });
    }
  });

  it('resetSwitchConfirmConfigs clears both model and effort switch confirm states', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        model_switch_confirm: CLOUD_CONFIG,
        effort_switch_confirm: EFFORT_CLOUD_CONFIG,
      }),
    );

    await refreshClientConfigs([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME], {
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);
    expect(peekEffortSwitchConfig()).toEqual(EFFORT_CLOUD_CONFIG);
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(false);
    expect(needsEffortSwitchConfigRefresh()).toBe(false);

    resetSwitchConfirmConfigs();
    expect(peekModelSwitchConfirmConfig()).toBeUndefined();
    expect(peekEffortSwitchConfig()).toBeUndefined();
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
    expect(needsEffortSwitchConfigRefresh()).toBe(true);

    const failing = jest.fn(async () => jsonResponse('no', 503));
    await refreshClientConfigs([MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME], {
      fetchImpl: failing as unknown as typeof fetch,
    });
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(false);
    expect(needsEffortSwitchConfigRefresh()).toBe(false);

    resetSwitchConfirmConfigs();
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
    expect(needsEffortSwitchConfigRefresh()).toBe(true);
  });

  it('requests a refresh again once a previously loaded memory cache entry expires after 24 hours', async () => {
    const prevNow = Date.now;
    let fakeNow = Date.parse('2026-01-01T00:00:00Z');
    Date.now = () => fakeNow;
    try {
      const fetchImpl = jest.fn(async () => jsonResponse(ENVELOPE));

      await refreshModelSwitchConfirmConfig({ fetchImpl: fetchImpl as unknown as typeof fetch });
      expect(peekModelSwitchConfirmConfig()).toEqual(CLOUD_CONFIG);
      expect(needsModelSwitchConfirmConfigRefresh()).toBe(false);

      fakeNow += 25 * 60 * 60 * 1000;
      expect(peekModelSwitchConfirmConfig()).toBeUndefined();
      expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
    } finally {
      Date.now = prevNow;
    }
  });

  it('keeps needing a refresh if resetSwitchConfirmConfigs runs while an earlier refresh is in flight', async () => {
    let release!: (response: Response) => void;
    const fetchImpl = jest.fn(
      () => new Promise<Response>((resolve) => { release = resolve; }),
    );

    const pending = refreshModelSwitchConfirmConfig({ fetchImpl: fetchImpl as unknown as typeof fetch });
    resetSwitchConfirmConfigs();
    release(jsonResponse(ENVELOPE));
    await pending;

    expect(peekModelSwitchConfirmConfig()).toBeUndefined();
    expect(needsModelSwitchConfirmConfigRefresh()).toBe(true);
  });
});

describe('rule hint parsing', () => {
  it('parses a per-rule localized hint', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: {
          enable: true,
          rules: [
            {
              from: 'a',
              to: 'b',
              hint: { en: 'Cache lost.', zh: '缓存失效。' },
            },
          ],
        },
      }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result?.rules).toEqual([
      {
        from: 'a',
        to: 'b',
        hint: { en: 'Cache lost.', zh: '缓存失效。' },
      },
    ]);
  });

  it('drops a rule whose hint is malformed', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: {
          enable: true,
          rules: [
            { from: 'a', to: 'b', hint: 42 },
            { from: 'c', to: 'd', hint: { en: 7 } },
            { from: 'e', to: 'f' },
          ],
        },
      }),
    );

    const result = await refreshModelSwitchConfirmConfig({
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });

    expect(result?.rules).toEqual([{ from: 'e', to: 'f' }]);
  });
});

describe('matchModelSwitchRule', () => {
  it('returns undefined when the config is missing or disabled', () => {
    expect(matchModelSwitchRule(undefined, 'a', 'b')).toBeUndefined();
    expect(
      matchModelSwitchRule({ enable: false, rules: [{ from: 'a', to: 'b' }] }, 'a', 'b'),
    ).toBeUndefined();
  });

  it('returns the matched rule only on an exact from/to match', () => {
    const rule = { from: 'a', to: 'b', hint: { zh: '提示' } };
    const config = { enable: true, rules: [rule] };
    expect(matchModelSwitchRule(config, 'a', 'b')).toEqual(rule);
    expect(matchModelSwitchRule(config, 'b', 'a')).toBeUndefined();
    expect(matchModelSwitchRule(config, 'a', 'c')).toBeUndefined();
    expect(matchModelSwitchRule(config, 'a', 'a')).toBeUndefined();
  });

  it('matches any rule in the array and carries that rule own hint', () => {
    const config = {
      enable: true,
      rules: [
        { from: 'x', to: 'y', hint: { en: 'first rule' } },
        { from: 'a', to: 'b', hint: { en: 'second rule' } },
        { from: 'a', to: 'c' },
      ],
    };
    expect(matchModelSwitchRule(config, 'a', 'b')?.hint?.en).toBe('second rule');
    expect(matchModelSwitchRule(config, 'a', 'c')).toEqual({ from: 'a', to: 'c' });
    expect(matchModelSwitchRule(config, 'x', 'y')?.hint?.en).toBe('first rule');
    expect(matchModelSwitchRule(config, 'y', 'x')).toBeUndefined();
  });

  it('matches any id in a from/to list', () => {
    const config = {
      enable: true,
      rules: [{ from: ['a', 'b'], to: ['c', 'd'], hint: { en: 'listed' } }],
    };
    expect(matchModelSwitchRule(config, 'a', 'c')?.hint?.en).toBe('listed');
    expect(matchModelSwitchRule(config, 'b', 'd')?.hint?.en).toBe('listed');
    expect(matchModelSwitchRule(config, 'a', 'd')).toBeDefined();
    expect(matchModelSwitchRule(config, 'x', 'c')).toBeUndefined();
    expect(matchModelSwitchRule(config, 'a', 'x')).toBeUndefined();
  });
});

describe('resolveModelSwitchHint', () => {
  const rule: ModelSwitchRule = {
    from: 'a',
    to: 'b',
    hint: { en: 'Cache lost.', zh: '缓存失效。' },
  };

  it('returns undefined when the rule is missing', () => {
    expect(resolveModelSwitchHint(undefined)).toBeUndefined();
  });

  it('always reads the en arm, even when zh is provided', () => {
    expect(resolveModelSwitchHint(rule)).toBe('Cache lost.');
  });

  it('returns undefined when the rule does not override the hint', () => {
    expect(resolveModelSwitchHint({ from: 'a', to: 'b' })).toBeUndefined();
    expect(resolveModelSwitchHint({ from: 'a', to: 'b', hint: { zh: '仅中文' } })).toBeUndefined();
  });
});

describe('matchModelSwitchRule model_id', () => {
  it('filters rules by model_id and ignores malformed model_id lists', async () => {
    const fetchImpl = jest.fn(async () =>
      jsonResponse({
        name: 'model_switch_confirm',
        config: {
          enable: true,
          rules: [
            { from: '*', to: '*', session_type: 'all', model_id: 'k2', hint: { en: 'k2 only' } },
            {
              from: '*',
              to: '*',
              session_type: 'all',
              model_id: ['bad', 1],
              hint: { en: 'invalid' },
            },
            { from: '*', to: '*', session_type: 'all', hint: { en: 'any model' } },
          ],
        },
      }),
    );
    await refreshModelSwitchConfirmConfig({ fetchImpl: fetchImpl as unknown as typeof fetch });
    const config = peekModelSwitchConfirmConfig();
    expect(matchModelSwitchRule(config, 'a', 'b', 'old', 'k2')?.hint?.en).toBe('k2 only');
    expect(matchModelSwitchRule(config, 'a', 'b', 'old', 'k3')?.hint?.en).toBe('any model');
    expect(matchModelSwitchRule(config, 'a', 'b', 'old')?.hint?.en).toBe('any model');
  });
});
