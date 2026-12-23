import { describe, expect, it } from 'bun:test';

import { startMcpIssuer } from '#/fixtures/index';
import { createFakeModel } from '#/model/fake-model';
import { createGitHubSource, createWebbridge, startOAuthServer } from '#/services/index';

const headers = { authorization: 'Bearer sk-test' };
const files = 'https://api.test/v1/files';

describe('scripted service behavior', () => {
  it('preserves the wire body and rejects unexpected OAuth endpoints', async () => {
    const server = await startOAuthServer();
    server.enqueue('/token', { status: 200, body: '{broken' });
    const result = await fetch(`${server.host}/token`, { method: 'POST', body: 'a=b%2Fc' });
    expect(await result.text()).toBe('{broken');
    expect(server.recorded[0]).toMatchObject({ path: '/token', body: 'a=b%2Fc', method: 'POST' });
    expect((await fetch(`${server.host}/token`)).status).toBe(404);
    await expect(server.close()).rejects.toThrow(/GET \/token/);
  });

  it('records MCP scopes and grants, holds exchange, and returns the scripted refresh error', async () => {
    const issuer = await startMcpIssuer({ hold: 'exchange', clientId: 'registered' });
    try {
      const registered = await fetch(`${issuer.url}/register`, { method: 'POST', body: JSON.stringify({ scope: 'read' }) });
      expect(registered.status).toBe(201);
      expect(await registered.json()).toMatchObject({ client_id: 'registered' });
      const exchange = fetch(`${issuer.url}/token`, { method: 'POST', body: 'grant_type=authorization_code' });
      await issuer.exchangeStarted;
      expect(issuer.registerScopes).toEqual(['read']);
      expect(issuer.counts).toMatchObject({ register: 1, exchange: 1, refresh: 0 });
      issuer.releaseExchange();
      expect(await (await exchange).json()).toMatchObject({ access_token: 'fresh-token' });
    } finally {
      await issuer.close();
    }
    const broken = await startMcpIssuer({ refresh: 'invalid_grant', registration: false });
    try {
      const refresh = await fetch(`${broken.url}/token`, { method: 'POST', body: 'grant_type=refresh_token' });
      expect(refresh.status).toBe(400);
      expect(await refresh.json()).toEqual({ error: 'invalid_grant' });
      expect(broken.counts.refresh).toBe(1);
      expect((await fetch(`${broken.url}/register`, { method: 'POST' })).status).toBe(404);
    } finally {
      await broken.close();
    }
  });

  it('keeps custom file ids and never exposes failed uploads to reads', async () => {
    const model = createFakeModel({
      files: {
        upload: ({ filename }) => filename === 'ok.png'
          ? { status: 201, body: { id: 'picture' } }
          : filename === 'missing.png' ? { status: 404, body: {} } : { disconnect: true },
        read: (id) => ({ status: 200, body: { id, status: 'pending' } }),
      },
    });
    try {
      const send = (filename: string) => {
        const body = new FormData();
        body.set('file', new File(['image'], filename));
        return model.fetch(files, { method: 'POST', headers, body });
      };
      expect((await send('ok.png')).status).toBe(201);
      expect(await (await model.fetch(`${files}/picture`, { headers })).json()).toEqual({ id: 'picture', status: 'pending' });
      expect((await send('missing.png')).status).toBe(404);
      await expect(send('reset.png')).rejects.toThrow();
      expect(model.uploads().map(({ state }) => state)).toEqual(['stored', 'rejected', 'aborted']);
      model.verify();
      expect((await model.fetch(`${files}/file-1`, { headers })).status).toBe(404);
      expect(() => model.verify()).toThrow(/never uploaded/);
    } finally {
      await model.close();
    }
  });

  it('reads a successful retry even when a rejected upload had the same id', async () => {
    const model = createFakeModel({
      files: { upload: ({ filename }) => ({ status: filename === 'retry.png' ? 200 : 503, body: { id: 'same' } }) },
    });
    try {
      for (const name of ['initial.png', 'retry.png']) {
        const body = new FormData();
        body.set('file', new File(['image'], name));
        await model.fetch(files, { method: 'POST', headers, body });
      }
      expect(model.uploads().map(({ state }) => state)).toEqual(['rejected', 'stored']);
      const response = await model.fetch(`${files}/same`, { headers });
      expect(response.status).toBe(200);
      expect(await response.json()).toMatchObject({ id: 'same', filename: 'retry.png' });
      model.verify();
    } finally {
      await model.close();
    }
  });

  it('keeps the last Webbridge status and records binary downloads separately', async () => {
    const bridge = createWebbridge({ statusSequence: ['error', { running: true }], binary: new Uint8Array([1, 2, 3]) });
    const status = 'http://127.0.0.1:10086/status';
    await expect(bridge.fetch(status)).rejects.toThrow(/connection refused/);
    expect(await (await bridge.fetch(status)).json()).toEqual({ running: true });
    const url = 'https://cdn.kimi.com/webbridge/example';
    const binary = await bridge.fetch(url);
    expect(binary.headers.get('content-length')).toBe('3');
    expect([...new Uint8Array(await binary.arrayBuffer())]).toEqual([1, 2, 3]);
    expect(await (await bridge.fetch(status)).json()).toEqual({ running: true });
    expect(bridge.statusCalls).toBe(3);
    expect(bridge.downloads).toEqual([url]);
    await expect(bridge.fetch('https://unrelated.test/')).rejects.toThrow(/Unexpected/);
  });

  it('checks GitHub repository, ref and archive consumption', async () => {
    const github = createGitHubSource({ repository: 'org/plugin', commits: ['sha'], ref: 'main', archive: new Uint8Array([7]) });
    expect(() => github.verify()).toThrow(/commit/);
    expect(await (await github.fetch('https://github.com/org/plugin/commits/main.atom')).text()).toContain('Commit/sha');
    const url = 'https://codeload.github.com/org/plugin/zip/sha';
    expect((await github.fetch(url, { method: 'HEAD' })).status).toBe(200);
    expect(() => github.verify()).toThrow(/archive/);
    expect(new Uint8Array(await (await github.fetch(url)).arrayBuffer())).toEqual(new Uint8Array([7]));
    github.verify();
    await expect(github.fetch('https://github.com/other/repo/commits/main.atom')).rejects.toThrow(/Unexpected/);
    expect(() => github.verify()).toThrow(/Unexpected/);
  });
});
