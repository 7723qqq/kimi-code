import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative as relativePath } from 'node:path';

export const RESULTS_FILE = 'NIGHTLY_RESULTS_FILE';
export const RESULTS_SUITE = 'NIGHTLY_RESULTS_SUITE';

const XML_ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };

function decodeXml(text) {
  return text.replaceAll(/&(#x[0-9a-fA-F]+|#\d+|[a-zA-Z]+);/g, (whole, entity) => {
    if (entity.startsWith('#x') || entity.startsWith('#X')) {
      return String.fromCodePoint(Number.parseInt(entity.slice(2), 16));
    }
    if (entity.startsWith('#')) return String.fromCodePoint(Number.parseInt(entity.slice(1), 10));
    return XML_ENTITIES[entity] ?? whole;
  });
}

function attributes(text) {
  const result = {};
  for (const match of text.matchAll(/([A-Za-z_:][\w:.-]*)\s*=\s*"([^"]*)"/g)) {
    result[match[1]] = decodeXml(match[2]);
  }
  return result;
}

function firstLine(text) {
  const line = String(text ?? '').split(/\r?\n/).find((part) => part.trim() !== '');
  return line === undefined ? '' : line.trim();
}

function normalizeFile(file, dir) {
  if (file === '') return '';
  let normalized = file.replaceAll('\\', '/');
  if (isAbsolute(file)) normalized = relativePath(dir, file).replaceAll('\\', '/');
  return normalized.replace(/^\.\//, '');
}

export function nightlyCaseId(project, title) {
  return createHash('sha256').update(project ? `[${project}] ${title}` : title).digest('hex').slice(0, 32);
}

export function projectNameOf(dir) {
  for (const name of ['vitest.config.ts', 'vitest.config.mts', 'vitest.projects.ts']) {
    try {
      const text = readFileSync(join(dir, name), 'utf8');
      const match = /test:\s*\{[\s\S]*?name:\s*['"]([^'"]+)['"]/.exec(text);
      if (match !== null) return match[1];
    } catch (error) {
      if (!(error instanceof Error && 'code' in error && error.code === 'ENOENT')) throw error;
    }
  }
  try {
    return JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')).name ?? dir;
  } catch {
    return dir;
  }
}

export function projectFor(entry, file, cache = new Map()) {
  if (entry.path === 'apps/kimi-code') return file.startsWith('test/tui/') ? 'cli-tui-dom' : 'cli';
  if (!cache.has(entry.dir)) cache.set(entry.dir, entry.project ?? projectNameOf(entry.dir));
  return cache.get(entry.dir);
}

export function parseJunitXml(xml, entry) {
  const records = [];
  const stack = [];
  const tag = /<(\/?)([A-Za-z][\w:-]*)([^>]*?)(\/?)>/g;
  let match;
  while ((match = tag.exec(xml)) !== null) {
    const [, closing, name, rawAttrs, selfClosing] = match;
    const attrs = attributes(rawAttrs);
    if (name === 'testsuite') {
      if (!closing && selfClosing !== '/') stack.push(attrs);
      else if (closing === '/') stack.pop();
      continue;
    }
    if (name !== 'testcase' || closing === '/') continue;
    let inner = '';
    if (selfClosing !== '/') {
      const end = xml.indexOf('</testcase>', tag.lastIndex);
      if (end !== -1) {
        inner = xml.slice(tag.lastIndex, end);
        tag.lastIndex = end + '</testcase>'.length;
      }
    }
    const rawFile = attrs.file ?? stack.find((suite) => suite.file !== undefined)?.file ?? '';
    const file = normalizeFile(rawFile, entry.dir);
    if (file === '') continue;
    const suiteNames = stack
      .filter((suite) => suite.line !== undefined && suite.name !== undefined)
      .map((suite) => suite.name);
    const title = [...suiteNames, attrs.name ?? ''].filter(Boolean).join(' > ');
    const failure = /<failure\b([^>]*)>/.exec(inner);
    const skipped = /<skipped\b/.test(inner) || attrs.status === 'skipped';
    records.push({
      project: projectFor(entry, file),
      file,
      title,
      status: failure !== null ? 'failed' : skipped ? 'skipped' : 'passed',
      note: failure !== null ? firstLine(decodeXml(attributes(failure[1]).message ?? '')) : undefined,
    });
  }
  return records;
}

export function parseVitestJson(text, entry) {
  const report = JSON.parse(text);
  const records = [];
  const errors = [];
  for (const result of report.testResults ?? []) {
    const file = normalizeFile(String(result.name ?? ''), entry.dir);
    const project = projectFor(entry, file);
    const assertions = result.assertionResults ?? [];
    if (assertions.length === 0 && result.status === 'failed') {
      errors.push(`${project} ${file}：${firstLine(result.message ?? 'test file failed')}`);
    }
    for (const assertion of assertions) {
      const ancestors = assertion.ancestorTitles ?? [];
      const title = [...ancestors, assertion.title ?? assertion.fullName ?? ''].filter(Boolean).join(' > ');
      const status =
        assertion.status === 'passed'
          ? 'passed'
          : assertion.status === 'failed'
            ? 'failed'
            : 'skipped';
      records.push({
        project,
        file,
        title,
        status,
        note:
          status === 'failed'
            ? firstLine(String(assertion.failureMessages?.[0] ?? ''))
            : undefined,
      });
    }
  }
  return { records, errors };
}

export function junitFilesFor(out) {
  const base = out.replace(/\.xml$/i, '');
  const dir = dirname(out);
  const names = new Set();
  if (existsSync(out)) names.add(out);
  let entries = [];
  try {
    entries = readdirSync(dir);
  } catch {
    entries = [];
  }
  for (const name of entries) {
    if (name.startsWith(`${basename(base)}.`) && name.endsWith('.xml')) names.add(join(dir, name));
  }
  return [...names].toSorted((left, right) => left.localeCompare(right));
}

export function shardFromArgs(args) {
  const value = args.find((arg) => arg.startsWith('--shard='))?.slice('--shard='.length);
  if (value === undefined) return null;
  const parts = value.split('/').map(Number);
  const [current, total] = parts;
  if (
    parts.length !== 2 ||
    !Number.isInteger(current) ||
    !Number.isInteger(total) ||
    current < 1 ||
    total < 1 ||
    current > total
  ) {
    return null;
  }
  return { current, total };
}

export function buildNightlyResults(entries, { suite = 'unit', shard = null, platform = process.platform } = {}) {
  const records = [];
  const errors = [];
  for (const entry of entries) {
    if (entry.project === undefined) entry.project = projectNameOf(entry.dir);
    let found = 0;
    let failedHere = 0;
    const errorsBefore = errors.length;
    const junitPaths = junitFilesFor(entry.out);
    for (const path of junitPaths) {
      const parsed = parseJunitXml(readFileSync(path, 'utf8'), entry);
      found += parsed.length;
      failedHere += parsed.filter((record) => record.status === 'failed').length;
      records.push(...parsed);
    }
    const vitestPath = entry.out.replace(/\.xml$/i, '.vitest.json');
    if (existsSync(vitestPath)) {
      const parsed = parseVitestJson(readFileSync(vitestPath, 'utf8'), entry);
      found += parsed.records.length;
      failedHere += parsed.records.filter((record) => record.status === 'failed').length;
      records.push(...parsed.records);
      errors.push(...parsed.errors);
    }
    if (entry.timedOut === true) {
      errors.push(`${entry.label} timed out after ${entry.timeoutMs ?? 'the'} package budget`);
    } else if (entry.exitCode !== 0 && failedHere === 0 && errors.length === errorsBefore) {
      errors.push(`${entry.label} exited with code ${String(entry.exitCode)} without recording a failing test`);
    }
  }

  const byId = new Map();
  const ambiguous = new Map();
  for (const record of records) {
    const id = nightlyCaseId(record.project, `${record.file} > ${record.title}`);
    const existing = byId.get(id);
    if (existing !== undefined) {
      const key = `${record.project}\u0000${record.file}`;
      if (!ambiguous.has(key)) ambiguous.set(key, new Set());
      ambiguous.get(key).add(id);
    } else {
      byId.set(id, { ...record, id });
    }
  }

  const fileMap = new Map();
  const failures = [];
  for (const record of byId.values()) {
    const key = `${record.project}\u0000${record.file}`;
    const file = fileMap.get(key) ?? {
      project: record.project,
      file: record.file,
      passed: 0,
      failed: 0,
      skipped: 0,
      passedIds: [],
      ambiguousIds: new Set(),
    };
    if (record.status === 'passed') {
      file.passed += 1;
      file.passedIds.push(record.id);
    } else if (record.status === 'failed') {
      file.failed += 1;
      failures.push({
        project: record.project,
        file: record.file,
        title: `${record.file} > ${record.title}`,
        status: 'failed',
        note: record.note ?? '',
      });
    } else {
      file.skipped += 1;
    }
    fileMap.set(key, file);
  }
  for (const [key, ids] of ambiguous) {
    const file = fileMap.get(key);
    if (file === undefined) continue;
    for (const id of ids) file.ambiguousIds.add(id);
  }
  const files = [...fileMap.values()]
    .map((file) => {
      const ambiguousIds = [...file.ambiguousIds].toSorted((left, right) => left.localeCompare(right));
      const passedIds = file.passedIds
        .filter((id) => !file.ambiguousIds.has(id))
        .toSorted((left, right) => left.localeCompare(right));
      const entry = {
        project: file.project,
        file: file.file,
        passed: file.passed,
        failed: file.failed,
        skipped: file.skipped,
      };
      if (passedIds.length > 0) entry.passedIds = passedIds;
      if (ambiguousIds.length > 0) entry.ambiguousIds = ambiguousIds;
      return entry;
    })
    .toSorted((left, right) =>
      left.project === right.project
        ? left.file.localeCompare(right.file)
        : left.project.localeCompare(right.project),
    );
  failures.sort((left, right) =>
    left.project === right.project
      ? left.title.localeCompare(right.title)
      : left.project.localeCompare(right.project),
  );
  return {
    schema: 2,
    suite,
    platform,
    shard,
    status: errors.length + failures.length === 0 ? 'passed' : 'failed',
    errors,
    failures,
    files,
  };
}

export function writeNightlyResults(file, entries, options = {}) {
  const report = buildNightlyResults(entries, options);
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  return report;
}
