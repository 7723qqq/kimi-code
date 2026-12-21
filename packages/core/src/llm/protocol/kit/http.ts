import { headerValue, type ResolvedEndpoint } from '@moonshot-ai/core/llm/endpoint';

const MAX_ENDPOINT_CLIENTS = 16;

function endpointCacheKey(endpoint: ResolvedEndpoint, extraKey: string | undefined): string {
  const headers =
    endpoint.headers === undefined
      ? null
      : Object.entries(endpoint.headers).toSorted(([left], [right]) =>
          left < right ? -1 : left > right ? 1 : 0,
        );
  return JSON.stringify([endpoint.baseUrl ?? null, endpoint.apiKey ?? null, headers, extraKey ?? null]);
}

export function createEndpointClientCache<TClient>(
  create: (endpoint: ResolvedEndpoint) => TClient,
  extraKey?: () => string | undefined,
): (endpoint: ResolvedEndpoint) => TClient {
  const buckets = new WeakMap<object, Map<string, TClient>>();
  let withoutFetch: Map<string, TClient> | undefined;
  return (endpoint) => {
    const fetch = endpoint.fetch;
    let bucket = fetch === undefined ? withoutFetch : buckets.get(fetch);
    if (bucket === undefined) {
      bucket = new Map();
      if (fetch === undefined) withoutFetch = bucket;
      else buckets.set(fetch, bucket);
    }
    const key = endpointCacheKey(endpoint, extraKey?.());
    const cached = bucket.get(key);
    if (cached !== undefined) {
      bucket.delete(key);
      bucket.set(key, cached);
      return cached;
    }
    const client = create(endpoint);
    bucket.set(key, client);
    if (bucket.size > MAX_ENDPOINT_CLIENTS) {
      const oldest = bucket.keys().next();
      if (!oldest.done) bucket.delete(oldest.value);
    }
    return client;
  };
}

export function headersToRecord(headers: unknown): Record<string, string> | null {
  if (
    headers === null ||
    typeof headers !== 'object' ||
    typeof (headers as { forEach?: unknown }).forEach !== 'function'
  ) {
    return null;
  }
  const record: Record<string, string> = {};
  (headers as { forEach(callback: (value: string, key: string) => void): void }).forEach(
    (value, key) => {
      record[key] = value;
    },
  );
  return record;
}

export function requestIdFromHeader(
  name: string,
): (headers: Readonly<Record<string, string>>) => string | undefined {
  return (headers) => headerValue(headers, name);
}

const MAX_RETRY_AFTER_MS = 2 ** 31 - 1;

export function parseRetryAfterMs(headers: unknown): number | null {
  const raw =
    headers !== null && typeof headers === 'object'
      ? typeof (headers as { get?: unknown }).get === 'function'
        ? (headers as { get(name: string): string | null }).get('retry-after')
        : headerValue(headers as Readonly<Record<string, string>>, 'retry-after')
      : null;
  if (raw === null || raw === undefined) return null;
  const seconds = Number.parseInt(raw, 10);
  if (!Number.isFinite(seconds) || seconds < 0) return null;
  return Math.min(seconds * 1000, MAX_RETRY_AFTER_MS);
}
