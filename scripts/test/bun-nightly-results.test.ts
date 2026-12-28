import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { describe, expect, test } from 'bun:test';

import {
  buildNightlyResults,
  parseJunitXml,
  parseVitestJson,
  shardFromArgs,
} from '../lib/bun-nightly-results.mjs';
import { istanbulSummary, mergeLcov, parseLcov } from '../lcov-coverage-summary.mjs';

const SAMPLE_JUNIT = `<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="bun test" tests="3" failures="1" skipped="1">
  <testsuite name="test/sample.test.ts" file="test/sample.test.ts" tests="3">
    <testsuite name="outer" file="test/sample.test.ts" line="1" tests="3">
      <testsuite name="inner" file="test/sample.test.ts" line="2" tests="3">
        <testcase name="passes one" file="test/sample.test.ts" line="3" />
        <testcase name="skips one" file="test/sample.test.ts" line="4"><skipped /></testcase>
        <testcase name="fails one" file="test/sample.test.ts" line="5"><failure message="expect(received).toBe(expected)&#10;Expected: 2" /></testcase>
      </testsuite>
    </testsuite>
  </testsuite>
</testsuites>`;

const SAMPLE_VITEST = JSON.stringify({
  testResults: [
    {
      name: '/repo/packages/pkg/src/unit.test.ts',
      status: 'failed',
      assertionResults: [
        { title: 'passes', ancestorTitles: ['outer'], status: 'passed' },
        { title: 'fails', ancestorTitles: ['outer'], status: 'failed', failureMessages: ['boom'] },
        { title: 'skips', ancestorTitles: [], status: 'pending' },
      ],
    },
  ],
});

describe('bun nightly results', () => {
  test('parses nested Bun JUnit tests with failures and skips', () => {
    const entry = { dir: '/repo/packages/pkg', path: 'packages/pkg', project: 'pkg' };
    const records = parseJunitXml(SAMPLE_JUNIT, entry);
    expect(records).toEqual([
      { project: 'pkg', file: 'test/sample.test.ts', title: 'outer > inner > passes one', status: 'passed', note: undefined },
      { project: 'pkg', file: 'test/sample.test.ts', title: 'outer > inner > skips one', status: 'skipped', note: undefined },
      {
        project: 'pkg',
        file: 'test/sample.test.ts',
        title: 'outer > inner > fails one',
        status: 'failed',
        note: 'expect(received).toBe(expected)',
      },
    ]);
  });

  test('parses Vitest JSON results as the split-suite leg reports them', () => {
    const entry = { dir: '/repo/packages/pkg', path: 'packages/pkg', project: 'pkg' };
    const parsed = parseVitestJson(SAMPLE_VITEST, entry);
    expect(parsed.records.map((record) => [record.title, record.status])).toEqual([
      ['outer > passes', 'passed'],
      ['outer > fails', 'failed'],
      ['skips', 'skipped'],
    ]);
    expect(parsed.records[1]?.note).toBe('boom');
    expect(parsed.errors).toEqual([]);
  });

  test('merges legs into schema 2 files, failures and shard metadata', () => {
    const dir = mkdtempSync(join(tmpdir(), 'bun-nightly-'));
    try {
      const out = join(dir, '00-pkg.xml');
      writeFileSync(out, SAMPLE_JUNIT);
      writeFileSync(out.replace(/\.xml$/i, '.vitest.json'), SAMPLE_VITEST);
      const report = buildNightlyResults(
        [{ path: 'packages/pkg', label: 'pkg', dir: '/repo/packages/pkg', project: 'pkg', out, exitCode: 1, timedOut: false }],
        { suite: 'unit', shard: { current: 1, total: 2 }, platform: 'linux' },
      );
      expect(report.status).toBe('failed');
      expect(report.shard).toEqual({ current: 1, total: 2 });
      expect(report.failures.map((failure) => failure.title)).toEqual([
        'src/unit.test.ts > outer > fails',
        'test/sample.test.ts > outer > inner > fails one',
      ]);
      expect(report.files).toHaveLength(2);
      expect(report.files.find((file) => file.file === 'test/sample.test.ts')).toMatchObject({
        passed: 1,
        failed: 1,
        skipped: 1,
      });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('records an error when a package exits nonzero without a failing test', () => {
    const dir = mkdtempSync(join(tmpdir(), 'bun-nightly-'));
    try {
      const report = buildNightlyResults(
        [{ path: 'packages/pkg', label: 'pkg', dir: '/repo/packages/pkg', project: 'pkg', out: join(dir, 'missing.xml'), exitCode: 2, timedOut: false }],
      );
      expect(report.status).toBe('failed');
      expect(report.errors).toEqual(['pkg exited with code 2 without recording a failing test']);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('reads shard metadata from forwarded args', () => {
    expect(shardFromArgs(['--shard=2/4'])).toEqual({ current: 2, total: 4 });
    expect(shardFromArgs(['--shard=3/2'])).toBeNull();
    expect(shardFromArgs([])).toBeNull();
  });

  test('parses lcov records and produces the istanbul summary shape', () => {
    const lcov = 'SF:src/a.ts\nDA:1,2\nDA:2,0\nend_of_record\nSF:src/b.ts\nDA:1,0\nend_of_record\n';
    const lines = parseLcov(lcov);
    expect(lines.get('src/a.ts')?.size).toBe(2);
    const root = resolve('/repo');
    const pkgDir = join(root, 'packages', 'pkg');
    const merged = mergeLcov(root, [{ dir: pkgDir, text: lcov }]);
    const summary = istanbulSummary(root, merged);
    expect(summary[join(pkgDir, 'src', 'a.ts')].lines).toMatchObject({ total: 2, covered: 1 });
    expect(summary.total.lines).toMatchObject({ total: 3, covered: 1 });
  });
});
