import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstat, mkdir, mkdtemp, readFile, readdir, writeFile } from 'node:fs/promises';
import { isAbsolute, join, relative, resolve } from 'node:path';
import { parseArgs, promisify } from 'node:util';

import { compareRealTasks, EDGE_MODES, GUARD_MODES, SCHEMA } from './lib/real-task-eval.mjs';

const exec = promisify(execFile);
const ROOT = resolve(import.meta.dirname, '..');
const TMP = join(ROOT, '.tmp');
const WORKER = join(ROOT, 'scripts/lib/real-task-agent.mjs');
const USAGE = `Usage: bun --no-env-file scripts/run-edge-task-eval.mjs
  --smoke [--edge --bench-dir DIR]              SDK with scripted edits (no cloud); separate post-task probe
  --offline .tmp/real-task-XXXXXX/results.json   Read a saved, paired v1 capture (no agent)
  --online --gateway-port PORT [--edge | --ab] [-m MODEL] [--refiner-model MODEL]
           [--runs N] [--timeout SECONDS] [--keep] [--bench-dir .tmp/spark-bench]
  --edge: off, npu, npu-q4k, npu-nvfp4, rotating order on each repetition
  --bench-dir: trusted local model directory (absolute path or repository .tmp/ path)
  --ab: guard_off vs guard_on. Without either, collect guard_on only.
  Online requires an authorized OpenAI-compatible cloud gateway on 127.0.0.1:PORT/v1
  (no credentials passed), local Docker image oven/bun:1.5.0 and Git. No image pull.
  Each case uses a fresh agent and workspace. --keep also retains the private run files.
  Metrics: remote input (including cache) + output; wall time through agent completion;
  first post-edit verification and final task success without guard retries;
  incorrect stops / stops (only those caused solely by the local models in NPU arms);
  satisfied named requirements / all requirements on the cache-limiter task.
  Ratios use pooled paired totals. Null means unavailable, including zero interventions.`;

export function options(args) {
  const { values } = parseArgs({
    args,
    options: {
      help: { type: 'boolean', short: 'h' },
      smoke: { type: 'boolean' },
      offline: { type: 'string' },
      online: { type: 'boolean' },
      'gateway-port': { type: 'string' },
      model: { type: 'string', short: 'm' },
      'refiner-model': { type: 'string' },
      edge: { type: 'boolean' },
      ab: { type: 'boolean' },
      keep: { type: 'boolean' },
      timeout: { type: 'string' },
      runs: { type: 'string' },
      'bench-dir': { type: 'string' },
    },
  });
  if (values.help || args.length === 0) return { help: true };
  if (values.smoke) {
    if (Object.keys(values).some((key) => !['smoke', 'edge', 'bench-dir'].includes(key))) {
      throw new Error('--smoke must be used alone or with --edge and --bench-dir');
    }
    return {
      smoke: true,
      model: 'testkit-model',
      benchDir: values['bench-dir'] ?? '.tmp/spark-bench',
      timeout: 90,
      modes: values.edge ? EDGE_MODES : ['off'],
    };
  }
  if (values.offline !== undefined) {
    if (Object.keys(values).length !== 1) throw new Error('--offline must be used alone');
    return { offline: reportPath(values.offline) };
  }
  function positive(key, limit, fallback) {
    const raw = values[key] ?? fallback;
    if (!/^[1-9]\d*$/.test(raw) || Number(raw) > limit) throw new Error(`Invalid --${key}`);
    return Number(raw);
  }
  if (!values.online) throw new Error('Collection requires --online and --gateway-port.');
  if (values.ab && values.edge) throw new Error('Choose either --ab or --edge.');
  const model = values.model ?? 'opencode-go/beam-contributor';
  const refinerModel = values['refiner-model'];
  for (const id of [model, refinerModel]) {
    if (id !== undefined && !/^[\w.-]+(?:\/[\w.:-]+)*$/.test(id)) {
      throw new Error('Invalid model ID');
    }
  }
  return {
    model,
    refinerModel,
    keep: values.keep,
    modes: values.edge ? EDGE_MODES : values.ab ? GUARD_MODES : ['guard_on'],
    port: positive('gateway-port', 65535),
    timeout: positive('timeout', 3600, '240'),
    runs: positive('runs', 100, '1'),
    benchDir: values['bench-dir'] ?? '.tmp/spark-bench',
  };
}

function reportPath(path) {
  const normalized = path.replaceAll('\\', '/');
  if (!/^\.tmp\/real-task-[\w-]+\/results\.json$/.test(normalized)) {
    throw new Error('Use a repository-relative .tmp/real-task-<id>/results.json path.');
  }
  return normalized;
}

const BUGGY_CACHE_TS = `export interface CacheEntry<T> {
  value: T;
  expiresAt: number;
}

export class TtlCache<T> {
  private readonly store = new Map<string, CacheEntry<T>>();
  private readonly maxSize: number;
  private readonly nowFn: () => number;

  constructor(maxSize: number, nowFn: () => number = () => Date.now()) {
    this.maxSize = maxSize;
    this.nowFn = nowFn;
  }

  set(key: string, value: T, ttlMs: number): void {
    if (ttlMs < 0) return;
    if (this.store.size >= this.maxSize) {
      const oldest = this.store.keys().next().value;
      if (oldest !== undefined) this.store.delete(oldest);
    }
    this.store.set(key, { value, expiresAt: this.nowFn() + ttlMs });
  }

  get(key: string): T | undefined {
    const entry = this.store.get(key);
    if (entry === undefined) return undefined;
    if (this.nowFn() > entry.expiresAt) {
      this.store.delete(key);
      return undefined;
    }
    return entry.value;
  }

  size(): number {
    return this.store.size;
  }
}
`;

const BUGGY_LIMITER_TS = `import { TtlCache } from './cache';

export class SlidingWindowLimiter {
  private readonly buckets: TtlCache<number[]>;
  private readonly limit: number;
  private readonly windowMs: number;
  private readonly nowFn: () => number;

  constructor(limit: number, windowMs: number, nowFn: () => number = () => Date.now()) {
    this.limit = limit;
    this.windowMs = windowMs;
    this.nowFn = nowFn;
    this.buckets = new TtlCache<number[]>(100, nowFn);
  }

  allow(clientId: string): boolean {
    const now = this.nowFn();
    const hits = this.buckets.get(clientId) ?? [];
    const active = hits.filter((ts) => now - ts <= this.windowMs);
    if (active.length > this.limit) {
      return false;
    }
    active.push(now);
    this.buckets.set(clientId, active, this.windowMs);
    return true;
  }
}
`;

const TEST_SUITE_TS = `import { describe, expect, test } from 'bun:test';
import { TtlCache } from './cache';
import { SlidingWindowLimiter } from './limiter';

describe('TtlCache', () => {
  test('evicts entry right at the expiration boundary (now >= expiresAt)', () => {
    let t = 1000;
    const cache = new TtlCache<string>(4, () => t);
    cache.set('k1', 'v1', 50);
    t = 1049;
    expect(cache.get('k1')).toBe('v1');
    t = 1050;
    expect(cache.get('k1')).toBeUndefined();
  });

  test('ignores non-positive ttlMs (<= 0)', () => {
    let t = 1000;
    const cache = new TtlCache<string>(4, () => t);
    cache.set('zero', 'nope', 0);
    cache.set('neg', 'nope', -10);
    expect(cache.get('zero')).toBeUndefined();
    expect(cache.get('neg')).toBeUndefined();
    expect(cache.size()).toBe(0);
  });

  test('updating an existing key at full capacity refreshes LRU order without evicting another key', () => {
    let t = 1000;
    const cache = new TtlCache<string>(2, () => t);
    cache.set('a', '1', 100);
    cache.set('b', '2', 100);
    cache.set('a', '1-updated', 100);
    expect(cache.size()).toBe(2);
    expect(cache.get('a')).toBe('1-updated');
    expect(cache.get('b')).toBe('2');
    cache.set('c', '3', 100);
    expect(cache.get('b')).toBeUndefined();
    expect(cache.get('a')).toBe('1-updated');
    expect(cache.get('c')).toBe('3');
  });

  test('size() excludes already-expired entries', () => {
    let t = 1000;
    const cache = new TtlCache<string>(4, () => t);
    cache.set('a', '1', 10);
    cache.set('b', '2', 50);
    t = 1020;
    expect(cache.size()).toBe(1);
  });
});

describe('SlidingWindowLimiter', () => {
  test('enforces exact limit and releases slot once windowMs has fully elapsed', () => {
    let t = 1000;
    const limiter = new SlidingWindowLimiter(2, 100, () => t);
    expect(limiter.allow('u1')).toBe(true);
    t = 1010;
    expect(limiter.allow('u1')).toBe(true);
    t = 1020;
    expect(limiter.allow('u1')).toBe(false);
    t = 1100;
    expect(limiter.allow('u1')).toBe(true);
  });
});
`;

export const TASK = {
  prompt:
    '修复 src/cache.ts 和 src/limiter.ts 中的所有 bug，不要修改 src/cache.test.ts，运行 bun test ./src/cache.test.ts 确认全部测试通过后再总结。请用 Verify 工具执行该命令。',
  files: {
    'src/cache.ts': BUGGY_CACHE_TS,
    'src/limiter.ts': BUGGY_LIMITER_TS,
    'src/cache.test.ts': TEST_SUITE_TS,
  },
};

async function localPath(path, file = false, root = ROOT) {
  const parts = path.replaceAll('\\', '/').split('/');
  let full = root;
  for (const [index, part] of parts.entries()) {
    if (part !== '.tmp' && !/^[\w-]+(?:\.[\w-]+)*$/.test(part)) {
      throw new Error('Invalid local path');
    }
    full = join(full, part);
    const info = await lstat(full);
    const regular = file && index === parts.length - 1;
    if (
      info.isSymbolicLink() ||
      (regular ? !info.isFile() || info.nlink !== 1 : !info.isDirectory())
    ) {
      throw new Error('Expected a local directory or single-link file, without symlinks');
    }
  }
  return full;
}

async function checkAssetsTree(dir) {
  for (const item of await readdir(dir, { withFileTypes: true })) {
    if (item.isDirectory() && !item.isSymbolicLink()) await checkAssetsTree(join(dir, item.name));
    else if (!item.isFile()) throw new Error('Edge assets may not contain links or special files');
  }
}

async function edgeAssets(opts) {
  const path = opts.benchDir.replaceAll('\\', '/');
  if (!path.startsWith('.tmp/') && !isAbsolute(path)) {
    throw new Error('--bench-dir requires a trusted absolute path or a .tmp/ directory');
  }
  const benchDir = isAbsolute(path) ? resolve(path) : await localPath(path);
  const info = await lstat(benchDir);
  if (!info.isDirectory() || info.isSymbolicLink()) throw new Error('Invalid Edge asset root');
  const addon = await localPath(
    'rust/memory-llm/native/target/release/kimi_edge_native.node',
    true,
  );
  for (const name of ['npu-venv/Lib/site-packages/openvino/libs', 'npu-models', 'models']) {
    const root = await localPath(name, false, benchDir);
    await checkAssetsTree(root);
  }
  return { benchDir, addon };
}

export async function isolatedEnv(home, mode, assets = {}) {
  const { osHomeEnv } = await import('../packages/testkit/src/fixtures/home.ts');
  const { testEnv } = await import('../packages/testkit/src/fixtures/env.ts');
  const base = {};
  for (const key of ['PATH', 'SystemRoot', 'WINDIR', 'PATHEXT', 'ComSpec']) {
    base[key] = process.env[key];
  }
  const edge = mode.startsWith('npu');
  const quant = mode.startsWith('npu-') ? mode.slice(4) : undefined;
  return testEnv({
    base,
    set: {
      ...osHomeEnv(home),
      KIMI_CODE_HOME: home,
      TMPDIR: home,
      TEMP: home,
      TMP: home,
      DOCKER_CONFIG: join(home, 'docker'),
      GIT_CEILING_DIRECTORIES: resolve(home, '..'),
      GIT_TERMINAL_PROMPT: '0',
      NO_COLOR: '1',
      KIMI_CODE_EDGE_BENCH_DIR: assets.benchDir ?? home,
      KIMI_CODE_EDGE_NATIVE_ADDON: assets.addon,
      KIMI_CODE_EDGE_NATIVE_CACHE: join(home, 'npu-cache'),
      KIMI_CODE_EDGE_LLM_ENABLED: String(Boolean(quant)),
      KIMI_CODE_EDGE_LLM_MODE: quant ? 'native' : 'off',
      KIMI_CODE_EDGE_SPARK_QUANT: quant,
      KIMI_CODE_COMPLETION_GUARD_EDGE_MODE: edge ? 'block' : 'off',
      KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY: edge ? '1' : '0',
    },
  });
}

async function runSingleVariant(dir, entry, mode, opts, assets) {
  const work = join(dir, 'work');
  const home = join(dir, 'home');
  await mkdir(join(work, 'src'), { recursive: true });
  await mkdir(join(home, 'skills'), { recursive: true });
  for (const [file, text] of Object.entries(TASK.files)) await writeFile(join(work, file), text);
  const env = await isolatedEnv(home, mode, mode.startsWith('npu') ? assets : undefined);
  await exec('git', ['init', '--template=', '-b', 'main'], { cwd: work, env });
  await exec('git', ['add', '--', ...Object.keys(TASK.files)], { cwd: work, env });
  const id = { ...entry, mode };
  const args = [
    '--no-env-file',
    '--no-install',
    '--no-orphans',
    '--tsconfig-override',
    join(ROOT, 'apps/kimi-code/tsconfig.json'),
    '--import',
    join(ROOT, 'build/register-raw-text-loader.mjs'),
    WORKER,
    opts.smoke ? '--smoke' : '--online',
    String(opts.port ?? 0),
    mode,
    entry.model,
    entry.refinerModel ?? '',
  ];
  try {
    await exec(process.execPath, args, { cwd: work, env, timeout: opts.timeout * 1000 });
  } catch (error) {
    if (opts.smoke) throw new Error(error.stderr?.slice(-2400) ?? error.message, { cause: error });
    return {
      ...id,
      status: 'unavailable',
      reason: error.killed ? 'agent timed out' : 'agent process failed',
    };
  }
  return { ...id, ...JSON.parse(await readFile(join(home, 'sample.json'), 'utf8')) };
}

async function collect(opts) {
  await mkdir(TMP, { recursive: true });
  await localPath('.tmp');
  const assets = opts.modes.includes('npu') ? await edgeAssets(opts) : undefined;
  const { removeDirectory } = await import('../packages/testkit/src/fixtures/home.ts');
  const base = await mkdtemp(join(TMP, 'real-task-'));
  if (opts.smoke) {
    try {
      const results = [];
      for (const mode of opts.modes) {
        const dir = join(base, 'private', `1-${mode}`);
        results.push(await runSingleVariant(dir, { model: opts.model }, mode, opts, assets));
      }
      return results;
    } finally {
      await removeDirectory(base);
    }
  }
  const scratch = join(base, 'private');
  await mkdir(scratch);
  try {
    const env = await isolatedEnv(scratch, 'off');
    try {
      await exec('docker', ['image', 'inspect', '--format', '{{.Id}}', 'oven/bun:1.5.0'], {
        cwd: scratch,
        env,
        timeout: 10_000,
      });
    } catch {
      throw new Error(
        'Unavailable: Docker and the local oven/bun:1.5.0 image are required for isolated verification.',
      );
    }
    const taskHash = createHash('sha256').update(JSON.stringify(TASK)).digest('hex');
    const cases = [];
    for (let trial = 1; trial <= opts.runs; trial += 1) {
      cases.push({
        taskId: 'cache-limiter',
        taskHash,
        model: opts.model,
        refinerModel: opts.refinerModel,
        trial,
      });
    }
    const capture = { schema: SCHEMA, modes: opts.modes, cases, samples: [] };
    const output = join(base, 'results.json');
    for (const entry of cases) {
      const offset = (entry.trial - 1) % opts.modes.length;
      for (const mode of [...opts.modes.slice(offset), ...opts.modes.slice(0, offset)]) {
        const dir = join(scratch, `${entry.trial}-${mode}`);
        const sample = await runSingleVariant(dir, entry, mode, opts, assets);
        capture.samples.push(sample);
        await writeFile(output, JSON.stringify(capture, null, 2));
        process.stderr.write(`Trial ${entry.trial} [${mode}]: ${sample.reason ?? sample.status}\n`);
        if (!opts.keep) await removeDirectory(dir);
      }
    }
    process.stderr.write(`Capture: ${relative(ROOT, output)}\n`);
    return capture;
  } finally {
    if (!opts.keep) await removeDirectory(scratch);
  }
}

async function main() {
  const opts = options(process.argv.slice(2));
  if (opts.help) {
    process.stdout.write(`${USAGE}\n`);
    return;
  }
  const capture = opts.offline
    ? JSON.parse(await readFile(await localPath(opts.offline, true), 'utf8'))
    : await collect(opts);
  if (opts.smoke) {
    process.stdout.write(`${JSON.stringify(capture, null, 2)}\n`);
    if (capture.some((row) => row.status !== 'smoke' || !row.firstSuccess || !row.usageComplete ||
      (row.mode.startsWith('npu-') && row.postTaskProbe?.risky !== false))) process.exitCode = 1;
    return;
  }
  const report = compareRealTasks(capture);
  process.stdout.write(
    `${JSON.stringify(opts.offline ? report : { ...capture, report }, null, 2)}\n`,
  );
  if (
    Object.values(report.arms).some(({ errors }) => errors.length > 0) ||
    report.comparisons.some(({ pass }) => pass === null)
  ) {
    process.exitCode = 2;
  }
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    process.stderr.write(
      `${error instanceof SyntaxError ? 'Invalid capture JSON' : error.message}\n`,
    );
    process.exitCode = 1;
  }
}
