import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { expect, test } from 'bun:test';

import { checkWiring } from '../checks/guards.mjs';
import { commandsOf } from '../checks/run-all.mjs';

const ROOT = join(import.meta.dirname, '..', '..');
const registry = JSON.parse(readFileSync(join(ROOT, 'scripts/checks/registry.json'), 'utf8')) as {
  invocations: { run: string; in: string; contains?: boolean }[];
  forbidden: { flags: string[]; in: string }[];
};

const readText = (file: string): string | undefined =>
  existsSync(join(ROOT, file)) ? readFileSync(join(ROOT, file), 'utf8') : undefined;
const fileExists = (file: string): boolean => existsSync(join(ROOT, file));
const manifest = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')) as {
  scripts: Record<string, string>;
};
const lintChecks = manifest.scripts['lint:checks'] ?? '';

test('every registered check is wired where the registry says it runs', () => {
  const findings = checkWiring(registry, readText, fileExists);

  expect(findings.map((finding) => `${finding.kind}: ${finding.entry.run} @ ${finding.entry.in}`)).toEqual([]);
});

test('lint runs oxlint once through the ratchet gate', () => {
  expect(manifest.scripts['lint']).toBe('bun scripts/checks/run-all.mjs lint:checks');
  const checks = commandsOf(lintChecks);
  expect(checks.filter((command) => command === 'bun scripts/checks/ratchet.mjs')).toHaveLength(1);
  expect(checks.join(' && ')).not.toMatch(/\boxlint\b/);
});
