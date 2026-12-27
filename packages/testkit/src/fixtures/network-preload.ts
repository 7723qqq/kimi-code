import { appendFileSync, writeFileSync } from 'node:fs';
import { Socket } from 'node:net';

import { FETCH_STUBS_ENV, installNetworkGuard, isLoopback, matchesFetchStub, NETWORK_LOG_ENV, type FetchStub } from '#/fixtures/network';

const log = process.env[NETWORK_LOG_ENV];
if (log === undefined || log === '') throw new Error(`The testkit network guard preload needs ${NETWORK_LOG_ENV}`);
writeFileSync(log, '', { flag: 'a' });
installNetworkGuard({ onViolation: (target) => appendFileSync(log, `${target}\n`) });

function guardedFetch(input: RequestInfo | URL, init: RequestInit | undefined, originalFetch: typeof fetch): Promise<Response> {
  const url = input instanceof Request ? input.url : input instanceof URL ? input.href : String(input);
  const parsed = URL.parse(url);
  if (parsed === null || (parsed.protocol !== 'http:' && parsed.protocol !== 'https:')) return originalFetch(input, init);
  const host = parsed.hostname.replace(/^\[|\]$/g, '');
  if (isLoopback(host)) return originalFetch(input, init);
  const port = parsed.port === '' ? (parsed.protocol === 'https:' ? 443 : 80) : Number(parsed.port);
  return new Promise<Response>((resolve, reject) => {
    void resolve;
    const socket = new Socket();
    socket.once('error', (error) => {
      reject(new TypeError('fetch failed', { cause: error }));
    });
    socket.once('connect', () => {
      socket.destroy();
      reject(new TypeError('fetch failed', { cause: new Error(`network guard allowed an unexpected connection to ${host}:${port}`) }));
    });
    socket.connect({ host, port });
  });
}

const stubs = JSON.parse(process.env[FETCH_STUBS_ENV] ?? '[]') as readonly FetchStub[];
if (stubs.length > 0) {
  const originalFetch = globalThis.fetch;
  globalThis.fetch = ((input, init) => {
    const url = input instanceof Request ? input.url : input instanceof URL ? input.href : String(input);
    const method = init?.method ?? (input instanceof Request ? input.method : 'GET');
    const stub = stubs.find((candidate) => matchesFetchStub(candidate, method, url));
    return stub === undefined ? guardedFetch(input, init, originalFetch) : Promise.resolve(new Response(null, { status: stub.status }));
  }) as typeof fetch;
}
