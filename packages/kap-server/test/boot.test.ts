import { afterEach, describe, expect, it, mock, spyOn } from 'bun:test';
import { mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { connect, createServer, type Server, type Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Writable } from 'node:stream';

import * as agentCore from '@moonshot-ai/agent-core-v2';
import {
  createDecorator,
  getActiveNativeEdgeRuntime,
  IAppendLogStore,
  IEnvironmentService,
  IFeatureManager,
  IMcpOAuthService,
  ISessionIndexMirror,
  ISessionManager,
  type Scope,
  IBootstrapService,
  IFileSystemStorageService,
  IHostRequestHeaders,
  IProviderDiscoveryService,
  InMemoryStorageService,
  IOAuthToolkit,
  ITelemetryService,
  noopTelemetryService,
  SyncDescriptor,
} from '@moonshot-ai/agent-core-v2';
import * as remoteControl from '@moonshot-ai/remote-control';
import { pino } from 'pino';
import { WebSocket } from 'ws';

import { waitForAssertion } from './helpers/waitFor';

import * as instanceRegistry from '../src/instanceRegistry';
import { listLiveServerInstances } from '../src/instanceRegistry';
import * as apiRoutes from '../src/routes/registerApiV1Routes';
import { ConversationService } from '../src/services/conversation/conversationService';
import { ManagedIdleExit } from '../src/services/managedIdleExit';
import { ModelCatalogRefreshScheduler } from '../src/services/modelCatalog/modelCatalogRefreshScheduler';
import { SessionIdleReaper } from '../src/services/sessionIdleReaper';
import { SessionWorktreeService } from '../src/services/worktrees/sessionWorktreeService';
import * as rpcTransport from '../src/transport/stdioRpc';
import * as superagentTransport from '../src/transport/ws/superagent/registerWsSuperagent';
import * as sessionTransport from '../src/transport/ws/v1/registerWsV1';
import { SessionEventBroadcaster } from '../src/transport/ws/v1/sessionEventBroadcaster';
import {
  listenWithPortRetry,
  type RunningServer,
  startServer,
} from '../src/start';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';
import { authedFetch } from './helpers/auth';
import { removeTempHome } from './helpers/tempHome';
import { restoreEnvs, restoreGlobals, setEnv, setGlobal } from './helpers/stubs';
import { createServerEdgeRuntimeManager, serverEdgeRuntime } from '../src/services/edgeRuntime';

describe('server-v2 boot', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;
  const clients: Socket[] = [];

  afterEach(async () => {
    mock.restore();
    try {
      for (const client of clients.splice(0)) client.destroy();
      if (server !== undefined) {
        await server.close();
        server = undefined;
      }
      if (home !== undefined) {
        await removeTempHome(home);
        home = undefined;
      }
    } finally {
      restoreEnvs();
      restoreGlobals();
    }
  });

  it('boots agent-core-v2 and serves the basic /api/v1 routes', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });

    const base = `http://127.0.0.1:${server.port}`;

    const healthz = await fetch(`${base}/api/v1/healthz`);
    expect(healthz.status).toBe(200);
    const healthBody = (await healthz.json()) as {
      code: number;
      data: { ok: boolean };
      request_id: string;
    };
    expect(healthBody.code).toBe(0);
    expect(healthBody.data.ok).toBe(true);
    expect(typeof healthBody.request_id).toBe('string');

    const meta = await authedFetch(server, base, '/api/v1/meta');
    expect(meta.status).toBe(200);
    const metaBody = (await meta.json()) as {
      code: number;
      data: { server_id: string; server_version: string; capabilities: Record<string, boolean> };
    };
    expect(metaBody.code).toBe(0);
    expect(typeof metaBody.data.server_id).toBe('string');
    expect(typeof metaBody.data.server_version).toBe('string');
    expect(metaBody.data.capabilities).toBeDefined();

    const auth = await authedFetch(server, base, '/api/v1/auth');
    expect(auth.status).toBe(200);
    const authBody = (await auth.json()) as {
      code: number;
      data: { models_ready: boolean; providers_count: number };
    };
    expect(authBody.code).toBe(0);
    expect(typeof authBody.data.models_ready).toBe('boolean');
    expect(authBody.data.providers_count).toBeGreaterThanOrEqual(0);

    const oauthPoll = await authedFetch(server, base, '/api/v1/oauth/login');
    expect(oauthPoll.status).toBe(200);
    const oauthBody = (await oauthPoll.json()) as { code: number; data: null };
    expect(oauthBody.code).toBe(0);
    expect(oauthBody.data).toBeNull();
  });

  it('reports opts.serverVersion as server_version instead of the package version', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-version-'));
    server = await startServer({
      hostIdentity: {
        productName: 'test-host',
        version: '9.9.9-host',
        platform: 'test_platform',
      },
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      serverVersion: '9.9.9-host',
    });

    const base = `http://127.0.0.1:${server.port}`;
    const meta = await authedFetch(server, base, '/api/v1/meta');
    const metaBody = (await meta.json()) as {
      code: number;
      data: { server_version: string };
    };
    expect(metaBody.data.server_version).toBe('9.9.9-host');

    const [instance] = await listLiveServerInstances(home);
    expect(instance?.serverVersion).toBe('9.9.9-host');

    const defaults = server.core.accessor.get(IHostRequestHeaders);
    expect(defaults.headers['User-Agent']).toBe('test-host/9.9.9-host');
    expect(server.core.accessor.get(IBootstrapService).clientIdentity).toEqual({
      productName: 'test-host',
      version: '9.9.9-host',
      platform: 'test_platform',
    });
  });

  it('seeds default Kimi identity headers from hostIdentity that opts.seeds can override', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-ua-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    const defaults = server.core.accessor.get(IHostRequestHeaders);
    expect(defaults.headers['User-Agent']).toBe('test-host/0.0.0-test');
    expect(defaults.headers['X-Msh-Version']).toBe('0.0.0-test');
    expect(defaults.headers['X-Msh-Platform']).toBe('test_platform');

    await server.close();
    server = undefined;
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      seeds: [[IHostRequestHeaders, { headers: { 'User-Agent': 'custom-host/9.9' } }]],
    });
    const overridden = server.core.accessor.get(IHostRequestHeaders);
    expect(overridden.headers['User-Agent']).toBe('custom-host/9.9');
  });

  it.each([false, true])('keeps the bootstrap environment live after startup (custom=%s)', async (custom) => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-live-env-'));
    const key = 'KIMI_TEST_BOOT_LIVE_ENV';
    setEnv(key, 'host-before');
    const env = custom ? { ...process.env, [key]: 'server-before' } : undefined;
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      env,
    });
    const bootstrap = server.core.accessor.get(IBootstrapService);
    const liveEnv = env ?? process.env;
    expect(bootstrap.homeDir).toBe(home);
    expect(bootstrap.getEnv(key)).toBe(custom ? 'server-before' : 'host-before');
    liveEnv[key] = 'after';
    expect(bootstrap.getEnv(key)).toBe('after');
    delete liveEnv[key];
    expect(bootstrap.getEnv(key)).toBeUndefined();
    liveEnv[key] = 'readded';
    expect(bootstrap.getEnv(key)).toBe('readded');
    if (custom) expect(process.env[key]).toBe('host-before');
  });

  it.each([false, true])('uses the per-server model refresh environment without mutating it (enabled=%s)', async (enabled) => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-refresh-env-'));
    const refreshProviderModels = mock(async () => ({ changed: [], unchanged: [], failed: [] }));
    const discovery: IProviderDiscoveryService = {
      _serviceBrand: undefined,
      onDidRetireModel: () => ({ dispose: () => {} }),
      refreshProviderModels,
      retiredModelReplacement: () => undefined,
    };
    const env: NodeJS.ProcessEnv = {
      KIMI_CODE_EDGE_LLM_MODE: 'off',
      KIMI_CODE_MODEL_CATALOG_REFRESH_ON_START: enabled ? '1' : '0',
      KIMI_CODE_MODEL_CATALOG_REFRESH_INTERVAL_MS: '0',
    };
    const original = { ...env };
    const acquire = spyOn(serverEdgeRuntime, 'acquire');
    try {
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        env,
        seeds: [[IProviderDiscoveryService, discovery]],
      });
      expect(server.core.accessor.get(IBootstrapService).homeDir).toBe(home);
      expect(acquire).toHaveBeenCalledTimes(1);
      expect(acquire.mock.calls[0]?.[0]).not.toBe(env);
      expect(acquire.mock.calls[0]?.[0]).toEqual({ ...original, KIMI_CODE_HOME: home });
      await server.close();
      server = undefined;
      expect(refreshProviderModels).toHaveBeenCalledTimes(enabled ? 1 : 0);
      expect(env).toEqual(original);
    } finally {
      acquire.mockRestore();
    }
  });

  it.skipIf(process.platform !== 'win32')('preserves a host-owned native edge runtime across close and restart', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-borrowed-edge-'));
    const request = mock(async () => '{}');
    const runtime = { request };
    setGlobal('__KIMI_CODE_EDGE_NATIVE_LIFECYCLE__', {
      activeNativeHandle: runtime,
      activeIdleTimer: undefined,
      gpuLoaded: false,
    });
    const env = {
      KIMI_CODE_EDGE_LLM_MODE: 'native',
      KIMI_CODE_MODEL_CATALOG_REFRESH_ON_START: '0',
      KIMI_CODE_MODEL_CATALOG_REFRESH_INTERVAL_MS: '0',
    };
    for (let attempt = 0; attempt < 2; attempt += 1) {
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        env,
      });
      await server.close();
      server = undefined;
      expect(getActiveNativeEdgeRuntime()).toBe(runtime);
    }
    expect(request).not.toHaveBeenCalled();
  });

  it('releases the server home before close resolves so cleanup needs no retry', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-home-close-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    await server.close();
    server = undefined;
    await rm(home, { recursive: true });
    home = undefined;
  });

  it('rejects invalid idle reclaim config before registering an instance', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-idle-reclaim-'));
    await expect(
      startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        env: { KIMI_CODE_SESSION_IDLE_RECLAIM_MS: 'nope' },
      }),
    ).rejects.toThrow(/KIMI_CODE_SESSION_IDLE_RECLAIM_MS.*non-negative integer/);
    expect(await listLiveServerInstances(home)).toEqual([]);
  });

  it('seeds explicit skill dirs into the core scope when skillDirs is provided', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-skills-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      skillDirs: ['/skills/explicit'],
    });
    expect(server.core.accessor.get(IBootstrapService).args.skillDirs).toEqual([
      '/skills/explicit',
    ]);

    await server.close();
    server = undefined;
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    expect(server.core.accessor.get(IBootstrapService).args.skillDirs).toBeUndefined();
  });

  it('does not shut down a host-injected telemetry service when server telemetry is disabled', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-host-telemetry-'));
    await writeFile(join(home, 'config.toml'), 'telemetry = false\n', 'utf8');
    const shutdown = mock(async () => {});

    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      seeds: [[ITelemetryService, { ...noopTelemetryService, shutdown }]],
    });

    await server.close();
    server = undefined;

    expect(shutdown).not.toHaveBeenCalled();
  });

  it('resolves close only after the engine has finished disposing its services', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-engine-dispose-'));
    const events: string[] = [];
    let releaseDispose!: () => void;
    const disposeGate = new Promise<void>((resolve) => {
      releaseDispose = resolve;
    });
    class SlowToDispose {
      declare readonly _serviceBrand: undefined;
      async dispose(): Promise<void> {
        events.push('dispose started');
        await disposeGate;
        events.push('dispose finished');
      }
    }
    const ISlowToDispose = createDecorator<SlowToDispose>('slowToDisposeBootTestService');
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      seeds: [[ISlowToDispose, new SyncDescriptor(SlowToDispose)]],
    });
    server.core.accessor.get(ISlowToDispose);

    const firstClose = server.close();
    const repeatedClose = server.close();
    const closing = firstClose.then(() => {
      events.push('close resolved');
    });
    server = undefined;
    try {
      expect(repeatedClose).toBe(firstClose);
      await waitForAssertion(() =>{  expect(events).toContain('dispose started'); });
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(events).toEqual(['dispose started']);
    } finally {
      releaseDispose();
    }
    await closing;
    expect(events).toEqual(['dispose started', 'dispose finished', 'close resolved']);
  });

  it('closes a connection on which the client has sent no request and finishes closing without waiting for the client', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-unused-connection-close-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    });
    const accepted = new Promise<void>((resolve) => {
      server!.app.server.once('connection', () =>{  resolve(); });
    });
    const client = connect(server.port, '127.0.0.1');
    clients.push(client);
    const disconnected = new Promise<boolean>((resolve) => {
      client.once('close', resolve);
    });
    await accepted;

    await server.close();
    server = undefined;

    expect(await disconnected).toBe(false);
  });

  it('answers a request that was in flight when closing began, closes its connection and finishes closing', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-in-flight-close-'));
    let requestArrived!: () => void;
    const arrived = new Promise<void>((resolve) => {
      requestArrived = resolve;
    });
    let releaseRequest!: () => void;
    const released = new Promise<void>((resolve) => {
      releaseRequest = resolve;
    });
    let holdNextRequest = false;
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      authTokenService: {
        _serviceBrand: undefined,
        getToken: () => 'in-flight-token',
        isValid: async (candidate) => {
          if (holdNextRequest) {
            holdNextRequest = false;
            requestArrived();
            await released;
          }
          return candidate === 'in-flight-token';
        },
      },
    });
    const ws = new WebSocket(`ws://127.0.0.1:${server.port}/api/v1/ws`, {
      headers: { authorization: 'Bearer in-flight-token' },
    });
    await new Promise<void>((resolve, reject) => {
      ws.once('open', () =>{  resolve(); });
      ws.once('error', reject);
    });
    const closingBegan = new Promise<void>((resolve) => {
      ws.once('close', () =>{  resolve(); });
    });
    holdNextRequest = true;
    const client = connect(server.port, '127.0.0.1');
    clients.push(client);
    client.setEncoding('utf8');
    let response = '';
    client.on('data', (chunk: string) => {
      response += chunk;
    });
    const disconnected = new Promise<boolean>((resolve) => {
      client.once('close', (hadError) =>{  resolve(hadError); });
    });
    client.write(
      `GET /api/v1/meta HTTP/1.1\r\nHost: 127.0.0.1:${server.port}\r\nAuthorization: Bearer in-flight-token\r\n\r\n`,
    );
    await arrived;

    const closing = server.close();
    server = undefined;
    await closingBegan;
    releaseRequest();
    await closing;

    expect(await disconnected).toBe(false);
    expect(response).toMatch(/^HTTP\/1\.1 200 /);
  });

  it('answers every request pipelined on a connection before closing began, then closes the connection', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-pipelined-close-'));
    let heldRequests = 0;
    let bothArrived!: () => void;
    const arrived = new Promise<void>((resolve) => {
      bothArrived = resolve;
    });
    let releaseRequests!: () => void;
    const released = new Promise<void>((resolve) => {
      releaseRequests = resolve;
    });
    let holdRequests = false;
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      authTokenService: {
        _serviceBrand: undefined,
        getToken: () => 'pipelined-token',
        isValid: async (candidate) => {
          if (holdRequests) {
            heldRequests += 1;
            if (heldRequests === 2) bothArrived();
            await released;
          }
          return candidate === 'pipelined-token';
        },
      },
    });
    const ws = new WebSocket(`ws://127.0.0.1:${server.port}/api/v1/ws`, {
      headers: { authorization: 'Bearer pipelined-token' },
    });
    await new Promise<void>((resolve, reject) => {
      ws.once('open', () =>{  resolve(); });
      ws.once('error', reject);
    });
    const closingBegan = new Promise<void>((resolve) => {
      ws.once('close', () =>{  resolve(); });
    });
    holdRequests = true;
    const client = connect(server.port, '127.0.0.1');
    clients.push(client);
    client.setEncoding('utf8');
    let responses = '';
    client.on('data', (chunk: string) => {
      responses += chunk;
    });
    const disconnected = new Promise<boolean>((resolve) => {
      client.once('close', resolve);
    });
    const request = `GET /api/v1/meta HTTP/1.1\r\nHost: 127.0.0.1:${server.port}\r\nAuthorization: Bearer pipelined-token\r\n\r\n`;
    client.write(request + request);
    await arrived;

    const closing = server.close();
    server = undefined;
    await closingBegan;
    releaseRequests();
    await closing;

    expect(await disconnected).toBe(false);
    expect(responses.match(/HTTP\/1\.1 200 /g)).toHaveLength(2);
  });

  it('disconnects open WebSocket clients and finishes closing without waiting for them to leave', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-ws-close-'));
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      disableAuth: true,
    });
    const ws = new WebSocket(`ws://127.0.0.1:${server.port}/api/v1/ws`);
    await new Promise<void>((resolve, reject) => {
      ws.once('open', () =>{  resolve(); });
      ws.once('error', reject);
    });
    const disconnected = new Promise<number>((resolve) => {
      ws.once('close', (code) =>{  resolve(code); });
    });
    const core = server.core;

    await server.close();
    server = undefined;

    expect(await disconnected).toBe(1001);
    expect(() => core.accessor.get(IBootstrapService)).toThrow();
  });

  it('releases the instance registration when edge acquisition rejects', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-acquire-failure-'));
    const failure = new Error('edge acquisition failed');
    const rejectionBefore = process.listeners('unhandledRejection');
    const exceptionBefore = process.listeners('uncaughtException');
    spyOn(serverEdgeRuntime, 'acquire').mockRejectedValueOnce(failure);

    const error = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    }).catch((cause: unknown) => cause);

    expect(error).toBe(failure);
    expect(await listLiveServerInstances(home)).toEqual([]);
    expect(process.listeners('unhandledRejection')).toEqual(rejectionBefore);
    expect(process.listeners('uncaughtException')).toEqual(exceptionBefore);
  });

  it.skipIf(process.platform !== 'win32')('preserves a borrowed native runtime after startup rollback', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-borrowed-rollback-'));
    const request = mock(async () => '{}');
    const runtime = { request };
    const failure = new Error('route registration failed');
    setGlobal('__KIMI_CODE_EDGE_NATIVE_LIFECYCLE__', {
      activeNativeHandle: runtime,
      activeIdleTimer: undefined,
      gpuLoaded: false,
    });
    spyOn(apiRoutes, 'registerApiV1Routes').mockImplementationOnce(() => { throw failure; });

    const error = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      env: {
        KIMI_CODE_EDGE_LLM_MODE: 'native',
        KIMI_CODE_MODEL_CATALOG_REFRESH_ON_START: '0',
        KIMI_CODE_MODEL_CATALOG_REFRESH_INTERVAL_MS: '0',
      },
    }).catch((cause: unknown) => cause);

    expect(error).toBe(failure);
    expect(getActiveNativeEdgeRuntime()).toBe(runtime);
    expect(request).not.toHaveBeenCalled();
    expect(await listLiveServerInstances(home)).toEqual([]);
  });

  it('preserves the bootstrap error and rollback errors while releasing the registration', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-bootstrap-failure-'));
    const failure = new Error('bootstrap failed');
    const cleanupFailure = new Error('edge release failed');
    const edgeClose = mock(async () => { throw cleanupFailure; });
    spyOn(serverEdgeRuntime, 'acquire').mockResolvedValueOnce({ close: edgeClose });
    spyOn(agentCore, 'bootstrap').mockImplementationOnce(() => { throw failure; });

    const error = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
    }).catch((cause: unknown) => cause);

    expect(error).toBeInstanceOf(AggregateError);
    expect((error as AggregateError).cause).toBe(failure);
    expect(cleanupFailures(error)).toEqual([failure, cleanupFailure]);
    expect(edgeClose).toHaveBeenCalledTimes(1);
    expect(await listLiveServerInstances(home)).toEqual([]);
  });

  it.each(['features', 'providers', 'routes', 'websockets', 'listen', 'background'] as const)(
    'rolls back every acquired resource after %s startup failure',
    async (stage) => {
      home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-partial-startup-'));
      const failure = new Error(`${stage} startup failed`);
      const edgeClose = mock(async () => {});
      const rejectionBefore = process.listeners('unhandledRejection');
      const exceptionBefore = process.listeners('uncaughtException');
      let core: Scope | undefined;
      let app: RunningServer['app'] | undefined;
      let providerDisposals = 0;
      let wsCloses = 0;
      const reaperClose = spyOn(SessionIdleReaper.prototype, 'close');
      const managedClose = spyOn(ManagedIdleExit.prototype, 'close');
      const schedulerDispose = spyOn(ModelCatalogRefreshScheduler.prototype, 'dispose');
      const conversationDispose = spyOn(ConversationService.prototype, 'dispose');
      const broadcasterClose = spyOn(SessionEventBroadcaster.prototype, 'close');
      spyOn(serverEdgeRuntime, 'acquire').mockResolvedValueOnce({ close: edgeClose });
      interceptBootstrap((scope) => {
        core = scope;
        if (stage === 'features') {
          spyOn(scope.accessor.get(IFeatureManager), 'provideUnit').mockImplementationOnce(() => {
            throw failure;
          });
        }
        const environments = scope.accessor.get(IEnvironmentService);
        const addProvider = environments.addProvider.bind(environments);
        spyOn(environments, 'addProvider').mockImplementation(async (factory) => {
          if (stage === 'providers') throw failure;
          const provider = await addProvider(factory);
          const dispose = provider.dispose.bind(provider);
          spyOn(provider, 'dispose').mockImplementation(async () => {
            providerDisposals += 1;
            await dispose();
          });
          return provider;
        });
      });
      const registerRoutes = apiRoutes.registerApiV1Routes;
      spyOn(apiRoutes, 'registerApiV1Routes').mockImplementation(async (...args) => {
        app = args[0] as RunningServer['app'];
        if (stage === 'routes') throw failure;
        if (stage === 'listen') {
          spyOn(app, 'listen').mockImplementationOnce(async () => { throw failure; });
        }
        await registerRoutes(...args);
      });
      const registerWs = sessionTransport.registerWsV1;
      spyOn(sessionTransport, 'registerWsV1').mockImplementation((...args) => {
        const wss = registerWs(...args);
        const close = wss.close.bind(wss);
        spyOn(wss, 'close').mockImplementation((callback) => {
          wsCloses += 1;
          close(callback);
        });
        return wss;
      });
      if (stage === 'websockets') {
        spyOn(superagentTransport, 'registerWsSuperagent').mockImplementationOnce(() => {
          throw failure;
        });
      }
      if (stage === 'background') {
        spyOn(SessionIdleReaper.prototype, 'start').mockImplementationOnce(() => {
          throw failure;
        });
      }
      class StartupFailureFeature {
        readonly id = 'startup-failure';
      }

      const error = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        managedBy: 'test',
        features: [StartupFailureFeature],
      }).catch((cause: unknown) => cause);

      expect(error).toBe(failure);
      expect(core).toBeDefined();
      expect(() => core!.accessor.get(IBootstrapService)).toThrow();
      expect(app?.server.listening ?? false).toBe(false);
      expect(edgeClose).toHaveBeenCalledTimes(1);
      expect(await listLiveServerInstances(home)).toEqual([]);
      expect(process.listeners('unhandledRejection')).toEqual(rejectionBefore);
      expect(process.listeners('uncaughtException')).toEqual(exceptionBefore);
      if (stage !== 'features') {
        expect(reaperClose).toHaveBeenCalledTimes(1);
        expect(managedClose).toHaveBeenCalledTimes(1);
        expect(schedulerDispose).toHaveBeenCalledTimes(1);
        expect(conversationDispose).toHaveBeenCalledTimes(1);
        expect(broadcasterClose).toHaveBeenCalledTimes(1);
      }
      if (stage !== 'features' && stage !== 'providers') expect(providerDisposals).toBe(1);
      if (stage === 'websockets' || stage === 'listen' || stage === 'background') {
        expect(wsCloses).toBe(1);
      }
    },
  );

  it.each(['rpc', 'remote', 'worktrees', 'http', 'broadcaster', 'sessions', 'mirror', 'mcp', 'providers', 'scope', 'retirements', 'edge', 'registration', 'multiple'] as const)(
    'continues cleanup and preserves a %s shutdown failure',
    async (stage) => {
      home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-close-failure-'));
      const failure = new Error(`${stage} shutdown failed`);
      const httpFailure = stage === 'multiple' ? new Error('HTTP shutdown failed') : failure;
      const edgeFailure = stage === 'multiple' ? new Error('edge shutdown failed') : failure;
      const rejectionBefore = process.listeners('unhandledRejection');
      const exceptionBefore = process.listeners('uncaughtException');
      const events: string[] = [];
      const edgeClose = mock(async () => {
        events.push('edge');
        if (stage === 'edge' || stage === 'multiple') throw edgeFailure;
      });
      spyOn(serverEdgeRuntime, 'acquire').mockResolvedValueOnce({ close: edgeClose });
      const createRegistry = instanceRegistry.createInstanceRegistry;
      spyOn(instanceRegistry, 'createInstanceRegistry').mockImplementation((options) => {
        const registry = createRegistry(options);
        const register = registry.register.bind(registry);
        spyOn(registry, 'register').mockImplementation(async (info) => {
          const registration = await register(info);
          const release = registration.release.bind(registration);
          spyOn(registration, 'release').mockImplementation(async () => {
            events.push('registration');
            await release();
            if (stage === 'registration') throw failure;
          });
          return registration;
        });
        return registry;
      });
      const createRemote = remoteControl.createRemoteControlManager;
      spyOn(remoteControl, 'createRemoteControlManager').mockImplementation((options) => {
        const remote = createRemote(options);
        const close = remote.close.bind(remote);
        spyOn(remote, 'close').mockImplementation(async () => {
          events.push('remote');
          await close();
          if (stage === 'remote') throw failure;
        });
        return remote;
      });
      const rpcClose = mock(async () => { throw failure; });
      if (stage === 'rpc') {
        spyOn(rpcTransport, 'startUnixRpcServer').mockResolvedValueOnce({ close: rpcClose });
      }
      let providerDisposals = 0;
      interceptBootstrap((core) => {
        const environments = core.accessor.get(IEnvironmentService);
        const addProvider = environments.addProvider.bind(environments);
        spyOn(environments, 'addProvider').mockImplementation(async (factory) => {
          const provider = await addProvider(factory);
          const dispose = provider.dispose.bind(provider);
          spyOn(provider, 'dispose').mockImplementation(async () => {
            events.push('providers');
            providerDisposals += 1;
            await dispose();
            if (stage === 'providers') throw failure;
          });
          return provider;
        });
      });
      const reaperClose = spyOn(SessionIdleReaper.prototype, 'close');
      const managedClose = spyOn(ManagedIdleExit.prototype, 'close');
      const schedulerDispose = spyOn(ModelCatalogRefreshScheduler.prototype, 'dispose');
      const conversationDispose = spyOn(ConversationService.prototype, 'dispose');
      const worktreeClose = SessionWorktreeService.prototype.close;
      spyOn(SessionWorktreeService.prototype, 'close').mockImplementation(async function (this: SessionWorktreeService) {
        events.push('worktrees');
        await worktreeClose.call(this);
        if (stage === 'worktrees' || stage === 'multiple') throw failure;
      });
      const broadcastClose = SessionEventBroadcaster.prototype.close;
      const broadcasterClose = spyOn(SessionEventBroadcaster.prototype, 'close').mockImplementation(async function (this: SessionEventBroadcaster) {
        events.push('broadcaster');
        await broadcastClose.call(this);
        if (stage === 'broadcaster') throw failure;
      });
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        managedBy: 'test',
        socketPath: stage === 'rpc' ? join(home, 'rpc.sock') : undefined,
      });
      const running = server;
      const closedSessions: string[] = [];
      if (stage === 'sessions') {
        const sessions = running.core.accessor.get(ISessionManager);
        const first = await sessions.create({ workDir: home });
        await sessions.create({ workDir: home });
        const close = sessions.close.bind(sessions);
        spyOn(sessions, 'close').mockImplementation(async (sessionId) => {
          await close(sessionId);
          closedSessions.push(sessionId);
          events.push('sessions');
          if (sessionId === first.id) throw failure;
        });
      }
      const mirror = running.core.accessor.get(ISessionIndexMirror);
      const mirrorDrain = mirror.drain.bind(mirror);
      const drainedMirror = spyOn(mirror, 'drain').mockImplementation(async () => {
        await mirrorDrain();
        if (stage === 'mirror') throw failure;
      });
      const mcp = running.core.accessor.get(IMcpOAuthService);
      const shutdown = mcp.shutdown.bind(mcp);
      const mcpShutdown = spyOn(mcp, 'shutdown').mockImplementation(async () => {
        await shutdown();
        if (stage === 'mcp') throw failure;
      });
      const disposeCore = running.core.dispose.bind(running.core);
      const scopeDispose = spyOn(running.core, 'dispose').mockImplementation(() => {
        events.push('scope');
        disposeCore();
        if (stage === 'scope') throw failure;
      });
      const disposeAsync = spyOn(running.core.instantiation, 'disposeAsync');
      const logStore = running.core.accessor.get(IAppendLogStore);
      const retire = logStore.drainRetirements.bind(logStore);
      const retirements = spyOn(logStore, 'drainRetirements').mockImplementation(async () => {
        await retire();
        if (stage === 'retirements') throw failure;
      });
      if (stage === 'http' || stage === 'multiple') {
        spyOn(running.app, 'close').mockImplementationOnce(() => { throw httpFailure; });
      }

      const closing = running.close();
      const repeated = running.close();
      server = undefined;
      const error = await closing.catch((cause: unknown) => cause);

      expect(repeated).toBe(closing);
      expect(running.close()).toBe(closing);
      expect(cleanupFailures(error)).toContain(failure);
      expect(new Set(cleanupFailures(error))).toEqual(
        new Set(stage === 'multiple' ? [failure, httpFailure, edgeFailure] : [failure]),
      );
      expect(running.app.server.listening).toBe(false);
      expect(() => running.core.accessor.get(IBootstrapService)).toThrow();
      expect(scopeDispose).toHaveBeenCalledTimes(1);
      expect(disposeAsync).toHaveBeenCalled();
      expect(drainedMirror).toHaveBeenCalled();
      expect(mcpShutdown).toHaveBeenCalled();
      expect(retirements).toHaveBeenCalled();
      expect(reaperClose).toHaveBeenCalledTimes(1);
      expect(managedClose).toHaveBeenCalledTimes(1);
      expect(schedulerDispose).toHaveBeenCalledTimes(1);
      expect(conversationDispose).toHaveBeenCalledTimes(1);
      expect(broadcasterClose).toHaveBeenCalledTimes(1);
      expect(providerDisposals).toBe(1);
      expect(edgeClose).toHaveBeenCalledTimes(1);
      if (stage === 'sessions') {
        expect(new Set(closedSessions).size).toBe(2);
        expect(events.lastIndexOf('sessions')).toBeLessThan(events.indexOf('providers'));
      }
      expect(events.indexOf('providers')).toBeLessThan(events.indexOf('scope'));
      expect(events.indexOf('scope')).toBeLessThan(events.indexOf('edge'));
      if (stage !== 'rpc') {
        expect(events.indexOf('edge')).toBeLessThan(events.indexOf('registration'));
      }
      expect(await listLiveServerInstances(home)).toEqual([]);
      expect(process.listeners('unhandledRejection')).toEqual(rejectionBefore);
      expect(process.listeners('uncaughtException')).toEqual(exceptionBefore);
      if (stage === 'rpc') expect(rpcClose).toHaveBeenCalledTimes(1);
    },
  );

  it.each(['registration', 'rpc'] as const)(
    'waits for in-flight %s startup before completing a requested shutdown',
    async (stage) => {
      home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-start-close-'));
      const rejectionBefore = process.listeners('unhandledRejection');
      const exceptionBefore = process.listeners('uncaughtException');
      const edgeClose = mock(async () => {});
      const rpcClose = mock(async () => {});
      const reaperStart = spyOn(SessionIdleReaper.prototype, 'start');
      const managedStart = spyOn(ManagedIdleExit.prototype, 'start');
      const catalogStart = spyOn(ModelCatalogRefreshScheduler.prototype, 'start');
      let requestClose: (() => void) | undefined;
      spyOn(serverEdgeRuntime, 'acquire').mockResolvedValueOnce({ close: edgeClose });
      const registerRoutes = apiRoutes.registerApiV1Routes;
      spyOn(apiRoutes, 'registerApiV1Routes').mockImplementation(async (...args) => {
        requestClose = args[2].onShutdown;
        await registerRoutes(...args);
      });
      const closeDuringStartup = async (): Promise<void> => {
        expect(requestClose).toBeDefined();
        requestClose!();
        await new Promise<void>((resolve) => { setImmediate(resolve); });
      };
      if (stage === 'rpc') {
        spyOn(rpcTransport, 'startUnixRpcServer').mockImplementationOnce(async () => {
          await closeDuringStartup();
          return { close: rpcClose };
        });
      } else {
        const createRegistry = instanceRegistry.createInstanceRegistry;
        spyOn(instanceRegistry, 'createInstanceRegistry').mockImplementation((options) => {
          const registry = createRegistry(options);
          const register = registry.register.bind(registry);
          spyOn(registry, 'register').mockImplementation(async (info) => {
            const registration = await register(info);
            const update = registration.update.bind(registration);
            spyOn(registration, 'update').mockImplementation(async (patch) => {
              await closeDuringStartup();
              await update(patch);
            });
            return registration;
          });
          return registry;
        });
      }

      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port: 0,
        homeDir: home,
        logLevel: 'silent',
        managedBy: 'test',
        socketPath: stage === 'rpc' ? join(home, 'rpc.sock') : undefined,
      });
      const running = server;
      const closing = running.close();
      server = undefined;
      await closing;

      expect(running.close()).toBe(closing);
      expect(running.app.server.listening).toBe(false);
      expect(() => running.core.accessor.get(IBootstrapService)).toThrow();
      expect(reaperStart).not.toHaveBeenCalled();
      expect(managedStart).not.toHaveBeenCalled();
      expect(catalogStart).not.toHaveBeenCalled();
      expect(edgeClose).toHaveBeenCalledTimes(1);
      if (stage === 'rpc') expect(rpcClose).toHaveBeenCalledTimes(1);
      expect(await listLiveServerInstances(home)).toEqual([]);
      expect(process.listeners('unhandledRejection')).toEqual(rejectionBefore);
      expect(process.listeners('uncaughtException')).toEqual(exceptionBefore);
    },
  );

  it('completes server cleanup when owned telemetry shutdown fails', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-telemetry-failure-'));
    const storage = new InMemoryStorageService();
    const write = storage.write.bind(storage);
    const failure = new Error('telemetry storage unavailable');
    spyOn(storage, 'write').mockImplementation(async (scope, key, data, options) => {
      if (scope === 'telemetry') throw failure;
      await write(scope, key, data, options);
    });
    const auth = {
      _serviceBrand: undefined,
      getCachedAccessToken: async () => {
        throw new Error('telemetry auth unavailable');
      },
    } as unknown as IOAuthToolkit;

    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logLevel: 'silent',
      telemetry: true,
      env: { ...process.env, KIMI_DISABLE_TELEMETRY: '0' },
      seeds: [
        [IFileSystemStorageService, storage],
        [IOAuthToolkit, auth],
      ],
    });
    const core = server.core;
    core.accessor.get(ITelemetryService).track2('session_ended', { reason: 'exit' });

    const closing = server.close();
    server = undefined;
    const error = await closing.catch((cause: unknown) => cause);

    expect(cleanupFailures(error)).toContain(failure);
    expect(() => core.accessor.get(IBootstrapService)).toThrow();
    expect(await listLiveServerInstances(home)).toEqual([]);
  });

  it('logs process-level exceptions without exiting and removes the handlers on close', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-'));
    const lines: string[] = [];
    const stream = new Writable({
      write(chunk, _encoding, callback) {
        lines.push(String(chunk));
        callback();
      },
    });
    const rejectionBefore = process.listeners('unhandledRejection');
    const exceptionBefore = process.listeners('uncaughtException');
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home,
      logger: pino({ level: 'error' }, stream),
    });

    expect(process.listenerCount('unhandledRejection')).toBe(rejectionBefore.length + 1);
    expect(process.listenerCount('uncaughtException')).toBe(exceptionBefore.length + 1);

    const onUncaughtException = process
      .listeners('uncaughtException')
      .find((listener) => !exceptionBefore.includes(listener)) as
      | ((error: Error) => void)
      | undefined;
    const onUnhandledRejection = process
      .listeners('unhandledRejection')
      .find((listener) => !rejectionBefore.includes(listener)) as
      | ((reason: unknown) => void)
      | undefined;
    expect(onUncaughtException).toBeDefined();
    expect(onUnhandledRejection).toBeDefined();

    onUncaughtException?.(new Error('synthetic uncaught'));
    onUnhandledRejection?.(new Error('synthetic rejection'));

    const output = lines.join('');
    expect(output).toContain('"msg":"uncaughtException"');
    expect(output).toContain('"msg":"unhandledRejection"');

    const healthz = await fetch(`http://127.0.0.1:${server.port}/api/v1/healthz`);
    expect(healthz.status).toBe(200);

    await server.close();
    server = undefined;

    expect(process.listenerCount('unhandledRejection')).toBe(rejectionBefore.length);
    expect(process.listenerCount('uncaughtException')).toBe(exceptionBefore.length);
  });

  it('does not leave process handlers installed when startup fails', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-'));
    const emptyAssets = await mkdtemp(join(tmpdir(), 'kimi-server-v2-assets-'));
    const rejectionBefore = process.listenerCount('unhandledRejection');
    const exceptionBefore = process.listenerCount('uncaughtException');
    try {
      await expect(
        startServer({
          hostIdentity: TEST_HOST_IDENTITY,
          host: '127.0.0.1',
          port: 0,
          homeDir: home,
          logLevel: 'silent',
          webAssetsDir: emptyAssets,
        }),
      ).rejects.toThrow('web assets');
      expect(process.listenerCount('unhandledRejection')).toBe(rejectionBefore);
      expect(process.listenerCount('uncaughtException')).toBe(exceptionBefore);
    } finally {
      await rm(emptyAssets, { recursive: true, force: true });
    }
  });
});

describe('server edge runtime ownership', () => {
  it.each(['off', 'none', 'disabled'])('does not probe native or sidecar runtimes when edge mode is %s', async (mode) => {
    const current = mock(() => undefined);
    const activate = mock(async () => ({ builtInNativeActive: false, attachedSidecar: false }));
    const stop = mock(async () => {});
    const manager = createServerEdgeRuntimeManager({ current, activate, stop });
    const lease = await manager.acquire({ KIMI_CODE_EDGE_LLM_MODE: mode });
    await lease.close();
    expect(current).not.toHaveBeenCalled();
    expect(activate).not.toHaveBeenCalled();
    expect(stop).not.toHaveBeenCalled();
  });

  it.each(['0', 'false', 'no'])('does not probe runtimes when edge is explicitly disabled with %s', async (enabled) => {
    const activate = mock(async () => ({ builtInNativeActive: false, attachedSidecar: false }));
    const stop = mock(async () => {});
    const manager = createServerEdgeRuntimeManager({ current: () => undefined, activate, stop });
    const lease = await manager.acquire({ KIMI_CODE_EDGE_LLM_ENABLED: enabled });
    await lease.close();
    expect(activate).not.toHaveBeenCalled();
    expect(stop).not.toHaveBeenCalled();
  });

  it('keeps a borrowed native runtime running after every server lease closes', async () => {
    const runtime = { request: mock(async () => '{}') };
    const stop = mock(async () => {});
    const manager = createServerEdgeRuntimeManager({
      current: () => runtime,
      activate: async () => ({ builtInNativeActive: true, attachedSidecar: false }),
      stop,
    });
    const first = await manager.acquire({});
    const second = await manager.acquire({});
    await first.close();
    await second.close();
    await second.close();
    expect(stop).not.toHaveBeenCalled();
    expect(runtime.request).not.toHaveBeenCalled();
  });

  it('stops an owned runtime once after its last lease and serializes restart with shutdown', async () => {
    const runtime = { request: mock(async () => '{}') };
    let active: ReturnType<typeof getActiveNativeEdgeRuntime>;
    let releaseStop!: () => void;
    const stopped = new Promise<void>((resolve) => { releaseStop = resolve; });
    const activate = mock(async () => {
      active = runtime;
      return { builtInNativeActive: true, attachedSidecar: false };
    });
    const stop = mock(async () => {
      await stopped;
      active = undefined;
    });
    const manager = createServerEdgeRuntimeManager({ current: () => active, activate, stop });
    const first = await manager.acquire({});
    const second = await manager.acquire({});
    await first.close();
    expect(stop).not.toHaveBeenCalled();
    const closing = second.close();
    expect(second.close()).toBe(closing);
    const next = manager.acquire({});
    try {
      await waitForAssertion(() => { expect(stop).toHaveBeenCalledTimes(1); });
      expect(activate).toHaveBeenCalledTimes(2);
    } finally {
      releaseStop();
    }
    await closing;
    const restarted = await next;
    expect(activate).toHaveBeenCalledTimes(3);
    await restarted.close();
    expect(stop).toHaveBeenCalledTimes(2);
  });

  it('allows a later activation after the previous activation rejects', async () => {
    let fail = true;
    const activate = mock(async () => {
      if (fail) {
        fail = false;
        throw new Error('edge activation failed');
      }
      return { builtInNativeActive: false, attachedSidecar: false };
    });
    const stop = mock(async () => {});
    const manager = createServerEdgeRuntimeManager({ current: () => undefined, activate, stop });
    await expect(manager.acquire({})).rejects.toThrow('edge activation failed');
    await (await manager.acquire({})).close();
    expect(activate).toHaveBeenCalledTimes(2);
    expect(stop).not.toHaveBeenCalled();
  });
});

function interceptBootstrap(onBoot: (core: Scope) => void): void {
  const bootstrap = agentCore.bootstrap;
  spyOn(agentCore, 'bootstrap').mockImplementation((...args) => {
    const result = bootstrap(...args);
    onBoot(result.app);
    return result;
  });
}

function cleanupFailures(error: unknown): unknown[] {
  return error instanceof AggregateError ? error.errors.flatMap(cleanupFailures) : [error];
}

function silentLogger() {
  return pino({ level: 'silent' });
}

function addrInUse(): NodeJS.ErrnoException {
  const err = new Error('listen EADDRINUSE') as NodeJS.ErrnoException;
  err.code = 'EADDRINUSE';
  return err;
}

function listenOnPort(host: string, port: number): Promise<Server> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', reject);
    server.listen({ host, port }, () =>{  resolve(server); });
  });
}

function closeNetServer(server: Server): Promise<void> {
  return new Promise((resolve) => server.close(() =>{  resolve(); }));
}

async function allocateAdjacentFreePair(
  host = '127.0.0.1',
): Promise<{ port: number; next: number }> {
  for (let i = 0; i < 30; i++) {
    const a = await listenOnPort(host, 0);
    const address = a.address();
    const port = typeof address === 'object' && address !== null ? address.port : 0;
    await closeNetServer(a);
    if (port <= 0 || port >= 65535) continue;
    const probe = await listenOnPort(host, port + 1).catch(() => null);
    if (probe === null) continue;
    await closeNetServer(probe);
    return { port, next: port + 1 };
  }
  throw new Error('could not allocate an adjacent free port pair');
}

describe('listenWithPortRetry', () => {
  it('returns the requested port when the first listen succeeds', async () => {
    const attempts: number[] = [];
    const result = await listenWithPortRetry({
      listen: async (_host, port) => {
        attempts.push(port);
        return `http://127.0.0.1:${String(port)}`;
      },
      host: '127.0.0.1',
      port: 5000,
      logger: silentLogger(),
    });

    expect(result.port).toBe(5000);
    expect(attempts).toEqual([5000]);
  });

  it('retries with port+1 on EADDRINUSE until a bind succeeds', async () => {
    const attempts: number[] = [];
    const result = await listenWithPortRetry({
      listen: async (_host, port) => {
        attempts.push(port);
        if (port < 5002) throw addrInUse();
        return `http://127.0.0.1:${String(port)}`;
      },
      host: '127.0.0.1',
      port: 5000,
      logger: silentLogger(),
    });

    expect(result.port).toBe(5002);
    expect(result.address).toBe('http://127.0.0.1:5002');
    expect(attempts).toEqual([5000, 5001, 5002]);
  });

  it('does not retry on non-EADDRINUSE errors', async () => {
    const attempts: number[] = [];
    const boom = Object.assign(new Error('listen EACCES'), { code: 'EACCES' });
    await expect(
      listenWithPortRetry({
        listen: async (_host, port) => {
          attempts.push(port);
          throw boom;
        },
        host: '127.0.0.1',
        port: 5000,
        logger: silentLogger(),
      }),
    ).rejects.toBe(boom);
    expect(attempts).toEqual([5000]);
  });

  it('throws after exhausting maxRetries', async () => {
    const attempts: number[] = [];
    await expect(
      listenWithPortRetry({
        listen: async (_host, port) => {
          attempts.push(port);
          throw addrInUse();
        },
        host: '127.0.0.1',
        port: 5000,
        logger: silentLogger(),
        maxRetries: 3,
      }),
    ).rejects.toMatchObject({ code: 'EADDRINUSE' });
    expect(attempts).toEqual([5000, 5001, 5002, 5003]);
  });

  it('does not walk ports when the requested port is 0 (ephemeral)', async () => {
    const attempts: number[] = [];
    const result = await listenWithPortRetry({
      listen: async (_host, port) => {
        attempts.push(port);
        return 'http://127.0.0.1:54321';
      },
      host: '127.0.0.1',
      port: 0,
      logger: silentLogger(),
    });

    expect(result.port).toBe(0);
    expect(attempts).toEqual([0]);
  });
});

describe('server-v2 boot — port retry', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;

  afterEach(async () => {
    if (server !== undefined) {
      await server.close();
      server = undefined;
    }
    if (home !== undefined) {
      await removeTempHome(home);
      home = undefined;
    }
  });

  it('retries on port+1 and advertises the bound port in the instance registry', async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-port-retry-'));
    const { port, next } = await allocateAdjacentFreePair();
    const occupant = await listenOnPort('127.0.0.1', port);
    try {
      server = await startServer({
        hostIdentity: TEST_HOST_IDENTITY,
        host: '127.0.0.1',
        port,
        homeDir: home,
        logLevel: 'silent',
      });

      expect(server.port).toBeGreaterThanOrEqual(next);
      const [instance] = await listLiveServerInstances(home);
      expect(instance?.port).toBe(server.port);
    } finally {
      await closeNetServer(occupant);
    }
  });
});
