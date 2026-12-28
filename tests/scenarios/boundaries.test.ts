import { readdir, readFile } from 'node:fs/promises';
import { dirname, join, relative, resolve, sep } from 'node:path';

import { expect, it } from 'bun:test';

const ROOT = import.meta.dirname;
const ALLOWED = [
  /^bun:test$/,
  /^vitest$/,
  /^node:/,
  /^@moonshot-ai\/testkit\/(model|kap|fixtures|bun|vitest(?:\/preset)?)$/,
  /^@moonshot-ai\/kap-server$/,
];

function offendingImports(file: string, source: string): string[] {
  const offending: string[] = [];
  for (const match of source.matchAll(/(?<![:.$\w])(?:from|import)\s*\(?\s*['"]([^'"]+)['"]/g)) {
    const specifier = match[1] ?? '';
    const local = relative(ROOT, resolve(dirname(file), specifier)).split(sep).join('/');
    const support = specifier.startsWith('.') && /^support\/[\w-]+$/.test(local);
    if (!support && !ALLOWED.some((pattern) => pattern.test(specifier))) offending.push(`${relative(ROOT, file)} imports ${specifier}`);
  }
  return offending;
}

async function sourceFiles(directory: string): Promise<string[]> {
  const files: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.name === 'node_modules') continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...(await sourceFiles(path)));
    else if (entry.name.endsWith('.ts') && !/^vitest(?:\.[\w-]+)?\.config\.ts$/.test(entry.name)) files.push(path);
  }
  return files;
}

it('drives the product only through the KAP server entry and the testkit', async () => {
  const sources = await Promise.all(
    (await sourceFiles(ROOT)).map(async (file) => [file, await readFile(file, 'utf8')] as const),
  );
  expect(sources.flatMap(([file, source]) => offendingImports(file, source))).toEqual([]);
});
