import { expect, test } from 'bun:test';
import { join } from 'node:path';

const packageRoot = join(import.meta.dir, '..', '..', '..');

function sections(entry: string): string[] {
  const script = `import { getConfigSectionContributions } from '#/app/config/configSectionContributions'; await import(${JSON.stringify(entry)}); console.log(JSON.stringify(getConfigSectionContributions().map((contribution) => contribution.domain).toSorted()));`;
  const proc = Bun.spawnSync([process.execPath, '-e', script], { cwd: packageRoot, stdout: 'pipe', stderr: 'pipe' });
  if (proc.exitCode !== 0) {
    throw new Error(`Importing ${entry} failed: ${new TextDecoder().decode(proc.stderr)}`);
  }
  return JSON.parse(new TextDecoder().decode(proc.stdout).trim()) as string[];
}

test('registers every config section that the engine root registers', () => {
  expect(sections('#/app/config/allSections')).toEqual(sections('#/index'));
});
