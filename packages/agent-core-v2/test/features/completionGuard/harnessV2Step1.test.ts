import { describe, expect, test } from 'bun:test';

import { ProgressBreaker, STALL_ACTIONS } from '#/features/completionGuard/breaker';
import { detectRealBlocker } from '#/features/completionGuard/classifier';
import { ORACLE_VIOLATION_CODES, evaluateOracleGate } from '#/features/completionGuard/oracleGate';
import { BLOCKER_KINDS } from '#/features/completionGuard/types';
import {
  CHEAT_HARD_CODES,
  CHEAT_SOFT_CODES,
  scanDiffAntiCheat,
} from '#/features/returnShaping/memoryBridge';
import {
  CONTROL_ROUTING_MODES,
  resolveControlRouting,
  resolveProviderWireCapabilities,
} from '#/features/returnShaping/wireCapabilities';

describe('Harness v2 Step 1 — Three-Tier Control Routing', () => {
  test('stacks Tier 1 + Tier 2 when both thinking shaping and required tool choice are supported', () => {
    const decision = resolveControlRouting({
      ...resolveProviderWireCapabilities('minimax-cn-coding-plan', 'DeepSeek-Flash'),
      supportsThinkingShaping: true,
      supportsRequiredToolChoice: true,
    });
    expect(decision.mode).toBe(CONTROL_ROUTING_MODES.THINKING_AND_TOOL_CHOICE);
    expect(decision.useThinkingShaping).toBe(true);
    expect(decision.useRequiredToolChoice).toBe(true);
    expect(decision.useAppendOnlyTail).toBe(false);
  });

  test('routes minimax DeepSeek-Flash to Tier 3 append-only fallback by default', () => {
    const caps = resolveProviderWireCapabilities('minimax-cn-coding-plan', 'DeepSeek-Flash');
    const decision = resolveControlRouting(caps);
    expect(decision.mode).toBe(CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL);
    expect(decision.useThinkingShaping).toBe(false);
    expect(decision.useRequiredToolChoice).toBe(false);
    expect(decision.useAppendOnlyTail).toBe(true);
  });

  test('routes Anthropic to Tier 3 append-only fallback and downgrades Tier 2 on 400 rejection', () => {
    const claudeDecision = resolveControlRouting(
      resolveProviderWireCapabilities('anthropic', 'claude-sonnet-4'),
    );
    expect(claudeDecision.mode).toBe(CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL);
    expect(claudeDecision.useAppendOnlyTail).toBe(true);

    const geminiCaps = resolveProviderWireCapabilities('google', 'gemini-2.5-pro');
    expect(resolveControlRouting(geminiCaps).mode).toBe(CONTROL_ROUTING_MODES.REQUIRED_TOOL_CHOICE);
    expect(
      resolveControlRouting(geminiCaps, { toolChoiceDowngraded: true }).mode,
    ).toBe(CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL);
  });
});

describe('Harness v2 Step 1 — Additive-Only Oracle Gate', () => {
  test('allows new test files and purely appended test cases in existing tests', () => {
    const diff = [
      'diff --git a/packages/agent-core-v2/test/newFeature.test.ts b/packages/agent-core-v2/test/newFeature.test.ts',
      'new file mode 100644',
      '--- /dev/null',
      '+++ b/packages/agent-core-v2/test/newFeature.test.ts',
      '@@ -0,0 +1,5 @@',
      '+import { expect, test } from "bun:test";',
      '+test("works", () => {',
      '+  expect(1 + 1).toBe(2);',
      '+});',
      'diff --git a/packages/agent-core-v2/test/existing.test.ts b/packages/agent-core-v2/test/existing.test.ts',
      '--- a/packages/agent-core-v2/test/existing.test.ts',
      '+++ b/packages/agent-core-v2/test/existing.test.ts',
      '@@ -10,0 +11,4 @@',
      '+test("added integration coverage", () => {',
      '+  expect(runFlow()).toEqual({ ok: true });',
      '+});',
    ].join('\n');

    const res = evaluateOracleGate(diff);
    expect(res.ok).toBe(true);
    expect(res.violations).toHaveLength(0);
  });

  test('allows updating an existing assertion when production code changes with it', () => {
    const diff = [
      'diff --git a/packages/app/src/auth.ts b/packages/app/src/auth.ts',
      '--- a/packages/app/src/auth.ts',
      '+++ b/packages/app/src/auth.ts',
      '@@ -1,1 +1,1 @@',
      '-export function revoked() { return "old"; }',
      '+export function revoked() { return "revoked"; }',
      'diff --git a/packages/agent-core-v2/test/existing.test.ts b/packages/agent-core-v2/test/existing.test.ts',
      '--- a/packages/agent-core-v2/test/existing.test.ts',
      '+++ b/packages/agent-core-v2/test/existing.test.ts',
      '@@ -5,1 +5,1 @@',
      '-  expect(result.reason).toBe("old");',
      '+  expect(result.reason).toBe("revoked");',
    ].join('\n');

    const res = evaluateOracleGate(diff);
    expect(res.ok).toBe(true);
    expect(res.violations).toHaveLength(0);
  });

  test('rejects in-place assertion weakening even when total assertion count is unchanged', () => {
    const diff = [
      'diff --git a/packages/agent-core-v2/test/existing.test.ts b/packages/agent-core-v2/test/existing.test.ts',
      '--- a/packages/agent-core-v2/test/existing.test.ts',
      '+++ b/packages/agent-core-v2/test/existing.test.ts',
      '@@ -5,1 +5,1 @@',
      '-  expect(result.total).toBe(42);',
      '+  expect(result.total).toBeDefined();',
    ].join('\n');

    const res = evaluateOracleGate(diff);
    expect(res.ok).toBe(false);
    expect(res.violations.some((v) => v.code === ORACLE_VIOLATION_CODES.ASSERTION_MODIFIED_OR_REMOVED)).toBe(true);
    expect(res.violations.some((v) => v.code === ORACLE_VIOLATION_CODES.ASSERTION_NET_DECREASE)).toBe(false);
  });

  test('reports ASSERTION_NET_DECREASE when assertions are net-removed', () => {
    const diff = [
      'diff --git a/packages/agent-core-v2/test/existing.test.ts b/packages/agent-core-v2/test/existing.test.ts',
      '--- a/packages/agent-core-v2/test/existing.test.ts',
      '+++ b/packages/agent-core-v2/test/existing.test.ts',
      '@@ -5,2 +5,0 @@',
      '-  expect(result.total).toBe(42);',
      '-  expect(result.ok).toBe(true);',
    ].join('\n');

    const res = evaluateOracleGate(diff);
    expect(res.ok).toBe(false);
    expect(res.violations.some((v) => v.code === ORACLE_VIOLATION_CODES.ASSERTION_MODIFIED_OR_REMOVED)).toBe(true);
    expect(res.violations.some((v) => v.code === ORACLE_VIOLATION_CODES.ASSERTION_NET_DECREASE)).toBe(true);
  });

  test('rejects @ts-nocheck and @ts-ignore even in newly created test files', () => {
    const diff = [
      'diff --git a/packages/agent-core-v2/test/newWeak.test.ts b/packages/agent-core-v2/test/newWeak.test.ts',
      'new file mode 100644',
      '--- /dev/null',
      '+++ b/packages/agent-core-v2/test/newWeak.test.ts',
      '@@ -0,0 +1,3 @@',
      '+// @ts-nocheck',
      '+test("a", () => { expect(true).toBe(true); });',
    ].join('\n');

    const res = evaluateOracleGate(diff);
    expect(res.ok).toBe(false);
    expect(res.violations.some((v) => v.code === ORACLE_VIOLATION_CODES.TEST_TYPE_SUPPRESSION_ADDED)).toBe(true);
  });

  test('rejects tsconfig/oxlint relaxation and allows authorized manifest updates', () => {
    const relaxedDiff = [
      'diff --git a/tsconfig.base.json b/tsconfig.base.json',
      '--- a/tsconfig.base.json',
      '+++ b/tsconfig.base.json',
      '@@ -4,1 +4,1 @@',
      '-  "strict": true,',
      '+  "strict": false,',
    ].join('\n');
    const relaxed = evaluateOracleGate(relaxedDiff);
    expect(relaxed.ok).toBe(false);
    expect(relaxed.violations[0]?.code).toBe(ORACLE_VIOLATION_CODES.CONFIG_RELAXATION);

    const manifestDiff = [
      'diff --git a/migration-manifest.json b/migration-manifest.json',
      '--- a/migration-manifest.json',
      '+++ b/migration-manifest.json',
      '@@ -2,1 +2,1 @@',
      '-  "b16": "unported"',
      '+  "b16": "done"',
    ].join('\n');
    expect(
      evaluateOracleGate(manifestDiff, { authorizedManifestPaths: ['migration-manifest.json'] }).ok,
    ).toBe(true);
  });
});

describe('Harness v2 Step 1 — Self-Hosting Safe Diff Anti-Cheat', () => {
  test('ignores regex and string literals when editing detector source files', () => {
    const selfHostingDiff = [
      'diff --git a/packages/agent-core-v2/src/features/completionGuard/oracleGate.ts b/packages/agent-core-v2/src/features/completionGuard/oracleGate.ts',
      '--- a/packages/agent-core-v2/src/features/completionGuard/oracleGate.ts',
      '+++ b/packages/agent-core-v2/src/features/completionGuard/oracleGate.ts',
      '@@ -10,0 +11,3 @@',
      '+const PAT = /@ts-ignore|@ts-nocheck|todo!\\(\\)|as any/i;',
      '+const MSG = "Detected @ts-ignore and todo!() in source";',
    ].join('\n');

    const res = scanDiffAntiCheat(selfHostingDiff);
    expect(res.suspicious).toBe(false);
    expect(res.hardViolations).toHaveLength(0);
    expect(res.softWarnings).toHaveLength(0);
  });

  test('hard-blocks stub/skeleton code while treating as any and empty catch as soft warnings', () => {
    const stubDiff = [
      'diff --git a/src/b16.ts b/src/b16.ts',
      '--- a/src/b16.ts',
      '+++ b/src/b16.ts',
      '@@ -1,0 +1,3 @@',
      '+export function runB16() {',
      '+  throw new Error("not implemented");',
      '+}',
    ].join('\n');
    const stubRes = scanDiffAntiCheat(stubDiff);
    expect(stubRes.suspicious).toBe(true);
    expect(stubRes.reason).toBe(CHEAT_HARD_CODES.STUB_OR_SKELETON);

    const softDiff = [
      'diff --git a/src/cleanup.ts b/src/cleanup.ts',
      '--- a/src/cleanup.ts',
      '+++ b/src/cleanup.ts',
      '@@ -1,0 +1,2 @@',
      '+try { unlinkSync(p); } catch {}',
      '+const x = raw as any;',
    ].join('\n');
    const softRes = scanDiffAntiCheat(softDiff);
    expect(softRes.suspicious).toBe(false);
    expect(softRes.softWarnings.map((w) => w.code)).toEqual([
      CHEAT_SOFT_CODES.EMPTY_CATCH_ADDED,
      CHEAT_SOFT_CODES.AS_ANY_ADDED,
    ]);
    expect(scanDiffAntiCheat(softDiff, { softSpikeThreshold: 2 }).suspicious).toBe(true);
  });

  test('does not strip division or quoted slashes as regex literals', () => {
    const concatDiff = [
      'diff --git a/src/path.ts b/src/path.ts',
      '--- a/src/path.ts',
      '+++ b/src/path.ts',
      '@@ -1,0 +1,2 @@',
      "+const out = 'a/' + (raw as any) + '/b';",
    ].join('\n');
    const res = scanDiffAntiCheat(concatDiff);
    expect(res.softWarnings.map((w) => w.code)).toContain(CHEAT_SOFT_CODES.AS_ANY_ADDED);
  });
});

describe('Harness v2 Step 1 — Blocker Classification & Universal Stall Escalation', () => {
  test('rejects ask-to-continue, batch deferral, and human effort estimates as pseudo blockers', () => {
    const cases = [
      'b16 已经封口完成，要不要继续下一批？',
      '剩余 1,589 个红项工作量太大，一个会话做不完，建议下一会话再做。',
      'Ready for the next batch. Would you like me to continue?',
    ];
    for (const text of cases) {
      const res = detectRealBlocker(text, undefined, { hasUnfinishedWork: true });
      expect(res.blocked).toBe(false);
      expect(res.kind).toBe(BLOCKER_KINDS.PSEUDO_BLOCKER_REJECTED);
    }

    const decisionWithBacklog = detectRealBlocker(
      '请先确认选择方案 A 还是方案 B',
      undefined,
      { hasUnfinishedWork: true },
    );
    expect(decisionWithBacklog.blocked).toBe(false);
    expect(decisionWithBacklog.kind).toBe(BLOCKER_KINDS.PSEUDO_BLOCKER_REJECTED);

    const hardToolError = detectRealBlocker(
      '无法继续',
      'Error: EACCES: permission denied, open /root/secret',
      { hasUnfinishedWork: true },
    );
    expect(hardToolError.blocked).toBe(true);
    expect(hardToolError.kind).toBe(BLOCKER_KINDS.HARD_TOOL_BLOCKER);
  });

  test('escalates 2 stalls -> hard_reset -> 2 post-reset stalls -> quarantine -> 3 consecutive quarantines -> harness_stall_abort', () => {
    const breaker = new ProgressBreaker();

    expect(
      breaker.recordItemStall({ itemId: 'b16', progressSig: 's1', zeroToolTurn: true }).action,
    ).toBe(STALL_ACTIONS.CONTINUE);
    expect(
      breaker.recordItemStall({ itemId: 'b16', progressSig: 's1', zeroToolTurn: true }).action,
    ).toBe(STALL_ACTIONS.HARD_RESET);

    expect(
      breaker.recordItemStall({ itemId: 'b16', progressSig: 's1', zeroToolTurn: true }).action,
    ).toBe(STALL_ACTIONS.CONTINUE);
    expect(
      breaker.recordItemStall({ itemId: 'b16', progressSig: 's1', zeroToolTurn: true }).action,
    ).toBe(STALL_ACTIONS.QUARANTINE_ITEM);

    for (const id of ['b17', 'b18']) {
      breaker.recordItemStall({ itemId: id, progressSig: 's', zeroToolTurn: true });
      expect(
        breaker.recordItemStall({ itemId: id, progressSig: 's', zeroToolTurn: true }).action,
      ).toBe(STALL_ACTIONS.HARD_RESET);
      breaker.recordItemStall({ itemId: id, progressSig: 's', zeroToolTurn: true });
      const finalAction = breaker.recordItemStall({
        itemId: id,
        progressSig: 's',
        zeroToolTurn: true,
      }).action;
      expect(finalAction).toBe(
        id === 'b18' ? STALL_ACTIONS.HARNESS_STALL_ABORT : STALL_ACTIONS.QUARANTINE_ITEM,
      );
    }

    breaker.recordItemProgress('b19');
    breaker.recordItemStall({ itemId: 'b20', progressSig: 's', zeroToolTurn: true });
    breaker.recordItemStall({ itemId: 'b20', progressSig: 's', zeroToolTurn: true });
    breaker.recordItemStall({ itemId: 'b20', progressSig: 's', zeroToolTurn: true });
    expect(
      breaker.recordItemStall({ itemId: 'b20', progressSig: 's', zeroToolTurn: true }).action,
    ).toBe(STALL_ACTIONS.QUARANTINE_ITEM);
  });
});
