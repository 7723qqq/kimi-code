import { describe, expect, test } from 'bun:test';
import { resolve } from 'node:path';

import {
  isNarrowVerifyCommand,
  isVerifiableEditTarget,
  suggestedVerifyCommand,
  verifyCommandCoversFile,
  verifyCommandCoversFiles,
} from '#/features/completionGuard/verifyScope';

const ROOT = resolve(process.cwd());

describe('verifiable edit targets', () => {
  test('accepts source files inside the workspace and rejects docs, external paths, and pseudo targets', () => {
    expect(isVerifiableEditTarget('src/a.ts', ROOT)).toBe(true);
    expect(isVerifiableEditTarget('packages/app/src/view.vue', ROOT)).toBe(true);
    expect(isVerifiableEditTarget('docs/AGENTS.md', ROOT)).toBe(false);
    expect(isVerifiableEditTarget(resolve(ROOT, '..', 'outside', 'file.ts'), ROOT)).toBe(false);
    expect(isVerifiableEditTarget('C:/Users/Administrator/.kimi-code/AGENTS.md', ROOT)).toBe(false);
    expect(isVerifiableEditTarget('<shell>', ROOT)).toBe(false);
  });
});

describe('verify command coverage', () => {
  test('a narrow pytest target clears only the matching source stem', () => {
    expect(verifyCommandCoversFile('pytest tests/test_a.py', 'src/a.py', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('pytest tests/test_a.py', 'src/b.py', { workspaceRoot: ROOT })).toBe(false);
    expect(verifyCommandCoversFile('pytest tests/test_a.py', 'src/a.rs', { workspaceRoot: ROOT })).toBe(false);
  });

  test('a narrow bun target matches .test.ts stems', () => {
    expect(verifyCommandCoversFile('bun test test/a.test.ts', 'src/a.ts', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('bun test test/a.test.ts', 'src/b.ts', { workspaceRoot: ROOT })).toBe(false);
  });

  test('a test directory target maps to its enclosing package', () => {
    expect(
      verifyCommandCoversFile('bun test packages/alpha/test/features', 'packages/alpha/src/a.ts', {
        workspaceRoot: ROOT,
      }),
    ).toBe(true);
    expect(
      verifyCommandCoversFile('bun test packages/alpha/test/features', 'packages/beta/src/b.ts', {
        workspaceRoot: ROOT,
      }),
    ).toBe(false);
  });

  test('unscoped commands cover only their ecosystem', () => {
    expect(verifyCommandCoversFile('cargo check', 'src/a.rs', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('cargo check', 'src/a.ts', { workspaceRoot: ROOT })).toBe(false);
    expect(verifyCommandCoversFile('bun run typecheck', 'src/a.ts', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('bun run typecheck', 'src/a.py', { workspaceRoot: ROOT })).toBe(false);
    expect(verifyCommandCoversFile('pytest -q', 'src/a.py', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('go test ./...', 'pkg/x/a.go', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('go test ./pkg/x', 'pkg/x/a.go', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile('go test ./pkg/x', 'pkg/y/b.go', { workspaceRoot: ROOT })).toBe(false);
  });

  test('cd restricts coverage to the directory the verify ran in', () => {
    const cmd = `cd "${resolve(ROOT, 'packages/alpha')}" && bun run typecheck`;
    expect(verifyCommandCoversFile(cmd, 'packages/alpha/src/a.ts', { workspaceRoot: ROOT })).toBe(true);
    expect(verifyCommandCoversFile(cmd, 'packages/beta/src/b.ts', { workspaceRoot: ROOT })).toBe(false);
  });

  test('unknown verify commands cover every verifiable file', () => {
    expect(verifyCommandCoversFiles('python manifest.py', ['src/a.py', 'src/b.py'], { workspaceRoot: ROOT })).toBe(
      true,
    );
  });

  test('identifies narrow test commands separately from full-suite verification', () => {
    expect(isNarrowVerifyCommand('pytest tests/test_a.py')).toBe(true);
    expect(isNarrowVerifyCommand('bun test test/a.test.ts')).toBe(true);
    expect(isNarrowVerifyCommand('bun test')).toBe(false);
    expect(isNarrowVerifyCommand('bun run e2e:headless login.spec.ts')).toBe(true);
    expect(isNarrowVerifyCommand('npx playwright test login.spec.ts')).toBe(true);
    expect(isNarrowVerifyCommand('bun run e2e:headless')).toBe(false);
    expect(isNarrowVerifyCommand('cargo check')).toBe(false);
    expect(isNarrowVerifyCommand('bun run typecheck')).toBe(false);
  });

  test('suggests one command per ecosystem present in the remaining files', () => {
    expect(suggestedVerifyCommand(['src/a.ts'])).toBe('bun test');
    expect(suggestedVerifyCommand(['src/a.rs'])).toBe('cargo check / cargo test');
    expect(suggestedVerifyCommand(['src/a.py'])).toBe('pytest');
    expect(suggestedVerifyCommand(['src/a.go'])).toBe('go test ./...');
    expect(suggestedVerifyCommand(['src/a.ts', 'src/a.rs'])).toBe('bun test / cargo check / cargo test');
    expect(suggestedVerifyCommand(['docs/AGENTS.md'])).toBeUndefined();
  });
});
