import { execFileSync, execSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { request as httpRequest } from 'node:http';
import { existsSync, realpathSync } from 'node:fs';
import { chmod, mkdir, mkdtemp, readFile, rename, rm, symlink, writeFile } from 'node:fs/promises';
import { createServer, type Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { basename, delimiter, dirname, join, resolve } from 'node:path';
import type { Readable } from 'node:stream';
import { text } from 'node:stream/consumers';
import { inflateSync } from 'node:zlib';

import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { ToolListChangedNotificationSchema } from '@modelcontextprotocol/sdk/types.js';
import { describe, expect, it } from 'bun:test';

import { TestkitError, WaitTimeoutError } from '#/errors';
import { kimiConfigToml, mergeKimiConfig } from '#/fixtures/config';
import { isolateProcessEnv, TEST_ENV_DEFAULTS, testEnv, UNIT_TEST_SWITCHES } from '#/fixtures/env';
import { createGitRepository, gitOutput } from '#/fixtures/git';
import { createTestHome, osHomeEnv, productRecords, PRODUCT_RECORD_MAX_BYTES, removeDirectory, shortPathOf, UNUSUAL_PATH_PART, type TestHome } from '#/fixtures/home';
import { fakeMcpServer, readMcpCalls, readMcpStarts, writeMcpConfig, type McpServerEntry } from '#/fixtures/mcp';
import { startFakeMcpHttpServer } from '#/fixtures/mcp-http';
import { BROKEN_DATA_URLS, dataUrl, mp4Header, ONE_PIXEL_PNG_BASE64, solidPng } from '#/fixtures/media';
import { installNetworkGuard, isLoopback, tcpTargetOf } from '#/fixtures/network';
import { createNormalizer, normalize } from '#/fixtures/normalize';
import { nodeShellCommand } from '#/fixtures/process';
import { deferred, gate, until, waitForEvent } from '#/fixtures/wait';
import { zipArchive, zipDirectory } from '#/fixtures/zip';

async function expectRejection(promise: Promise<unknown>, predicate: (error: unknown) => boolean): Promise<void> {
  const settled = await promise.then(
    () => {
      throw new Error('expected the promise to reject');
    },
    (error: unknown) => error,
  );
  expect(predicate(settled)).toBe(true);
}

function stderrText(stream: Readable | null): Promise<string> {
  if (stream === null) return Promise.resolve('');
  return text(stream);
}

function bump(counts: number[], index: number): void {
  counts[index] = (counts[index] ?? 0) + 1;
}

function failFirst(failures: number): () => { status: number; text: string } | undefined {
  let remaining = failures;
  return () => {
    remaining -= 1;
    return remaining >= 0 ? { status: 503, text: 'Temporarily unavailable' } : undefined;
  };
}

describe('testEnv', () => {
  it('drops KIMI_ variables, vendor keys and proxies, then applies the test defaults', () => {
    const env = testEnv({
      base: {
        PATH: '/usr/bin',
        KIMI_CODE_EXPERIMENTAL_FLAG: '1',
        KIMI_MODEL_NAME: 'real',
        OPENAI_API_KEY: 'sk-real',
        HTTPS_PROXY: 'http://proxy.example.test',
      },
    });
    expect(env).toEqual({ PATH: '/usr/bin', ...TEST_ENV_DEFAULTS });
  });

  it('keeps listed variables and applies overrides, including removals', () => {
    const env = testEnv({
      base: { KIMI_CODE_HOME: '/data', KIMI_SHELL_PATH: '/bin/zsh' },
      keep: ['KIMI_SHELL_PATH'],
      set: { KIMI_CODE_HOME: '/tmp/home', KIMI_DISABLE_TELEMETRY: undefined },
    });
    expect(env['KIMI_SHELL_PATH']).toBe('/bin/zsh');
    expect(env['KIMI_CODE_HOME']).toBe('/tmp/home');
    expect(env).not.toHaveProperty('KIMI_DISABLE_TELEMETRY');
  });

  it('applies the unit-test switches by default and drops them when each is set to undefined', () => {
    const switches = Object.keys(UNIT_TEST_SWITCHES);
    expect(switches.length).toBeGreaterThan(0);
    expect(testEnv({ base: {} })).toMatchObject(UNIT_TEST_SWITCHES);
    const productDefaults = testEnv({
      base: {},
      set: Object.fromEntries(switches.map((name) => [name, undefined])),
    });
    for (const name of switches) expect(productDefaults).not.toHaveProperty(name);
    expect(productDefaults['KIMI_DISABLE_TELEMETRY']).toBe('1');
  });

  it('drops inherited git variables and points git at the testkit configuration only', async () => {
    const env = testEnv({
      base: {
        PATH: '/usr/bin',
        GIT_DIR: '/work/repo/.git',
        GIT_WORK_TREE: '/work/repo',
        GIT_INDEX_FILE: '/work/repo/.git/index',
        GIT_CONFIG_GLOBAL: '/home/dev/.gitconfig',
        GIT_CONFIG_COUNT: '1',
        GIT_CONFIG_KEY_0: 'commit.gpgsign',
        GIT_CONFIG_VALUE_0: 'true',
        GIT_CONFIG_PARAMETERS: "'commit.gpgsign'='true'",
      },
    });
    expect(Object.keys(env).filter((name) => name.startsWith('GIT_')).toSorted()).toEqual(['GIT_CONFIG_GLOBAL', 'GIT_CONFIG_NOSYSTEM']);
    expect(env['GIT_CONFIG_NOSYSTEM']).toBe('1');
    expect(await readFile(env['GIT_CONFIG_GLOBAL']!, 'utf8')).toBe('[core]\n\texcludesFile = /dev/null\n\tattributesFile = /dev/null\n');
  });

  it('keeps the developer git configuration and the enclosing repository away from test repositories', async () => {
    const home = await createTestHome('testkit-git-isolation');
    try {
      const outer = join(home.root, 'outer');
      await createGitRepository(outer, { files: { 'outer.txt': 'outer\n' } });
      const outerRefs = gitOutput(outer, 'for-each-ref', '--format=%(refname) %(objectname)');
      const hooks = join(home.home, 'hooks');
      await mkdir(hooks);
      await writeFile(join(hooks, 'pre-commit'), '#!/bin/sh\nexit 1\n');
      await chmod(join(hooks, 'pre-commit'), 0o755);
      await writeFile(
        join(home.home, '.gitconfig'),
        `[commit]\n\tgpgsign = true\n[tag]\n\tgpgsign = true\n[gpg]\n\tprogram = ${join(home.root, 'missing-signer').replaceAll('\\', '/')}\n[core]\n\thooksPath = ${hooks.replaceAll('\\', '/')}\n`,
      );
      await mkdir(join(home.home, '.config', 'git'), { recursive: true });
      await writeFile(join(home.home, '.config', 'git', 'ignore'), 'ignored.txt\n');
      const env = testEnv({
        base: { ...process.env, ...osHomeEnv(home.home), GIT_DIR: join(outer, '.git'), GIT_INDEX_FILE: join(outer, '.git', 'index') },
      });
      const repo = home.workspace;
      const git = (...args: string[]): string =>
        execFileSync('git', ['-c', 'user.name=Probe', '-c', 'user.email=probe@example.com', ...args], { cwd: repo, env, encoding: 'utf8' }).trimEnd();

      git('init', '-q', '-b', 'main');
      await writeFile(join(repo, 'ignored.txt'), 'probe\n');
      expect(git('status', '--porcelain', '--untracked-files=all')).toBe('?? ignored.txt');
      git('add', 'ignored.txt');
      git('commit', '-q', '-m', 'first');
      git('tag', 'v1');

      expect(git('log', '--format=%s')).toBe('first');
      expect(git('tag', '--list')).toBe('v1');
      expect(gitOutput(outer, 'for-each-ref', '--format=%(refname) %(objectname)')).toBe(outerRefs);
    } finally {
      await home.remove();
    }
  });

  it('isolates process.env and restores it exactly', () => {
    process.env['KIMI_TESTKIT_PROBE'] = 'outer';
    const before = { ...process.env };
    const restore = isolateProcessEnv({ set: { TESTKIT_ADDED: 'yes' } });
    try {
      expect(process.env['KIMI_TESTKIT_PROBE']).toBeUndefined();
      expect(process.env['TESTKIT_ADDED']).toBe('yes');
      expect(process.env['KIMI_DISABLE_TELEMETRY']).toBe('1');
    } finally {
      restore();
    }
    expect({ ...process.env }).toEqual(before);
    delete process.env['KIMI_TESTKIT_PROBE'];
  });
});

describe('kimiConfigToml', () => {
  it('writes the product config keys in snake case and quotes keys that need it', () => {
    const toml = kimiConfigToml({
      defaultModel: 'e2e/stub',
      defaultPermissionMode: 'yolo',
      providers: { e2e: { type: 'kimi', baseUrl: 'http://127.0.0.1:1/v1', apiKey: 'sk-test', customHeaders: { 'X-Test': '1' } } },
      models: { 'e2e/stub': { provider: 'e2e', model: 'stub', maxContextSize: 128_000, capabilities: ['image_in'], extra: { default_effort: 'high' } } },
      loopControl: { max_attempts_per_step: 1 },
      hooks: [{ event: 'Stop', command: 'echo stopped' }],
    });
    expect(toml).toBe(
      [
        'default_model = "e2e/stub"',
        'default_permission_mode = "yolo"',
        '',
        '[providers.e2e]',
        'type = "kimi"',
        'base_url = "http://127.0.0.1:1/v1"',
        'api_key = "sk-test"',
        '',
        '[providers.e2e.custom_headers]',
        'X-Test = "1"',
        '',
        '[models."e2e/stub"]',
        'provider = "e2e"',
        'model = "stub"',
        'max_context_size = 128000',
        'capabilities = [ "image_in" ]',
        'default_effort = "high"',
        '',
        '[loop_control]',
        'max_attempts_per_step = 1',
        '',
        '[[hooks]]',
        'event = "Stop"',
        'command = "echo stopped"',
        '',
      ].join('\n'),
    );
  });

  it('appends raw text so tests can write a broken config on purpose', () => {
    const toml = kimiConfigToml({ defaultModel: 'm', raw: '[providers.broken\ntype = ' });
    expect(toml).toBe('default_model = "m"\n\n[providers.broken\ntype = \n');
  });

  it('merges configs so a test can extend a base config', () => {
    const merged = mergeKimiConfig(
      { defaultModel: 'a', providers: { one: { type: 'openai' } }, hooks: [{ event: 'Stop', command: 'x' }] },
      { providers: { two: { type: 'kimi' } }, hooks: [{ event: 'Notification', command: 'y' }], raw: '# trailing' },
    );
    expect(merged.defaultModel).toBe('a');
    expect(Object.keys(merged.providers ?? {})).toEqual(['one', 'two']);
    expect(merged.hooks?.map((hook) => hook['event'])).toEqual(['Stop', 'Notification']);
    expect(merged.raw).toBe('# trailing');
  });
});

describe('createTestHome', () => {
  it('creates separate home, data and workspace directories and removes them', async () => {
    const home = await createTestHome('testkit-self-test');
    expect(new Set([home.home, home.dataDir, home.workspace]).size).toBe(3);
    for (const path of [home.home, home.dataDir, home.workspace]) {
      expect(path.startsWith(home.root)).toBe(true);
      expect(existsSync(path)).toBe(true);
    }
    await home.remove();
    expect(existsSync(home.root)).toBe(false);
  });

  it('lists the logs and the files inside each session the product left in the data directory, named by a short session id', async () => {
    const home = await createTestHome('testkit-records');
    try {
      expect(await productRecords(home)).toEqual([]);
      const session = join(home.dataDir, 'sessions', 'wm_1', 'session_062f87fe-8ae5-4768-864b-3dbdca8414a1');
      const written = [
        join(home.dataDir, 'logs', 'kimi-code.log'),
        join(home.dataDir, 'logs', 'incidents', 'incident.json'),
        join(session, 'agents', 'main', 'wire.jsonl'),
        join(session, 'agents', 'agent-1', 'wire.jsonl'),
        join(session, 'logs', 'kimi-code.log'),
        join(session, 'state.json'),
        join(session, 'agents', 'main', 'file-history', 'blob@v1'),
        join(session, 'presence', '1234.json'),
        join(home.dataDir, 'sessions', '.index-cache', 'scan.json'),
        join(home.dataDir, 'sessions', '.index-dirty', 'session_062f87fe-8ae5-4768-864b-3dbdca8414a1.1796292527341'),
        join(home.dataDir, 'config.toml'),
        join(home.dataDir, 'session_index.jsonl'),
        join(home.dataDir, 'cache', 'query-store', 'cluster.meta.json'),
      ];
      for (const path of written) {
        await mkdir(dirname(path), { recursive: true });
        await writeFile(path, '{}\n');
      }
      const snapshots = join(home.root, 'product-records');
      const sessionSnapshot = join(snapshots, 'sessions', 'wm_1', 'session_062f87fe-8ae5-4768-864b-3dbdca8414a1');
      const records = await productRecords(home);
      expect(records).toEqual([
        { name: 'product-log-incidents/incident.json', path: join(snapshots, 'logs', 'incidents', 'incident.json') },
        { name: 'product-log-kimi-code.log', path: join(snapshots, 'logs', 'kimi-code.log') },
        { name: 'product-session-062f87fe/agents/agent-1/wire.jsonl', path: join(sessionSnapshot, 'agents', 'agent-1', 'wire.jsonl') },
        { name: 'product-session-062f87fe/agents/main/wire.jsonl', path: join(sessionSnapshot, 'agents', 'main', 'wire.jsonl') },
        { name: 'product-session-062f87fe/logs/kimi-code.log', path: join(sessionSnapshot, 'logs', 'kimi-code.log') },
        { name: 'product-session-062f87fe/state.json', path: join(sessionSnapshot, 'state.json') },
      ]);
      for (const record of records) expect('path' in record && (await readFile(record.path, 'utf8'))).toBe('{}\n');
    } finally {
      await home.remove();
    }
  });

  it('keeps what a product record held after the product replaces or removes the file', async () => {
    const home = await createTestHome('testkit-records');
    try {
      const session = join(home.dataDir, 'sessions', 'wm_1', 'session_062f87fe-8ae5-4768-864b-3dbdca8414a1');
      const state = join(session, 'state.json');
      const pending = join(session, 'state.json.tmp.17372.a475e11a');
      await mkdir(session, { recursive: true });
      await writeFile(state, '{"turn":1}\n');
      await writeFile(pending, '{"turn":2}\n');
      const records = await productRecords(home);
      await rename(pending, state);
      const held = await Promise.all(records.map(async (record) => [record.name, 'path' in record ? await readFile(record.path, 'utf8') : record.body]));
      expect(held).toEqual([
        ['product-session-062f87fe/state.json', '{"turn":1}\n'],
        ['product-session-062f87fe/state.json.tmp.17372.a475e11a', '{"turn":2}\n'],
      ]);
    } finally {
      await home.remove();
    }
  });

  it('names a product record over the size limit instead of attaching it', async () => {
    const home = await createTestHome('testkit-records');
    try {
      const wire = join(home.dataDir, 'sessions', 'wm_1', 'session_062f87fe-8ae5-4768-864b-3dbdca8414a1', 'agents', 'main', 'wire.jsonl');
      await mkdir(dirname(wire), { recursive: true });
      await writeFile(wire, Buffer.alloc(PRODUCT_RECORD_MAX_BYTES + 1));
      expect(await productRecords(home)).toEqual([
        {
          name: 'product-session-062f87fe/agents/main/wire.jsonl.too-large.txt',
          body: `${wire} was not attached: it has ${PRODUCT_RECORD_MAX_BYTES + 1} bytes, over the limit of ${PRODUCT_RECORD_MAX_BYTES} bytes.`,
        },
      ]);
    } finally {
      await home.remove();
    }
  });
});

const CAN_HOLD_A_PATH = process.platform === 'darwin' || process.platform === 'win32';

interface HeldPath {
  readonly path: string;
  release(): Promise<void>;
}

async function holdPathDeepIn(home: TestHome): Promise<HeldPath> {
  const deep = join(home.home, 'AppData', 'Local', 'Vendor', 'User Data', 'Default', 'Cache');
  await mkdir(deep, { recursive: true });
  let released = false;
  if (process.platform === 'win32') {
    const holder = spawn(process.execPath, ['-e', "console.log('ready'); setInterval(() => {}, 60_000);"], { cwd: deep });
    await new Promise<void>((resolve, reject) => {
      holder.stdout?.on('data', (chunk: Buffer) => {
        if (chunk.toString().includes('ready')) resolve();
      });
      holder.once('error', reject);
    });
    return {
      path: deep,
      release: async () => {
        if (!released) {
          holder.kill();
          released = true;
        }
      },
    };
  }
  const locked = join(deep, 'data_0');
  await writeFile(locked, 'x');
  execFileSync('chflags', ['uchg', locked]);
  return {
    path: locked,
    release: async () => {
      if (!released && existsSync(locked)) execFileSync('chflags', ['nouchg', locked]);
      released = true;
    },
  };
}

describe('removeDirectory', () => {
  it.skipIf(!CAN_HOLD_A_PATH)('gives up within seconds and names the path when something deep in the directory stays held', async () => {
    const home = await createTestHome('testkit-remove');
    const held = await holdPathDeepIn(home);
    try {
      const error: unknown = await removeDirectory(home.root).then(
        () => {},
        (error: unknown) => error,
      );
      expect(String(error)).toContain(home.root);
    } finally {
      await held.release();
      await home.remove();
    }
  }, 20_000);

  it.skipIf(!CAN_HOLD_A_PATH)('retries after failing on a held path and removes the directory once the path is released', async () => {
    const home = await createTestHome('testkit-remove');
    const held = await holdPathDeepIn(home);
    const removal = removeDirectory(home.root);
    try {
      let settled = false;
      void removal.then(
        () => {
          settled = true;
        },
        () => {
          settled = true;
        },
      );
      for (let i = 0; i < 60 && !settled; i += 1) {
        await new Promise((resolve) => setTimeout(resolve, 10));
      }
      expect(settled).toBe(false);
      expect(existsSync(held.path)).toBe(true);
      await held.release();
      await removal;
      expect(existsSync(home.root)).toBe(false);
    } finally {
      await held.release();
      await home.remove();
    }
  }, 20_000);
});

describe('nodeShellCommand', () => {
  it('runs the source unchanged through the platform shell, escapes and shell metacharacters included', () => {
    const source = 'process.stdout.write(JSON.stringify(["a\\nb", "say \\"hi\\"", "50% & $HOME > `x` | %PATH%"]))';
    const output = execSync(nodeShellCommand(source), { encoding: 'utf8' });
    expect(JSON.parse(output)).toEqual(['a\nb', 'say "hi"', '50% & $HOME > `x` | %PATH%']);
  });
});

describe('media fixtures', () => {
  it('builds a valid solid PNG of the requested size', () => {
    const png = solidPng(3, 2, [0, 128, 255, 255]);
    expect(png.subarray(0, 8)).toEqual(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
    expect(png.readUInt32BE(16)).toBe(3);
    expect(png.readUInt32BE(20)).toBe(2);
    const idatLength = png.readUInt32BE(33);
    const pixels = inflateSync(png.subarray(41, 41 + idatLength));
    expect(pixels.length).toBe(2 * (1 + 3 * 4));
    expect([...pixels.subarray(1, 5)]).toEqual([0, 128, 255, 255]);
  });

  it('ships a decodable one pixel PNG and an MP4 file type box', () => {
    const png = Buffer.from(ONE_PIXEL_PNG_BASE64, 'base64');
    expect(png.subarray(1, 4).toString('ascii')).toBe('PNG');
    expect(png.readUInt32BE(16)).toBe(1);
    expect(png.readUInt32BE(20)).toBe(1);
    const mp4 = mp4Header();
    expect(mp4.readUInt32BE(0)).toBe(mp4.length);
    expect(mp4.subarray(4, 8).toString('ascii')).toBe('ftyp');
  });

  it('builds data URLs and keeps the broken variants broken', () => {
    expect(dataUrl('image/png', Buffer.from('ab'))).toBe('data:image/png;base64,YWI=');
    expect(BROKEN_DATA_URLS.missingComma.includes(',')).toBe(false);
  });
});

describe('normalize', () => {
  it('numbers each distinct id by first appearance and keeps relations', () => {
    const value = normalize({
      first: '0f8fad5b-d9cb-469f-a165-70867728950e',
      again: 'see 0F8FAD5B-D9CB-469F-A165-70867728950E',
      second: '7c9e6679-7425-40de-944b-e07fc1f90ae7',
      at: '2026-11-18T07:40:32.123Z',
    });
    expect(value).toEqual({ first: '<uuid:1>', again: 'see <uuid:1>', second: '<uuid:2>', at: '<time>' });
  });

  it('replaces paths with tokens, including macOS private and Windows forms, and CRLF', () => {
    const value = normalize(
      ['/private/var/folders/x/home/a.txt', '/var/folders/x/home/b.txt', 'C:\\var\\folders\\x\\home', 'one\r\ntwo'],
      { paths: { '<home>': '/var/folders/x/home' } },
    );
    expect(value).toEqual(['<home>/a.txt', '<home>/b.txt', 'C:<home>', 'one\ntwo']);
  });

  it('tokenizes chosen keys and keeps numbering across calls of one normalizer', () => {
    const normalizer = createNormalizer({ idKeys: ['session_id'], timeKeys: ['created_at'] });
    expect(normalizer({ session_id: 'a', created_at: 17 }) as unknown).toEqual({ session_id: '<session_id:1>', created_at: '<time>' });
    expect(normalizer([{ session_id: 'b' }, { session_id: 'a' }])).toEqual([{ session_id: '<session_id:2>' }, { session_id: '<session_id:1>' }]);
  });
});

describe('wait helpers', () => {
  it('until resolves with the first ready value and times out with the last value', async () => {
    let calls = 0;
    await expect(until('third call', () => (++calls >= 3 ? calls : false), { intervalMs: 1 })).resolves.toBe(3);
    await expect(until('never', () => false, { timeoutMs: 20, intervalMs: 5 })).rejects.toThrow(
      /Timed out after 20 ms waiting for never \(last value: false\)/,
    );
  });

  it('waitForEvent settles once, unsubscribes, and reports what it waited for', async () => {
    let unsubscribed = 0;
    const settled = waitForEvent<number>(
      (settle) => {
        queueMicrotask(() => {
          settle(1);
          settle(2);
        });
        return () => {
          unsubscribed += 1;
        };
      },
      { timeoutMs: 1000, describe: () => 'a number' },
    );
    await expect(settled).resolves.toBe(1);
    expect(unsubscribed).toBe(1);
    const timedOut = waitForEvent<number>(() => () => {}, { timeoutMs: 10, describe: () => 'nothing' });
    await expect(timedOut).rejects.toBeInstanceOf(WaitTimeoutError);
  });

  it('deferred and gate settle exactly once', async () => {
    const value = deferred<number>();
    value.resolve(1);
    value.resolve(2);
    await expect(value.promise).resolves.toBe(1);
    expect(value.settled).toBe(true);
    const door = gate();
    expect(door.isOpen).toBe(false);
    door.open();
    await door.wait();
    expect(door.isOpen).toBe(true);
  });
});

describe('network guard', () => {
  it('resolves numeric port strings to the same TCP host as numeric ports', () => {
    for (const port of [443, '443', '00443', '0x1bb', '4e2', ' +443 ', '0', '65535']) {
      expect(tcpTargetOf([port, '127.0.0.1'])).toEqual({ host: '127.0.0.1', port });
    }
    expect(tcpTargetOf(['443'])).toEqual({ host: 'localhost', port: '443' });
    expect(tcpTargetOf(['443', ''])).toEqual({ host: 'localhost', port: '443' });
  });

  it('leaves IPC paths and invalid positional port strings to Node', () => {
    for (const path of ['./443', '-1', 'example.sock', String.raw`\\.\pipe\example`]) {
      expect(tcpTargetOf([path])).toBeUndefined();
    }
    expect(tcpTargetOf([{ path: '443' }])).toBeUndefined();
    for (const port of ['', '  ', '65536', '0.5', 'Infinity']) {
      expect(tcpTargetOf([port, '127.0.0.1'])).toBeUndefined();
    }
  });

  it('uses a TCP port when the options contain an empty IPC path', () => {
    const options = { host: '127.0.0.1', port: '443', path: '' };
    expect(tcpTargetOf([options])).toEqual({ host: '127.0.0.1', port: '443' });
    expect(tcpTargetOf([[options, null]])).toEqual({ host: '127.0.0.1', port: '443' });
  });

  it('recognizes the IPv4 loopback range only for valid IPv4 literals', () => {
    const loopback = [
      '127.0.0.1', '127.255.255.255', 'localhost', 'app.localhost', '::1', '[::1]', '0:0:0:0:0:0:0:1', '::ffff:127.0.0.1',
    ];
    const other = ['192.0.2.1', '127.example.test', '127.0.0.256', '[127.0.0.1]'];
    expect(loopback.filter(isLoopback)).toEqual(loopback);
    expect(other.filter(isLoopback)).toEqual([]);
  });

  it('fails a test that handled a blocked connection and clears the violation for the next test', async () => {
    const args = ['test', 'test-fixtures/test/network-guard.test.ts', '--timeout', '10000'];
    const probe = spawn(process.execPath, args, { cwd: resolve(import.meta.dirname, '..') });
    const [stdout, stderr, [code]] = await Promise.all([text(probe.stdout), text(probe.stderr), once(probe, 'close')]);
    const output = `${stdout}\n${stderr}`.replaceAll(/\x1B\[[0-9;]*m/g, '');
    expect(code).toBe(1);
    expect(output).toContain(
      'The test tried to reach 1 non-loopback address(es); tests must stay offline:\n- blocked.example.test:443',
    );
    expect(output).toContain('(fail) handles the connection error in the test body');
    expect(output).toContain('(fail) uninstalls a nested guard after inspecting the violation');
    expect(output).toContain('1 pass');
    expect(output).toContain('2 fail');
  });

  it('lets loopback connections through', async () => {
    const sockets = new Set<Socket>();
    const server = createServer((socket) => {
      sockets.add(socket);
      socket.end('ok');
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    const address = server.address();
    if (address === null || typeof address === 'string') throw new Error('no port');
    const guard = installNetworkGuard();
    try {
      await expect(get(`http://127.0.0.1:${address.port}/`)).resolves.toBe('connected');
      expect(guard.violations()).toEqual([]);
    } finally {
      guard.uninstall();
      for (const socket of sockets) socket.destroy();
      await new Promise<void>((resolve) => server.close(() =>{  resolve(); }));
    }
  });
});

describe('fake MCP server', () => {
  it('answers the official MCP client over stdio and logs every call', async () => {
    const home = await createTestHome('fake-mcp');
    try {
      const callLog = join(home.root, 'mcp-calls.jsonl');
      const entry = fakeMcpServer('docs', {
        callLog,
        tools: [
          { name: 'search', description: 'Search the docs.', inputSchema: { properties: { query: { type: 'string' } }, required: ['query'] }, reply: 'found 2 pages' },
          { name: 'ping' },
        ],
      });
      const client = new Client({ name: 'testkit-test', version: '0.0.0' });
      await client.connect(new StdioClientTransport({ command: entry.command, args: [...entry.args] }));
      try {
        expect((await client.listTools()).tools).toEqual([
          { name: 'search', description: 'Search the docs.', inputSchema: { type: 'object', properties: { query: { type: 'string' } }, required: ['query'] } },
          { name: 'ping', inputSchema: { type: 'object', properties: {} } },
        ]);
        expect(await client.callTool({ name: 'search', arguments: { query: 'cache' } })).toMatchObject({ content: [{ type: 'text', text: 'found 2 pages' }] });
        expect(await client.callTool({ name: 'ping', arguments: {} })).toMatchObject({ content: [{ type: 'text', text: 'ping done' }] });
        expect(await client.callTool({ name: 'missing', arguments: {} })).toMatchObject({ isError: true });
      } finally {
        await client.close();
      }
      expect(await readMcpCalls(callLog)).toEqual([
        { server: 'docs', tool: 'search', arguments: { query: 'cache' } },
        { server: 'docs', tool: 'ping', arguments: {} },
        { server: 'docs', tool: 'missing', arguments: {} },
      ]);
    } finally {
      await home.remove();
    }
  });

  it('writes the mcp.json that the product reads, and reads no calls before the first one', async () => {
    const home = await createTestHome('fake-mcp-config');
    try {
      const entry = fakeMcpServer('docs', { tools: [{ name: 'ping' }] });
      const path = await writeMcpConfig(join(home.dataDir, 'mcp.json'), { docs: entry });
      expect(JSON.parse(await readFile(path, 'utf8'))).toEqual({ mcpServers: { docs: { command: process.execPath, args: [...entry.args] } } });
      expect(await readMcpCalls(join(home.root, 'never-written.jsonl'))).toEqual([]);
    } finally {
      await home.remove();
    }
  });

  it('renders replies from the call arguments, its environment, its cwd and the client name', async () => {
    const home = await createTestHome('fake-mcp-replies');
    try {
      const structured = { rows: [{ id: 1 }], total: 1 };
      const entry = fakeMcpServer('replies', {
        tools: [
          { name: 'echo', reply: { text: { argument: 'text' } } },
          { name: 'read_env', reply: { text: { envNamedBy: 'name' } } },
          { name: 'get_cwd', reply: { text: { cwd: true } } },
          { name: 'whoami', reply: { text: { clientName: true } } },
          { name: 'boom', reply: { text: 'boom!', isError: true } },
          { name: 'structured', reply: { structuredContent: structured, meta: { 'example.com/trace': 'abc123' } } },
        ],
      });
      const client = await connectStdio(entry, { cwd: home.workspace, env: { ...testEnv(), EXAMPLE_VALUE: 'from-env' } });
      try {
        const call = (name: string, args: Record<string, unknown> = {}) => client.callTool({ name, arguments: args });
        expect(await call('echo', { text: 'hello' })).toEqual({ content: [{ type: 'text', text: 'hello' }] });
        expect(await call('read_env', { name: 'EXAMPLE_VALUE' })).toEqual({ content: [{ type: 'text', text: 'from-env' }] });
        expect(await call('read_env', { name: 'EXAMPLE_MISSING' })).toEqual({ content: [{ type: 'text', text: '' }] });
        expect(await call('whoami')).toEqual({ content: [{ type: 'text', text: 'testkit-test' }] });
        expect(await call('boom')).toEqual({ content: [{ type: 'text', text: 'boom!' }], isError: true });
        expect(await call('structured')).toEqual({ content: [], structuredContent: structured, _meta: { 'example.com/trace': 'abc123' } });
        const cwd = await call('get_cwd');
        expect(cwd.content).toEqual([{ type: 'text', text: expect.any(String) }]);
        expect(realpathSync((cwd.content as Array<{ text: string }>)[0]!.text)).toBe(realpathSync(home.workspace));
      } finally {
        await client.close();
      }
    } finally {
      await home.remove();
    }
  });

  it('logs where it started, then fails or exits on cue', async () => {
    const home = await createTestHome('fake-mcp-lifecycle');
    try {
      const startLog = join(home.root, 'mcp-starts.jsonl');
      const failing = new StdioClientTransport({ ...stdioParams(fakeMcpServer('broken', { tools: [], startLog, exitBeforeConnect: { code: 2, stderr: 'fatal: missing API token' } })), stderr: 'pipe' });
      const stderr = stderrText(failing.stderr as Readable | null);
      await expectRejection(new Client({ name: 'testkit-test', version: '0.0.0' }).connect(failing), () => true);
      expect(await stderr).toContain('fatal: missing API token');

      const replying = await connectStdio(fakeMcpServer('replying', { tools: [{ name: 'exit_after_reply', reply: 'bye', exitAfterReply: { code: 0 } }] }));
      const repliedThenClosed = closed(replying);
      expect(await replying.callTool({ name: 'exit_after_reply', arguments: {} })).toEqual({ content: [{ type: 'text', text: 'bye' }] });
      await repliedThenClosed;

      const exitSignal = join(home.root, 'exit');
      const crashing = await connectStdio(fakeMcpServer('crashing', { tools: [{ name: 'ping' }], exitAfterConnect: { whenFile: exitSignal } }));
      const crashed = closed(crashing);
      expect(await crashing.callTool({ name: 'ping', arguments: {} })).toEqual({ content: [{ type: 'text', text: 'ping done' }] });
      await writeFile(exitSignal, '');
      await crashed;

      expect((await readMcpStarts(startLog)).map((start) => start.server)).toEqual(['broken']);
      expect(realpathSync((await readMcpStarts(startLog))[0]!.cwd)).toBe(realpathSync(process.cwd()));
    } finally {
      await home.remove();
    }
  });

  it('can leave tools/list unanswered so the client times out', async () => {
    const client = await connectStdio(fakeMcpServer('hanging', { tools: [{ name: 'ping' }], hangListTools: true }));
    try {
      await expectRejection(client.listTools(undefined, { timeout: 200 }), (error: unknown) => {
        expect(String(error)).toMatch(/timed out/i);
        return true;
      });
      expect(await client.callTool({ name: 'ping', arguments: {} })).toEqual({ content: [{ type: 'text', text: 'ping done' }] });
    } finally {
      await client.close();
    }
  });

  it('hands out tools/list in pages and refuses a cursor it never issued', async () => {
    const client = await connectStdio(fakeMcpServer('paged', { tools: [{ name: 'search' }, { name: 'read' }, { name: 'write' }], toolsPerPage: 2 }));
    try {
      const first = await client.listTools();
      expect(first.tools.map((tool) => tool.name)).toEqual(['search', 'read']);
      const second = await client.listTools({ cursor: first.nextCursor });
      expect(second.tools.map((tool) => tool.name)).toEqual(['write']);
      expect(second.nextCursor).toBeUndefined();
      await expect(client.listTools({ cursor: 'made-up' })).rejects.toThrow('Unknown cursor made-up');
    } finally {
      await client.close();
    }
  });

  it('serves every streamable HTTP client its own session and announces tool changes to each', async () => {
    const server = await startFakeMcpHttpServer({ tools: [{ name: 'echo', reply: { text: { argument: 'text' } } }] });
    const clients = [await connectHttp(server.url), await connectHttp(server.url)];
    try {
      const announced = clients.map(() => 0);
      clients.forEach((client, index) => {
        client.setNotificationHandler(ToolListChangedNotificationSchema, () => {
          bump(announced, index);
        });
      });
      expect(await clients[1]!.callTool({ name: 'echo', arguments: { text: 'second session' } })).toEqual({ content: [{ type: 'text', text: 'second session' }] });

      server.addTool({ name: 'added', description: 'Initial description' });
      await until('both clients hear about the added tool', () => announced.every((count) => count === 1));
      expect((await clients[0]!.listTools()).tools.map((tool) => tool.name)).toEqual(['echo', 'added']);
      server.updateTool('added', { description: 'Updated description' });
      await until('both clients hear about the updated tool', () => announced.every((count) => count === 2));
      expect((await clients[0]!.listTools()).tools.find((tool) => tool.name === 'added')?.description).toBe('Updated description');
      server.removeTool('added');
      await until('both clients hear about the removed tool', () => announced.every((count) => count === 3));
      expect((await clients[1]!.listTools()).tools.map((tool) => tool.name)).toEqual(['echo']);
      expect(server.requests.filter((request) => request.rpcMethods.includes('initialize'))).toHaveLength(2);
    } finally {
      await Promise.all(clients.map((client) => client.close()));
      await server.close();
    }
  });

  it('turns away requests without the bearer token and lets the test answer a request itself', async () => {
    const server = await startFakeMcpHttpServer({
      tools: [{ name: 'ping' }],
      bearerToken: 'good-token',
      intercept: failFirst(1),
    });
    try {
      await expectRejection(connectHttp(server.url, 'good-token'), (error: unknown) => {
        expect(error).toMatchObject({ code: 503 });
        return true;
      });
      await expectRejection(connectHttp(server.url), (error: unknown) => {
        expect(error).toMatchObject({ code: 401 });
        return true;
      });
      const client = await connectHttp(server.url, 'good-token');
      try {
        expect(await client.callTool({ name: 'ping', arguments: {} })).toEqual({ content: [{ type: 'text', text: 'ping done' }] });
      } finally {
        await client.close();
      }
      expect(server.requests[0]).toMatchObject({ method: 'POST', path: '/mcp', rpcMethods: ['initialize'] });
    } finally {
      await server.close();
    }
  });
});

function stdioParams(entry: McpServerEntry): { command: string; args: string[] } {
  return { command: entry.command, args: [...entry.args] };
}

async function connectStdio(entry: McpServerEntry, options: { cwd?: string; env?: Record<string, string> } = {}): Promise<Client> {
  const client = new Client({ name: 'testkit-test', version: '0.0.0' });
  await client.connect(new StdioClientTransport({ ...stdioParams(entry), ...options }));
  return client;
}

async function connectHttp(url: string, bearerToken?: string): Promise<Client> {
  const client = new Client({ name: 'testkit-test', version: '0.0.0' });
  const headers = bearerToken === undefined ? undefined : { authorization: `Bearer ${bearerToken}` };
  await client.connect(new StreamableHTTPClientTransport(new URL(url), { requestInit: { headers } }));
  return client;
}

function closed(client: Client): Promise<void> {
  return new Promise((resolve) => {
    client.onclose = resolve;
  });
}

function get(url: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const request = httpRequest(url, (response) => {
      response.resume();
      resolve('connected');
    });
    request.on('error', (error) => {
      if ((error as NodeJS.ErrnoException).code === 'HPE_INVALID_CONSTANT') resolve('connected');
      else reject(error);
    });
    request.end();
  });
}


describe('zip fixtures', () => {
  it('zips a directory under slash-separated names in sorted order, with an entry per folder', async () => {
    const root = await mkdtemp(join(tmpdir(), 'zip-directory-'));
    try {
      await mkdir(join(root, 'skills', 'demo'), { recursive: true });
      await writeFile(join(root, 'skills', 'demo', 'SKILL.md'), 'hi');
      await writeFile(join(root, 'kimi.plugin.json'), '{"name":"demo"}');

      expect(Buffer.from(await zipDirectory(root))).toEqual(Buffer.from(zipArchive({
        'kimi.plugin.json': '{"name":"demo"}',
        'skills/': '',
        'skills/demo/': '',
        'skills/demo/SKILL.md': 'hi',
      })));
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  it('keeps every file of a directory in name order, also numeric names and names an object key would swallow', async () => {
    const root = await mkdtemp(join(tmpdir(), 'zip-directory-names-'));
    try {
      for (const name of ['2', '10', '__proto__']) await writeFile(join(root, name), name);

      const archive = Buffer.from(await zipDirectory(root));
      const names: string[] = [];
      for (let offset = 0; archive.readUInt32LE(offset) === 0x04034b50;) {
        const nameLength = archive.readUInt16LE(offset + 26);
        names.push(archive.toString('utf8', offset + 30, offset + 30 + nameLength));
        offset += 30 + nameLength + archive.readUInt32LE(offset + 18);
      }

      expect(names).toEqual(['10', '2', '__proto__']);
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });
});

describe('fake MCP shim', () => {
  it('launches a PATH shim with exact arguments and reports a server failure', async () => {
    const home = await createTestHome('fake-mcp-shim');
    const pathKey = Object.keys(process.env).find((key) => key.toLowerCase() === 'path') ?? 'PATH';
    const previousPath = process.env[pathKey];
    try {
      const binDir = join(home.root, 'bin');
      const argvLog = join(home.root, 'argv.json');
      const startLog = join(home.root, 'starts.jsonl');
      const callLog = join(home.root, 'calls.jsonl');
      const entry = fakeMcpServer('shim', {
        shim: { binDir, argvLog, args: ['two words', '你好 世界'] },
        startLog,
        callLog,
        tools: [{ name: 'ping', reply: 'shim reached' }],
      });
      expect(entry.command).toMatch(/^fake-mcp-shim-[a-f0-9-]+$/);
      const script = await readFile(join(binDir, `${entry.command}${process.platform === 'win32' ? '.cmd' : ''}`));
      expect([...script].every((byte) => byte < 128)).toBe(true);
      process.env[pathKey] = [binDir, previousPath].filter((value) => value !== undefined).join(delimiter);
      const client = new Client({ name: 'testkit-test', version: '0.0.0' });
      try {
        await client.connect(new StdioClientTransport({ ...stdioParams(entry), env: { ...testEnv(), ...entry.env } }));
        expect(await client.callTool({ name: 'ping', arguments: {} })).toEqual({ content: [{ type: 'text', text: 'shim reached' }] });
        expect(JSON.parse(await readFile(argvLog, 'utf8'))).toEqual([entry.args[0], 'two words', '你好 世界']);
        expect(await readMcpCalls(callLog)).toEqual([{ server: 'shim', tool: 'ping', arguments: {} }]);
        expect((await readMcpStarts(startLog)).map(({ server }) => server)).toEqual(['shim']);
      } finally {
        await client.close();
      }

      const failing = fakeMcpServer('broken-shim', {
        shim: { binDir, argvLog, args: ['two words', '你好 世界'] },
        tools: [],
        exitBeforeConnect: { code: 2, stderr: 'shim server failed' },
      });
      const transport = new StdioClientTransport({ ...stdioParams(failing), env: { ...testEnv(), ...failing.env }, stderr: 'pipe' });
      const stderr = text(transport.stderr as Readable);
      const brokenClient = new Client({ name: 'testkit-test', version: '0.0.0' });
      try {
        await expect(brokenClient.connect(transport)).rejects.toThrow();
        expect(await stderr).toContain('shim server failed');
        expect(JSON.parse(await readFile(argvLog, 'utf8'))).toEqual([failing.args[0], 'two words', '你好 世界']);
      } finally {
        await brokenClient.close();
      }
    } finally {
      if (previousPath === undefined) delete process.env[pathKey];
      else process.env[pathKey] = previousPath;
      await home.remove();
    }
  }, 20_000);
});

describe('shortPathOf', () => {
  it.skipIf(process.platform !== 'win32')('spells a folder named with spaces, %TEMP% and non-ASCII characters in 8.3 form that opens the same folder', async () => {
    const folder = await mkdtemp(join(tmpdir(), `long folder %TEMP%${UNUSUAL_PATH_PART}-`));
    await writeFile(join(folder, 'probe.txt'), 'same folder');
    const shortPath = shortPathOf(folder);
    expect(basename(shortPath)).toMatch(/~\d/);
    expect(shortPath.includes(UNUSUAL_PATH_PART)).toBe(false);
    expect(realpathSync.native(shortPath)).toBe(realpathSync.native(folder));
    expect(await readFile(join(shortPath, 'probe.txt'), 'utf8')).toBe('same folder');
  });

  it.skipIf(process.platform === 'win32')('refuses to give an 8.3 short name off Windows', () => {
    expect(() => shortPathOf(tmpdir())).toThrow(TestkitError);
  });
});
