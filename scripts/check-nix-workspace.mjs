#!/usr/bin/env bun
import { globSync, readFileSync } from 'node:fs';
import { join, posix, resolve, sep } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const read = (file) => readFileSync(join(root, file), 'utf8');

function workspacePatterns() {
  const manifest = JSON.parse(read('package.json'));
  const patterns = Array.isArray(manifest.workspaces)
    ? manifest.workspaces
    : manifest.workspaces?.packages ?? [];
  if (patterns.length === 0) throw new Error('Expected a workspaces.packages list in package.json');
  const includes = [];
  const excludes = ['**/node_modules/**'];
  for (const entry of patterns) {
    if (typeof entry !== 'string' || entry === '') {
      throw new Error(`Unsupported package.json workspaces entry: ${String(entry)}`);
    }
    if (entry.startsWith('!')) excludes.push(posix.join(entry.slice(1).replace(/^\.\//, ''), 'package.json'));
    else includes.push(posix.join(entry.replace(/^\.\//, ''), 'package.json'));
  }
  return { includes, excludes };
}

function workspaceMembers() {
  const { includes, excludes } = workspacePatterns();
  const paths = new Set(
    globSync(includes, { cwd: root, exclude: excludes }).map((file) =>
      posix.dirname(file.split(sep).join('/')),
    ),
  );
  if (paths.size === 0) throw new Error('No workspace package manifests found');
  const sortedPaths = [...paths].toSorted((a, b) => a.localeCompare(b));
  const names = new Set();
  for (const dir of sortedPaths) {
    const manifest = posix.join(dir, 'package.json');
    const { name } = JSON.parse(read(manifest));
    if (typeof name !== 'string' || !name || names.has(name)) {
      throw new Error(`Invalid or duplicate package name in ${manifest}: ${name}`);
    }
    names.add(name);
  }
  return {
    workspacePaths: sortedPaths.map((dir) => `./${dir}`),
    workspaceNames: [...names].toSorted((a, b) => a.localeCompare(b)),
  };
}

function flakeList(source, key) {
  const match = source.match(new RegExp(`^\\s*${key}\\s*=\\s*\\[([^\\]]*)\\]\\s*;`, 'm'));
  if (!match) throw new Error(`Expected literal ${key} list in flake.nix`);
  const tokens = match[1].trim().split(/\s+/).filter(Boolean);
  return tokens.map((token) => {
    const entry = key === 'workspaceNames' ? /^"([^"]+)"$/.exec(token) : /^(\.\/[^\s]+)$/.exec(token);
    if (!entry) throw new Error(`Invalid ${key} entry: ${token}`);
    return entry[1];
  });
}

try {
  const expected = workspaceMembers();
  if (!expected.workspaceNames.includes('@moonshot-ai/kimi-code')) {
    throw new Error('CLI workspace @moonshot-ai/kimi-code missing');
  }
  const flake = read('flake.nix').replaceAll(/\/\*[\s\S]*?\*\/|#[^\n]*/g, '');
  for (const [key, values] of Object.entries(expected)) {
    const actual = flakeList(flake, key);
    const problems = [
      ...values.filter((value) => !actual.includes(value)).map((value) => `missing ${value}`),
      ...actual.filter((value) => !values.includes(value)).map((value) => `stale ${value}`),
      ...actual
        .filter((value, index) => actual.indexOf(value) !== index)
        .map((value) => `duplicate ${value}`),
    ];
    if (problems.length > 0) {
      console.error(`flake.nix ${key}: ${problems.join(', ')}`);
      process.exitCode = 1;
    }
  }
  if (!process.exitCode) {
    console.log(`flake.nix matches all ${expected.workspaceNames.length} workspace members.`);
  }
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
}
