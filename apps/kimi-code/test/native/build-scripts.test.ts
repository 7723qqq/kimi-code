import { describe, expect, it } from 'bun:test';
import { readFile } from 'node:fs/promises';

import {
  SUPERAGENT_HOST_ASSET,
  superAgentHostBinaryName,
  superAgentHostRelativePath,
} from '../../scripts/native/manifest.mjs';
import { SEA_EXEC_ARGV, seaCodeCacheEnabled } from '../../scripts/native/sea-options.mjs';

describe('superagent host asset', () => {
  it('names the binary per platform and keeps it executable', () => {
    expect(superAgentHostBinaryName('win32')).toBe('kimi-superagent-host.exe');
    expect(superAgentHostBinaryName('linux')).toBe('kimi-superagent-host');
    expect(superAgentHostRelativePath('darwin')).toBe(
      'runtime/superagent-host/kimi-superagent-host',
    );
    expect(SUPERAGENT_HOST_ASSET.key).toBe('superagent-host');
    expect(SUPERAGENT_HOST_ASSET.mode).toBe(0o755);
  });
});

describe('sea-options', () => {
  it('bakes a bounded young generation into the binary', () => {
    expect(SEA_EXEC_ARGV).toEqual(['--max-semi-space-size=16']);
    expect(Object.isFrozen(SEA_EXEC_ARGV)).toBe(true);
  });

  it('only enables the V8 code cache when the target matches the build host', () => {
    expect(seaCodeCacheEnabled('darwin-arm64', 'darwin-arm64')).toBe(true);
    expect(seaCodeCacheEnabled('linux-x64', 'darwin-arm64')).toBe(false);
  });
});

describe('native-bun-build', () => {
  it('keeps package.json resolution enabled for external plugins', async () => {
    const source = await readFile(
      new URL('../../scripts/native/build-bun.mjs', import.meta.url),
      'utf8',
    );
    expect(source).toContain("'--compile-autoload-package-json'");
    expect(source).toContain("'--no-compile-autoload-bunfig'");
  });

  it('uses Bun 1.5 AOT for host builds while keeping dynamic plugin code loadable', async () => {
    const source = await readFile(
      new URL('../../scripts/native/build-bun.mjs', import.meta.url),
      'utf8',
    );
    expect(source).toContain("'--aot'");
    expect(source).toContain("'--aot-allow-code-from-disk'");
    expect(source).toContain('KIMI_CODE_BUN_DISABLE_AOT');
  });

  it('offers an AOT explain check over the staged entry', async () => {
    const source = await readFile(
      new URL('../../scripts/native/check-aot.mjs', import.meta.url),
      'utf8',
    );
    const manifest = JSON.parse(
      await readFile(new URL('../../package.json', import.meta.url), 'utf8'),
    ) as { scripts?: Record<string, string> };
    expect(manifest.scripts?.['check:native:aot']).toBe('bun scripts/native/check-aot.mjs');
    expect(source).toContain("'--aot'");
    expect(source).toContain("'--explain'");
    expect(source).toContain("'bun-stage'");
  });
});
