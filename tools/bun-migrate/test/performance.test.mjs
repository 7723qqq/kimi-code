import { describe, expect, it } from 'bun:test';
import { globSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
/**
 * Performance regression guards.
 *
 * These do not assert exact multipliers — a busy machine would make the suite
 * flaky. They assert the direction each rule claims, so a rule that says
 * "speed" cannot silently start being slower, and a rule that says
 * "report-only because it measured slower" keeps that property.
 *
 * The full numbers live in PERFORMANCE.md. This file only checks the sign.
 */
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os, { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const nodeAvailable = (() => Bun.spawnSync(['node', '--version']).exitCode === 0)();

/**
 * The object entry containing a marker line, from that line through the closing
 * `},`.
 *
 * A note qualifying a pairing sits on a different line from its `bun:` key, so
 * searching line by line finds the key and misses the note — the assertion that
 * the rule table states interoperability instead of byte equality failed on a
 * correct table for exactly that reason.
 */
function entryText(source, marker) {
  const lines = source.split('\n');
  const start = lines.findIndex((line) => line.includes(marker));
  if (start < 0) return '';
  const out = [lines[start]];
  for (let index = start + 1; index < lines.length; index += 1) {
    out.push(lines[index]);
    if (/^\s*\},?\s*$/.test(lines[index])) break;
  }
  return out.join('\n');
}

function median(values) {
  const sorted = values.toSorted((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
}

/**
 * Interleave two benchmarks round by round and take the median per-round ratio.
 *
 * Measuring all of A then all of B lets a scheduling spike or another parallel
 * test file land entirely on one side; alternating the order keeps both sides
 * under the same load. This is what makes the speed direction assertions usable
 * when `bun test` runs the whole suite concurrently.
 */
function interleavedRatio(fnA, fnB, iterations, rounds = 7) {
  for (let i = 0; i < Math.max(3, iterations / 10); i += 1) {
    fnA();
    fnB();
  }
  const measure = (fn) => {
    const t0 = Bun.nanoseconds();
    for (let i = 0; i < iterations; i += 1) fn();
    return (Bun.nanoseconds() - t0) / iterations;
  };
  const ratios = [];
  for (let round = 0; round < rounds; round += 1) {
    if (round % 2 === 0) {
      const a = measure(fnA);
      const b = measure(fnB);
      ratios.push(a / b);
    } else {
      const b = measure(fnB);
      const a = measure(fnA);
      ratios.push(a / b);
    }
  }
  return median(ratios);
}

function benchSync(fn, iterations, rounds = 5) {
  for (let i = 0; i < Math.max(3, iterations / 10); i += 1) fn();
  const samples = [];
  for (let round = 0; round < rounds; round += 1) {
    const t0 = Bun.nanoseconds();
    for (let i = 0; i < iterations; i += 1) fn();
    samples.push((Bun.nanoseconds() - t0) / iterations);
  }
  return median(samples);
}

async function benchAsync(fn, iterations, rounds = 5) {
  for (let i = 0; i < Math.max(3, iterations / 10); i += 1) await fn();
  const samples = [];
  for (let round = 0; round < rounds; round += 1) {
    const t0 = Bun.nanoseconds();
    for (let i = 0; i < iterations; i += 1) await fn();
    samples.push((Bun.nanoseconds() - t0) / iterations);
  }
  return median(samples);
}

describe('speed claims hold', () => {
  it('Bun.CryptoHasher beats createHash', () => {
    const text = 'x'.repeat(1000);
    const nodePer = benchSync(
      () => require('node:crypto').createHash('sha256').update(text).digest('hex'),
      400,
    );
    const bunPer = benchSync(() => Bun.CryptoHasher.hash('sha256', text, 'hex'), 400);
    expect(nodePer / bunPer).toBeGreaterThan(1.1);
  });

  it('the one-shot static form beats the constructor chain it replaces', () => {
    const text = 'x'.repeat(256);
    const classPer = benchSync(
      () => new Bun.CryptoHasher('sha256').update(text).digest('hex'),
      400,
    );
    const staticPer = benchSync(() => Bun.CryptoHasher.hash('sha256', text, 'hex'), 400);
    expect(classPer / staticPer).toBeGreaterThan(1.1);
  });

  it('Bun.gzipSync beats gzipSync', () => {
    const text = 'compressible '.repeat(100);
    const nodeGzip = () => require('node:zlib').gzipSync(text);
    // The rule wraps Bun's Uint8Array in a Buffer; measure the rewrite, not the raw call.
    const bunGzip = () => Buffer.from(Bun.gzipSync(text));
    // Bun 1.5 narrowed this margin: the test payload now measures about 1.39x,
    // so the assertion guards the remaining win without claiming the old 34x.
    const ratio = interleavedRatio(nodeGzip, bunGzip, 200, 7);
    expect(ratio).toBeGreaterThan(1.1);
  });

  it('Bun.stripANSI beats stripVTControlCharacters', () => {
    const text = '\u001B[31mred\u001B[0m '.repeat(20);
    const nodePer = benchSync(() => require('node:util').stripVTControlCharacters(text), 800);
    const bunPer = benchSync(() => Bun.stripANSI(text), 800);
    expect(nodePer / bunPer).toBeGreaterThan(2);
  });

  it('Bun.Glob beats globSync on a populated directory', async () => {
    const dir = await mkdtemp(join(os.tmpdir(), 'perfglob-'));
    try {
      for (let i = 0; i < 200; i += 1) await writeFile(join(dir, `f${i}.yaml`), '');
      const nodePer = benchSync(() => globSync('*.yaml', { cwd: dir }), 30);
      const bunPer = benchSync(() => [...new Bun.Glob('*.yaml').scanSync({ cwd: dir })], 30);
      expect(nodePer / bunPer).toBeGreaterThan(1.2);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe('report-only claims hold', () => {
  it('Bun.write is not faster than writeFile', async () => {
    const dir = await mkdtemp(join(os.tmpdir(), 'perfwrite-'));
    try {
      const target = join(dir, 't.txt');
      const body = 'y'.repeat(100_000);
      const nodePer = await benchAsync(() => writeFile(target, body), 40);
      const bunPer = await benchAsync(() => Bun.write(target, body), 40);
      expect(nodePer / bunPer).toBeLessThan(1.2);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('Bun.file().text() is not faster than readFile', async () => {
    const dir = await mkdtemp(join(os.tmpdir(), 'perfread-'));
    try {
      const file = join(dir, 'r.txt');
      await writeFile(file, 'z'.repeat(1000));
      const nodePer = await benchAsync(
        () => require('node:fs/promises').readFile(file, 'utf8'),
        200,
      );
      const bunPer = await benchAsync(() => Bun.file(file).text(), 200);
      expect(nodePer / bunPer).toBeLessThan(1.2);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('raw deflate bytes diverge even on a 5-byte payload on Bun 1.5', () => {
    if (!nodeAvailable)
      throw new Error(
        'node must be on PATH: a differential case that skips reports a pass it did not earn',
      );
    const hex = (engine, size) => {
      const source =
        engine === 'node'
          ? `const {deflateRawSync}=require('node:zlib');console.log(Buffer.from(deflateRawSync('x'.repeat(${size}))).toString('hex'));`
          : `console.log(Buffer.from(Bun.deflateSync('x'.repeat(${size}))).toString('hex'));`;
      return Bun.spawnSync([engine, '-e', source]).stdout.toString().trim();
    };
    expect(hex('bun', 1)).toBe(hex('node', 1));
    expect(hex('bun', 5)).not.toBe(hex('node', 5));
    expect(hex('bun', 5000)).not.toBe(hex('node', 5000));
  });

  it('Bun.deepEquals still ignores an undefined-valued key', () => {
    expect(Bun.deepEquals({ a: undefined }, {})).toBe(true);
    expect(require('node:util').isDeepStrictEqual({ a: undefined }, {})).toBe(false);
  });
});

describe('the speed evidence is measured the way it is documented', () => {
  it('compares implementations in one process, not two', () => {
    const source = [
      "const { createHash } = require('node:crypto');",
      "const buf = 'x'.repeat(1024);",
      'let t = Bun.nanoseconds();',
      'for (let i = 0; i < 300; i += 1) createHash("sha256").update(buf).digest("hex");',
      'const nodePer = (Bun.nanoseconds() - t) / 300;',
      't = Bun.nanoseconds();',
      'for (let i = 0; i < 300; i += 1) Bun.CryptoHasher.hash("sha256", buf, "hex");',
      'const bunPer = (Bun.nanoseconds() - t) / 300;',
      'process.stdout.write(JSON.stringify({ nodePer, bunPer }));',
    ].join('\n');
    const result = Bun.spawnSync(['bun', '-e', source]);
    const measured = JSON.parse(result.stdout.toString().trim());
    expect(measured.nodePer).toBeGreaterThan(measured.bunPer);
  });

  it('reaches parity or better for sha512 and md5 at a high iteration count', () => {
    const source = [
      "const { createHash } = require('node:crypto');",
      'const med = (a) => a.toSorted((x, y) => x - y)[Math.floor(a.length / 2)];',
      'function bench(fn, iters) {',
      '  const t0 = Bun.nanoseconds();',
      '  for (let i = 0; i < iters; i += 1) fn();',
      '  return (Bun.nanoseconds() - t0) / iters;',
      '}',
      'const out = {};',
      'for (const algo of ["sha512", "md5"]) {',
      '  const buf = "x".repeat(64);',
      '  const node = () => createHash(algo).update(buf).digest("hex");',
      '  const bun = () => Bun.CryptoHasher.hash(algo, buf, "hex");',
      '  for (let i = 0; i < 200; i += 1) { node(); bun(); }',
      '  const ratios = [];',
      '  for (let r = 0; r < 7; r += 1) {',
      '    const n = r % 2 === 0 ? bench(node, 2000) : null;',
      '    const b = bench(bun, 2000);',
      '    const nn = n ?? bench(node, 2000);',
      '    ratios.push(nn / b);',
      '  }',
      '  out[algo] = med(ratios);',
      '}',
      'process.stdout.write(JSON.stringify(out));',
    ].join('\n');
    const result = Bun.spawnSync(['bun', '-e', source]);
    const ratios = JSON.parse(result.stdout.toString().trim());
    expect(ratios.sha512).toBeGreaterThan(0.9);
    expect(ratios.md5).toBeGreaterThan(0.9);
  });

  it('the per-file scan cost does not grow super-linearly', () => {
    const root = mkdtempSync(join(tmpdir(), 'perf-'));
    try {
      const sizes = [100, 400];
      const roots = [];
      for (const size of sizes) {
        const dir = join(root, `p${size}`);
        roots.push(dir);
        for (let index = 0; index < size; index += 1) {
          const moduleDir = join(dir, 'src', `m${index % 20}`);
          mkdirSync(moduleDir, { recursive: true });
          writeFileSync(
            join(moduleDir, `f${index}.js`),
            "import { createHash } from 'node:crypto';\nexport const a = (t) => createHash('sha256').update(t).digest('hex');\n",
          );
        }
        writeFileSync(
          join(dir, 'package.json'),
          '{"name":"p","version":"1.0.0","type":"module"}\n',
        );
      }
      // Run both scans inside one process, interleaved, after a warm-up. Spawning
      // a fresh CLI per size measured process startup and parallel-suite scheduling
      // noise more than the per-file scan cost.
      const src = pathToFileURL(join(import.meta.dir, '..', 'src')).href;
      const child = `
        const { loadProject } = await import(${JSON.stringify(`${src}/project.mjs`)});
        const { createJournal } = await import(${JSON.stringify(`${src}/journal.mjs`)});
        const { applySourceLayer } = await import(${JSON.stringify(`${src}/layers/source.mjs`)});
        const roots = ${JSON.stringify(roots)};
        const med = (a) => a.toSorted((x, y) => x - y)[Math.floor(a.length / 2)];
        function run(root) {
          const project = loadProject(root);
          const journal = createJournal(['source']);
          applySourceLayer(project, journal);
          return journal.changes.length;
        }
        run(roots[0]);
        run(roots[1]);
        const samples = [[], []];
        for (let round = 0; round < 5; round += 1) {
          const order = round % 2 === 0 ? [0, 1] : [1, 0];
          for (const index of order) {
            const t0 = Bun.nanoseconds();
            run(roots[index]);
            samples[index].push((Bun.nanoseconds() - t0) / 1e6);
          }
        }
        process.stdout.write(JSON.stringify({ small: med(samples[0]), large: med(samples[1]) }));
      `;
      const result = Bun.spawnSync(['bun', '-e', child], { stdout: 'pipe', stderr: 'pipe' });
      if (result.exitCode !== 0) {
        throw new Error(`scan benchmark failed: ${result.stderr.toString().slice(0, 400)}`);
      }
      const { small, large } = JSON.parse(result.stdout.toString().trim());
      const growth = large / small;
      const fileRatio = sizes[1] / sizes[0];
      expect(`growth=${growth < fileRatio * 2 ? 'linear' : 'super-linear'}`).toBe('growth=linear');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

/**
 * What `Bun.gzipSync` actually produces, pinned so the documentation cannot drift
 * back to "byte identical".
 *
 * The claim that survived in three files was a tautology: comparing
 * `require('node:zlib').gzipSync` against `Bun.gzipSync` inside Bun compares one
 * implementation against itself. Against a stream Node produced, the bytes differ
 * for most payloads while both directions still decode. A migration that stores
 * compressed data is safe; one that checksums it is not, and that distinction has
 * to be recorded somewhere a future edit will trip over.
 */
describe('gzip output is interoperable, not byte-identical', () => {
  const PAYLOADS = [
    ['x * 16', 'x'.repeat(16), false],
    ['x * 100', 'x'.repeat(100), false],
    ['x * 1000', 'x'.repeat(1000), false],
    ['x * 1024', 'x'.repeat(1024), false],
    ['x * 2048', 'x'.repeat(2048), false],
    ['hello world * 100', 'hello world'.repeat(100), false],
    ['compressible * 1000', 'compressible '.repeat(1000), false],
  ];

  it('matches Bun own node:zlib, which is the same implementation', () => {
    const text = 'compressible '.repeat(1000);
    const viaNodeSpecifier = require('node:zlib').gzipSync(text);
    const viaBunGlobal = Buffer.from(Bun.gzipSync(text));
    expect(viaBunGlobal.equals(viaNodeSpecifier)).toBe(true);
  });

  for (const [label, payload, expectedIdentical] of PAYLOADS) {
    it(`compared with a real Node stream, ${label} is ${expectedIdentical ? 'identical' : 'different'}`, () => {
      if (!nodeAvailable)
        throw new Error('node must be on PATH: this compares against a stream Node produced');
      const source = `const {gzipSync}=require('node:zlib');process.stdout.write(gzipSync(${JSON.stringify(payload)}).toString('hex'));`;
      const fromNode = Bun.spawnSync(['node', '-e', source]).stdout.toString().trim();
      const fromBun = Buffer.from(Bun.gzipSync(payload)).toString('hex');
      expect(`${label} identical=${fromNode === fromBun}`).toBe(
        `${label} identical=${expectedIdentical}`,
      );
    });
  }

  it('decodes a Node-produced stream', () => {
    if (!nodeAvailable)
      throw new Error('node must be on PATH: this decodes a stream Node produced');
    const text = 'hello world'.repeat(100);
    const source = `const {gzipSync}=require('node:zlib');process.stdout.write(gzipSync(${JSON.stringify(text)}).toString('hex'));`;
    const hex = Bun.spawnSync(['node', '-e', source]).stdout.toString().trim();
    const decoded = Buffer.from(Bun.gunzipSync(Buffer.from(hex, 'hex'))).toString();
    expect(decoded).toBe(text);
  });

  it('states interoperability rather than byte equality in the rule tables', () => {
    const pairings = readFileSync(join(import.meta.dir, '..', 'src', 'pairings.mjs'), 'utf8');
    const surface = readFileSync(join(import.meta.dir, '..', 'src', 'bun-surface.mjs'), 'utf8');
    const gzipSummary = pairings
      .split('\n')
      .find((line) => line.includes('gzipSync(data) -> Buffer.from(Bun.gzipSync(data))'));
    expect(gzipSummary?.includes('byte identical')).toBe(false);
    expect(gzipSummary?.includes('not byte-identical')).toBe(true);
    expect(entryText(surface, "bun: 'Bun.gzipSync'")).toContain('not to a stream produced by Node');
  });
});
