import { randomBytes } from 'node:crypto';
import { mkdir, rename, rm, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'pathe';
import { dump } from 'js-yaml';

import { parseFrontmatter } from '#/_base/text/frontmatter';

import { isSafeRegexPattern } from '../code';
import { toHardRule } from './rules';
import type { HardRule, MemoryCode } from '../types';

export const proposalsFileName = 'proposals.md';
export const MAX_PENDING_PROPOSALS = 50;

const dirQueues = new Map<string, Promise<void>>();

function isEnoent(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    (error as { readonly code?: unknown }).code === 'ENOENT'
  );
}

function sameRule(left: HardRule, right: HardRule): boolean {
  return (
    left.id === right.id &&
    left.pattern === right.pattern &&
    left.regex === right.regex &&
    left.action === right.action &&
    left.scope === right.scope &&
    left.reason === right.reason
  );
}

function isValidRegexPattern(pattern: string): boolean {
  if (!isSafeRegexPattern(pattern)) return false;
  try {
    new RegExp(pattern, 'i');
    return true;
  } catch {
    return false;
  }
}

async function withDirLock<T>(dir: string, task: () => Promise<T>): Promise<T> {
  const key = resolve(dir);
  const previous = dirQueues.get(key) ?? Promise.resolve();
  let release!: () => void;
  const gate = new Promise<void>((done) => {
    release = done;
  });
  const current = previous.then(
    () => gate,
    () => gate,
  );
  dirQueues.set(key, current);
  await previous.catch(() => {});
  try {
    return await task();
  } finally {
    release();
    if (dirQueues.get(key) === current) dirQueues.delete(key);
  }
}

async function writeFileAtomic(path: string, content: string): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const tmpPath = `${path}.${process.pid}.${randomBytes(6).toString('hex')}.tmp`;
  try {
    await writeFile(tmpPath, content, 'utf8');
    await rename(tmpPath, path);
  } catch (error) {
    await rm(tmpPath, { force: true }).catch(() => {});
    throw error;
  }
}

async function readProposalLines(path: string): Promise<string[]> {
  try {
    const text = await Bun.file(path).text();
    return text
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
  } catch (error) {
    if (isEnoent(error)) return [];
    throw error;
  }
}

export async function proposeRule(homeDir: string, storeRoot: string, rule: unknown): Promise<void> {
  const dir = join(homeDir, storeRoot);
  await withDirLock(dir, async () => {
    await mkdir(dir, { recursive: true });
    const path = join(dir, proposalsFileName);
    const lines = [...(await readProposalLines(path)), `- ${JSON.stringify(rule)}`];
    const kept = lines.slice(-MAX_PENDING_PROPOSALS);
    await writeFileAtomic(path, `${kept.join('\n')}\n`);
  });
}

export async function approveProposal(
  homeDir: string,
  storeRoot: string,
  index: number,
  defaults: MemoryCode,
): Promise<HardRule> {
  const dir = join(homeDir, storeRoot);
  return withDirLock(dir, async () => {
    const proposalsPath = join(dir, proposalsFileName);
    const lines = (await Bun.file(proposalsPath).text())
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
    const picked = lines[index];
    if (picked === undefined) throw new Error(`proposal ${String(index)} not found`);
    let rawProposal: unknown;
    try {
      rawProposal = JSON.parse(picked.replace(/^-\s*/, ''));
    } catch {
      throw new Error(`proposal ${String(index)} is not valid JSON`);
    }
    const rule = toHardRule(rawProposal);
    if (rule === undefined) throw new Error(`proposal ${String(index)} is not a valid rule`);
    if (rule.regex && !isValidRegexPattern(rule.pattern)) {
      throw new Error(`proposal ${String(index)} has an unsafe or invalid regex pattern`);
    }

    const codePath = join(dir, 'code.md');
    let content = '';
    try {
      content = await Bun.file(codePath).text();
    } catch (error) {
      if (!isEnoent(error)) throw error;
      content = '';
    }
    const parsed = parseFrontmatter(content);
    const data = parsed.data as { rules?: unknown } | null | undefined;
    const existing = Array.isArray(data?.rules) ? data.rules : [];
    const defaultById = new Map<string, HardRule>(
      defaults.rules.map((entry) => [entry.id, entry]),
    );
    const byId = new Map<string, HardRule>();
    for (const entry of existing) {
      const parsedRule = toHardRule(entry);
      if (parsedRule === undefined) continue;
      const defaultRule = defaultById.get(parsedRule.id);
      if (defaultRule !== undefined && sameRule(parsedRule, defaultRule)) continue;
      byId.set(parsedRule.id, parsedRule);
    }
    byId.set(rule.id, rule);
    const rules = [...byId.values()];
    const body = (parsed.body ?? '').trim();
    await writeFileAtomic(
      codePath,
      `---\n${dump({ rules })}---\n${body.length > 0 ? `${body}\n` : ''}`,
    );

    const remaining = [...lines.slice(0, index), ...lines.slice(index + 1)];
    await writeFileAtomic(proposalsPath, remaining.length === 0 ? '' : `${remaining.join('\n')}\n`);
    return rule;
  });
}

export function proposalsPath(homeDir: string, storeRoot: string): string {
  return join(homeDir, storeRoot, proposalsFileName);
}
