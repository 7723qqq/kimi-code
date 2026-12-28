import { spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';

import { nightlyCaseId, parseJunitXml, parseVitestJson, projectNameOf } from './lib/bun-nightly-results.mjs';
import { listTestProjects } from './lib/test-projects.mjs';

const root = resolve(import.meta.dirname, '..');

export function failedFiles(report) {
  return [...new Set(report.testResults.filter(file => file.status === 'failed').map(file => {
    const path = relative(root, file.name).replaceAll('\\', '/');
    if (!/^(apps|packages|tests)\/.+\.[cm]?[jt]sx?$/.test(path)) throw new Error('Unexpected Vitest module path');
    return path;
  }))];
}

function byTest(report) {
  return Map.groupBy(report.testResults.flatMap(file => file.assertionResults.map(test => ({
    id: JSON.stringify([file.name, test.fullName]), status: test.status,
  }))), test => test.id);
}

export function compareFailures(original, control) {
  const outcomes = byTest(control);
  let passed = 0;
  let failed = 0;
  let unknown = 0;
  for (const [id, tests] of byTest(original)) {
    const count = tests.filter(test => test.status === 'failed').length;
    if (!count) continue;
    const replay = outcomes.get(id);
    if (replay?.length !== tests.length) unknown += count;
    else if (replay.every(test => test.status === 'passed')) passed += count;
    else if (replay.every(test => test.status === 'failed')) failed += count;
    else unknown += count;
  }
  return { passed, failed, unknown };
}

export function controlDocument(counts, success, commit) {
  const metrics = Object.entries(counts).map(([result, value]) => ({
    name: `unit.coverage.control_${result}`, value, unit: 'tests', kind: 'count', baseline: null, labels: {},
  }));
  metrics.push({ name: 'unit.coverage.control_success', value: Number(success), unit: 'runs', kind: 'count', baseline: null, labels: {} });
  return { schema: 1, source: 'unit-coverage-control', commit, platform: 'linux', metrics };
}

function report(line) {
  console.log(`::warning::${line}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n### 覆盖率失败对照\n\n${line}\n`);
}

function projectsToDirs() {
  const dirs = new Map();
  for (const project of listTestProjects(root, 'test')) {
    const name = projectNameOf(project.dir);
    dirs.set(name, project.dir);
    if (project.path === 'apps/kimi-code') {
      dirs.set('cli', project.dir);
      dirs.set('cli-tui-dom', project.dir);
    }
  }
  return dirs;
}

function rerunFile(dir, file) {
  const pkgPath = relative(root, dir).replaceAll('\\', '/');
  const manifest = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  const split = String(manifest.scripts?.test ?? '').includes('run-split-suite.mjs');
  const desktop = pkgPath === 'apps/desktop';
  const text = readFileSync(join(dir, file), 'utf8');
  let vitestLeg = false;
  if (split) {
    const suites = manifest.kimi?.vitestSuites;
    if (text.includes('vi.resetModules')) vitestLeg = true;
    else if (Array.isArray(suites) && suites.includes(file)) vitestLeg = true;
  }
  if (desktop) {
    if (file.startsWith('tests/main/')) vitestLeg = true;
    else if (file.startsWith('src/')) vitestLeg = true;
  }
  const temp = mkdtempSync(join(tmpdir(), 'kimi-coverage-control-'));
  try {
    const entry = { dir, path: pkgPath, project: projectNameOf(dir) };
    if (vitestLeg) {
      const json = join(temp, 'result.json');
      const environment =
        split && manifest.kimi?.vitestEnvironment !== undefined
          ? ['--environment', manifest.kimi.vitestEnvironment]
          : [];
      const result = spawnSync(
        process.execPath,
        [
          '--bun',
          'vitest',
          'run',
          '--configLoader',
          'native',
          ...environment,
          '--reporter=default',
          '--reporter=json',
          `--outputFile.json=${json}`,
          file,
        ],
        { cwd: dir, encoding: 'utf8', timeout: 300_000 },
      );
      if (!existsSync(json)) return { records: [], code: result.status ?? 1 };
      return { records: parseVitestJson(readFileSync(json, 'utf8'), entry).records, code: result.status ?? 1 };
    }
    const xml = join(temp, 'result.xml');
    const preload = split ? ['--preload', resolve(root, 'scripts/test/bun-vitest-compat.ts')] : [];
    const result = spawnSync(
      process.execPath,
      [
        'test',
        '--isolate',
        '--timeout',
        '30000',
        ...preload,
        '--reporter=junit',
        `--reporter-outfile=${xml}`,
        file,
      ],
      { cwd: dir, encoding: 'utf8', timeout: 300_000 },
    );
    if (!existsSync(xml)) return { records: [], code: result.status ?? 1 };
    return { records: parseJunitXml(readFileSync(xml, 'utf8'), entry), code: result.status ?? 1 };
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

function compareNightlyFailures(original) {
  const dirs = projectsToDirs();
  const grouped = new Map();
  for (const failure of original.failures ?? []) {
    const dir = dirs.get(failure.project);
    if (dir === undefined) continue;
    const key = `${dir}\u0000${failure.file}`;
    const group = grouped.get(key) ?? { dir, file: failure.file, failures: [] };
    group.failures.push(failure);
    grouped.set(key, group);
  }
  let passed = 0;
  let failed = 0;
  let unknown = 0;
  let success = true;
  const matched = new Set();
  for (const group of grouped.values()) {
    const { records, code } = rerunFile(group.dir, group.file);
    if (code !== 0) success = false;
    const outcomes = new Map(
      records.map((record) => [
        nightlyCaseId(record.project, `${record.file} > ${record.title}`),
        record.status,
      ]),
    );
    for (const failure of group.failures) {
      matched.add(failure);
      const status = outcomes.get(nightlyCaseId(failure.project, failure.title));
      if (status === 'passed') passed += 1;
      else if (status === 'failed') failed += 1;
      else unknown += 1;
    }
  }
  for (const failure of original.failures ?? []) {
    if (!matched.has(failure)) unknown += 1;
  }
  return { counts: { passed, failed, unknown }, success, files: grouped.size };
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const path = resolve(root, '.tmp/unit-results-coverage.json');
  if (!existsSync(path)) {
    report('插桩单测未生成用例报告，无法核对失败范围。');
  } else {
    const original = JSON.parse(readFileSync(path, 'utf8'));
    if (!(original.failures ?? []).length) {
      report('插桩命令失败但没有可复跑的失败文件，请核对套件或环境错误。');
    } else {
      const { counts, success, files } = compareNightlyFailures(original);
      const { passed, failed, unknown } = counts;
      const metrics = process.env.UNIT_COVERAGE_CONTROL_METRICS;
      if (metrics) writeFileSync(metrics, JSON.stringify(controlDocument(counts, success, process.env.GITHUB_SHA)));
      const conclusion = success ? '通过' : '失败或存在套件错误';
      report(`同机未插桩对照${conclusion}。首错中 ${passed} 条对照通过，${failed} 条仍失败，${unknown} 条证据不足（重跑 ${files} 个文件）。仅重跑失败文件，不覆盖首次结果。`);
    }
  }
}
