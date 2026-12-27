import { describe, expect, test } from 'bun:test';

import { classifyToolCall } from '#/features/completionGuard/classifier';
import { resolveEffectivePolicy } from '#/features/completionGuard/completionGuardConfig';

const checks = resolveEffectivePolicy({ enabled: true }, 'provider', 'model', new Set()).checks;

function classify(command: string) {
  return classifyToolCall(
    { name: 'bash', arguments: JSON.stringify({ command }) },
    checks,
  );
}

describe('completionGuard repository verification commands', () => {
  test('recognizes the package test entrypoint', () => {
    expect(classify('cd D:/kimi/kimi-code && bun run test --package=packages/app-core').kind).toBe(
      'verify',
    );
  });

  test('recognizes split-suite and package-test scripts invoked through bun', () => {
    expect(
      classify('cd D:/kimi/kimi-code/packages/app-client && bun ../../scripts/run-split-suite.mjs').kind,
    ).toBe('verify');
    expect(
      classify('cd D:/kimi/kimi-code/packages/kap-server && bun ../../scripts/run-package-tests.mjs --root=test')
        .kind,
    ).toBe('verify');
  });

  test('tracks only paths actually written by interpreter scripts', () => {
    const script = [
      "python3 - <<'PY'",
      'from pathlib import Path',
      "p = Path('packages/app-core/test/wireContract.test.ts')",
      "print('scripts/run-split-suite.mjs')",
      'p.write_text("export {};\\n")',
      'PY',
    ].join('\n');
    const result = classify(script);
    expect(result.kind).toBe('edit');
    expect(result.shellEdits?.targets).toEqual(['packages/app-core/test/wireContract.test.ts']);
  });
});
