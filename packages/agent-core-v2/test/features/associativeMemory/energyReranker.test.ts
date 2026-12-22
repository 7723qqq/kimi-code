import { describe, expect, it } from 'bun:test';

import {
  createEnergyReranker,
  resolveEnergyReranker,
} from '#/features/associativeMemory/energyReranker';

function syntheticVector(dim: number, seed: number): number[] {
  const values = Array.from({ length: dim }, () => 0);
  let squared = 0;
  for (let index = 0; index < dim; index += 1) {
    const value =
      Math.sin((index + 1) * (0.11 + seed * 0.37)) + 0.5 * Math.cos((index + 1) * 0.013 * seed);
    values[index] = value;
    squared += value * value;
  }
  const scale = 1 / Math.sqrt(squared);
  return values.map((value) => Math.fround(value * scale));
}

function sigmoid(logit: number): number {
  return 1 / (1 + Math.exp(-logit));
}

describe('createEnergyReranker', () => {
  it('returns undefined for an unsupported dense dimension', () => {
    expect(createEnergyReranker(1536)).toBeUndefined();
  });

  it('requires the matching embedding model name', () => {
    expect(resolveEnergyReranker('bge-small-en-v1.5', 384)).toBeDefined();
    expect(resolveEnergyReranker('Xenova/bge-small-en-v1.5', 384)).toBeDefined();
    expect(resolveEnergyReranker('bge-small-zh-v1.5', 512)).toBeDefined();
    expect(resolveEnergyReranker('bekko-a8m', 384)).toBeUndefined();
    expect(resolveEnergyReranker('bekko-a25m', 384)).toBeUndefined();
    expect(resolveEnergyReranker('bge-small-en-v1.5', 512)).toBeUndefined();
    expect(resolveEnergyReranker(undefined, 384)).toBeUndefined();
  });

  it('matches the exported English model', () => {
    const reranker = createEnergyReranker(384);
    expect(reranker?.embeddingDimension).toBe(384);
    const scores = reranker!.scoreCandidates('login session credential', syntheticVector(384, 1), [
      {
        id: 'positive',
        text: 'the authentication service refreshes the session token twice before failing',
        denseVector: syntheticVector(384, 2),
      },
      {
        id: 'negative',
        text: 'the week starts on monday',
        denseVector: syntheticVector(384, 3),
      },
    ]);
    expect(scores.get('positive')).toBeCloseTo(sigmoid(-0.2706475257873535), 3);
    expect(scores.get('negative')).toBeCloseTo(sigmoid(1.4930956363677979), 3);
  });

  it('matches the exported Chinese model', () => {
    const reranker = createEnergyReranker(512);
    expect(reranker?.embeddingDimension).toBe(512);
    const scores = reranker!.scoreCandidates('登录 凭证 过期', syntheticVector(512, 1), [
      {
        id: 'positive',
        text: '登录状态使用的访问令牌每七天过期一次',
        denseVector: syntheticVector(512, 2),
      },
      {
        id: 'negative',
        text: '周一是一周的开始',
        denseVector: syntheticVector(512, 3),
      },
    ]);
    expect(scores.get('positive')).toBeCloseTo(sigmoid(2.1763336658477783), 3);
    expect(scores.get('negative')).toBeCloseTo(sigmoid(3.0557472705841064), 3);
  });

  it('ignores vectors whose dimension does not match the model', () => {
    const reranker = createEnergyReranker(384)!;
    const scores = reranker.scoreCandidates(
      'cue',
      [1, 0],
      [{ id: 'candidate', text: 'text', denseVector: [1, 0] }],
    );
    expect(scores.size).toBe(0);
  });
});
