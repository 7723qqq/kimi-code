import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'bun:test';

import {
  evaluateProbe,
  extractTestPathsFromCommand,
  main,
  parseProbe,
  renderIndexMarkdown,
  validateCatalog,
} from '../fork-features.mjs';

const tempDirs: string[] = [];

function makeTempWorkspace(): string {
  const dir = mkdtempSync(join(tmpdir(), 'fork-features-test-'));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
});

describe('fork-features probe parser and evaluator', () => {
  it('parses all supported probe types and rejects malformed ones', () => {
    expect(parseProbe('file:src/a.ts')).toEqual({ ok: true, kind: 'file', path: 'src/a.ts' });
    expect(parseProbe('dir-nonempty:src')).toEqual({ ok: true, kind: 'dir-nonempty', path: 'src' });
    expect(parseProbe('contains:src/a.ts::export const x')).toEqual({
      ok: true,
      kind: 'contains',
      path: 'src/a.ts',
      needle: 'export const x',
    });
    expect(parseProbe('regex:src/a.ts::tui:\\s*\'ga\'').ok).toBe(true);
    expect(parseProbe('json-key:package.json::scripts.test').ok).toBe(true);

    expect(parseProbe('unknown:src/a.ts').ok).toBe(false);
    expect(parseProbe('contains:src/a.ts').ok).toBe(false);
    expect(parseProbe('regex:src/a.ts::[unclosed').ok).toBe(false);
    expect(parseProbe('no-prefix').ok).toBe(false);
  });

  it('evaluates file, dir-nonempty, contains, regex, and json-key probes', () => {
    const root = makeTempWorkspace();
    mkdirSync(join(root, 'src'), { recursive: true });
    mkdirSync(join(root, 'empty'), { recursive: true });
    writeFileSync(join(root, 'src', 'mod.ts'), "export const FLAG = 'enabled';\n", 'utf8');
    writeFileSync(join(root, 'meta.json'), JSON.stringify({ nested: { ok: true } }), 'utf8');

    expect(evaluateProbe('file:src/mod.ts', root).ok).toBe(true);
    expect(evaluateProbe('file:src/missing.ts', root).ok).toBe(false);

    expect(evaluateProbe('dir-nonempty:src', root).ok).toBe(true);
    expect(evaluateProbe('dir-nonempty:empty', root).ok).toBe(false);

    expect(evaluateProbe("contains:src/mod.ts::FLAG = 'enabled'", root).ok).toBe(true);
    expect(evaluateProbe('contains:src/mod.ts::MISSING', root).ok).toBe(false);

    expect(evaluateProbe("regex:src/mod.ts::FLAG\\s*=\\s*'enabled'", root).ok).toBe(true);
    expect(evaluateProbe('regex:src/mod.ts::^nope$', root).ok).toBe(false);

    expect(evaluateProbe('json-key:meta.json::nested.ok', root).ok).toBe(true);
    expect(evaluateProbe('json-key:meta.json::nested.missing', root).ok).toBe(false);
  });
});

describe('fork-features catalog lifecycle', () => {
  it('supports add, render, check-index, update, and verify round-trip', () => {
    const root = makeTempWorkspace();
    mkdirSync(join(root, 'fork-features', 'guides'), { recursive: true });
    writeFileSync(join(root, 'fork-features', 'guides', 'tools-and-runtime.md'), '# Guide\n', 'utf8');
    writeFileSync(join(root, 'feature.ts'), 'export const HELLO = 1;\n', 'utf8');

    const catalogPath = join(root, 'fork-features', 'catalog.json');
    const indexPath = join(root, 'fork-features', 'INDEX.md');
    writeFileSync(
      catalogPath,
      JSON.stringify({ schemaVersion: 1, updatedAt: '2026-01-01', features: [] }, null, 2),
      'utf8',
    );

    const addCode = main([
      'add',
      '--root', root,
      '--catalog', catalogPath,
      '--id', 'sample-feature',
      '--name', 'Sample Feature',
      '--category', 'tools-and-runtime',
      '--risk', 'high',
      '--summary', 'A test entry for verification.',
      '--path', 'feature.ts',
      '--probe', 'file:feature.ts',
      '--probe', 'contains:feature.ts::HELLO = 1',
    ]);
    expect(addCode).toBe(0);

    const dupCode = main([
      'add',
      '--root', root,
      '--catalog', catalogPath,
      '--id', 'sample-feature',
      '--name', 'Duplicate',
      '--category', 'tools-and-runtime',
      '--summary', 'Should fail.',
      '--path', 'feature.ts',
      '--probe', 'file:feature.ts',
    ]);
    expect(dupCode).toBe(1);

    expect(main(['render', '--root', root, '--catalog', catalogPath, '--index', indexPath])).toBe(0);
    expect(main(['check-index', '--root', root, '--catalog', catalogPath, '--index', indexPath])).toBe(0);
    expect(main(['verify', '--root', root, '--catalog', catalogPath])).toBe(0);

    const rendered = readFileSync(indexPath, 'utf8');
    expect(rendered).toContain('sample-feature');

    rmSync(join(root, 'feature.ts'));
    expect(main(['verify', '--root', root, '--catalog', catalogPath])).toBe(1);

    expect(
      main([
        'update',
        'sample-feature',
        '--root', root,
        '--catalog', catalogPath,
        '--status', 'deprecated',
      ]),
    ).toBe(0);
    expect(main(['verify', '--root', root, '--catalog', catalogPath])).toBe(0);

    const staleCatalog = JSON.parse(readFileSync(catalogPath, 'utf8'));
    expect(validateCatalog(staleCatalog, root)).toEqual([]);
    expect(renderIndexMarkdown(staleCatalog)).toContain('deprecated');
  });

  it('extracts test paths and detects broken test references via check-tests', () => {
    expect(
      extractTestPathsFromCommand('cd packages/agent-core-v2 && bun test --isolate test/features/advisor'),
    ).toEqual(['packages/agent-core-v2/test/features/advisor']);
    expect(
      extractTestPathsFromCommand('cargo test --manifest-path apps/kimi-code/rust/Cargo.toml'),
    ).toEqual(['apps/kimi-code/rust/Cargo.toml']);

    const root = makeTempWorkspace();
    mkdirSync(join(root, 'fork-features', 'guides'), { recursive: true });
    mkdirSync(join(root, 'packages', 'pkg', 'test'), { recursive: true });
    writeFileSync(join(root, 'fork-features', 'guides', 'tools-and-runtime.md'), '# Guide\n', 'utf8');
    writeFileSync(join(root, 'package.json'), JSON.stringify({ scripts: { 'check:ok': 'echo ok' } }), 'utf8');
    writeFileSync(join(root, 'packages', 'pkg', 'test', 'ok.test.ts'), '', 'utf8');

    const catalogPath = join(root, 'fork-features', 'catalog.json');
    writeFileSync(
      catalogPath,
      JSON.stringify({
        schemaVersion: 1,
        features: [
          {
            id: 'ok-feat',
            name: 'OK',
            category: 'tools-and-runtime',
            risk: 'low',
            status: 'active',
            summary: 'ok',
            guide: 'guides/tools-and-runtime.md',
            paths: ['packages/pkg/test/ok.test.ts'],
            probes: ['file:packages/pkg/test/ok.test.ts'],
            tests: [
              'bun run check:ok',
              'cd packages/pkg && bun test --isolate test/ok.test.ts',
            ],
          },
        ],
      }),
      'utf8',
    );
    expect(main(['check-tests', '--root', root, '--catalog', catalogPath])).toBe(0);

    const badCatalog = JSON.parse(readFileSync(catalogPath, 'utf8'));
    badCatalog.features[0].tests.push('bun run check:missing');
    writeFileSync(catalogPath, JSON.stringify(badCatalog), 'utf8');
    expect(main(['check-tests', '--root', root, '--catalog', catalogPath])).toBe(1);
  });

  it('rejects path traversal, directory reads in content probes, and skips value-taking bun test flags', () => {
    const root = makeTempWorkspace();
    mkdirSync(join(root, 'src'), { recursive: true });
    writeFileSync(join(root, 'src', 'a.ts'), 'export const X = 1;\n', 'utf8');

    expect(evaluateProbe('contains:../secret.txt::root', root).ok).toBe(false);
    expect(evaluateProbe('file:../secret.txt', root).ok).toBe(false);
    const dirProbe = evaluateProbe('contains:src::X', root);
    expect(dirProbe.ok).toBe(false);
    expect(dirProbe.reason).toContain('not a file');

    expect(
      extractTestPathsFromCommand(
        'cd packages/core && bun test --isolate -t "my test" --timeout 5000 test/a.test.ts',
      ),
    ).toEqual(['packages/core/test/a.test.ts']);

    const catalogPath = join(root, 'catalog.json');
    writeFileSync(
      catalogPath,
      JSON.stringify({
        schemaVersion: 1,
        features: [
          {
            id: 'alpha',
            name: 'Alpha',
            category: 'tools-and-runtime',
            risk: 'low',
            status: 'active',
            summary: 'alpha',
            guide: 'guides/tools-and-runtime.md',
            paths: ['src/a.ts'],
            probes: ['file:src/a.ts'],
          },
        ],
      }),
      'utf8',
    );
    expect(main(['show', '--json', '--catalog', catalogPath, 'alpha'])).toBe(0);
    expect(
      validateCatalog(
        {
          schemaVersion: 1,
          features: [
            {
              id: 'bad-tags',
              name: 'Bad',
              category: 'tools-and-runtime',
              risk: 'low',
              status: 'active',
              summary: 'bad',
              guide: 'guides/tools-and-runtime.md',
              paths: ['src/a.ts'],
              probes: ['file:src/a.ts'],
              tags: [123 as unknown as string],
            },
          ],
        },
        undefined,
      ).length,
    ).toBeGreaterThan(0);
  });
});
