import { describe, expect, it, jest, mock } from 'bun:test';

import {
  fetchChannelFeed,
  fetchLatestFromCdn,
  fetchLatestVersionFromCdn,
} from '#/cli/update/cdn';
import {
  kimiCodeCdnCanaryChannelUrl,
  kimiCodeCdnLatestJsonUrl,
  kimiCodeCdnLatestUrl,
  kimiCodeCdnStableChannelUrl,
} from '#/constant/region-urls';
import { createFakeClock, type FakeClock } from '#test/helpers/fake-clock';

/** Let the promise chains behind a settled clock tick run. */
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i += 1) await Promise.resolve();
}

async function advanceAsync(clock: FakeClock, byMs: number): Promise<void> {
  await settle();
  clock.advance(byMs);
  await settle();
}

function mockFetchOk(body: string): typeof fetch {
  return mock(async () => ({
    ok: true,
    status: 200,
    text: async () => body,
  })) as unknown as unknown as typeof fetch;
}

function mockFetchStatus(status: number): typeof fetch {
  return mock(async () => ({
    ok: status >= 200 && status < 300,
    status,
    text: async () => '',
  })) as unknown as unknown as typeof fetch;
}

type Route = { readonly status?: number; readonly body?: string } | Error;

/** URL-routed fetch mock: unrouted URLs return 404. */
function mockRoutedFetch(routes: Record<string, Route>): typeof fetch {
  return mock(async (input: string | URL) => {
    const route = routes[String(input)];
    if (route === undefined) {
      return { ok: false, status: 404, text: async () => '' };
    }
    if (route instanceof Error) throw route;
    const status = route.status ?? 200;
    return {
      ok: status >= 200 && status < 300,
      status,
      text: async () => route.body ?? '',
    };
  }) as unknown as unknown as typeof fetch;
}

const MANIFEST_BODY = JSON.stringify({
  schemaVersion: 1,
  version: '2.0.0',
  publishedAt: '2026-06-12T00:00:00.000Z',
  rollout: [
    { percent: 30, delaySeconds: 0 },
    { percent: 30, delaySeconds: 43_200 },
    { percent: 40, delaySeconds: 86_400 },
  ],
});

describe('fetchLatestVersionFromCdn', () => {
  it('returns the trimmed semver returned by CDN /latest', async () => {
    const f = mockFetchOk('  0.5.0\n');
    await expect(fetchLatestVersionFromCdn(f)).resolves.toBe('0.5.0');
    expect(f).toHaveBeenCalledWith(
      kimiCodeCdnLatestUrl(),
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );
  });

  it('throws when response is non-2xx', async () => {
    await expect(fetchLatestVersionFromCdn(mockFetchStatus(404))).rejects.toThrow(/HTTP 404/);
  });

  it('throws when body is not valid semver', async () => {
    await expect(fetchLatestVersionFromCdn(mockFetchOk('not-a-version'))).rejects.toThrow(
      /invalid semver/,
    );
  });

  it('throws when body is empty', async () => {
    await expect(fetchLatestVersionFromCdn(mockFetchOk('   '))).rejects.toThrow(/invalid semver/);
  });

  it('propagates the underlying fetch error', async () => {
    const f = mock(async () => {
      throw new Error('network down');
    }) as unknown as unknown as typeof fetch;
    await expect(fetchLatestVersionFromCdn(f)).rejects.toThrow(/network down/);
  });
});

describe('fetchLatestFromCdn', () => {
  it('parses latest.json and returns the manifest', async () => {
    const f = mockRoutedFetch({ [kimiCodeCdnLatestJsonUrl()]: { body: MANIFEST_BODY } });
    await expect(fetchLatestFromCdn(f)).resolves.toEqual({
      latest: '2.0.0',
      manifest: {
        version: '2.0.0',
        publishedAt: '2026-06-12T00:00:00.000Z',
        rollout: [
          { percent: 30, delaySeconds: 0 },
          { percent: 30, delaySeconds: 43_200 },
          { percent: 40, delaySeconds: 86_400 },
        ],
      },
    });
    expect(f).toHaveBeenCalledWith(
      kimiCodeCdnLatestJsonUrl(),
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );
    expect(f).toHaveBeenCalledTimes(1);
  });

  it('ignores unknown manifest fields (lenient parsing)', async () => {
    const body = JSON.stringify({
      schemaVersion: 99,
      version: '2.0.0',
      publishedAt: '2026-06-12T00:00:00.000Z',
      rollout: [],
      futureField: { nested: true },
    });
    const f = mockRoutedFetch({ [kimiCodeCdnLatestJsonUrl()]: { body } });
    const result = await fetchLatestFromCdn(f);
    expect(result.manifest).toEqual({
      version: '2.0.0',
      publishedAt: '2026-06-12T00:00:00.000Z',
      rollout: [],
    });
  });

  it('defaults a missing rollout to an empty plan (fully rolled out)', async () => {
    const body = JSON.stringify({
      version: '2.0.0',
      publishedAt: '2026-06-12T00:00:00.000Z',
    });
    const f = mockRoutedFetch({ [kimiCodeCdnLatestJsonUrl()]: { body } });
    const result = await fetchLatestFromCdn(f);
    expect(result.manifest?.rollout).toEqual([]);
  });

  const fallbackCases: ReadonlyArray<readonly [string, Route]> = [
    ['latest.json is missing (HTTP 404)', { status: 404 }],
    ['latest.json fetch throws', new Error('network down')],
    ['body is not valid JSON', { body: 'not json {' }],
    [
      'version is not semver',
      { body: JSON.stringify({ version: 'nope', publishedAt: '2026-06-12T00:00:00.000Z' }) },
    ],
    [
      'publishedAt is unparseable',
      { body: JSON.stringify({ version: '2.0.0', publishedAt: 'garbage' }) },
    ],
    [
      'a batch percent is out of range',
      {
        body: JSON.stringify({
          version: '2.0.0',
          publishedAt: '2026-06-12T00:00:00.000Z',
          rollout: [{ percent: 150, delaySeconds: 0 }],
        }),
      },
    ],
    [
      'a batch delay is negative',
      {
        body: JSON.stringify({
          version: '2.0.0',
          publishedAt: '2026-06-12T00:00:00.000Z',
          rollout: [{ percent: 100, delaySeconds: -1 }],
        }),
      },
    ],
  ];

  for (const [name, route] of fallbackCases) {
    it(`falls back to plain /latest when ${name}`, async () => {
      const f = mockRoutedFetch({
        [kimiCodeCdnLatestJsonUrl()]: route,
        [kimiCodeCdnLatestUrl()]: { body: '1.9.0\n' },
      });
      await expect(fetchLatestFromCdn(f)).resolves.toEqual({
        latest: '1.9.0',
        manifest: null,
      });
    });
  }

  it('throws when both latest.json and plain /latest fail', async () => {
    const f = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: { status: 500 },
      [kimiCodeCdnLatestUrl()]: { status: 500 },
    });
    await expect(fetchLatestFromCdn(f)).rejects.toThrow(/HTTP 500/);
  });

  it('propagates the plain /latest error when the fallback also breaks', async () => {
    const f = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: new Error('json down'),
      [kimiCodeCdnLatestUrl()]: { body: 'not-a-version' },
    });
    await expect(fetchLatestFromCdn(f)).rejects.toThrow(/invalid semver/);
  });

  it('falls back to plain /latest when latest.json hangs past the request timeout', async () => {
    const clock = createFakeClock();
    const f = mock(async (input: string | URL, init?: RequestInit) => {
      if (String(input) === kimiCodeCdnLatestJsonUrl()) {
        return new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener(
            'abort',
            () => {
              reject(new Error('aborted'));
            },
            { once: true },
          );
        });
      }
      if (String(input) === kimiCodeCdnLatestUrl()) {
        return { ok: true, status: 200, text: async () => '1.9.0\n' };
      }
      return { ok: false, status: 404, text: async () => '' };
    }) as unknown as unknown as typeof fetch;

    const result = fetchLatestFromCdn(f, undefined, clock);
    await advanceAsync(clock, 3_000);

    await expect(result).resolves.toEqual({
      latest: '1.9.0',
      manifest: null,
    });
  });

  it('rejects when plain /latest also hangs past the request timeout', async () => {
    const clock = createFakeClock();
    const f = mock(async (_input: string | URL, init?: RequestInit) => {
      return new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener(
          'abort',
          () => {
            reject(new Error('aborted'));
          },
          { once: true },
        );
      });
    }) as unknown as unknown as typeof fetch;

    const result = fetchLatestFromCdn(f, undefined, clock);
    // Keep the rejection handled while the faked clock runs: Bun's
    // `expect(promise).rejects` blocks until the promise settles, so the
    // assertion itself can only run once the timeouts have fired.
    void result.catch(() => {});
    await advanceAsync(clock, 6_000);
    // The first request aborted, so the /latest fallback armed its own timeout.
    await advanceAsync(clock, 3_000);

    await expect(result).rejects.toThrow(/aborted/);
  });

  it('honors a custom request timeout instead of the background budget', async () => {
    const clock = createFakeClock();
    const f = mock(async (_input: string | URL, init?: RequestInit) => {
      return new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener(
          'abort',
          () => {
            reject(new Error('aborted'));
          },
          { once: true },
        );
      });
    }) as unknown as unknown as typeof fetch;

    const result = fetchLatestFromCdn(f, 10_000, clock);
    let rejected = false;
    void result.catch(() => {
      rejected = true;
    });
    await advanceAsync(clock, 6_000);
    expect(rejected).toBe(false);
    await advanceAsync(clock, 14_000);
    // The first request aborted at its custom timeout, so the /latest
    // fallback armed its own 10s budget after the clock had moved on.
    await advanceAsync(clock, 10_000);

    // Bun's `expect(promise).rejects` blocks until the promise settles, so the
    // assertion only happens once the faked clock has produced the rejection.
    await expect(result).rejects.toThrow(/aborted/);
    expect(rejected).toBe(true);
  });
});

function pointerBody(version: string): string {
  return JSON.stringify({
    schemaVersion: 1,
    version,
    publishedAt: '2026-10-26T01:00:00.000Z',
    rollout: [],
  });
}

describe('fetchChannelFeed', () => {
  it('reads only the latest feed on the latest channel', async () => {
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: { body: MANIFEST_BODY },
      [kimiCodeCdnCanaryChannelUrl()]: { body: pointerBody('0.0.0-canary.42') },
    });

    await expect(fetchChannelFeed('latest', fetchImpl)).resolves.toMatchObject({
      channel: 'latest',
      latest: '2.0.0',
    });
    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl).toHaveBeenCalledWith(kimiCodeCdnLatestJsonUrl(), expect.anything());
  });

  it('reads only canary even when latest has a higher version', async () => {
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: { body: MANIFEST_BODY },
      [kimiCodeCdnCanaryChannelUrl()]: { body: pointerBody('0.0.0-canary.42') },
    });

    await expect(fetchChannelFeed('canary', fetchImpl)).resolves.toEqual({
      channel: 'canary',
      latest: '0.0.0-canary.42',
      manifest: {
        version: '0.0.0-canary.42',
        publishedAt: '2026-10-26T01:00:00.000Z',
        rollout: [],
      },
    });
    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl).toHaveBeenCalledWith(kimiCodeCdnCanaryChannelUrl(), expect.anything());
  });

  it('aborts a canary response whose body stalls after headers arrive', async () => {
    const clock = createFakeClock();
    const fetchImpl = mock(async () => ({
      ok: true,
      status: 200,
      text: async () => new Promise<string>(() => {}),
    })) as unknown as typeof fetch;
    const outcome = fetchChannelFeed('canary', fetchImpl, 10, clock).then(
      () => 'resolved' as const,
      () => 'rejected' as const,
    );

    await advanceAsync(clock, 10);

    await expect(outcome).resolves.toBe('rejected');
  });

  it('fails without requesting latest when the canary pointer is unavailable', async () => {
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: { body: MANIFEST_BODY },
      [kimiCodeCdnCanaryChannelUrl()]: { status: 503 },
    });

    await expect(fetchChannelFeed('canary', fetchImpl)).rejects.toThrow(/HTTP 503/);
    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl).toHaveBeenCalledWith(kimiCodeCdnCanaryChannelUrl(), expect.anything());
  });

  it('reads the stable manifest from /channels/stable.json without touching latest pointers', async () => {
    const body = JSON.stringify({
      schemaVersion: 1,
      version: '1.8.0',
      publishedAt: '2026-06-12T00:00:00.000Z',
      rollout: [
        { percent: 5, delaySeconds: 0 },
        { percent: 95, delaySeconds: 259_200 },
      ],
    });
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnStableChannelUrl()]: { body },
    });

    expect(await fetchChannelFeed('stable', fetchImpl)).toEqual({
      channel: 'stable',
      latest: '1.8.0',
      manifest: {
        version: '1.8.0',
        publishedAt: '2026-06-12T00:00:00.000Z',
        rollout: [
          { percent: 5, delaySeconds: 0 },
          { percent: 95, delaySeconds: 259_200 },
        ],
      },
    });
    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl).toHaveBeenCalledWith(kimiCodeCdnStableChannelUrl(), expect.anything());
  });

  it('treats an unpublished stable pointer as an empty feed without touching latest', async () => {
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnLatestJsonUrl()]: { body: MANIFEST_BODY },
      [kimiCodeCdnStableChannelUrl()]: { status: 404 },
    });

    expect(await fetchChannelFeed('stable', fetchImpl)).toEqual({
      channel: 'stable',
      latest: null,
      manifest: null,
    });
    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl).toHaveBeenCalledWith(kimiCodeCdnStableChannelUrl(), expect.anything());
  });

  it('still rejects non-404 stable failures and missing canary pointers', async () => {
    const fetchImpl = mockRoutedFetch({
      [kimiCodeCdnStableChannelUrl()]: { status: 503 },
      [kimiCodeCdnCanaryChannelUrl()]: { status: 404 },
    });

    const stableError = await fetchChannelFeed('stable', fetchImpl).catch((error: unknown) => error);
    expect(stableError).toBeInstanceOf(Error);
    expect((stableError as Error).message).toMatch(/HTTP 503/);
    const canaryError = await fetchChannelFeed('canary', fetchImpl).catch((error: unknown) => error);
    expect(canaryError).toBeInstanceOf(Error);
    expect((canaryError as Error).message).toMatch(/HTTP 404/);
  });
});
