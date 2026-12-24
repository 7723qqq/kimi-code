import { describe, expect, it } from 'bun:test';

import type { IEdgeCoProcessorClient } from '#/features/edgeCoProcessor/types';
import {
  collectAllowedReceiptRefs,
  distillFactCardConstraintsAsync,
} from '#/features/returnShaping/edgeFactCard';
import type { FactCard, ReturnReceipt } from '#/features/returnShaping/types';

const SAMPLE_CARD: FactCard = {
  epochId: 'mc_10',
  stepRange: [1, 10],
  backRef: { spillRefs: [] },
  verifiedChanges: [],
  eliminatedHypotheses: [],
  establishedConstraints: ['keep rust/Cargo.toml isolated'],
  openFacts: { unverifiedFiles: [], activeFails: [], quarantined: [] },
};

const SAMPLE_RECEIPTS: readonly ReturnReceipt[] = [
  {
    kind: 'verify',
    step: 4,
    toolCallId: 'tc_verify_1',
    cmd: 'bun run check:no-comments',
    exitCode: 0,
    redCount: 0,
    failedItems: [],
    warningCount: 0,
    spillRef: 'spill:v1',
  },
  {
    kind: 'edit',
    step: 3,
    toolCallId: 'tc_edit_1',
    path: 'packages/agent-core-v2/src/features/edgeCoProcessor/client.ts',
    linesDelta: 12,
    blindWrite: false,
    isError: false,
  },
];

describe('returnShaping edgeFactCard', () => {
  it('redacts secrets before calling edge model and merges grounded constraints', async () => {
    let seenState = '';
    const client: IEdgeCoProcessorClient = {
      decide: () => Promise.resolve([]),
      editShort: (_slot, req) => {
        seenState = req.state;
        return Promise.resolve({
          value: {
            establishedConstraints: [
              'keep rust/Cargo.toml isolated',
              'zero comments in packages/agent-core-v2',
            ],
            sourceRefs: ['tc_verify_1'],
          } as never,
          verifiedSourceRefs: ['tc_verify_1'],
          rejectedSourceRefs: [],
        });
      },
    };
    const secretReceipt: ReturnReceipt = {
      kind: 'verify',
      step: 5,
      toolCallId: 'tc_secret',
      cmd: 'curl -H "Authorization: Bearer sk-1234567890abcdefghijklmnop" http://127.0.0.1:8080',
      exitCode: 0,
      redCount: 0,
      failedItems: [],
      warningCount: 0,
    };
    const allowed = collectAllowedReceiptRefs([...SAMPLE_RECEIPTS, secretReceipt]);
    expect(allowed).toContain('tc_verify_1');
    expect(allowed).toContain('spill:v1');

    const enriched = await distillFactCardConstraintsAsync(client, SAMPLE_CARD, [
      ...SAMPLE_RECEIPTS,
      secretReceipt,
    ]);
    expect(seenState).not.toContain('sk-1234567890abcdefghijklmnop');
    expect(enriched.establishedConstraints).toEqual([
      'keep rust/Cargo.toml isolated',
      'zero comments in packages/agent-core-v2',
    ]);
    expect(enriched.verifiedChanges).toEqual([]);
  });

  it('returns the original card when no verified refs exist', async () => {
    const client: IEdgeCoProcessorClient = {
      decide: () => Promise.resolve([]),
      editShort: () =>
        Promise.resolve({
          value: {
            establishedConstraints: ['invented constraint'],
            sourceRefs: [],
          } as never,
          verifiedSourceRefs: [],
          rejectedSourceRefs: [],
        }),
    };
    const result = await distillFactCardConstraintsAsync(client, SAMPLE_CARD, SAMPLE_RECEIPTS);
    expect(result).toBe(SAMPLE_CARD);
  });
});
