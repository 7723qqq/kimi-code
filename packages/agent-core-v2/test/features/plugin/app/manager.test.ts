import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import type { ILogger } from '#/_base/log/log';
import type { FetchLike } from '#/_base/utils/fetchLike';
import { PluginManager } from '#/features/plugin/app/manager';
import { setGlobal, restoreGlobals } from '#test/helpers/stubs';

import { createZipFromDir } from './zip-helper';

describe('PluginManager', () => {
  let home: string;
  let root: string;

  beforeEach(async () => {
    home = await mkdtemp(join(tmpdir(), 'plugin-manager-home-'));
    root = await mkdtemp(join(tmpdir(), 'plugin-manager-root-'));
    await mkdir(join(home, 'plugins'), { recursive: true });
    await mkdir(join(root, 'commands'), { recursive: true });
    await writeFile(
      join(root, 'commands', 'deploy.md'),
      '---\ndescription: Deploy\n---\n\nBody',
      'utf8',
    );
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        commands: ['./commands'],
        hooks: [{ event: 'Stop', command: 'echo stop' }],
      }),
      'utf8',
    );
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: [
          {
            id: 'demo',
            root,
            source: 'local-path',
            enabled: true,
            installedAt: '2026-01-01T00:00:00.000Z',
          },
        ],
      }),
      'utf8',
    );
  });

  afterEach(async () => {
    restoreGlobals();
    await rm(home, { recursive: true, force: true });
    await rm(root, { recursive: true, force: true });
  });

  it('loads installed plugins and exposes summaries, hooks, and commands', async () => {
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    expect(manager.summaries()).toEqual([
      expect.objectContaining({
        id: 'demo',
        state: 'ok',
        commandCount: 1,
        hookCount: 1,
      }),
    ]);
    expect(manager.enabledHooks()).toEqual([
      {
        event: 'Stop',
        command: 'echo stop',
        cwd: root,
        env: { KIMI_CODE_HOME: home, KIMI_PLUGIN_ROOT: root },
      },
    ]);
    await expect(manager.enabledCommands()).resolves.toEqual([
      expect.objectContaining({ pluginId: 'demo', name: 'deploy', description: 'Deploy' }),
    ]);
  });

  it('matches a language-only client locale to a regional translation', async () => {
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        interface: {
          defaultLocale: 'zh-CN',
          locales: './locales/',
          mcpOverrides: {
            mac: { displayName: '中文 MCP', description: '中文 MCP 描述' },
          },
        },
        mcpServers: {
          mac: { command: 'sh', args: ['./bin/kimi-cu-mcp'] },
        },
      }),
      'utf8',
    );
    await mkdir(join(root, 'locales'), { recursive: true });
    await writeFile(
      join(root, 'locales', 'en-US.json'),
      JSON.stringify({
        mcpOverrides: {
          mac: { displayName: 'English MCP', description: 'English MCP description' },
        },
      }),
      'utf8',
    );
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    for (const locale of ['en', 'en-US', 'en-GB']) {
      expect(manager.info('demo', locale)?.mcpServers[0]).toMatchObject({
        name: 'mac',
        displayName: 'English MCP',
        description: 'English MCP description',
      });
    }

    for (const locale of [undefined, 'zh', 'zh-CN', 'zh-HK']) {
      expect(manager.info('demo', locale)?.mcpServers[0]).toMatchObject({
        name: 'mac',
        displayName: '中文 MCP',
        description: '中文 MCP 描述',
      });
    }
  });

  it('falls back to the first same-language variant when no exact or default locale matches', async () => {
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        interface: { locales: './locales/' },
        mcpServers: {
          mac: { command: 'sh', args: ['./bin/kimi-cu-mcp'] },
        },
      }),
      'utf8',
    );
    await mkdir(join(root, 'locales'), { recursive: true });
    await writeFile(
      join(root, 'locales', 'zh-TW.json'),
      JSON.stringify({ mcpOverrides: { mac: { displayName: '繁體 MCP' } } }),
      'utf8',
    );
    await writeFile(
      join(root, 'locales', 'zh_HK.json'),
      JSON.stringify({ mcpOverrides: { mac: { displayName: '香港 MCP' } } }),
      'utf8',
    );
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    expect(manager.info('demo', 'zh-CN')?.mcpServers[0]?.displayName).toBe('香港 MCP');
    expect(manager.info('demo', 'de-DE')?.mcpServers[0]?.displayName).toBeUndefined();
  });

  it('installs a local-path plugin into the managed root', async () => {
    const sourceRoot = await mkdtemp(join(tmpdir(), 'plugin-install-source-'));
    try {
      await writeFile(
        join(sourceRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'other' }),
        'utf8',
      );
      const manager = new PluginManager({ kimiHomeDir: home });

      const record = await manager.install(sourceRoot);

      expect(record.id).toBe('other');
      expect(record.root).toContain(await realpath(join(home, 'plugins', 'managed', 'other')));
      expect(manager.get('other')?.manifest?.name).toBe('other');
    } finally {
      await rm(sourceRoot, { recursive: true, force: true });
    }
  });

  it('installs a zip-url plugin', async () => {
    const sourceRoot = await mkdtemp(join(tmpdir(), 'plugin-zip-source-'));
    let server: ReturnType<typeof createServer> | undefined;
    try {
      await writeFile(
        join(sourceRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'zip-plugin' }),
        'utf8',
      );
      const zip = await createZipFromDir(sourceRoot);
      server = createServer((_req, res) => {
        res.end(zip);
      });
      await new Promise<void>((resolve) => server?.listen(0, '127.0.0.1', resolve));
      const address = server?.address();
      if (address === null || typeof address === 'string' || address === undefined) {
        throw new Error('bad server address');
      }
      const manager = new PluginManager({ kimiHomeDir: home });

      const record = await manager.install(`http://127.0.0.1:${address.port}/plugin.zip`);

      expect(record.id).toBe('zip-plugin');
      expect(record.source).toBe('zip-url');
      expect(manager.get('zip-plugin')?.manifest?.name).toBe('zip-plugin');
    } finally {
      const srv = server;
      if (srv !== undefined) {
        await new Promise<void>((resolve, reject) =>
          srv.close((err) => (err === undefined ? resolve() : reject(err))),
        );
      }
      await rm(sourceRoot, { recursive: true, force: true });
    }
  });

  it('inspects a zip-url plugin without installing it', async () => {
    const sourceRoot = await mkdtemp(join(tmpdir(), 'plugin-inspect-source-'));
    let server: ReturnType<typeof createServer> | undefined;
    try {
      await writeFile(
        join(sourceRoot, 'kimi.plugin.json'),
        JSON.stringify({
          name: 'inspect-demo',
          version: '1.0.0',
          interface: { shortDescription: 'short', longDescription: 'long' },
          mcpServers: { demo: { command: 'node', args: [] } },
        }),
        'utf8',
      );
      const zip = await createZipFromDir(sourceRoot);
      server = createServer((_req, res) => {
        res.end(zip);
      });
      await new Promise<void>((resolve) => server?.listen(0, '127.0.0.1', resolve));
      const address = server?.address();
      if (address === null || typeof address === 'string' || address === undefined) {
        throw new Error('bad server address');
      }
      const manager = new PluginManager({ kimiHomeDir: home });
      const sha256 = createHash('sha256').update(zip).digest('hex');

      const capabilities = await manager.inspect(`http://127.0.0.1:${address.port}/plugin.zip`, {
        expectedSha256: sha256,
        expectedPluginId: 'inspect-demo',
      });

      expect(capabilities.mcpServers.map((entry) => entry.name)).toEqual(['demo']);
      expect(manager.get('inspect-demo')).toBeUndefined();
    } finally {
      const srv = server;
      if (srv !== undefined) {
        await new Promise<void>((resolve, reject) =>
          srv.close((err) => (err === undefined ? resolve() : reject(err))),
        );
      }
      await rm(sourceRoot, { recursive: true, force: true });
    }
  });

  it('inspects current local skills and localized MCP metadata without installing or running it', async () => {
    await mkdir(join(root, 'skills', 'review'), { recursive: true });
    await mkdir(join(root, 'locales'), { recursive: true });
    await writeFile(
      join(root, 'skills', 'review', 'SKILL.md'),
      '---\nname: review\ndescription: Review changes\n---\n\nReview the changes.',
      'utf8',
    );
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        skills: ['./skills'],
        interface: { locales: './locales/' },
        hooks: [{ event: 'Stop', command: 'preview-must-not-run' }],
        mcpServers: { demo: { command: 'preview-must-not-run', args: [] } },
      }),
      'utf8',
    );
    const localeFile = join(root, 'locales', 'zh-CN.json');
    await writeFile(
      localeFile,
      JSON.stringify({
        skillOverrides: { review: { displayName: '评审', description: '评审改动' } },
        mcpOverrides: { demo: { displayName: '本地工具' } },
      }),
      'utf8',
    );
    const network = mock(async () => {
      throw new Error('Local inspection must not use the network');
    });
    setGlobal('fetch', network);
    const manager = new PluginManager({ kimiHomeDir: home });
    const installedBefore = await readFile(join(home, 'plugins', 'installed.json'), 'utf8');

    const first = await manager.inspect(root, { expectedPluginId: 'demo', locale: 'zh' });
    expect(first.skills).toEqual([
      { name: 'review', displayName: '评审', description: '评审改动' },
    ]);
    expect(first.mcpServers).toEqual([
      expect.objectContaining({ name: 'demo', displayName: '本地工具' }),
    ]);

    await writeFile(
      localeFile,
      JSON.stringify({ mcpOverrides: { demo: { displayName: '更新后的工具' } } }),
      'utf8',
    );
    const second = await manager.inspect(root, { expectedPluginId: 'demo', locale: 'zh' });
    expect(second.mcpServers[0]?.displayName).toBe('更新后的工具');
    expect(manager.list()).toEqual([]);
    expect(manager.enabledMcpServers()).toEqual({});
    expect(manager.enabledHooks()).toEqual([]);
    expect(await readFile(join(home, 'plugins', 'installed.json'), 'utf8')).toBe(installedBefore);
    expect(network).not.toHaveBeenCalled();
  });

  it('keeps verified preview archives reusable for installation and separate by plugin identity', async () => {
    const zip = await createZipFromDir(root);
    const digest = createHash('sha256').update(zip).digest('hex');
    const source = 'https://plugins.example.test/demo.zip';
    const fetchMock = mock(async (input: Parameters<FetchLike>[0]) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
      if (url === source) return new Response(zip);
      throw new Error(`Unexpected inspection request: ${url}`);
    });
    setGlobal('fetch', fetchMock);
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.inspect(source, { expectedSha256: digest, expectedPluginId: 'demo' });

    const mismatch = await manager
      .inspect(source, { expectedSha256: digest, expectedPluginId: 'another-plugin' })
      .then(
        () => undefined,
        (failure: unknown) => failure,
      );
    expect(mismatch).toMatchObject({
      code: 'plugin.load_failed',
      details: { expectedPluginId: 'another-plugin', actualPluginId: 'demo' },
    });

    const installed = await manager.install(source, {
      expectedSha256: digest,
      expectedPluginId: 'demo',
    });
    expect(installed.id).toBe('demo');
    expect(manager.get('demo')?.state).toBe('ok');
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('installs a github plugin through codeload', async () => {
    const sourceRoot = await mkdtemp(join(tmpdir(), 'plugin-github-source-'));
    try {
      await writeFile(
        join(sourceRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'github-plugin' }),
        'utf8',
      );
      const zip = await createZipFromDir(sourceRoot);
      const fetchMock = mock(async (input: Parameters<FetchLike>[0]) => {
        const url =
          typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
        if (url.endsWith('/commits/v1.atom')) {
          return new Response(
            '<entry><id>tag:github.com,2008:Grit::Commit/1111111111111111111111111111111111111111</id></entry>',
          );
        }
        return new Response(zip);
      });
      setGlobal('fetch', fetchMock as FetchLike);
      const manager = new PluginManager({ kimiHomeDir: home });

      const record = await manager.install('https://github.com/owner/repo/tree/v1');

      expect(record.id).toBe('github-plugin');
      expect(record.source).toBe('github');
      expect(record.github).toEqual({
        owner: 'owner',
        repo: 'repo',
        ref: { kind: 'branch', value: 'v1' },
        installedSha: '1111111111111111111111111111111111111111',
      });
      expect(fetchMock).toHaveBeenCalledWith(
        'https://codeload.github.com/owner/repo/zip/1111111111111111111111111111111111111111',
        expect.objectContaining({ signal: expect.any(AbortSignal) }),
      );
      const stored = JSON.parse(
        await readFile(join(home, 'plugins', 'installed.json'), 'utf8'),
      ) as { plugins: Array<{ id: string; github?: { installedSha?: string } }> };
      expect(
        stored.plugins.find((plugin) => plugin.id === 'github-plugin')?.github?.installedSha,
      ).toBe('1111111111111111111111111111111111111111');
      expect(manager.get('github-plugin')?.manifest?.name).toBe('github-plugin');
    } finally {
      await rm(sourceRoot, { recursive: true, force: true });
    }
  });

  it('checks github plugin updates against latest release', async () => {
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: [
          {
            id: 'demo',
            root,
            source: 'github',
            enabled: true,
            installedAt: '2026-01-01T00:00:00.000Z',
            originalSource: 'https://github.com/owner/repo',
            github: { owner: 'owner', repo: 'repo', ref: { kind: 'branch', value: 'v1' } },
          },
        ],
      }),
      'utf8',
    );
    setGlobal(
      'fetch',
      mock().mockResolvedValue({
        status: 302,
        ok: false,
        headers: new Headers({ location: 'https://github.com/owner/repo/releases/tag/v2' }),
      }),
    );
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    await expect(manager.checkUpdates()).resolves.toEqual([
      {
        id: 'demo',
        source: 'github',
        current: { kind: 'branch', value: 'v1' },
        latest: { kind: 'tag', value: 'v2' },
        displayVersion: 'v2',
        updateAvailable: true,
      },
    ]);
  });

  it('reports a pinned branch update only when its commit advances', async () => {
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: [
          {
            id: 'demo',
            root,
            source: 'github',
            enabled: true,
            installedAt: '2026-01-01T00:00:00.000Z',
            originalSource: 'https://github.com/owner/repo/tree/main',
            github: {
              owner: 'owner',
              repo: 'repo',
              ref: { kind: 'branch', value: 'main' },
              installedSha: '1111111111111111111111111111111111111111',
            },
          },
        ],
      }),
      'utf8',
    );
    setGlobal(
      'fetch',
      mock()
        .mockResolvedValueOnce(
          new Response(
            '<entry><id>tag:github.com,2008:Grit::Commit/1111111111111111111111111111111111111111</id></entry>',
          ),
        )
        .mockResolvedValueOnce(
          new Response(
            '<entry><id>tag:github.com,2008:Grit::Commit/2222222222222222222222222222222222222222</id></entry>',
          ),
        ),
    );
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    await expect(manager.checkUpdates()).resolves.toEqual([
      expect.objectContaining({ id: 'demo', updateAvailable: false }),
    ]);
    await expect(manager.checkUpdates()).resolves.toEqual([
      expect.objectContaining({
        id: 'demo',
        current: { kind: 'branch', value: 'main' },
        latest: { kind: 'branch', value: 'main' },
        updateAvailable: true,
      }),
    ]);
  });

  it('treats legacy commit metadata without originalSource as pinned', async () => {
    const sha = '1111111111111111111111111111111111111111';
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: [
          {
            id: 'demo',
            root,
            source: 'github',
            enabled: true,
            installedAt: '2026-01-01T00:00:00.000Z',
            github: { owner: 'owner', repo: 'repo', ref: { kind: 'sha', value: sha } },
          },
        ],
      }),
      'utf8',
    );
    const fetchMock = mock();
    setGlobal('fetch', fetchMock);
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    await expect(manager.checkUpdates()).resolves.toEqual([
      expect.objectContaining({
        id: 'demo',
        latest: { kind: 'sha', value: sha },
        updateAvailable: false,
      }),
    ]);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('keeps successful update results when another repository lookup fails', async () => {
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: ['good', 'offline'].map((id) => ({
          id,
          root,
          source: 'github',
          enabled: true,
          installedAt: '2026-01-01T00:00:00.000Z',
          github: {
            owner: 'owner',
            repo: id,
            ref: { kind: 'tag', value: 'v1' },
          },
        })),
      }),
      'utf8',
    );
    setGlobal(
      'fetch',
      mock(async (input: Parameters<FetchLike>[0]) => {
        const url =
          typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
        if (url.includes('/offline/')) throw new Error('network offline');
        return new Response(null, {
          status: 302,
          headers: { location: 'https://github.com/owner/good/releases/tag/v2' },
        });
      }) as FetchLike,
    );
    const warn = mock();
    const log: ILogger = {
      error: mock(),
      warn,
      info: mock(),
      debug: mock(),
      child: mock(),
    };
    const manager = new PluginManager({ kimiHomeDir: home, log });
    await manager.load();

    const statuses = await manager.checkUpdates();

    expect(statuses).toHaveLength(2);
    const good = statuses.find((status) => status.id === 'good');
    const offline = statuses.find((status) => status.id === 'offline');
    expect(good).toEqual(expect.objectContaining({ id: 'good', updateAvailable: true }));
    expect(good?.checkFailed).toBeUndefined();
    expect(good?.errorMessage).toBeUndefined();
    expect(offline).toEqual(
      expect.objectContaining({
        id: 'offline',
        source: 'github',
        current: { kind: 'tag', value: 'v1' },
        latest: { kind: 'tag', value: 'v1' },
        displayVersion: 'v1',
        updateAvailable: false,
        checkFailed: true,
      }),
    );
    expect(offline?.errorMessage).toBe('network offline');
    expect(warn).toHaveBeenCalledWith(
      'plugin update check failed',
      expect.objectContaining({ id: 'offline' }),
    );
  });

  it('persists enabled state changes', async () => {
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    await manager.setEnabled('demo', false);

    expect(manager.get('demo')?.enabled).toBe(false);
    const stored = JSON.parse(await readFile(join(home, 'plugins', 'installed.json'), 'utf8')) as {
      plugins: Array<{ id: string; enabled: boolean }>;
    };
    expect(stored.plugins).toEqual([expect.objectContaining({ id: 'demo', enabled: false })]);
  });
});
