import { describe, expect, it } from 'bun:test';

import {
  DEFAULT_EDGE_NOUL_MIN_CONFIDENCE,
  proposeConceptLabelWithEdge,
  shouldSupersedeWithEdge,
} from '#/features/associativeMemory/edgeHooks';
import type { IEdgeCoProcessorClient } from '#/features/edgeCoProcessor/types';

function mockClient(overrides: Partial<IEdgeCoProcessorClient>): IEdgeCoProcessorClient {
  return {
    decide: () => Promise.resolve([]),
    editShort: () =>
      Promise.reject(new Error('not mocked')),
    ...overrides,
  };
}

describe('associativeMemory edgeHooks', () => {
  it('returns supersede decision only when confidence meets threshold', async () => {
    const high = mockClient({
      decide: () =>
        Promise.resolve([
          {
            id: 'supersede_check',
            probs: [0.1, 0.9],
            selected: 1,
            expectedScore: 0.9,
            confidence: DEFAULT_EDGE_NOUL_MIN_CONFIDENCE + 0.1,
          },
        ]),
    });
    expect(await shouldSupersedeWithEdge(high, 'timeout 2000', 'timeout 5000')).toBe(true);

    const low = mockClient({
      decide: () =>
        Promise.resolve([
          {
            id: 'supersede_check',
            probs: [0.45, 0.55],
            selected: 1,
            expectedScore: 0.55,
            confidence: 0.55,
          },
        ]),
    });
    expect(await shouldSupersedeWithEdge(low, 'a', 'b')).toBeUndefined();
  });

  it('rejects ambiguous, invalid and mismatched answers even with a high confidence', async () => {
    const answer = {
      id: 'supersede_check',
      probs: [0.1, 0.9],
      selected: 1,
      expectedScore: 0.9,
      confidence: 0.9,
    };
    for (const answers of [
      [],
      [answer, answer],
      [{ ...answer, id: 'another' }],
      [{ ...answer, confidence: Number.NaN }],
      [{ ...answer, confidence: 1.1 }],
      [{ ...answer, selected: 2 }],
      [{ ...answer, probs: [0.9, 0.1] }],
      [{ ...answer, probs: [0.1, Number.NaN] }],
      [{ ...answer, probs: [0, 0.9] }],
    ]) {
      const client = mockClient({ decide: () => Promise.resolve(answers) });
      expect(await shouldSupersedeWithEdge(client, 'old', 'new')).toBeUndefined();
    }
    const no = mockClient({
      decide: () => Promise.resolve([{ ...answer, selected: 0, probs: [0.9, 0.1], expectedScore: 0.1 }]),
    });
    expect(await shouldSupersedeWithEdge(no, 'old', 'new')).toBe(false);
  });

  it('uses the value comparison only for matching numeric fields and keeps scopes separate', async () => {
    const prompts: string[] = [];
    const client = mockClient({
      decide: (_slot, _state, questions) => {
        prompts.push(...questions.map((q) => q.prompt));
        return Promise.resolve([]);
      },
    });
    await shouldSupersedeWithEdge(client, 'cache ttl 30s', 'cache ttl 60s');
    await shouldSupersedeWithEdge(client, 'cache ttl 30s', 'cache ttl for tests 60s');
    await shouldSupersedeWithEdge(client, 'cache ttl 30s', 'cache ttl 30s');
    expect(prompts).toHaveLength(2);
    expect(prompts[0]).toContain('exact same setting');
    expect(prompts[1]).toContain('supersede');
  });

  it('normalizes proposed concept labels and rejects empty or oversized output', async () => {
    const okClient = mockClient({
      editShort: () =>
        Promise.resolve({
          value: { label: '  Loopback   Edge   Client  ' } as never,
          verifiedSourceRefs: [],
          rejectedSourceRefs: [],
        }),
    });
    expect(await proposeConceptLabelWithEdge(okClient, ['atom 1', 'atom 2'])).toBe(
      'Loopback Edge Client',
    );

    const emptyClient = mockClient({
      editShort: () =>
        Promise.resolve({
          value: { label: '   ' } as never,
          verifiedSourceRefs: [],
          rejectedSourceRefs: [],
        }),
    });
    expect(await proposeConceptLabelWithEdge(emptyClient, ['atom 1'])).toBeUndefined();
    expect(await proposeConceptLabelWithEdge(okClient, [])).toBeUndefined();
  });
});
