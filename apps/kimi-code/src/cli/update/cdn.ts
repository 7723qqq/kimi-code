import { valid } from 'semver';
import { z } from 'zod';

import {
  kimiCodeCdnCanaryChannelUrl,
  kimiCodeCdnLatestJsonUrl,
  kimiCodeCdnLatestUrl,
  kimiCodeCdnStableChannelUrl,
} from '#/constant/region-urls';
import { SYSTEM_RENDER_CLOCK, type RenderClock } from '#/utils/render-clock';

import type { UpdateChannel, UpdateManifest } from './types';

const CDN_FETCH_TIMEOUT_MS = 3_000;

const RolloutBatchSchema = z.object({
  percent: z.number().int().min(0).max(100),
  delaySeconds: z.number().int().min(0),
});

/**
 * CDN `latest.json` wire format. Deliberately NOT `.strict()` — unknown
 * fields are ignored so future manifest additions never break shipped
 * clients (the plain-text `/latest` taught us that hard-failing on
 * unexpected content bricks the update path forever).
 */
export const UpdateManifestSchema = z.object({
  version: z.string().refine((value) => valid(value) !== null, { error: 'invalid semver' }),
  publishedAt: z
    .string()
    .refine((value) => Number.isFinite(Date.parse(value)), { error: 'invalid timestamp' }),
  rollout: z.array(RolloutBatchSchema).readonly().default([]),
});

export interface FetchLatestResult {
  /** Raw newest version — what `kimi upgrade` installs, never rollout-gated. */
  readonly latest: string;
  /** Null when the JSON manifest was unavailable and we fell back to plain text. */
  readonly manifest: UpdateManifest | null;
}

async function fetchWithTimeout<T>(
  fetchImpl: typeof fetch,
  input: string,
  timeoutMs: number,
  clock: RenderClock,
  read: (response: Response) => Promise<T>,
): Promise<T> {
  const controller = new AbortController();
  const timeout = clock.setTimeout(() => {
    controller.abort();
  }, timeoutMs);
  const operation = (async () => {
    const response = await fetchImpl(input, { signal: controller.signal });
    return read(response);
  })();
  const aborted = new Promise<never>((_resolve, reject) => {
    controller.signal.addEventListener('abort', () => {
      reject(new Error('aborted'));
    });
  });
  try {
    return await Promise.race([operation, aborted]);
  } finally {
    clock.clearTimeout(timeout);
  }
}

/**
 * Fetch the latest published Kimi Code version from the CDN.
 *
 * **Throws** on any failure (network error, non-2xx, empty body, non-semver
 * text). Callers must catch — `refreshUpdateCache` deliberately lets the
 * error propagate so the existing cache stays intact instead of being
 * overwritten with a null `latest` on a transient blip.
 *
 * `fetchImpl` and `clock` are injectable for tests; they default to the global
 * `fetch` and the system clock.
 */
export async function fetchLatestVersionFromCdn(
  fetchImpl: typeof fetch = fetch,
  timeoutMs: number = CDN_FETCH_TIMEOUT_MS,
  clock: RenderClock = SYSTEM_RENDER_CLOCK,
): Promise<string> {
  return fetchWithTimeout(fetchImpl, kimiCodeCdnLatestUrl(), timeoutMs, clock, async (response) => {
    if (!response.ok) {
      throw new Error(`CDN /latest returned HTTP ${response.status}`);
    }
    const raw = (await response.text()).trim();
    if (valid(raw) === null) {
      throw new Error(`CDN /latest returned invalid semver: ${JSON.stringify(raw)}`);
    }
    return raw;
  });
}

class CdnHttpError extends Error {
  constructor(
    readonly status: number,
    url: string,
  ) {
    super(`CDN ${url} returned HTTP ${status}`);
  }
}

async function fetchManifestFromCdn(
  fetchImpl: typeof fetch,
  url: string,
  timeoutMs: number,
  clock: RenderClock,
): Promise<UpdateManifest> {
  return fetchWithTimeout(fetchImpl, url, timeoutMs, clock, async (response) => {
    if (!response.ok) {
      throw new CdnHttpError(response.status, url);
    }
    return UpdateManifestSchema.parse(JSON.parse(await response.text()));
  });
}

/**
 * Fetch the rollout manifest, falling back to the plain-text `/latest` when
 * `latest.json` is unavailable or malformed. The fallback removes any
 * deployment-order coupling between client releases and the CDN file, and a
 * null manifest means "fully rolled out" — exactly the pre-rollout behavior.
 *
 * **Throws** only when both sources fail; callers must catch (see above).
 */
export async function fetchLatestFromCdn(
  fetchImpl: typeof fetch = fetch,
  timeoutMs: number = CDN_FETCH_TIMEOUT_MS,
  clock: RenderClock = SYSTEM_RENDER_CLOCK,
): Promise<FetchLatestResult> {
  const manifest = await fetchManifestFromCdn(
    fetchImpl,
    kimiCodeCdnLatestJsonUrl(),
    timeoutMs,
    clock,
  ).catch(() => null);
  if (manifest !== null) {
    return { latest: manifest.version, manifest };
  }
  const latest = await fetchLatestVersionFromCdn(fetchImpl, timeoutMs, clock);
  return { latest, manifest: null };
}

export interface ChannelFeed {
  readonly channel: UpdateChannel;
  readonly latest: string | null;
  readonly manifest: UpdateManifest | null;
}

export async function fetchChannelFeed(
  channel: UpdateChannel,
  fetchImpl: typeof fetch = fetch,
  timeoutMs: number = CDN_FETCH_TIMEOUT_MS,
  clock: RenderClock = SYSTEM_RENDER_CLOCK,
): Promise<ChannelFeed> {
  if (channel === 'latest') {
    return { channel, ...(await fetchLatestFromCdn(fetchImpl, timeoutMs, clock)) };
  }
  if (channel === 'stable') {
    const url = kimiCodeCdnStableChannelUrl();
    try {
      const manifest = await fetchManifestFromCdn(fetchImpl, url, timeoutMs, clock);
      return { channel, latest: manifest.version, manifest };
    } catch (error) {
      if (error instanceof CdnHttpError && error.status === 404) {
        return { channel, latest: null, manifest: null };
      }
      throw error;
    }
  }
  const manifest = await fetchManifestFromCdn(
    fetchImpl,
    kimiCodeCdnCanaryChannelUrl(),
    timeoutMs,
    clock,
  );
  return { channel, latest: manifest.version, manifest };
}
