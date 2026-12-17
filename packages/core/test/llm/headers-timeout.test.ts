import http from 'node:http';

import { afterEach, describe, expect, it, vi } from 'bun:test';

import {
  createLlmHeadersTimeoutFetch,
  getLlmHeadersTimeoutDispatcher,
  LLM_HEADERS_TIMEOUT_ENV,
  resetLlmConnections,
  resolveLlmHeadersTimeoutMs,
  setLlmProxyDispatcherFactory,
} from '#/llm/transport/headers-timeout';

const originalFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = originalFetch;
  setLlmProxyDispatcherFactory(undefined);
  resetLlmConnections();
});

describe('LLM headers timeout', () => {
  it('as an API consumer, I want positive bounded header timeouts accepted and invalid values rejected', () => {
    expect(resolveLlmHeadersTimeoutMs({})).toBeUndefined();
    expect(resolveLlmHeadersTimeoutMs({ [LLM_HEADERS_TIMEOUT_ENV]: '' })).toBeUndefined();
    expect(resolveLlmHeadersTimeoutMs({ [LLM_HEADERS_TIMEOUT_ENV]: '45000' })).toBe(45_000);
    expect(resolveLlmHeadersTimeoutMs({ [LLM_HEADERS_TIMEOUT_ENV]: ' 1 ' })).toBe(1);
    for (const value of ['abc', '0', '-1', '1.5', '3000000000']) {
      expect(() => resolveLlmHeadersTimeoutMs({ [LLM_HEADERS_TIMEOUT_ENV]: value }))
        .toThrow(LLM_HEADERS_TIMEOUT_ENV);
    }
  });

  it('as an API consumer, I want a dispatcher added only when header timeouts are enabled', async () => {
    const fetchStub = vi.fn(async (_input: Parameters<typeof fetch>[0], _init?: RequestInit) =>
      new Response('ok'));
    globalThis.fetch = fetchStub as unknown as typeof fetch;

    await createLlmHeadersTimeoutFetch({})('https://example.test');
    expect(fetchStub.mock.calls[0]?.[1]).toBeUndefined();

    await createLlmHeadersTimeoutFetch({ [LLM_HEADERS_TIMEOUT_ENV]: '45000' })(
      'https://example.test',
      { method: 'POST' },
    );
    expect(fetchStub.mock.calls[1]?.[1]).toMatchObject({
      method: 'POST',
      dispatcher: expect.any(Object),
    });
  });

  it('as an API consumer, I want HTTP proxies supported while SOCKS and invalid proxies keep the default dispatcher', () => {
    expect(getLlmHeadersTimeoutDispatcher(45_000, {
      HTTP_PROXY: 'http://127.0.0.1:3128',
      no_proxy: 'localhost',
    })).toBeDefined();
    expect(getLlmHeadersTimeoutDispatcher(45_000, {
      ALL_PROXY: 'socks5://127.0.0.1:1080',
    })).toBeUndefined();
    expect(getLlmHeadersTimeoutDispatcher(45_000, {
      HTTP_PROXY: 'not-a-url',
    })).toBeUndefined();
  });

  it('as an API consumer, I want the replaced dispatcher closed when the cache key changes', () => {
    const first = getLlmHeadersTimeoutDispatcher(11_000, { no_proxy: 'first.example' }) as unknown as {
      closed: boolean;
    };
    expect(first).toBeDefined();
    expect(first.closed).toBe(false);

    const second = getLlmHeadersTimeoutDispatcher(11_000, { no_proxy: 'second.example' });
    expect(second).toBeDefined();
    expect(second).not.toBe(first);
    expect(first.closed).toBe(true);
  });

async function startPoolServer() {
  let mode: 'ok' | '403' = 'ok';
  const seenPorts: number[] = [];
  const server = http.createServer((req, res) => {
    const port = req.socket.remotePort ?? 0;
    seenPorts.push(port);
    if (mode === '403') {
      res.writeHead(403, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { message: 'This model is not available in your country' } }));
      return;
    }
    if (req.url === '/stream') {
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      res.write('data: part1\n\n');
      setTimeout(() => {
        res.end('data: [DONE]\n\n');
      }, 60);
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ port }));
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (address === null || typeof address === 'string') {
    throw new Error('Expected IPv4 server address');
  }
  return {
    baseUrl: `http://127.0.0.1:${String(address.port)}`,
    seenPorts,
    setMode: (next: 'ok' | '403') => {
      mode = next;
    },
    close: () => server.close(),
  };
}

async function startProxyServer() {
  const socketPorts: number[] = [];
  let forceForbidden = true;
  const proxy = http.createServer(async (req, res) => {
    socketPorts.push(req.socket.remotePort ?? 0);
    const chunks: Buffer[] = [];
    for await (const chunk of req) chunks.push(chunk as Buffer);
    if (forceForbidden) {
      res.writeHead(403, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { message: 'This model is not available in your country' } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(
      JSON.stringify({
        method: req.method,
        contentType: req.headers['content-type'],
        bodySize: Buffer.concat(chunks).length,
      }),
    );
  });
  await new Promise<void>((resolve) => proxy.listen(0, '127.0.0.1', resolve));
  const address = proxy.address();
  if (address === null || typeof address === 'string') {
    throw new Error('Expected IPv4 proxy address');
  }
  return {
    proxyUrl: `http://127.0.0.1:${String(address.port)}`,
    socketPorts,
    setForbidden: (next: boolean) => {
      forceForbidden = next;
    },
    close: () => proxy.close(),
  };
}

  it('as a runtime consumer, I want pooled connections evicted on HTTP 403 and explicit reset without aborting in-flight streams', async () => {
    resetLlmConnections();
    const server = await startPoolServer();

    try {
      const llmFetch = createLlmHeadersTimeoutFetch({});

      const r1 = await llmFetch(`${server.baseUrl}/v1/chat`);
      expect(r1.status).toBe(200);
      await r1.text();
      await new Promise<void>((resolve) => setImmediate(resolve));

      const r2 = await llmFetch(`${server.baseUrl}/v1/chat`);
      expect(r2.status).toBe(200);
      await r2.text();
      await new Promise<void>((resolve) => setImmediate(resolve));
      expect(server.seenPorts[1]).toBe(server.seenPorts[0]);

      server.setMode('403');
      const r403 = await llmFetch(`${server.baseUrl}/v1/chat`);
      expect(r403.status).toBe(403);
      expect(await r403.text()).toContain('not available in your country');
      await new Promise<void>((resolve) => setImmediate(resolve));

      server.setMode('ok');
      const r3 = await llmFetch(`${server.baseUrl}/v1/chat`);
      expect(r3.status).toBe(200);
      await r3.text();
      await new Promise<void>((resolve) => setImmediate(resolve));
      expect(server.seenPorts[3]).not.toBe(server.seenPorts[2]);

      const streamPromise = llmFetch(`${server.baseUrl}/stream`).then((response) => response.text());
      await Bun.sleep(15);
      resetLlmConnections();
      const r4 = await llmFetch(`${server.baseUrl}/v1/chat`);
      await r4.text();
      expect(await streamPromise).toBe('data: part1\n\ndata: [DONE]\n\n');
      expect(server.seenPorts.at(-1)).not.toBe(server.seenPorts[3]);
    } finally {
      server.close();
    }
  });

  it('as a proxy consumer, I want HTTP proxy tunnels rotated after HTTP 403 and Request/FormData preserved', async () => {
    resetLlmConnections();
    const proxy = await startProxyServer();

    try {
      const llmFetch = createLlmHeadersTimeoutFetch({
        HTTP_PROXY: proxy.proxyUrl,
      });

      const failed = await llmFetch(new Request('http://example.com/v1/chat', { method: 'POST', body: '{}' }));
      expect(failed.status).toBe(403);
      await failed.text();

      proxy.setForbidden(false);
      const form = new FormData();
      form.append('file', new File([new Uint8Array([1, 2, 3])], 'sample.png', { type: 'image/png' }));
      const recovered = await llmFetch('http://example.com/v1/files', {
        method: 'POST',
        body: form,
      });
      expect(recovered.status).toBe(200);
      const payload = (await recovered.json()) as {
        method: string;
        contentType: string;
        bodySize: number;
      };
      expect(payload.method).toBe('POST');
      expect(payload.contentType).toContain('multipart/form-data');
      expect(payload.bodySize).toBeGreaterThan(0);
      expect(proxy.socketPorts).toHaveLength(2);
      expect(proxy.socketPorts[1]).not.toBe(proxy.socketPorts[0]);
    } finally {
      proxy.close();
    }
  });

  it('as a runtime consumer, I want custom proxy dispatcher factories wired for SOCKS and proxy updates', () => {
    const customDispatcher = { close: vi.fn(), closed: false } as unknown as NonNullable<
      ReturnType<typeof getLlmHeadersTimeoutDispatcher>
    >;
    const factory = vi.fn(() => customDispatcher);
    setLlmProxyDispatcherFactory(factory);

    const resolved = getLlmHeadersTimeoutDispatcher(15_000, { ALL_PROXY: 'socks5://127.0.0.1:1080' });
    expect(resolved).toBe(customDispatcher);
    expect(factory).toHaveBeenCalledWith(
      { ALL_PROXY: 'socks5://127.0.0.1:1080' },
      { headersTimeout: 15_000, bodyTimeout: 0 },
    );
  });
});
