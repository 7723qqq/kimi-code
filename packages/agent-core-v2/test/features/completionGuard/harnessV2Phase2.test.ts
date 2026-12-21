import { describe, expect, test } from 'bun:test';

import { DifferentialCoverageGate } from '#/features/completionGuard/diffCoverageGate';
import { ExecutionLedger, LEDGER_ITEM_STATUSES } from '#/features/completionGuard/ledger';
import {
  WORK_GRAPH_CONVENTIONS_MAX_LINES,
  WorkGraphScheduler,
  checkWiringAndOrphans,
} from '#/features/completionGuard/workGraph';

describe('Phase 2: WorkGraphScheduler DAG, export invalidation, conventions cap, and orphan gate', () => {
  test('schedules bottom-up clusters, invalidates dependents on export change, and caps conventions at 50 lines', () => {
    const scheduler = new WorkGraphScheduler();
    const dag = scheduler.buildDag([
      {
        id: 'types',
        label: 'core/types',
        filePath: 'src/core/types.ts',
        exportedSymbols: ['SessionConfig'],
      },
      {
        id: 'parser',
        label: 'core/parser',
        filePath: 'src/core/parser.ts',
        dependsOn: ['types'],
        exportedSymbols: ['parseSession'],
      },
      {
        id: 'runner',
        label: 'app/runner',
        filePath: 'src/app/runner.ts',
        dependsOn: ['parser'],
      },
      {
        id: 'utils',
        label: 'core/utils',
        filePath: 'src/core/utils.ts',
      },
    ]);

    expect(dag.hasCycle).toBe(false);
    expect(dag.topologicalOrder.indexOf('types')).toBeLessThan(
      dag.topologicalOrder.indexOf('parser'),
    );
    expect(dag.topologicalOrder.indexOf('parser')).toBeLessThan(
      dag.topologicalOrder.indexOf('runner'),
    );

    const firstCluster = scheduler.nextBottomUpCluster(new Set());
    expect(firstCluster.map((n) => n.id)).toEqual(['types', 'utils']);

    const secondCluster = scheduler.nextBottomUpCluster(new Set(['types', 'utils']));
    expect(secondCluster.map((n) => n.id)).toEqual(['parser']);

    const invalidated = scheduler.invalidateDependentsOnExportChange('src/core/types.ts', [
      'SessionConfig',
    ]);
    expect(invalidated).toEqual(['parser', 'runner']);

    const nonExportChange = scheduler.invalidateDependentsOnExportChange('src/core/types.ts', [
      'privateHelper',
    ]);
    expect(nonExportChange).toEqual([]);

    const manyLines = Array.from({ length: 80 }, (_, idx) => `Rule ${idx + 1}: keep it strict`);
    const injected = scheduler.injectConventions(manyLines);
    expect(injected.split('\n')).toHaveLength(WORK_GRAPH_CONVENTIONS_MAX_LINES);
  });

  test('detects b16-style orphan unwired module and passes once wired into caller/index', () => {
    const orphanDiff = [
      'diff --git a/src/modules/b16Helper.ts b/src/modules/b16Helper.ts',
      'new file mode 100644',
      '--- /dev/null',
      '+++ b/src/modules/b16Helper.ts',
      '@@ -0,0 +1,3 @@',
      '+export function computeB16Metric(x: number): number {',
      '+  return x * 2;',
      '+}',
    ].join('\n');

    const orphanRes = checkWiringAndOrphans(orphanDiff);
    expect(orphanRes.ok).toBe(false);
    expect(orphanRes.orphanModules).toHaveLength(1);
    expect(orphanRes.orphanModules[0]!.filePath).toBe('src/modules/b16Helper.ts');

    const wiredDiff = [
      orphanDiff,
      'diff --git a/src/modules/index.ts b/src/modules/index.ts',
      '--- a/src/modules/index.ts',
      '+++ b/src/modules/index.ts',
      '@@ -1,1 +1,2 @@',
      '+export { computeB16Metric } from "./b16Helper";',
    ].join('\n');

    const wiredRes = checkWiringAndOrphans(wiredDiff);
    expect(wiredRes.ok).toBe(true);
    expect(wiredRes.orphanModules).toHaveLength(0);
  });
});

describe('Phase 2: DifferentialCoverageGate LCOV + diff promotion', () => {
  test('blocks promotion when newly added executable lines have 0 hits and promotes once covered', () => {
    const gate = new DifferentialCoverageGate();
    const diff = [
      'diff --git a/src/billing.ts b/src/billing.ts',
      '--- a/src/billing.ts',
      '+++ b/src/billing.ts',
      '@@ -10,0 +11,5 @@',
      '+export type PriceRow = { amount: number };',
      '+export function calcTax(amount: number): number {',
      '+  if (amount <= 0) return 0;',
      '+  return amount * 0.1;',
      '+}',
    ].join('\n');

    const uncoveredLcov = [
      'SF:src/billing.ts',
      'DA:12,1',
      'DA:13,1',
      'DA:14,0',
      'end_of_record',
    ].join('\n');

    const evalFail = gate.evaluate(uncoveredLcov, diff);
    expect(evalFail.ok).toBe(false);
    expect(evalFail.uncoveredLines.some((u) => u.filePath === 'src/billing.ts' && u.line === 14)).toBe(true);

    const promoFail = gate.promoteCandidateItems(
      [{ id: 'billing', filePaths: ['src/billing.ts'] }],
      uncoveredLcov,
      diff,
    );
    expect(promoFail.promotedIds).toEqual([]);
    expect(promoFail.rejectedIds).toEqual(['billing']);

    const coveredLcov = [
      'SF:src/billing.ts',
      'DA:12,1',
      'DA:13,1',
      'DA:14,2',
      'end_of_record',
    ].join('\n');

    const promoPass = gate.promoteCandidateItems(
      [{ id: 'billing', filePaths: ['src/billing.ts'] }],
      coveredLcov,
      diff,
    );
    expect(promoPass.promotedIds).toEqual(['billing']);
    expect(promoPass.rejectedIds).toEqual([]);
  });
});

describe('Phase 2: ExecutionLedger v2 state machine & review evidence sign-off', () => {
  test('supports candidate_done -> verified_done, needs_human freezing blocked_by dependents, and structured review evidence', () => {
    const ledger = new ExecutionLedger();
    ledger.registerItem('item-a', 'src/a.ts');
    ledger.registerItem('item-b', 'src/b.ts');
    ledger.registerItem('item-c', 'src/c.ts');

    const cand = ledger.markCandidateDone('item-a');
    expect(cand?.status).toBe(LEDGER_ITEM_STATUSES.CANDIDATE_DONE);
    expect(ledger.doneCount()).toBe(0);

    const verified = ledger.promoteToVerifiedDone('item-a');
    expect(verified?.status).toBe(LEDGER_ITEM_STATUSES.VERIFIED_DONE);
    expect(ledger.doneCount()).toBe(1);

    const human = ledger.markNeedsHuman('item-b', 'Missing external API contract', ['item-c']);
    expect(human.item?.status).toBe(LEDGER_ITEM_STATUSES.NEEDS_HUMAN);
    expect(human.frozenDependentIds).toEqual(['item-c']);
    const snap = ledger.exportSnapshot();
    const itemC = snap.items.find((i) => i.id === 'item-c');
    expect(itemC?.status).toBe(LEDGER_ITEM_STATUSES.BLOCKED_BY);
    expect(itemC?.blockedBy).toBe('item-b');

    ledger.registerItem('audit-1', 'src/auth.ts');
    expect(ledger.canSignOffReviewItem('audit-1')).toBe(false);
    expect(
      ledger.recordReviewEvidence('audit-1', {
        file: 'src/auth.ts',
        lineRange: '42-58',
        symbol: 'verifyJwt',
        verdict: 'ok',
        evidenceQuote: '',
      }),
    ).toBeUndefined();
    expect(ledger.canSignOffReviewItem('audit-1')).toBe(false);

    const signed = ledger.recordReviewEvidence('audit-1', {
      file: 'src/auth.ts',
      lineRange: '42-58',
      symbol: 'verifyJwt',
      verdict: 'safe',
      evidenceQuote: 'signature verified via jose.jwtVerify before claims access',
    });
    expect(signed?.status).toBe(LEDGER_ITEM_STATUSES.VERIFIED_DONE);
    expect(ledger.canSignOffReviewItem('audit-1')).toBe(true);
  });
});
