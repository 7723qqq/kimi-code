import { AsyncLocalStorage } from 'node:async_hooks';

import { Agent, EnvHttpProxyAgent, undiciFetch, type Dispatcher } from '@moonshot-ai/core/utils/undici-npm';

import { log } from '@moonshot-ai/core/utils/log';

export const LLM_HEADERS_TIMEOUT_ENV = 'KIMI_CODE_LLM_HEADERS_TIMEOUT_MS';

const MAX_HEADERS_TIMEOUT_MS = 2 ** 31 - 1;
const NATIVE_FETCH = globalThis.fetch;

type Env = Readonly<Record<string, string | undefined>>;

export interface LlmProxyDispatcherOptions {
  readonly headersTimeout?: number;
  readonly bodyTimeout?: number;
}

export type LlmProxyDispatcherFactory = (
  env: Env,
  options?: LlmProxyDispatcherOptions,
) => Dispatcher | undefined;

interface PoolGeneration {
  readonly epoch: number;
  readonly key: string;
  readonly dispatcher: Dispatcher | undefined;
  hasSuccess: boolean;
  retired: boolean;
}

interface TransportAttemptState {
  warmPoolRejected: boolean;
}

const attemptStorage = new AsyncLocalStorage<TransportAttemptState>();

export function resolveLlmHeadersTimeoutMs(env: Env = process.env): number | undefined {
  const raw = env[LLM_HEADERS_TIMEOUT_ENV];
  if (raw === undefined || raw.trim() === '') return undefined;
  const value = Number(raw);
  if (!Number.isInteger(value) || value <= 0 || value > MAX_HEADERS_TIMEOUT_MS) {
    throw new Error(
      `${LLM_HEADERS_TIMEOUT_ENV} must be a positive integer no greater than ${MAX_HEADERS_TIMEOUT_MS}, got ${JSON.stringify(raw)}.`,
    );
  }
  return value;
}

const SOCKS_SCHEMES = new Set(['socks', 'socks4', 'socks4a', 'socks5', 'socks5h']);
const LOOPBACK_NO_PROXY = ['localhost', '127.0.0.1', '::1', '[::1]'] as const;

function schemeOf(value: string): string | undefined {
  return /^([a-z][a-z0-9+.-]*):/i.exec(value)?.[1]?.toLowerCase();
}

function firstNonBlank(env: Env, keys: readonly string[]): string | undefined {
  for (const key of keys) {
    const value = env[key]?.trim();
    if (value !== undefined && value.length > 0) return value;
  }
  return undefined;
}

function httpSchemeValue(value: string | undefined): string | undefined {
  return value !== undefined && !SOCKS_SCHEMES.has(schemeOf(value) ?? '') ? value : undefined;
}

function resolveHttpProxyUrls(env: Env): { httpProxy?: string; httpsProxy?: string } | undefined {
  const allProxy = httpSchemeValue(firstNonBlank(env, ['all_proxy', 'ALL_PROXY']));
  const httpProxy = httpSchemeValue(firstNonBlank(env, ['http_proxy', 'HTTP_PROXY'])) ?? allProxy;
  const httpsProxy = httpSchemeValue(firstNonBlank(env, ['https_proxy', 'HTTPS_PROXY'])) ?? allProxy;
  if (httpProxy === undefined && httpsProxy === undefined) return undefined;
  return { httpProxy, httpsProxy };
}

function hasSocksProxy(env: Env): boolean {
  return [
    firstNonBlank(env, ['all_proxy', 'ALL_PROXY']),
    firstNonBlank(env, ['https_proxy', 'HTTPS_PROXY']),
    firstNonBlank(env, ['http_proxy', 'HTTP_PROXY']),
  ].some((value) => value !== undefined && SOCKS_SCHEMES.has(schemeOf(value) ?? ''));
}

function resolveNoProxy(env: Env): string {
  const raw =
    [env['no_proxy'], env['NO_PROXY']].find((value) => (value?.trim() ?? '').length > 0) ?? '';
  const hosts = raw
    .split(',')
    .map((host) => host.trim())
    .filter((host) => host.length > 0);
  if (hosts.includes('*')) return '*';
  for (const loopback of LOOPBACK_NO_PROXY) {
    if (!hosts.includes(loopback)) hosts.push(loopback);
  }
  return hosts.join(',');
}

let warnedSocksProxy = false;
let warnedInvalidProxy = false;
let proxyDispatcherFactory: LlmProxyDispatcherFactory | undefined;
let factoryVersion = 0;
let nextEpoch = 1;
let cached: PoolGeneration | undefined;
let fallbackConnectionCloseNext = false;

function closeDispatcher(dispatcher: Dispatcher | undefined): void {
  if (dispatcher === undefined) return;
  void Promise.resolve(dispatcher.close?.()).catch(() => undefined);
}

function retireGeneration(gen: PoolGeneration): void {
  if (gen.retired) return;
  gen.retired = true;
  if (gen.dispatcher === undefined) {
    fallbackConnectionCloseNext = true;
  }
  if (cached === gen) {
    cached = undefined;
  }
  closeDispatcher(gen.dispatcher);
}

export function setLlmProxyDispatcherFactory(factory: LlmProxyDispatcherFactory | undefined): void {
  proxyDispatcherFactory = factory;
  factoryVersion += 1;
  resetLlmConnections();
}

export function resetLlmConnections(): void {
  const current = cached;
  cached = undefined;
  if (current !== undefined && !current.retired) {
    current.retired = true;
    closeDispatcher(current.dispatcher);
  } else {
    fallbackConnectionCloseNext = true;
  }
}

export function runWithLlmTransportScope<T>(
  work: (state: Readonly<TransportAttemptState>) => Promise<T>,
): Promise<T> {
  const state: TransportAttemptState = { warmPoolRejected: false };
  return attemptStorage.run(state, () => work(state));
}

function envCacheKey(timeoutMs: number | undefined, managedDirect: boolean, env: Env): string {
  return JSON.stringify([
    timeoutMs,
    managedDirect,
    factoryVersion,
    env['http_proxy'],
    env['HTTP_PROXY'],
    env['https_proxy'],
    env['HTTPS_PROXY'],
    env['all_proxy'],
    env['ALL_PROXY'],
    env['no_proxy'],
    env['NO_PROXY'],
  ]);
}

function buildDispatcher(
  timeoutMs: number | undefined,
  env: Env,
  allowManagedWithoutTimeout: boolean,
): Dispatcher | undefined {
  const headersTimeout = timeoutMs ?? 0;
  const agentOptions: LlmProxyDispatcherOptions = {
    headersTimeout,
    bodyTimeout: 0,
  };
  if (proxyDispatcherFactory !== undefined) {
    const proxied = proxyDispatcherFactory(env, agentOptions);
    if (proxied !== undefined) return proxied;
    if (allowManagedWithoutTimeout || timeoutMs !== undefined) {
      return new Agent(agentOptions);
    }
    return undefined;
  }
  const httpProxyUrls = resolveHttpProxyUrls(env);
  if (httpProxyUrls !== undefined) {
    try {
      return new EnvHttpProxyAgent({
        httpProxy: httpProxyUrls.httpProxy ?? '',
        httpsProxy: httpProxyUrls.httpsProxy ?? '',
        noProxy: resolveNoProxy(env),
        headersTimeout,
        bodyTimeout: 0,
      });
    } catch (error) {
      if (!warnedInvalidProxy) {
        warnedInvalidProxy = true;
        const reason = error instanceof Error ? error.message : String(error);
        log.warn(
          { env: LLM_HEADERS_TIMEOUT_ENV, reason },
          'ignoring invalid proxy configuration; requests connect directly',
        );
      }
      return allowManagedWithoutTimeout ? new Agent(agentOptions) : undefined;
    }
  }
  if (hasSocksProxy(env)) {
    if (!warnedSocksProxy) {
      warnedSocksProxy = true;
      log.warn(
        { env: LLM_HEADERS_TIMEOUT_ENV },
        'SOCKS proxies do not support custom LLM dispatchers without proxy factory; using default fetch',
      );
    }
    return undefined;
  }
  if (!allowManagedWithoutTimeout && timeoutMs === undefined) {
    return undefined;
  }
  return new Agent(agentOptions);
}

function resolvePoolGeneration(
  timeoutMs: number | undefined,
  env: Env,
  allowManagedWithoutTimeout: boolean,
): PoolGeneration {
  const key = envCacheKey(timeoutMs, allowManagedWithoutTimeout, env);
  if (cached !== undefined && !cached.retired && cached.key === key) {
    return cached;
  }
  const dispatcher = buildDispatcher(timeoutMs, env, allowManagedWithoutTimeout);
  const previous = cached;
  const generation: PoolGeneration = {
    epoch: nextEpoch++,
    key,
    dispatcher,
    hasSuccess: false,
    retired: false,
  };
  cached = generation;
  if (previous !== undefined && !previous.retired && previous.dispatcher !== dispatcher) {
    previous.retired = true;
    closeDispatcher(previous.dispatcher);
  }
  return generation;
}

function isAbortLikeError(error: unknown): boolean {
  if (error instanceof DOMException && error.name === 'AbortError') return true;
  if (error instanceof Error) {
    return error.name === 'AbortError' || (error as { code?: unknown }).code === 'ABORT_ERR';
  }
  return false;
}

function shouldEvictPoolForStatus(status: number): boolean {
  return status === 403 || status === 407;
}

function isRequestLike(input: Parameters<typeof fetch>[0]): input is Request {
  return (
    typeof input === 'object' &&
    input !== null &&
    !(input instanceof URL) &&
    'url' in input &&
    typeof (input as { url?: unknown }).url === 'string'
  );
}

async function toUndiciFetchArgs(
  input: Parameters<typeof fetch>[0],
  init: RequestInit | undefined,
  dispatcher: Dispatcher,
): Promise<readonly [Parameters<typeof undiciFetch>[0], Parameters<typeof undiciFetch>[1]]> {
  const target: string | URL = isRequestLike(input) ? input.url : input;
  const headers = new Headers(isRequestLike(input) ? input.headers : undefined);
  if (init?.headers !== undefined) {
    new Headers(init.headers).forEach((value, key) => {
      headers.set(key, value);
    });
  }
  const method = init?.method ?? (isRequestLike(input) ? input.method : undefined);
  let body: RequestInit['body'] = init?.body;
  if (body === undefined && isRequestLike(input) && input.body !== null) {
    body = await input.arrayBuffer();
  }
  const signal = init?.signal ?? (isRequestLike(input) ? input.signal : undefined);
  const redirect = init?.redirect ?? (isRequestLike(input) ? input.redirect : undefined);

  if (typeof FormData !== 'undefined' && body instanceof FormData) {
    const serialized = new Response(body);
    if (!headers.has('content-type')) {
      const contentType = serialized.headers.get('content-type');
      if (contentType !== null) headers.set('content-type', contentType);
    }
    body = await serialized.arrayBuffer();
  }

  const headerEntries: [string, string][] = [];
  headers.forEach((value, key) => {
    headerEntries.push([key, value]);
  });

  const needsHalfDuplex = typeof ReadableStream !== 'undefined' && body instanceof ReadableStream;
  const undiciInit = {
    ...(method === undefined ? {} : { method }),
    ...(headerEntries.length === 0 ? {} : { headers: headerEntries }),
    ...(body === undefined || body === null ? {} : { body }),
    ...(signal === undefined || signal === null ? {} : { signal }),
    ...(redirect === undefined ? {} : { redirect }),
    ...(needsHalfDuplex ? { duplex: 'half' } : {}),
    dispatcher,
  } as unknown as Parameters<typeof undiciFetch>[1];

  return [target as Parameters<typeof undiciFetch>[0], undiciInit];
}

function toGlobalResponse(res: Awaited<ReturnType<typeof undiciFetch>>): Response {
  const headers = new Headers();
  res.headers.forEach((value, key) => {
    headers.append(key, value);
  });
  const body: ConstructorParameters<typeof Response>[0] =
    res.status === 204 || res.status === 304 || res.status === 205 || res.body === null
      ? null
      : (res.body as unknown as ConstructorParameters<typeof Response>[0]);
  return new Response(body, {
    status: res.status,
    statusText: res.statusText,
    headers,
  });
}

function withConnectionClose(init?: RequestInit): RequestInit {
  const headers = new Headers(init?.headers);
  if (!headers.has('connection')) {
    headers.set('connection', 'close');
  }
  return { ...init, headers };
}

export function createLlmHeadersTimeoutFetch(env: Env = process.env): typeof fetch {
  const wrapped = (async (
    input: Parameters<typeof fetch>[0],
    init?: Parameters<typeof fetch>[1],
  ): Promise<Response> => {
    const timeoutMs = resolveLlmHeadersTimeoutMs(env);
    const activeFetch = globalThis.fetch;
    const isStubbedFetch = activeFetch !== NATIVE_FETCH;

    const generation = resolvePoolGeneration(timeoutMs, env, !isStubbedFetch);
    const dispatcher = generation.dispatcher;
    const attempt = attemptStorage.getStore();

    let response: Response;
    try {
      if (isStubbedFetch) {
        if (timeoutMs === undefined || dispatcher === undefined) {
          response = await activeFetch(input, init);
        } else {
          response = await activeFetch(input, {
            ...init,
            dispatcher,
          } as unknown as Parameters<typeof fetch>[1]);
        }
      } else if (typeof input === 'string' && input.startsWith('data:')) {
        response = await NATIVE_FETCH(input, init);
      } else if (dispatcher !== undefined) {
        const [target, undiciInit] = await toUndiciFetchArgs(input, init, dispatcher);
        response = toGlobalResponse(await undiciFetch(target, undiciInit));
      } else {
        const effectiveInit = fallbackConnectionCloseNext
          ? ((fallbackConnectionCloseNext = false), withConnectionClose(init))
          : init;
        response = await NATIVE_FETCH(input, effectiveInit);
      }
    } catch (error) {
      if (!isAbortLikeError(error)) {
        retireGeneration(generation);
      }
      throw error;
    }

    if (response.ok) {
      generation.hasSuccess = true;
    } else if (shouldEvictPoolForStatus(response.status)) {
      if (generation.hasSuccess && attempt !== undefined) {
        attempt.warmPoolRejected = true;
      }
      retireGeneration(generation);
    }

    return response;
  }) as typeof fetch & { Response: typeof Response };

  wrapped.Response = Response;
  return wrapped;
}

export function getLlmHeadersTimeoutDispatcher(
  timeoutMs: number,
  env: Env = process.env,
): Dispatcher | undefined {
  return resolvePoolGeneration(timeoutMs, env, false).dispatcher;
}
