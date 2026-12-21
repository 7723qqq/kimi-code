import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { fail } from './exec.mjs';
import { nativeIntermediatesDir, targetTriple } from './paths.mjs';

const target = targetTriple();
const entry = join(nativeIntermediatesDir(), 'bun-stage', target, 'bun-entry.ts');
if (!existsSync(entry)) {
  fail(`AOT check entry not found: ${entry}. Run "bun run build:native:bun" first.`);
}

const args = ['check', '--no-script', '--aot', '--explain', entry, '--no-pretty'];
console.log(`==> bun ${args.join(' ')}`);
const result = Bun.spawnSync([process.execPath, ...args], {
  stdout: 'inherit',
  stderr: 'inherit',
});
process.exit(result.exitCode);