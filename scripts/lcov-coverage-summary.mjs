import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { listTestProjects } from './lib/test-projects.mjs';

export function parseLcov(text) {
  const files = new Map();
  let current;
  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith('SF:')) {
      current = { file: line.slice(3).trim(), lines: new Map() };
      continue;
    }
    if (current === undefined) continue;
    if (line.startsWith('DA:')) {
      const [number, count] = line.slice(3).split(',').map(Number);
      if (Number.isInteger(number) && Number.isFinite(count)) {
        current.lines.set(number, Math.max(current.lines.get(number) ?? 0, count));
      }
      continue;
    }
    if (line === 'end_of_record') {
      files.set(current.file, current.lines);
      current = undefined;
    }
  }
  return files;
}

export function mergeLcov(root, reports) {
  const merged = new Map();
  for (const { dir, text } of reports) {
    for (const [file, lines] of parseLcov(text)) {
      const key = relative(root, resolve(dir, file)).replaceAll('\\', '/');
      const existing = merged.get(key) ?? new Map();
      for (const [number, count] of lines) {
        existing.set(number, Math.max(existing.get(number) ?? 0, count));
      }
      merged.set(key, existing);
    }
  }
  return merged;
}

export function istanbulSummary(root, merged) {
  const summary = {};
  let total = 0;
  let covered = 0;
  for (const [file, lines] of [...merged].toSorted(([left], [right]) => left.localeCompare(right))) {
    const count = lines.size;
    const hit = [...lines.values()].filter((value) => value > 0).length;
    total += count;
    covered += hit;
    summary[join(root, file)] = {
      lines: { total: count, covered: hit, skipped: 0, pct: count === 0 ? 100 : (hit / count) * 100 },
    };
  }
  summary.total = {
    lines: { total, covered, skipped: 0, pct: total === 0 ? 100 : (covered / total) * 100 },
  };
  return summary;
}

function lcovReports(root) {
  const dirs = new Set([root]);
  for (const project of listTestProjects(root, 'test')) dirs.add(project.dir);
  const reports = [];
  for (const dir of [...dirs].toSorted((left, right) => left.localeCompare(right))) {
    const path = join(dir, 'coverage', 'lcov.info');
    if (existsSync(path)) reports.push({ dir, text: readFileSync(path, 'utf8') });
  }
  return reports;
}

function main() {
  const { values } = parseArgs({
    options: {
      root: { type: 'string', default: process.cwd() },
      out: { type: 'string' },
    },
  });
  if (values.out === undefined) throw new Error('Pass --out <coverage-summary.json>');
  const root = resolve(values.root);
  const summary = istanbulSummary(root, mergeLcov(root, lcovReports(root)));
  mkdirSync(dirname(values.out), { recursive: true });
  writeFileSync(values.out, `${JSON.stringify(summary)}\n`);
  const total = summary.total.lines;
  process.stdout.write(`lcov summary: ${Object.keys(summary).length - 1} files, ${total.covered}/${total.total} lines\n`);
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === resolve(import.meta.filename)) {
  main();
}
