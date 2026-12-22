import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, mock } from 'bun:test';
import { execFileSync, spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { startHttpFixture, zipArchive } from '@moonshot-ai/testkit/fixtures';
import { say, startFakeModel } from '@moonshot-ai/testkit/model';
import { WebSocket } from 'ws';

import { type RunningServer, startServer } from '../src/start';
import { authHeaders, bearerToken } from './helpers/auth';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';
import { setEnv, setGlobal, restoreEnvs, restoreGlobals } from './helpers/stubs';
import { removeTempHome } from './helpers/tempHome';
import { waitForAssertion } from './helpers/waitFor';

interface Envelope<T> {
  code: number;
  msg: string;
  data: T;
  request_id: string;
}

const CATALOG_URL = 'http://marketplace.test/marketplace.json';

const CATALOG = {
  version: '1',
  plugins: [
    {
      id: 'demo-plugin',
      tier: 'official',
      displayName: 'Demo Plugin',
      version: 'v2.0.0',
      source: 'https://cdn.example.test/demo.zip',
    },
    {
      id: 'third-party-plugin',
      displayName: 'Third Party',
      source: 'https://github.com/example/third',
    },
    {
      id: 'relative-plugin',
      displayName: 'Relative',
      source: './plugins/relative.zip',
    },
    {
      id: 'alias-plugin',
      displayName: 'Alias',
      source: '   ',
      url: './plugins/alias.zip',
    },
    {
      id: 'blank-tier-plugin',
      displayName: 'Blank Tier',
      tier: '  ',
      source: 'https://example.test/bt.zip',
    },
    {
      id: 'gh-plugin',
      displayName: 'GH Plugin',
      version: 2,
      source: 'https://github.com/example/gh/releases/tag/v2.0.0',
    },
    {
      id: 'kimi-browser-extension',
      displayName: 'Kimi Browser Extension',
      source: 'https://cdn.example.test/kimi-browser-extension.zip',
    },
    {
      id: 'kimi-cu',
      displayName: 'Kimi Computer Use',
      source: 'https://cdn.example.test/kimi-cu.zip',
      platforms: ['darwin', 'linux'],
    },
    {
      id: 'kimi-cu-win',
      displayName: 'Kimi Computer Use for Windows',
      source: 'https://cdn.example.test/kimi-cu-win.zip',
      platforms: ['win32'],
    },
    {
      id: '  meta-alias-plugin  ',
      name: 'Meta Alias',
      shortDescription: 'Aliased metadata',
      websiteURL: 'https://example.test/meta',
      keywords: ['web', 3, '  ', 'tools'],
      source: 'https://example.test/meta.zip',
    },
  ],
};

describe('server-v2 /api/v1 plugins', () => {
  let server: RunningServer | undefined;
  let home: string | undefined;
  let base: string;
  let custom = false;
  const createdDirs: string[] = [];

  beforeAll(async () => {
    home = await mkdtemp(join(tmpdir(), 'kimi-server-v2-plugins-'));
    await bootDefault();
  });

  async function bootDefault(): Promise<void> {
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home!,
      logLevel: 'silent',
      pluginMarketplaceUrl: CATALOG_URL,
    });
    base = `http://127.0.0.1:${server.port}`;
    custom = false;
  }

  beforeEach(async () => {
    const realFetch = globalThis.fetch;
    setGlobal(
      'fetch',
      mock(async (url: string | URL, init?: RequestInit) => {
        if (url === CATALOG_URL) {
          return new Response(JSON.stringify(CATALOG), { status: 200 });
        }
        if (url === 'https://github.com/example/third/releases/latest') {
          return new Response(null, {
            status: 302,
            headers: { location: 'https://github.com/example/third/releases/tag/v3.1.0' },
          });
        }
        if (typeof url === 'string' && url.includes('/releases/latest')) {
          return new Response(null, { status: 404 });
        }
        return realFetch(url as never, init);
      }),
    );
  });

  afterEach(async () => {
    restoreGlobals();
    restoreEnvs();
    if (custom) {
      await server?.close();
      server = undefined;
      await bootDefault();
    }
    for (const dir of createdDirs.splice(0)) {
      await rm(dir, { recursive: true, force: true });
    }
  });

  afterAll(async () => {
    if (server !== undefined) {
      await server.close();
      server = undefined;
    }
    if (home !== undefined) {
      await removeTempHome(home);
      home = undefined;
    }
  });

  async function call<T>(
    method: 'GET' | 'POST',
    path: string,
    body?: unknown,
  ): Promise<{ status: number; body: Envelope<T> }> {
    const res = await fetch(`${base}${path}`, {
      method,
      headers: authHeaders(server as RunningServer, { 'content-type': 'application/json' }),
      body: method === 'POST' ? JSON.stringify(body ?? {}) : undefined,
    } as never);
    return { status: res.status, body: (await res.json()) as Envelope<T> };
  }

  async function makePluginDir(id: string, version: string): Promise<string> {
    const dir = await mkdtemp(join(tmpdir(), `kimi-test-plugin-${id}-`));
    createdDirs.push(dir);
    await writeFile(
      join(dir, 'kimi.plugin.json'),
      JSON.stringify({ name: id, version, description: 'test plugin' }),
    );
    return dir;
  }

  it('installs, lists, disables, enables, and removes a plugin', async () => {
    const empty = await call<{ plugins: unknown[] }>('GET', '/api/v1/plugins');
    expect(empty.body.data.plugins).toEqual([]);

    const source = await makePluginDir('demo-plugin', '1.0.0');
    const installed = await call<{ id: string; version: string; enabled: boolean }>(
      'POST',
      '/api/v1/plugins',
      { source },
    );
    expect(installed.body.code).toBe(0);
    expect(installed.body.data).toMatchObject({
      id: 'demo-plugin',
      version: '1.0.0',
      enabled: true,
    });

    const info = await call<{ skills: unknown[]; mcpServers: unknown[]; installedAt: string }>(
      'GET',
      '/api/v1/plugins/demo-plugin?locale=en-US',
    );
    expect(info.body.code).toBe(0);
    expect(info.body.data.skills).toEqual([]);
    expect(info.body.data.mcpServers).toEqual([]);
    expect(typeof info.body.data.installedAt).toBe('string');

    const preview = await call<null>('POST', '/api/v1/plugins/preview', {
      marketplaceId: 'demo-plugin',
      expectedVersion: 'stale-version',
    });
    expect(preview.body.code).toBe(40934);
    expect(preview.body.msg).toContain('version');

    const list = await call<{ plugins: { id: string; enabled: boolean }[] }>(
      'GET',
      '/api/v1/plugins',
    );
    expect(list.body.data.plugins.map((p) => [p.id, p.enabled])).toEqual([['demo-plugin', true]]);

    const disabled = await call<{ ok: true }>('POST', '/api/v1/plugins/demo-plugin:disable');
    expect(disabled.body.code).toBe(0);
    const afterDisable = await call<{ plugins: { enabled: boolean }[] }>('GET', '/api/v1/plugins');
    expect(afterDisable.body.data.plugins[0]?.enabled).toBe(false);

    const enabled = await call<{ ok: true }>('POST', '/api/v1/plugins/demo-plugin:enable');
    expect(enabled.body.code).toBe(0);

    const removed = await call<{ ok: true }>('POST', '/api/v1/plugins/demo-plugin:remove');
    expect(removed.body.code).toBe(0);
    const afterRemove = await call<{ plugins: unknown[] }>('GET', '/api/v1/plugins');
    expect(afterRemove.body.data.plugins).toEqual([]);
  });

  it('rejects bare ids, bogus actions, and unknown plugins', async () => {
    const bare = await call('POST', '/api/v1/plugins/demo-plugin');
    expect(bare.body.code).toBe(40001);
    const bogus = await call('POST', '/api/v1/plugins/demo-plugin:explode');
    expect(bogus.body.code).toBe(40001);
    const unknown = await call('POST', '/api/v1/plugins/nope:remove');
    expect(unknown.body.code).toBe(40419);
    const badSource = await call('POST', '/api/v1/plugins', { source: '' });
    expect(badSource.body.code).toBe(40001);
  });

  it('fans out event.plugin.changed over WS on install and remove', async () => {
    const ws = new WebSocket(`${base.replace('http', 'ws')}/api/v1/ws`, [
      `kimi-code.bearer.${bearerToken(server!)}`,
    ]);
    const types: string[] = [];
    try {
      await new Promise<void>((resolve, reject) => {
        ws.once('open', () => {
          resolve();
        });
        ws.once('error', reject);
      });
      ws.on('message', (data: Buffer) => {
        const frame = JSON.parse(data.toString('utf8')) as { type?: string };
        if (frame.type !== undefined) types.push(frame.type);
      });

      const source = await makePluginDir('demo-plugin', '1.0.0');
      await call('POST', '/api/v1/plugins', { source });
      await waitForAssertion(() => {
        expect(types).toContain('event.plugin.changed');
      });

      await call('POST', '/api/v1/plugins/demo-plugin:remove');
      await waitForAssertion(() => {
        expect(types.filter((t) => t === 'event.plugin.changed').length).toBeGreaterThanOrEqual(2);
      });
    } finally {
      ws.close();
    }
  });

  it('maps client-fixable install input errors to 4xx, never 50001', async () => {
    const relative = await call('POST', '/api/v1/plugins', { source: 'relative/dir' });
    expect(relative.body.code).toBe(40001);
    const missing = await call('POST', '/api/v1/plugins', {
      source: join(home!, 'no-such-plugin-dir'),
    });
    expect(missing.body.code).toBe(40409);
    const noManifest = await mkdtemp(join(tmpdir(), 'kimi-no-manifest-'));
    createdDirs.push(noManifest);
    const unloadable = await call('POST', '/api/v1/plugins', { source: noManifest });
    expect(unloadable.body.code).toBe(40001);
  });

  it('caches the catalog availability for later install checks', async () => {
    const { body } = await call<{ entries: { id: string }[] }>(
      'GET',
      '/api/v1/plugins/marketplace',
    );
    expect(body.code).toBe(0);

    const cachePath = join(home!, 'plugins', 'availability.json');
    const cache = JSON.parse(await readFile(cachePath, 'utf8')) as {
      version: number;
      sources: Record<string, Record<string, unknown>>;
    };
    expect(cache.version).toBe(1);
    const sources = Object.values(cache.sources);
    expect(sources).toHaveLength(1);
    const cached = Object.keys(sources[0]!);
    expect(cached).toContain('demo-plugin');
    expect(cached).toContain('kimi-browser-extension');
    const listed = new Set(body.data.entries.map((entry) => entry.id));
    expect(listed).toContain('demo-plugin');
  });

  it('serves the marketplace catalog merged with live install state', async () => {
    const before = await call<{
      entries: {
        id: string;
        tier: string;
        displayName: string;
        source: string;
        version?: string;
        capabilityId?: string;
        description?: string;
        homepage?: string;
        keywords?: string[];
        installed?: { version?: string };
      }[];
    }>('GET', '/api/v1/plugins/marketplace');
    expect(before.body.code).toBe(0);
    const cuId = process.platform === 'win32' ? 'kimi-cu-win' : 'kimi-cu';
    expect(before.body.data.entries.map((e) => [e.id, e.tier])).toEqual([
      ['demo-plugin', 'official'],
      ['third-party-plugin', 'third-party'],
      ['relative-plugin', 'third-party'],
      ['alias-plugin', 'third-party'],
      ['blank-tier-plugin', 'third-party'],
      ['gh-plugin', 'third-party'],
      ['kimi-browser-extension', 'third-party'],
      [cuId, 'third-party'],
      ['meta-alias-plugin', 'third-party'],
    ]);
    expect(before.body.data.entries[0]?.installed).toBeUndefined();
    const relative = before.body.data.entries.find((e) => e.id === 'relative-plugin');
    expect(relative?.source).toBe('http://marketplace.test/plugins/relative.zip');
    const alias = before.body.data.entries.find((e) => e.id === 'alias-plugin');
    expect(alias?.source).toBe('http://marketplace.test/plugins/alias.zip');
    expect(before.body.data.entries.find((e) => e.id === 'gh-plugin')?.version).toBe('2.0.0');
    expect(
      before.body.data.entries.find((e) => e.id === 'third-party-plugin')?.version,
    ).toBeUndefined();
    expect(
      before.body.data.entries.find((e) => e.id === 'kimi-browser-extension')?.capabilityId,
    ).toBeUndefined();
    expect(before.body.data.entries.some((e) => e.source.startsWith('capability:'))).toBe(false);
    const meta = before.body.data.entries.find((e) => e.id === 'meta-alias-plugin');
    expect(meta?.displayName).toBe('Meta Alias');
    expect(meta?.description).toBe('Aliased metadata');
    expect(meta?.homepage).toBe('https://example.test/meta');
    expect(meta?.keywords).toEqual(['web', 'tools']);

    const source = await makePluginDir('demo-plugin', '1.0.0');
    await call('POST', '/api/v1/plugins', { source });

    const after = await call<{
      entries: {
        id: string;
        installed?: { version?: string; enabled: boolean };
        updateAvailable?: boolean;
      }[];
    }>('GET', '/api/v1/plugins/marketplace');
    const demo = after.body.data.entries.find((e) => e.id === 'demo-plugin');
    expect(demo?.installed).toBeUndefined();
    const installed = await call<{ plugins: { id: string; version?: string }[] }>(
      'GET',
      '/api/v1/plugins',
    );
    expect(installed.body.data.plugins.find((p) => p.id === 'demo-plugin')?.version).toBe('1.0.0');
  });

  it('rejects a catalog whose entry has no usable source', async () => {
    const realFetch = globalThis.fetch;
    setGlobal(
      'fetch',
      mock(async (url: string | URL, init?: RequestInit) => {
        if (url === CATALOG_URL) {
          return new Response(JSON.stringify({ plugins: [{ id: 'bad', source: '   ' }] }), {
            status: 200,
          });
        }
        return realFetch(url as never, init);
      }),
    );
    const { body } = await call('GET', '/api/v1/plugins/marketplace');
    expect(body.code).toBe(50001);
    expect(body.msg).toContain('unavailable');
  });

  it('rejects a catalog with an unsupported entry type', async () => {
    const realFetch = globalThis.fetch;
    setGlobal(
      'fetch',
      mock(async (url: string | URL, init?: RequestInit) => {
        if (url === CATALOG_URL) {
          return new Response(
            JSON.stringify({
              plugins: [{ id: 'bad', type: 'integration', source: 'https://example.test/x.zip' }],
            }),
            { status: 200 },
          );
        }
        return realFetch(url as never, init);
      }),
    );
    const { body } = await call('GET', '/api/v1/plugins/marketplace');
    expect(body.code).toBe(50001);
    expect(body.msg).toContain('unavailable');
  });

  it('treats the dev marketplace server as the default catalog', async () => {
    await server?.close();
    setEnv('KIMI_CODE_PLUGIN_MARKETPLACE_URL', CATALOG_URL);
    setEnv('KIMI_CODE_PLUGIN_MARKETPLACE_FROM_DEV_SERVER', '1');
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home!,
      logLevel: 'silent',
    });
    base = `http://127.0.0.1:${server.port}`;
    custom = true;

    const { body } = await call<{ entries: { id: string; capabilityId?: string }[] }>(
      'GET',
      '/api/v1/plugins/marketplace',
    );
    expect(body.code).toBe(0);
    expect(body.data.entries.find((e) => e.id === 'kimi-browser-extension')?.capabilityId).toBe(
      'kimi-webbridge',
    );

    const cuSupported =
      process.platform === 'darwin' || (process.platform === 'win32' && process.arch === 'x64');
    const expectedCuId = process.platform === 'win32' ? 'kimi-cu-win' : 'kimi-cu';
    const after0 = await call<{
      entries: { id: string; capabilityId?: string; installed?: { version?: string } }[];
    }>('GET', '/api/v1/plugins/marketplace');
    if (!cuSupported) {
      expect(after0.body.data.entries.find((e) => e.id === expectedCuId)).toBeUndefined();
      return;
    }

    const winSource = await makePluginDir(expectedCuId, '0.5.4');
    await call('POST', '/api/v1/plugins', { source: winSource });
    const after = await call<{
      entries: { id: string; capabilityId?: string; installed?: { version?: string } }[];
    }>('GET', '/api/v1/plugins/marketplace');
    const cu = after.body.data.entries.find((e) => e.id === expectedCuId);
    expect(cu?.capabilityId).toBe('kimi-cu');
    expect(cu?.installed?.version).toBe('0.5.4');

    await call('POST', `/api/v1/plugins/${expectedCuId}:remove`);
  });

  it('maps an unreachable marketplace to 50001', async () => {
    const realFetch = globalThis.fetch;
    setGlobal(
      'fetch',
      mock(async (url: string | URL, init?: RequestInit) => {
        if (url === CATALOG_URL) {
          throw new Error('network down');
        }
        return realFetch(url as never, init);
      }),
    );
    const { body } = await call('GET', '/api/v1/plugins/marketplace');
    expect(body.code).toBe(50001);
    expect(body.msg).toContain('unavailable');
  });

  it('reads a local marketplace catalog from disk (plain path or file://)', async () => {
    await server?.close();
    const catalogDir = await mkdtemp(join(tmpdir(), 'kimi-local-catalog-'));
    createdDirs.push(catalogDir);
    const fileUrlPluginPath = join(catalogDir, 'plugins', 'file.zip');
    await writeFile(
      join(catalogDir, 'marketplace.json'),
      JSON.stringify({
        plugins: [
          { id: 'local-plugin', source: './zips/local.zip' },
          { id: 'file-url-plugin', source: pathToFileURL(fileUrlPluginPath).href },
        ],
      }),
    );
    server = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: home!,
      logLevel: 'silent',
      pluginMarketplaceUrl: join(catalogDir, 'marketplace.json'),
    });
    base = `http://127.0.0.1:${server.port}`;
    custom = true;

    const { body } = await call<{
      entries: {
        id: string;
        classification: string;
        tier: string;
        displayName: string;
        source: string;
      }[];
    }>('GET', '/api/v1/plugins/marketplace');
    expect(body.code).toBe(0);
    expect(body.data.entries).toEqual([
      {
        id: 'local-plugin',
        classification: 'third_party',
        tier: 'third-party',
        displayName: 'local-plugin',
        source: join(catalogDir, 'zips', 'local.zip'),
      },
      {
        id: 'file-url-plugin',
        classification: 'third_party',
        tier: 'third-party',
        displayName: 'file-url-plugin',
        source: fileUrlPluginPath,
      },
    ]);
  });

  it('supports custom marketplace source query, reload, updates check, and per-server MCP toggles', async () => {
    const customDir = await mkdtemp(join(tmpdir(), 'kimi-custom-market-'));
    createdDirs.push(customDir);
    const pluginDir = join(customDir, 'plug-a');
    await writeFile(
      join(customDir, 'marketplace.json'),
      JSON.stringify({
        plugins: [{ id: 'plug-a', displayName: 'Plug A', source: './plug-a', version: '1.0.0' }],
      }),
    );
    const { mkdir } = await import('node:fs/promises');
    await mkdir(pluginDir, { recursive: true });
    await writeFile(
      join(pluginDir, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'plug-a',
        version: '1.0.0',
        mcpServers: {
          srv1: { transport: 'stdio', command: 'echo', args: ['hi'] },
        },
      }),
    );

    const customSource = join(customDir, 'marketplace.json');
    const marketRes = await call<{ entries: { id: string }[] }>(
      'GET',
      `/api/v1/plugins/marketplace?source=${encodeURIComponent(customSource)}`,
    );
    expect(marketRes.body.code).toBe(0);
    expect(marketRes.body.data.entries.map((e) => e.id)).toEqual(['plug-a']);

    const previewRes = await call<{ mcpServers: { name: string }[] }>(
      'POST',
      '/api/v1/plugins/preview',
      { marketplaceId: 'plug-a', marketplaceSource: customSource },
    );
    expect(previewRes.body.code).toBe(0);
    expect(previewRes.body.data.mcpServers.map((s) => s.name)).toEqual(['srv1']);

    const installRes = await call<{ id: string }>('POST', '/api/v1/plugins', {
      marketplaceId: 'plug-a',
      marketplaceSource: customSource,
    });
    expect(installRes.body.code).toBe(0);

    const disableMcp = await call<{ ok: true }>(
      'POST',
      '/api/v1/plugins/plug-a/mcp-servers/srv1:disable',
    );
    expect(disableMcp.body.code).toBe(0);

    const infoAfterDisable = await call<{ mcpServers: { name: string; enabled: boolean }[] }>(
      'GET',
      '/api/v1/plugins/plug-a',
    );
    expect(infoAfterDisable.body.data.mcpServers[0]?.enabled).toBe(false);

    const enableMcp = await call<{ ok: true }>(
      'POST',
      '/api/v1/plugins/plug-a/mcp-servers/srv1:enable',
    );
    expect(enableMcp.body.code).toBe(0);

    const missingMcp = await call('POST', '/api/v1/plugins/plug-a/mcp-servers/nope:enable');
    expect(missingMcp.body.code).toBe(40408);

    const reloadRes = await call<{ added: string[]; removed: string[]; errors: unknown[] }>(
      'POST',
      '/api/v1/plugins:reload',
    );
    expect(reloadRes.body.code).toBe(0);
    expect(Array.isArray(reloadRes.body.data.added)).toBe(true);

    const updatesRes = await call<{ updates: unknown[] }>('GET', '/api/v1/plugins/updates');
    expect(updatesRes.body.code).toBe(0);
    expect(updatesRes.body.data.updates).toEqual([]);

    await call('POST', '/api/v1/plugins/plug-a:remove');
  });

  it('installs a GitLab monorepo subdirectory plugin over /api/v1/plugins and offers its skill in a real session turn', async () => {
    const repoRoot = await mkdtemp(join(tmpdir(), 'kap-git-subdir-'));
    const bareRepo = join(repoRoot, 'acme', 'team', 'plugins.git');
    const workRepo = join(repoRoot, 'work');
    const workDir = join(repoRoot, 'session-workspace');
    await mkdir(bareRepo, { recursive: true });
    await mkdir(join(workRepo, 'packages', 'acme-git-plugin', 'skills', 'board-v2-skill'), {
      recursive: true,
    });
    await mkdir(workDir, { recursive: true });

    const gitEnv = { ...process.env, GIT_TERMINAL_PROMPT: '0' };
    execFileSync('git', ['init', '--bare', '--initial-branch=main'], {
      cwd: bareRepo,
      env: gitEnv,
    });
    execFileSync('git', ['init', '-b', 'feat/board/v2'], { cwd: workRepo, env: gitEnv });
    execFileSync('git', ['remote', 'add', 'origin', bareRepo], { cwd: workRepo, env: gitEnv });
    await writeFile(
      join(workRepo, 'packages', 'acme-git-plugin', 'kimi.plugin.json'),
      JSON.stringify({
        name: 'acme-git-plugin',
        version: '1.3.0',
        description: 'Git subdir plugin',
        skills: ['./skills'],
      }),
      'utf8',
    );
    await writeFile(
      join(workRepo, 'packages', 'acme-git-plugin', 'skills', 'board-v2-skill', 'SKILL.md'),
      '---\nname: board-v2-skill\ndescription: UniqueGitLabMonorepoSubdirSkill\n---\n\nSkill body.',
      'utf8',
    );
    execFileSync('git', ['add', '.'], { cwd: workRepo, env: gitEnv });
    execFileSync(
      'git',
      [
        '-c',
        'user.name=Bot',
        '-c',
        'user.email=bot@example.com',
        '-c',
        'commit.gpgsign=false',
        'commit',
        '-m',
        'init',
      ],
      { cwd: workRepo, env: gitEnv },
    );
    execFileSync('git', ['push', 'origin', 'feat/board/v2'], { cwd: workRepo, env: gitEnv });

    const gitExecPath = execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim();
    const backendBin = join(gitExecPath, 'git-http-backend');
    const gitHttp = await startHttpFixture((req, res) => {
      const parsed = new URL(req.url ?? '/', 'http://127.0.0.1');
      const child = spawn(backendBin, [], {
        env: {
          ...process.env,
          GIT_PROJECT_ROOT: repoRoot,
          GIT_HTTP_EXPORT_ALL: '1',
          PATH_INFO: decodeURIComponent(parsed.pathname),
          QUERY_STRING: parsed.search.slice(1),
          REQUEST_METHOD: req.method ?? 'GET',
          CONTENT_TYPE: req.headers['content-type'] ?? '',
          CONTENT_LENGTH: req.headers['content-length'] ?? '',
          REMOTE_ADDR: '127.0.0.1',
        },
        stdio: ['pipe', 'pipe', 'pipe'],
      });
      req.pipe(child.stdin);
      const chunks: Buffer[] = [];
      child.stdout.on('data', (chunk: Buffer) => chunks.push(chunk));
      child.on('close', () => {
        const output = Buffer.concat(chunks);
        const crlf = output.indexOf('\r\n\r\n');
        const lf = output.indexOf('\n\n');
        const useCrlf = crlf !== -1 && (lf === -1 || crlf < lf);
        const sep = useCrlf ? crlf : lf;
        const sepLen = useCrlf ? 4 : 2;
        const headers: Record<string, string> = {};
        let statusCode = 200;
        for (const line of output.subarray(0, sep).toString('utf8').split(/\r?\n/)) {
          const colon = line.indexOf(':');
          if (colon === -1) continue;
          const key = line.slice(0, colon).trim();
          const value = line.slice(colon + 1).trim();
          if (key.toLowerCase() === 'status') statusCode = Number.parseInt(value, 10) || 200;
          else headers[key] = value;
        }
        res.writeHead(statusCode, headers);
        res.end(output.subarray(sep + sepLen));
      });
    });

    const model = await startFakeModel();
    model.script(say('Plugin skill received.'));
    const sessionHome = await mkdtemp(join(tmpdir(), 'kap-git-session-home-'));
    await writeFile(
      join(sessionHome, 'config.toml'),
      [
        'default_model = "testkit"',
        '[providers.testkit]',
        'type = "kimi"',
        `base_url = "${model.baseUrl}"`,
        'api_key = "sk-testkit"',
        '[models.testkit]',
        'provider = "testkit"',
        'model = "testkit-model"',
        'max_context_size = 262144',
      ].join('\n'),
      'utf8',
    );
    const sessionServer = await startServer({
      hostIdentity: TEST_HOST_IDENTITY,
      host: '127.0.0.1',
      port: 0,
      homeDir: sessionHome,
      logLevel: 'silent',
    });
    const sessionBase = `http://127.0.0.1:${sessionServer.port}`;
    const sessionHeaders = {
      ...authHeaders(sessionServer),
      'content-type': 'application/json',
    };

    const gitlabSource = `${gitHttp.origin}/acme/team/plugins/-/tree/feat/board/v2/packages/acme-git-plugin`;
    try {
      const installResp = (await fetch(`${sessionBase}/api/v1/plugins`, {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ source: gitlabSource }),
      }).then((r) => r.json())) as Envelope<{
        id: string;
        version?: string;
        source: string;
        origin: string;
        skillCount: number;
      }>;
      expect(installResp.code).toBe(0);
      expect(installResp.data).toMatchObject({
        id: 'acme-git-plugin',
        version: '1.3.0',
        source: 'git',
        origin: 'custom',
        skillCount: 1,
      });

      const createdSession = (await fetch(`${sessionBase}/api/v1/sessions`, {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ metadata: { cwd: workDir } }),
      }).then((r) => r.json())) as Envelope<{ id: string }>;
      expect(createdSession.code).toBe(0);
      const sessionId = createdSession.data.id;
      expect(sessionId).toBeDefined();

      const promptResp = (await fetch(
        `${sessionBase}/api/v1/sessions/${encodeURIComponent(sessionId)}/prompts`,
        {
          method: 'POST',
          headers: sessionHeaders,
          body: JSON.stringify({
            content: [{ type: 'text', text: 'hello' }],
            permission_mode: 'yolo',
          }),
        },
      ).then((r) => r.json())) as Envelope<unknown>;
      expect(promptResp.code).toBe(0);

      const deadline = Date.now() + 15_000;
      while (model.requests('main').length === 0 && Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }

      const llmRequests = model.requests('main');
      expect(llmRequests).toHaveLength(1);
      const requestDump = JSON.stringify(llmRequests[0]);
      expect(requestDump).toContain('acme-git-plugin:board-v2-skill');
      expect(requestDump).toContain('UniqueGitLabMonorepoSubdirSkill');
      model.verify();
    } finally {
      await sessionServer.close();
      await model.close();
      await gitHttp.close();
      await rm(sessionHome, { recursive: true, force: true });
      await rm(repoRoot, { recursive: true, force: true });
    }
  });
});
