import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';

import { describe, expect, it } from 'bun:test';

import { parseAgentFileText } from '#/project/projectAgentProfileLoader/internal/agentFile';

const libraryRoot = resolve(import.meta.dir, '..', '..', '..', '..', '..', 'workbuddy-agents-all');
const agentsDir = join(libraryRoot, 'agents');
const present = existsSync(agentsDir);

async function collectSubagentProblems(
  files: readonly string[],
  names: ReadonlySet<string>,
  builtinSubagents: ReadonlySet<string>,
): Promise<string[]> {
  const problems: string[] = [];

  for (const file of files) {
    const text = await readFile(join(agentsDir, file), 'utf8');
    const definition = parseAgentFileText({ path: file, source: 'extra', text });
    for (const subagent of definition.subagents ?? []) {
      if (!names.has(subagent)) problems.push(`${file}: unknown subagent ${subagent}`);
    }
    const body = text
      .split(/\r?\n/)
      .filter((line) => !line.startsWith('> **Kimi Code 适配**') && !line.startsWith('> 保持原文'))
      .join('\n');
    for (const match of body.matchAll(/\bsubagent_type["']?\s*[:=]\s*["']([A-Za-z0-9_-]+)["']/g)) {
      const reference = match[1]!;
      if (!names.has(reference) && !builtinSubagents.has(reference)) {
        problems.push(`${file}: unknown subagent_type ${reference}`);
      }
    }
    if (file.endsWith('-lead.md')) {
      if (/\bteam_name\b/.test(body)) problems.push(`${file}: legacy team_name parameter`);
      if (/Agent 工具的 `name` 参数|name 参数/.test(body)) {
        problems.push(`${file}: unsupported Agent name parameter`);
      }
      if (/\bname:\s*"/.test(body)) problems.push(`${file}: unsupported Agent name property`);
    }
  }

  return problems;
}

describe.skipIf(!present)('WorkBuddy expert library', () => {
  it('parses every shipped agent file and keeps names aligned with filenames', async () => {
    const files = (await readdir(agentsDir)).filter((file) => file.endsWith('.md')).toSorted();
    expect(files.length).toBeGreaterThan(0);

    const names = new Set<string>();
    const failures: string[] = [];
    for (const file of files) {
      const text = await readFile(join(agentsDir, file), 'utf8');
      try {
        const definition = parseAgentFileText({ path: file, source: 'extra', text });
        names.add(definition.name);
        if (definition.name !== file.replace(/\.md$/, '')) {
          failures.push(`${file}: name is ${definition.name}`);
        }
      } catch (error) {
        failures.push(`${file}: ${error instanceof Error ? error.message : String(error)}`);
      }
    }

    expect(failures).toEqual([]);
    expect(names.size).toBe(files.length);
  });

  it('keeps catalog.json and the skill catalog pointing at files that exist', async () => {
    const catalog = JSON.parse(
      await readFile(join(libraryRoot, 'catalog.json'), 'utf8'),
    ) as { agentNames?: string[] }[];
    const files = new Set(
      (await readdir(agentsDir)).filter((file) => file.endsWith('.md')).map((file) => file.slice(0, -'.md'.length)),
    );

    const missing = catalog
      .flatMap((entry) => entry.agentNames ?? [])
      .filter((name) => !files.has(name));
    expect(missing).toEqual([]);
  });

  it('keeps subagent references and Agent tool parameters aligned with kimi-code', async () => {
    const builtinSubagents = new Set(['coder', 'explore', 'plan']);
    const files = (await readdir(agentsDir)).filter((file) => file.endsWith('.md')).toSorted();
    const names = new Set(files.map((file) => file.slice(0, -'.md'.length)));

    const problems = await collectSubagentProblems(files, names, builtinSubagents);

    expect(problems).toEqual([]);
  });
});
