import { expect, it } from 'bun:test';
import { resolve } from 'node:path';

const PKG_ROOT = resolve(import.meta.dirname, '../../..');

function readRegisteredDomains(entry: string): string[] {
  const script = `
    import ${JSON.stringify(entry)};
    import { getConfigSectionContributions } from ${JSON.stringify('#/app/config/configSectionContributions')};
    const domains = getConfigSectionContributions().map((c) => c.domain).toSorted();
    process.stdout.write(JSON.stringify(domains));
  `;
  const proc = Bun.spawnSync([process.execPath, '-e', script], { cwd: PKG_ROOT });
  if (proc.exitCode !== 0) {
    throw new Error(`failed to evaluate ${entry}: ${proc.stderr.toString()}`);
  }
  return JSON.parse(proc.stdout.toString()) as string[];
}

it('registers every config section that the engine root registers', () => {
  const engineDomains = readRegisteredDomains('#/index');
  const sectionsDomains = readRegisteredDomains('#/app/config/allSections');
  expect(sectionsDomains).toEqual(engineDomains);
});
