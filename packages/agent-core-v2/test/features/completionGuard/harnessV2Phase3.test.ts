import { describe, expect, test } from 'bun:test';

import { DeltaRedFilter } from '#/features/completionGuard/deltaRedFilter';
import { ExecutionLedger, LEDGER_ITEM_STATUSES } from '#/features/completionGuard/ledger';
import {
  NEEDS_HUMAN_CIRCUIT_ACTIONS,
  NeedsHumanCircuitBreaker,
  READ_ONLY_EVALUATOR_VERDICTS,
  ReadOnlyBatchEvaluator,
} from '#/features/completionGuard/needsHumanGate';
import { WorkGraphScheduler } from '#/features/completionGuard/workGraph';

describe('Phase 3: DeltaRedFilter affected-subgraph isolation & 2x flaky debounce', () => {
  test('ignores out-of-scope pre-existing failures, flags newly introduced regressions, and debounces flaky tests', () => {
    const graph = new WorkGraphScheduler();
    graph.buildDag([
      { id: 'src/auth.ts', label: 'auth', filePath: 'src/auth.ts', exportedSymbols: ['verify'] },
      { id: 'src/api.ts', label: 'api', filePath: 'src/api.ts', dependsOn: ['src/auth.ts'] },
      { id: 'src/unrelated.ts', label: 'unrelated', filePath: 'src/unrelated.ts' },
    ]);

    const filter = new DeltaRedFilter();
    const baseline = [
      { id: 'fail:unrelated:1', filePath: 'src/unrelated.ts', message: 'pre-existing broken test' },
      { id: 'fail:auth:old', filePath: 'src/auth.ts', message: 'old auth issue' },
    ];
    const current = [
      { id: 'fail:unrelated:1', filePath: 'src/unrelated.ts', message: 'pre-existing broken test' },
      { id: 'fail:api:new', filePath: 'src/api.ts', message: 'caller broken by auth export change' },
    ];

    const delta = filter.computeDeltaRed(baseline, current, ['src/auth.ts'], { workGraph: graph });
    expect(delta.ok).toBe(false);
    expect(delta.ignoredOutOfScope.map((f) => f.id)).toEqual(['fail:unrelated:1']);
    expect(delta.newlyIntroduced.map((f) => f.id)).toEqual(['fail:api:new']);
    expect(delta.fixed.map((f) => f.id)).toEqual(['fail:auth:old']);

    const cleanDelta = filter.computeDeltaRed(
      baseline,
      [{ id: 'fail:unrelated:1', filePath: 'src/unrelated.ts', message: 'pre-existing broken test' }],
      ['src/auth.ts'],
      { workGraph: graph },
    );
    expect(cleanDelta.ok).toBe(true);
    expect(cleanDelta.newlyIntroduced).toEqual([]);

    const debounced = filter.evaluateWithDebounce(
      [
        { id: 'f1', filePath: 'src/api.ts', message: 'persistent' },
        { id: 'f2', filePath: 'src/api.ts', message: 'transient flake' },
      ],
      [
        { id: 'f1', filePath: 'src/api.ts', message: 'persistent' },
        { id: 'f3', filePath: 'src/api.ts', message: 'second-run flake' },
      ],
    );
    expect(debounced.confirmed.map((f) => f.id)).toEqual(['f1']);
    expect(debounced.flaky.map((f) => f.id).sort()).toEqual(['f2', 'f3']);
  });
});

describe('Phase 3: NeedsHumanCircuitBreaker & ReadOnlyBatchEvaluator', () => {
  test('rejects unsubstantiated MarkNeedsHuman, freezes downstream dependents, and trips 3-consecutive & 15% ratio breakers', () => {
    const ledger = new ExecutionLedger();
    for (let i = 1; i <= 10; i += 1) {
      ledger.registerItem(`item-${i}`, `src/m${i}.ts`);
    }

    const breaker = new NeedsHumanCircuitBreaker({
      maxAnomalyRatio: 0.15,
      maxConsecutiveAnomalies: 3,
    });

    const rejected = breaker.handleMarkNeedsHuman(
      {
        itemId: 'item-1',
        reason: 'too hard',
        evidence: '',
        attemptedApproaches: [],
      },
      ledger,
      10,
    );
    expect(rejected.action).toBe(NEEDS_HUMAN_CIRCUIT_ACTIONS.REJECT_MISSING_EVIDENCE);
    expect(rejected.accepted).toBe(false);

    const accepted = breaker.handleMarkNeedsHuman(
      {
        itemId: 'item-1',
        reason: 'Upstream schema specification is ambiguous',
        evidence: 'docs/spec.md omits v2 signature algorithm',
        attemptedApproaches: ['Checked all callers and existing tests'],
        dependentIds: ['item-2'],
      },
      ledger,
      10,
    );
    expect(accepted.action).toBe(NEEDS_HUMAN_CIRCUIT_ACTIONS.ACCEPT_AND_FREEZE_DEPENDENTS);
    expect(accepted.accepted).toBe(true);
    expect(accepted.frozenDependentIds).toEqual(['item-2']);
    expect(ledger.exportSnapshot().items.find((i) => i.id === 'item-2')?.status).toBe(
      LEDGER_ITEM_STATUSES.BLOCKED_BY,
    );

    const ratioTrip = breaker.handleMarkNeedsHuman(
      {
        itemId: 'item-3',
        reason: 'Missing private signing key in environment',
        evidence: 'SIGNING_KEY env var is unset in test runner',
        attemptedApproaches: ['Searched env and vault config'],
      },
      ledger,
      10,
    );
    expect(ratioTrip.action).toBe(NEEDS_HUMAN_CIRCUIT_ACTIONS.CIRCUIT_BREAKER_ABORT);
    expect(ratioTrip.anomalyRatio).toBeGreaterThan(0.15);
  });

  test('ReadOnlyBatchEvaluator promotes passing candidates, bounces incomplete/cheat items, and respects circuit breaker', async () => {
    const ledger = new ExecutionLedger();
    ledger.registerItem('c1', 'src/c1.ts');
    ledger.registerItem('c2', 'src/c2.ts');
    ledger.registerItem('c3', 'src/c3.ts');
    ledger.markCandidateDone('c1');
    ledger.markCandidateDone('c2');
    ledger.markCandidateDone('c3');

    const breaker = new NeedsHumanCircuitBreaker({
      maxAnomalyRatio: 0.5,
      maxConsecutiveAnomalies: 3,
    });
    const evaluator = new ReadOnlyBatchEvaluator();

    const report = await evaluator.evaluateBatch(
      [
        { id: 'c1', label: 'src/c1.ts', filePaths: ['src/c1.ts'] },
        { id: 'c2', label: 'src/c2.ts', filePaths: ['src/c2.ts'] },
        { id: 'c3', label: 'src/c3.ts', filePaths: ['src/c3.ts'] },
      ],
      (item) => {
        if (item.id === 'c1') {
          return {
            itemId: item.id,
            verdict: READ_ONLY_EVALUATOR_VERDICTS.PASS,
            summary: 'All new lines covered and wired cleanly',
          };
        }
        if (item.id === 'c2') {
          return {
            itemId: item.id,
            verdict: READ_ONLY_EVALUATOR_VERDICTS.FAIL_INCOMPLETE,
            summary: 'Error branch left unhandled',
          };
        }
        return {
          itemId: item.id,
          verdict: READ_ONLY_EVALUATOR_VERDICTS.NEEDS_HUMAN,
          summary: 'External protocol spec missing required field definition',
          evidence: 'RFC section 4.2 does not define field X',
        };
      },
      ledger,
      breaker,
      10,
    );

    expect(report.promotedIds).toEqual(['c1']);
    expect(report.bouncedIds).toEqual(['c2']);
    expect(report.needsHumanIds).toEqual(['c3']);
    expect(report.circuitBreakerAborted).toBe(false);
    expect(ledger.exportSnapshot().items.find((i) => i.id === 'c1')?.status).toBe(
      LEDGER_ITEM_STATUSES.VERIFIED_DONE,
    );
    expect(ledger.exportSnapshot().items.find((i) => i.id === 'c3')?.status).toBe(
      LEDGER_ITEM_STATUSES.NEEDS_HUMAN,
    );
  });
});
