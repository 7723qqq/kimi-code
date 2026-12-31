import { describe, expect, test } from 'bun:test';

import { createAssistantMessage, createToolMessage, createUserMessage, type Message } from '@moonshot-ai/core/llm/message';

import {
  resolveEffectivePolicy,
} from '#/features/completionGuard/completionGuardConfig';
import { exportPreferencePairs } from '#/features/completionGuard/dataset';
import {
  inferInferredVerify,
  inferredVerifyToGoalCheckResult,
  isInferredVerifyCommand,
  parseFailureCount,
} from '#/features/completionGuard/implicitVerify';
import { deriveWorkState } from '#/features/completionGuard/tracker';
import type { GuardAuditEvent } from '#/features/completionGuard/types';

const checks = resolveEffectivePolicy(
  { enabled: true },
  'minimax-cn-coding-plan',
  'DeepSeek-Flash',
  new Set(),
).checks;

function runVerify(cmd: string, output: string, after?: Message[]): Message[] {
  const messages: Message[] = [
    createUserMessage('fix the failing tests'),
    createAssistantMessage([{ type: 'text', text: 'run tests' }], [
      { type: 'function', id: 'call_v1', name: 'shell', arguments: JSON.stringify({ command: cmd }) },
    ]),
    createToolMessage('call_v1', output),
    ...(after ?? []),
  ];
  return messages;
}

describe('parseFailureCount', () => {
  test('parses bun, vitest, pytest, tsc, cargo, eslint, and go failure summaries', () => {
    expect(parseFailureCount(' 3 pass\n 2 fail\nRan 5 tests across 1 file.')).toBe(2);
    expect(parseFailureCount(' Tests  1 failed | 2 passed (3)')).toBe(1);
    expect(parseFailureCount('1 failed, 4 passed in 0.12s')).toBe(1);
    expect(parseFailureCount('src/a.ts(1,2): error TS2322: nope\nFound 2 errors.')).toBe(2);
    expect(parseFailureCount('error: could not compile `app` due to 3 previous errors')).toBe(3);
    expect(parseFailureCount('\u001B[31m✖ 4 problems (2 errors, 2 warnings)\u001B[0m')).toBe(2);
    expect(parseFailureCount('--- FAIL: TestA\n--- FAIL: TestB')).toBe(2);
    expect(parseFailureCount('all green')).toBeUndefined();
  });
});

describe('isInferredVerifyCommand', () => {
  test('accepts common test, typecheck, and build commands and rejects unrelated shell calls', () => {
    expect(isInferredVerifyCommand('bun test test/a.test.ts', checks)).toBe(true);
    expect(isInferredVerifyCommand('pytest -q', checks)).toBe(true);
    expect(isInferredVerifyCommand('bunx tsc --noEmit', checks)).toBe(true);
    expect(isInferredVerifyCommand('cargo check', checks)).toBe(true);
    expect(isInferredVerifyCommand('bun run build', checks)).toBe(true);
    expect(isInferredVerifyCommand('ls -la', checks)).toBe(false);
    expect(isInferredVerifyCommand('git status', checks)).toBe(false);
  });
});

describe('inferInferredVerify', () => {
  test('derives redCount from a failing verify command and zero from a passing one', () => {
    const failing = deriveWorkState(
      runVerify('bun test', 'exit code 1\n 3 pass\n 2 fail\nRan 5 tests across 1 file.'),
      checks,
    );
    const failSignal = inferInferredVerify(failing, checks);
    expect(failSignal).toBeDefined();
    expect(failSignal?.cmd).toBe('bun test');
    expect(failSignal?.exitCode).toBe(1);
    expect(failSignal?.redCount).toBe(2);
    const goal = inferredVerifyToGoalCheckResult(failSignal!);
    expect(goal.ok).toBe(false);
    expect(goal.redCount).toBe(2);
    expect(goal.exitCode).toBe(1);

    const passing = deriveWorkState(runVerify('bun test', ' 5 pass\n 0 fail'), checks);
    const passSignal = inferInferredVerify(passing, checks);
    expect(passSignal?.exitCode).toBe(0);
    expect(passSignal?.redCount).toBe(0);
    expect(inferredVerifyToGoalCheckResult(passSignal!).ok).toBe(true);
  });

  test('does not manufacture a green verdict from empty test runs or tool metadata queries', () => {
    for (const cmd of ['bun run tsc --version', 'bun test --help', 'vitest list', 'echo "bun test"']) {
      expect(isInferredVerifyCommand(cmd, checks)).toBe(false);
    }
    for (const [cmd, output] of [
      ['bun test ./fixture.ts', '0 pass\n0 fail\nRan 0 tests across 1 file.\nexit code 0'],
      ['vitest run', '\u001B[33mNo test files found, exiting with code 0\u001B[0m'],
      ['pytest', 'no tests ran in 0.01s'],
    ] as const) {
      expect(inferInferredVerify(deriveWorkState(runVerify(cmd, output), checks), checks)).toBeUndefined();
    }
    const failed = runVerify('bun test', '0 pass\n2 fail\nCommand failed with exit code: 1.');
    expect(inferInferredVerify(deriveWorkState(failed, checks), checks)?.exitCode).toBe(1);
    const mixed = runVerify('bun test', 'Ran 3 tests across 1 file.\nRan 0 tests across 1 file.');
    expect(inferInferredVerify(deriveWorkState(mixed, checks), checks)?.exitCode).toBe(0);
  });

  test('ignores stale verification followed by newer edits and non-verify commands', () => {
    const stale = runVerify('bun test', ' 3 pass\n 2 fail', [
      createAssistantMessage([{ type: 'text', text: 'edit' }], [
        { type: 'function', id: 'call_e1', name: 'write_file', arguments: '{"path":"src/a.ts","content":"x"}' },
      ]),
      createToolMessage('call_e1', 'Wrote 1 line'),
    ]);
    expect(inferInferredVerify(deriveWorkState(stale, checks), checks)).toBeUndefined();

    const nonVerify = deriveWorkState(runVerify('ls -la', 'a.ts\nb.ts'), checks);
    expect(inferInferredVerify(nonVerify, checks)).toBeUndefined();
  });
});

describe('inferred_verify reward weighting', () => {
  const events: GuardAuditEvent[] = [
    {
      ts: '2026-12-19T00:00:00.000Z',
      agentId: 'main',
      turnId: 1,
      step: 1,
      provider: 'p',
      model: 'm',
      mode: 'thinking_and_msg',
      kind: 'intercept_continue',
      injectedThinking: 'fix the failing test now',
      remainingBefore: 2,
      verifySource: 'inferred_verify',
      violations: ['goal_remaining'],
    },
    {
      ts: '2026-12-19T00:00:01.000Z',
      agentId: 'main',
      turnId: 1,
      step: 2,
      provider: 'p',
      model: 'm',
      mode: 'thinking_and_msg',
      kind: 'followup_step',
      nextTools: ['Edit'],
      remainingBefore: 2,
      verifySource: 'inferred_verify',
    },
    {
      ts: '2026-12-19T00:00:02.000Z',
      agentId: 'main',
      turnId: 1,
      step: 2,
      provider: 'p',
      model: 'm',
      mode: 'thinking_and_msg',
      kind: 'allow_done',
      remainingAfter: 0,
      verifySource: 'inferred_verify',
    },
  ];

  test('marks and discounts inferred_verify pairs relative to explicit goal_check pairs', () => {
    const [inferredPair] = exportPreferencePairs(events);
    expect(inferredPair?.rewardSource).toBe('inferred_verify');
    expect(inferredPair?.remainingBefore).toBe(2);
    expect(inferredPair?.remainingAfter).toBe(0);
    expect(inferredPair?.deltaRemaining).toBe(-2);
    expect(inferredPair?.reward).toBe(0.6);
    expect(inferredPair?.discountedReward).toBe(1.2);

    const explicit = events.map((ev) => ({ ...ev, verifySource: 'goal_check' as const }));
    const [explicitPair] = exportPreferencePairs(explicit);
    expect(explicitPair?.rewardSource).toBe('delta_remaining');
    expect(explicitPair?.reward).toBe(1);
    expect(explicitPair?.discountedReward).toBe(2);
  });
});