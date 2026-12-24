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
