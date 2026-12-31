#!/usr/bin/env bun
import fs from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '../..');
const LIBRARY = path.join(ROOT, 'workbuddy-agents-all');
const DEFAULT_OUT = path.join(ROOT, '.agents/agents/workbuddy');

function usage() {
  return 'usage: bun scripts/workbuddy-experts/enable-team.mjs <专家ID|Agent名>... [--out <dir>]';
}

const args = process.argv.slice(2);
if (args.length === 0 || args.includes('--help') || args.includes('-h')) {
  process.stdout.write(`${usage()}\n`);
  process.exit(args.length === 0 ? 1 : 0);
}

let outDir = DEFAULT_OUT;
const ids = [];
for (let index = 0; index < args.length; index += 1) {
  const arg = args[index];
  if (arg === '--out') {
    const next = args[++index];
    if (!next) {
      process.stderr.write(`✗ enable-team: --out needs a directory\n`);
      process.exit(1);
    }
    outDir = path.resolve(ROOT, next);
    continue;
  }
  ids.push(arg);
}

const catalog = JSON.parse(fs.readFileSync(path.join(LIBRARY, 'catalog.json'), 'utf8'));
const byId = new Map(catalog.map((item) => [item.id, item]));
const byLowerId = new Map(catalog.map((item) => [item.id.toLowerCase(), item]));
const selected = [];
for (const raw of ids) {
  const id = raw.trim();
  const entry =
    byId.get(id) ??
    byLowerId.get(id.toLowerCase()) ??
    catalog.find((item) => item.nameZh === id || item.agentNames?.includes(id));
  if (!entry) {
    process.stderr.write(`✗ enable-team: unknown expert ${id}\n`);
    process.exitCode = 1;
    continue;
  }
  if (!entry.agentNames || entry.agentNames.length === 0) {
    process.stderr.write(
      `✗ enable-team: ${entry.id} has no agent prompts (status=${entry.status})\n`,
    );
    process.exitCode = 1;
    continue;
  }
  selected.push(entry);
}
if (selected.length === 0) process.exit(1);

fs.mkdirSync(outDir, { recursive: true });
let copied = 0;
for (const entry of selected) {
  for (const name of entry.agentNames) {
    const source = path.join(LIBRARY, 'agents', `${name}.md`);
    if (!fs.existsSync(source)) {
      process.stderr.write(`✗ enable-team: missing agent file ${source}\n`);
      process.exitCode = 1;
      continue;
    }
    fs.copyFileSync(source, path.join(outDir, `${name}.md`));
    copied += 1;
  }
  const target = path.relative(ROOT, outDir).replaceAll('\\', '/');
  process.stdout.write(`${entry.id}: ${entry.agentNames.length} agent(s) -> ${target}\n`);
}
const target = path.relative(ROOT, outDir).replaceAll('\\', '/');
process.stdout.write(`copied ${copied} agent file(s) to ${target}\n`);
