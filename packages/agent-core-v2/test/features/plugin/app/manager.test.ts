import { afterEach, beforeEach, describe, expect, it, mock, type Mock } from 'bun:test';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { createAssetDownload, createKimiServices } from '@moonshot-ai/testkit/services';

import type { ILogger } from '#/_base/log/log';
import type { FetchLike } from '#/_base/utils/fetchLike';
import { PluginManager } from '#/features/plugin/app/manager';
import { discoverFileSkills } from '#/features/skill/catalog/fileSkillDiscovery';
import { waitForAssertion } from '#test/helpers/waitFor';
import { setGlobal, restoreGlobals } from '#test/helpers/stubs';

import { createZipFromDir } from './zip-helper';

type MockFetch = Mock<typeof fetch> & typeof fetch;

function mockFetch(fn: typeof fetch): MockFetch {
  return mock(fn) as unknown as MockFetch;
}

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

  async function makeZip(
    id: string,
    version = '1.0.0',
    skillName?: string,
    customize?: (sourceRoot: string) => Promise<void>,
  ): Promise<{ dir: string; buffer: Buffer }> {
    const dir = await mkdtemp(join(tmpdir(), 'plugin-zip-fixture-'));
    const sourceRoot = join(dir, 'source');
    await mkdir(sourceRoot);
    await writeFile(
      join(sourceRoot, 'kimi.plugin.json'),
      JSON.stringify({
        name: id,
        version,
        skills: skillName === undefined ? undefined : ['./skills'],
      }),
      'utf8',
    );
    if (skillName !== undefined) {
      const skillDir = join(sourceRoot, 'skills', skillName);
      await mkdir(skillDir, { recursive: true });
      await writeFile(
        join(skillDir, 'SKILL.md'),
        `---\nname: ${skillName}\ndescription: Test skill\n---\n\nBody`,
        'utf8',
      );
    }
    await customize?.(sourceRoot);
    return { dir, buffer: await createZipFromDir(sourceRoot) };
  }

  async function makeLegacyWebbridge(): Promise<string> {
    const legacyRoot = await mkdtemp(join(tmpdir(), 'plugin-legacy-webbridge-'));
    await writeFile(
      join(legacyRoot, 'kimi.plugin.json'),
      JSON.stringify({ name: 'kimi-webbridge', version: '1.0.0' }),
      'utf8',
    );
    await writeFile(
      join(home, 'plugins', 'installed.json'),
      JSON.stringify({
        version: 1,
        plugins: [
          {
            id: 'kimi-webbridge',
            root: legacyRoot,
            source: 'zip-url',
            origin: 'marketplace',
            catalogId: 'kimi-webbridge',
            enabled: false,
            installedAt: '2020-01-01T00:00:00.000Z',
            capabilities: { mcpServers: { mac: { enabled: false } } },
          },
        ],
      }),
      'utf8',
    );
    return legacyRoot;
  }

  function installWebbridge(
    manager: PluginManager,
    fixture: { readonly buffer: Buffer },
  ): ReturnType<PluginManager['installAndReload']> {
    return manager.installAndReload('https://example.test/kimi-browser-extension.zip', {
      expectedSha256: createHash('sha256').update(fixture.buffer).digest('hex'),
      expectedPluginId: 'kimi-browser-extension',
      origin: 'marketplace',
      catalogId: 'kimi-browser-extension',
      migrateFrom: 'kimi-webbridge',
      requiredSkill: 'kimi-webbridge',
      fetchImpl: createAssetDownload(fixture.buffer).fetch,
    });
  }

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

  it('applies interface overrides and locale translations without changing capability identifiers', async () => {
    await mkdir(join(root, 'skills', 'directory-skill'), { recursive: true });
    await writeFile(
      join(root, 'skills', 'directory-skill', 'SKILL.md'),
      '---\nname: runtime-skill\ndescription: Original skill description\n---\n\nBody',
      'utf8',
    );
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        skills: ['./skills'],
        interface: {
          defaultLocale: 'zh-CN',
          locales: './locales/',
          mcpOverrides: {
            mac: {
              displayName: 'Friendly MCP',
              description: 'Friendly MCP description',
              iconUrl: 'https://example.com/friendly-mcp.png',
            },
          },
          skillOverrides: {
            'directory-skill': {
              displayName: 'Friendly skill',
              description: 'Friendly skill description',
            },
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
          mac: {
            displayName: 'English MCP',
            description: 'English MCP description',
          },
        },
        skillOverrides: {
          'directory-skill': {
            displayName: 'English skill',
            description: 'English skill description',
          },
        },
      }),
      'utf8',
    );
    await writeFile(
      join(root, 'locales', 'en.json'),
      JSON.stringify({
        skillOverrides: {
          'directory-skill': { displayName: 'Base English skill' },
        },
      }),
      'utf8',
    );
    await writeFile(
      join(root, 'locales', 'zh-TW.json'),
      JSON.stringify({
        skillOverrides: {
          'directory-skill': { displayName: 'Taiwan skill' },
        },
      }),
      'utf8',
    );
    await writeFile(
      join(root, 'locales', 'zh.json'),
      JSON.stringify({
        skillOverrides: {
          'directory-skill': { displayName: 'Base Chinese skill' },
        },
      }),
      'utf8',
    );
    const manager = new PluginManager({ kimiHomeDir: home });

    await manager.load();
    const info = manager.info('demo');
    const english = manager.info('demo', 'en');
    const chinese = manager.info('demo', 'zh-CN');

    expect(info?.skills).toEqual([
      {
        name: 'runtime-skill',
        displayName: 'Friendly skill',
        description: 'Friendly skill description',
      },
    ]);
    expect(info?.mcpServers[0]).toMatchObject({
      name: 'mac',
      displayName: 'Friendly MCP',
      description: 'Friendly MCP description',
      iconUrl: 'https://example.com/friendly-mcp.png',
      runtimeName: 'plugin-demo:mac',
      transport: 'stdio',
      command: 'sh',
    });
    expect(english?.skills).toEqual([
      {
        name: 'runtime-skill',
        displayName: 'Base English skill',
        description: 'Friendly skill description',
      },
    ]);
    expect(english?.mcpServers[0]).toMatchObject({
      name: 'mac',
      displayName: 'Friendly MCP',
      description: 'Friendly MCP description',
      iconUrl: 'https://example.com/friendly-mcp.png',
      runtimeName: 'plugin-demo:mac',
      transport: 'stdio',
      command: 'sh',
    });
    expect(chinese?.skills).toEqual([
      {
        name: 'runtime-skill',
        displayName: 'Base Chinese skill',
        description: 'Friendly skill description',
      },
    ]);
    expect(info?.manifest?.interface?.skillOverrides?.['directory-skill']?.displayName).toBe(
      'Friendly skill',
    );
    expect(info?.manifest?.interface?.mcpOverrides?.['mac']?.iconUrl).toBe(
      'https://example.com/friendly-mcp.png',
    );
  });

  it('matches language-only locales to regional translations and preserves the manifest default', async () => {
    await mkdir(join(root, 'skills', 'directory-skill'), { recursive: true });
    await writeFile(
      join(root, 'skills', 'directory-skill', 'SKILL.md'),
      '---\nname: runtime-skill\ndescription: Original skill description\n---\n\nBody',
      'utf8',
    );
    await writeFile(
      join(root, 'kimi.plugin.json'),
      JSON.stringify({
        name: 'demo',
        skills: ['./skills'],
        interface: {
          defaultLocale: 'zh-CN',
          locales: './locales/',
          mcpOverrides: {
            mac: { displayName: '中文 MCP', description: '中文 MCP 描述' },
          },
          skillOverrides: {
            'directory-skill': { displayName: '中文技能', description: '中文技能描述' },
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
        skillOverrides: {
          'directory-skill': {
            displayName: 'English skill',
            description: 'English skill description',
          },
        },
      }),
      'utf8',
    );
    const manager = new PluginManager({ kimiHomeDir: home });
    await manager.load();

    for (const locale of ['en', 'en-US', 'en-GB']) {
      const info = manager.info('demo', locale);
      expect(info?.skills).toEqual([
        {
          name: 'runtime-skill',
          displayName: 'English skill',
          description: 'English skill description',
        },
      ]);
      expect(info?.mcpServers[0]).toMatchObject({
        name: 'mac',
        displayName: 'English MCP',
        description: 'English MCP description',
      });
    }

    for (const locale of [undefined, 'zh', 'zh-CN']) {
      const info = manager.info('demo', locale);
      expect(info?.skills).toEqual([
        {
          name: 'runtime-skill',
          displayName: '中文技能',
          description: '中文技能描述',
        },
      ]);
      expect(info?.mcpServers[0]).toMatchObject({
        name: 'mac',
        displayName: '中文 MCP',
        description: '中文 MCP 描述',
      });
    }
  });

  it('reuses cached archives and inspections across locales, restarts, and installation', async () => {
    const fixture = await makeZip('cache-demo', '1.0.0', 'cache-skill', async (sourceRoot) => {
      await mkdir(join(sourceRoot, 'locales'), { recursive: true });
      await writeFile(
        join(sourceRoot, 'kimi.plugin.json'),
        JSON.stringify({
          name: 'cache-demo',
          version: '1.0.0',
          skills: ['./skills'],
          interface: {
            locales: './locales/',
            skillOverrides: {
              'cache-skill': { displayName: '默认技能', description: '默认描述' },
            },
          },
        }),
        'utf8',
      );
      await writeFile(
        join(sourceRoot, 'locales', 'en-US.json'),
        JSON.stringify({
          skillOverrides: {
            'cache-skill': { displayName: 'English skill', description: 'English description' },
          },
        }),
        'utf8',
      );
    });
    try {
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const source = 'https://example.test/cache-demo.zip';
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);
      const discoverSkills = mock(discoverFileSkills);
      const options = { expectedSha256: sha256sum, expectedPluginId: 'cache-demo', fetchImpl };
      const manager = new PluginManager({ kimiHomeDir: home, discoverSkills });

      const chinese = await manager.inspect(source, { ...options, locale: 'zh-CN' });
      const english = await manager.inspect(source, { ...options, locale: 'en' });

      expect(chinese.skills[0]).toMatchObject({ displayName: '默认技能', description: '默认描述' });
      expect(english.skills[0]).toMatchObject({
        displayName: 'English skill',
        description: 'English description',
      });
      expect(fetchImpl).toHaveBeenCalledTimes(1);
      expect(discoverSkills).toHaveBeenCalledTimes(1);
      const archivePath = join(home, 'plugins', 'cache', 'archives', `${sha256sum}.zip`);
      expect((await readFile(archivePath)).equals(fixture.buffer)).toBe(true);

      const restarted = new PluginManager({ kimiHomeDir: home, discoverSkills });
      const afterRestart = await restarted.inspect(source, { ...options, locale: 'en-US' });

      expect(afterRestart.skills[0]).toMatchObject({ displayName: 'English skill' });
      expect(fetchImpl).toHaveBeenCalledTimes(1);
      expect(discoverSkills).toHaveBeenCalledTimes(2);

      await restarted.install(source, options);

      expect(fetchImpl).toHaveBeenCalledTimes(1);
      expect(restarted.get('cache-demo')?.manifest?.version).toBe('1.0.0');
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('validates the expected plugin ID when an inspection archive is already cached', async () => {
    const fixture = await makeZip('actual-id');
    try {
      const expectedSha256 = createHash('sha256').update(fixture.buffer).digest('hex');
      const source = 'https://example.test/shared-archive.zip';
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);
      const manager = new PluginManager({ kimiHomeDir: home });
      await manager.inspect(source, { expectedSha256, expectedPluginId: 'actual-id', fetchImpl });

      await expect(
        manager.inspect(source, { expectedSha256, expectedPluginId: 'different-id', fetchImpl }),
      ).rejects.toThrow('Plugin manifest ID mismatch');
      expect(fetchImpl).toHaveBeenCalledTimes(1);
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('shares one in-flight archive download across concurrent previews and installation', async () => {
    const fixture = await makeZip('concurrent-cache', '1.0.0', 'concurrent-skill');
    const services = createKimiServices();
    try {
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const source = services.pluginArchive('concurrent-cache.zip', fixture.buffer).url;
      const gate = services.holdNext('plugin-archive');
      const fetchImpl = mockFetch(services.fetch);
      const options = { expectedSha256: sha256sum, expectedPluginId: 'concurrent-cache', fetchImpl };
      const manager = new PluginManager({ kimiHomeDir: home });

      const chinese = manager.inspect(source, { ...options, locale: 'zh-CN' });
      const english = manager.inspect(source, { ...options, locale: 'en-US' });
      const installation = manager.install(source, options);
      try {
        await waitForAssertion(() => {
          expect(fetchImpl).toHaveBeenCalledTimes(1);
        });
      } finally {
        gate.release();
      }
      const [chineseResult, englishResult, installed] = await Promise.all([
        chinese,
        english,
        installation,
      ]);

      expect(chineseResult.skills[0]?.name).toBe('concurrent-skill');
      expect(englishResult.skills[0]?.name).toBe('concurrent-skill');
      expect(installed.id).toBe('concurrent-cache');
      services.verify();
      expect(fetchImpl).toHaveBeenCalledTimes(1);
    } finally {
      await services.close();
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('replaces a corrupt cached archive and uses a new archive when the hash changes', async () => {
    const fixture = await makeZip('recovery-cache');
    const nextFixture = await makeZip('recovery-cache', '2.0.0', 'next-skill');
    try {
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const source = 'https://example.test/recovery-cache.zip';
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);
      const options = { expectedSha256: sha256sum, expectedPluginId: 'recovery-cache', fetchImpl };
      const archivePath = join(home, 'plugins', 'cache', 'archives', `${sha256sum}.zip`);
      await new PluginManager({ kimiHomeDir: home }).inspect(source, options);
      expect(fetchImpl).toHaveBeenCalledTimes(1);

      await writeFile(archivePath, 'corrupt archive');
      await new PluginManager({ kimiHomeDir: home }).inspect(source, options);

      expect(fetchImpl).toHaveBeenCalledTimes(2);
      expect((await readFile(archivePath)).equals(fixture.buffer)).toBe(true);

      const nextSha256 = createHash('sha256').update(nextFixture.buffer).digest('hex');
      const nextFetch = mockFetch(createAssetDownload(nextFixture.buffer).fetch);
      const next = await new PluginManager({ kimiHomeDir: home }).inspect(source, {
        expectedSha256: nextSha256,
        expectedPluginId: 'recovery-cache',
        fetchImpl: nextFetch,
      });

      expect(next.skills[0]?.name).toBe('next-skill');
      expect(nextFetch).toHaveBeenCalledTimes(1);
      expect(fetchImpl).toHaveBeenCalledTimes(2);
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
      await rm(nextFixture.dir, { recursive: true, force: true });
    }
  });

  it('rejects a SHA mismatch before trying to extract the archive', async () => {
    const manager = new PluginManager({ kimiHomeDir: home });
    const fetchImpl = mockFetch(createAssetDownload('not a zip').fetch);

    await expect(
      manager.install('https://example.test/plugin.zip', {
        expectedSha256: '0'.repeat(64),
        expectedPluginId: 'demo',
        origin: 'marketplace',
        catalogId: 'demo',
        fetchImpl,
      }),
    ).rejects.toThrow('SHA-256 mismatch');
    expect(manager.get('demo')).toBeUndefined();
  });

  it('normalizes catalog and manifest IDs before installing and inspecting archives', async () => {
    const fixture = await makeZip('MY-PLUGIN');
    try {
      const manager = new PluginManager({ kimiHomeDir: home });
      const expectedSha256 = createHash('sha256').update(fixture.buffer).digest('hex');
      const source = 'https://example.test/case-plugin.zip';
      const options = {
        expectedSha256,
        expectedPluginId: 'my-plugin',
        fetchImpl: createAssetDownload(fixture.buffer).fetch,
      };

      await expect(manager.inspect(source, options)).resolves.toBeDefined();
      const record = await manager.install(source, options);
      expect(record.id).toBe('my-plugin');
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('rejects a manifest ID mismatch before publishing the managed copy', async () => {
    const fixture = await makeZip('actual-id');
    try {
      const manager = new PluginManager({ kimiHomeDir: home });
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);

      await expect(
        manager.install('https://example.test/plugin.zip', {
          expectedSha256: sha256sum,
          expectedPluginId: 'expected-id',
          origin: 'marketplace',
          catalogId: 'expected-id',
          fetchImpl,
        }),
      ).rejects.toThrow('Plugin manifest ID mismatch');
      expect(manager.get('actual-id')).toBeUndefined();
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('converts marketplace and custom reinstalls while preserving installedAt', async () => {
    const fixture = await makeZip('demo', '2.0.0');
    const customSource = await mkdtemp(join(tmpdir(), 'plugin-custom-reinstall-'));
    try {
      await writeFile(
        join(customSource, 'kimi.plugin.json'),
        JSON.stringify({ name: 'demo', version: '3.0.0' }),
        'utf8',
      );
      const manager = new PluginManager({ kimiHomeDir: home });
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);
      const source = 'https://example.test/plugin.zip';
      const installMarketplace = () =>
        manager.install(source, {
          expectedSha256: sha256sum,
          expectedPluginId: 'demo',
          origin: 'marketplace',
          catalogId: 'demo',
          fetchImpl,
        });

      const marketplace = await installMarketplace();
      const custom = await manager.install(customSource);
      expect(custom).toMatchObject({
        origin: 'custom',
        catalogId: undefined,
        installedAt: marketplace.installedAt,
        manifest: { version: '3.0.0' },
      });

      const reinstalled = await installMarketplace();
      expect(reinstalled).toMatchObject({
        origin: 'marketplace',
        catalogId: 'demo',
        installedAt: marketplace.installedAt,
        manifest: { version: '2.0.0' },
      });
      await manager.reload();
      expect(manager.summaries()[0]).toMatchObject({
        origin: 'marketplace',
        catalogId: 'demo',
        installedAt: marketplace.installedAt,
      });
    } finally {
      await rm(fixture.dir, { recursive: true, force: true });
      await rm(customSource, { recursive: true, force: true });
    }
  });

  it('migrates a plugin atomically while preserving legacy state', async () => {
    const legacyRoot = await mkdtemp(join(tmpdir(), 'plugin-legacy-'));
    const fixture = await makeZip('new-plugin', '2.0.0');
    try {
      await writeFile(
        join(legacyRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'legacy', version: '1.0.0' }),
        'utf8',
      );
      await writeFile(
        join(home, 'plugins', 'installed.json'),
        JSON.stringify({
          version: 1,
          plugins: [
            {
              id: 'legacy',
              root: legacyRoot,
              source: 'zip-url',
              origin: 'marketplace',
              catalogId: 'legacy',
              enabled: false,
              installedAt: '2020-01-01T00:00:00.000Z',
              capabilities: { mcpServers: { mac: { enabled: false } } },
            },
          ],
        }),
        'utf8',
      );
      const manager = new PluginManager({ kimiHomeDir: home });
      await manager.load();
      const sha256sum = createHash('sha256').update(fixture.buffer).digest('hex');
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);

      const record = await manager.install('https://example.test/new-plugin.zip', {
        expectedSha256: sha256sum,
        expectedPluginId: 'new-plugin',
        origin: 'marketplace',
        catalogId: 'new-plugin',
        migrateFrom: 'legacy',
        fetchImpl,
      });

      expect(record).toMatchObject({
        id: 'new-plugin',
        enabled: false,
        installedAt: '2020-01-01T00:00:00.000Z',
        origin: 'marketplace',
        catalogId: 'new-plugin',
        capabilities: { mcpServers: { mac: { enabled: false } } },
      });
      expect(manager.get('legacy')).toBeUndefined();
      const stored = JSON.parse(
        await readFile(join(home, 'plugins', 'installed.json'), 'utf8'),
      ) as { plugins: Array<{ id: string }> };
      expect(stored.plugins.map((plugin) => plugin.id)).toEqual(['new-plugin']);
    } finally {
      await rm(legacyRoot, { recursive: true, force: true });
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('keeps the legacy plugin when migration validation fails', async () => {
    const legacyRoot = await mkdtemp(join(tmpdir(), 'plugin-legacy-'));
    const fixture = await makeZip('new-plugin', '2.0.0');
    try {
      await writeFile(
        join(legacyRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'legacy', version: '1.0.0' }),
        'utf8',
      );
      await writeFile(
        join(home, 'plugins', 'installed.json'),
        JSON.stringify({
          version: 1,
          plugins: [
            {
              id: 'legacy',
              root: legacyRoot,
              source: 'zip-url',
              origin: 'marketplace',
              catalogId: 'legacy',
              enabled: false,
              installedAt: '2020-01-01T00:00:00.000Z',
            },
          ],
        }),
        'utf8',
      );
      const manager = new PluginManager({ kimiHomeDir: home });
      await manager.load();
      const fetchImpl = mockFetch(createAssetDownload(fixture.buffer).fetch);

      await expect(
        manager.install('https://example.test/new-plugin.zip', {
          expectedSha256: '0'.repeat(64),
          expectedPluginId: 'new-plugin',
          origin: 'marketplace',
          catalogId: 'new-plugin',
          migrateFrom: 'legacy',
          fetchImpl,
        }),
      ).rejects.toThrow('SHA-256 mismatch');
      expect(manager.get('new-plugin')).toBeUndefined();
      expect(manager.get('legacy')).toMatchObject({
        enabled: false,
        installedAt: '2020-01-01T00:00:00.000Z',
      });
    } finally {
      await rm(legacyRoot, { recursive: true, force: true });
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  it('materializes the canonical WebBridge plugin and target skill before committing migration', async () => {
    const legacyRoot = await makeLegacyWebbridge();
    const fixture = await makeZip('kimi-browser-extension', '2.0.0', 'kimi-webbridge');
    try {
      const manager = new PluginManager({ kimiHomeDir: home });
      await manager.load();

      const { record, summary } = await installWebbridge(manager, fixture);

      expect(record).toMatchObject({
        id: 'kimi-browser-extension',
        enabled: false,
        installedAt: '2020-01-01T00:00:00.000Z',
        state: 'ok',
        skillCount: 1,
        capabilities: { mcpServers: { mac: { enabled: false } } },
      });
      expect(summary).toEqual({ added: [], removed: [], errors: [] });
      expect(manager.get('kimi-webbridge')).toBeUndefined();
      const stored = JSON.parse(
        await readFile(join(home, 'plugins', 'installed.json'), 'utf8'),
      ) as { plugins: Array<{ id: string }> };
      expect(stored.plugins.map((plugin) => plugin.id)).toEqual(['kimi-browser-extension']);
    } finally {
      await rm(legacyRoot, { recursive: true, force: true });
      await rm(fixture.dir, { recursive: true, force: true });
    }
  });

  for (const { label, skillName } of [
    { label: 'missing', skillName: undefined },
    { label: 'wrong', skillName: 'other-skill' },
  ]) {
    it(`keeps the legacy WebBridge record when the new package has a ${label} target skill`, async () => {
      const legacyRoot = await makeLegacyWebbridge();
      const fixture = await makeZip('kimi-browser-extension', '2.0.0', skillName);
      try {
        const manager = new PluginManager({ kimiHomeDir: home });
        await manager.load();
        const before = await readFile(join(home, 'plugins', 'installed.json'), 'utf8');

        await expect(installWebbridge(manager, fixture)).rejects.toThrow(
          'does not provide required skill "kimi-webbridge"',
        );

        expect(manager.get('kimi-browser-extension')).toBeUndefined();
        expect(manager.get('kimi-webbridge')).toMatchObject({
          enabled: false,
          installedAt: '2020-01-01T00:00:00.000Z',
          capabilities: { mcpServers: { mac: { enabled: false } } },
        });
        await expect(readFile(join(home, 'plugins', 'installed.json'), 'utf8')).resolves.toBe(before);
      } finally {
        await rm(legacyRoot, { recursive: true, force: true });
        await rm(fixture.dir, { recursive: true, force: true });
      }
    });
  }

  it('ignores unrelated plugin reload errors when validating the WebBridge migration', async () => {
    const legacyRoot = await makeLegacyWebbridge();
    const brokenRoot = await mkdtemp(join(tmpdir(), 'plugin-broken-'));
    const fixture = await makeZip('kimi-browser-extension', '2.0.0', 'kimi-webbridge');
    try {
      const installedPath = join(home, 'plugins', 'installed.json');
      const installed = JSON.parse(await readFile(installedPath, 'utf8')) as {
        plugins: Array<Record<string, unknown>>;
      };
      installed.plugins.push({
        id: 'broken-plugin',
        root: brokenRoot,
        source: 'local-path',
        enabled: true,
        installedAt: '2020-01-01T00:00:00.000Z',
      });
      await mkdir(join(brokenRoot, 'skills'), { recursive: true });
      await writeFile(
        join(brokenRoot, 'kimi.plugin.json'),
        JSON.stringify({ name: 'broken-plugin', version: '1.0.0', skills: ['./skills'] }),
        'utf8',
      );
      await writeFile(installedPath, JSON.stringify(installed), 'utf8');
      let breakDiscovery = false;
      const manager = new PluginManager({
        kimiHomeDir: home,
        discoverSkills: async (roots) => {
          if (breakDiscovery && roots.some((root) => root.path.includes('plugin-broken-'))) {
            throw new Error('unrelated discovery failed');
          }
          return discoverFileSkills(roots);
        },
      });
      await manager.load();
      breakDiscovery = true;

      const result = await installWebbridge(manager, fixture);

      expect(result.record.state).toBe('ok');
      expect(result.summary.errors).toEqual([
        expect.objectContaining({ id: 'broken-plugin' }),
      ]);
      expect(manager.get('kimi-browser-extension')?.state).toBe('ok');
    } finally {
      await rm(legacyRoot, { recursive: true, force: true });
      await rm(brokenRoot, { recursive: true, force: true });
      await rm(fixture.dir, { recursive: true, force: true });
    }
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
