import { describe, expect, it } from 'bun:test';
import type { InProcessEdgeNativeRuntime } from '#/features/edgeCoProcessor/nativeRuntime';
import {
  DEFAULT_ATOMIC_PRINCIPLES,
  findUngroundedNumbers,
  routeAndVerifyPrinciple,
  solvePromoPrinciple,
  solveTwoGroupPairPrinciple,
} from '#/features/edgeCoProcessor/principleRouter';

function createFakeRuntime(handlers: {
  noul: (state: string, prompt: string) => number;
  generate: (prompt: string) => string;
}): InProcessEdgeNativeRuntime {
  return {
    risk: () => Promise.resolve(undefined),
    embed: () => Promise.resolve([]),
    rerank: () => Promise.resolve([]),
    ensureGpuStarted: () => Promise.resolve(),
    gpuDecide: () => Promise.resolve({ logits: [0, 0], probs: [0.5, 0.5], selected: 0, confidence: 0.5 }),
    gpuDecideNoul: (state, prompt) => {
      const pTrue = handlers.noul(state, prompt);
      return Promise.resolve({ probs: [1 - pTrue, pTrue], selected: pTrue >= 0.5 ? 1 : 0, confidence: Math.max(pTrue, 1 - pTrue) });
    },
    gpuGenerate: (prompt) => Promise.resolve({ text: handlers.generate(prompt), tokens: 32, elapsedMs: 12 }),
    stop: () => Promise.resolve(),
  };
}

function noulForPrompt(prompt: string): number {
  if (prompt.includes('different attributes')) return 0.96;
  if (prompt.includes('buy-M-get-K')) return 0.01;
  return 0.95;
}

function extractionAttempt(call: number): string {
  if (call === 1) {
    return JSON.stringify({ g1_name: '木球', g1_targetA: 1, g1_targetB: 1, g1_other: 0, g2_name: '金属球', g2_targetA: 4, g2_targetB: 3, g2_other: 2, distinguishable: true });
  }
  return JSON.stringify({ g1_name: '木球', g1_targetA: 5, g1_targetB: 8, g1_other: 6, g2_name: '金属球', g2_targetA: 4, g2_targetB: 3, g2_other: 2, distinguishable: true });
}

describe('principleRouter solvers', () => {
  it('solves at_least vs exact promo differences accurately', () => {
    const milkTea = solvePromoPrinciple({ buy: 3, free: 1, unitPrice: 12, target: 10, mode: 'at_least' });
    expect(milkTea.answer).toBe(96);

    const exact9 = solvePromoPrinciple({ buy: 3, free: 2, unitPrice: 10, target: 9, mode: 'exact' });
    const atLeast9 = solvePromoPrinciple({ buy: 3, free: 2, unitPrice: 10, target: 9, mode: 'at_least' });
    expect(exact9.answer).toBe(70);
    expect(atLeast9.answer).toBe(60);
  });

  it('distinguishes tactile selectable vs blind draw in two-group guarantee', () => {
    const candyTouch = solveTwoGroupPairPrinciple({
      g1_targetA: 7,
      g1_targetB: 9,
      g1_other: 8,
      g2_targetA: 7,
      g2_targetB: 6,
      g2_other: 4,
      distinguishable: true,
    });
    expect(candyTouch.answer).toBe(21);

    const candyBlind = solveTwoGroupPairPrinciple({
      g1_targetA: 7,
      g1_targetB: 9,
      g1_other: 8,
      g2_targetA: 7,
      g2_targetB: 6,
      g2_other: 4,
      distinguishable: false,
    });
    expect(candyBlind.answer).toBe(29);
  });

  it('detects ungrounded invented numbers strictly against source text', () => {
    const source = '木球：红5，蓝8，绿6；金属球：红4，蓝3，绿2。';
    expect(
      findUngroundedNumbers(source, { g1_targetA: 5, g1_targetB: 8, g1_other: 6, g2_targetA: 4, g2_targetB: 3, g2_other: 2 }),
    ).toEqual([]);
    expect(
      findUngroundedNumbers(source, { g1_targetA: 1, g1_targetB: 1, g1_other: 0, g2_targetA: 4, g2_targetB: 3, g2_other: 2 }),
    ).toEqual([1, 1, 0]);
  });
});

describe('routeAndVerifyPrinciple', () => {
  it('retries once when extraction invents ungrounded numbers and succeeds', async () => {
    let calls = 0;
    const rt = createFakeRuntime({
      noul: (_state, prompt) => noulForPrompt(prompt),
      generate: () => {
        calls += 1;
        return extractionAttempt(calls);
      },
    });
    const out = await routeAndVerifyPrinciple(rt, '木球：红5，蓝8，绿6；金属球：红4，蓝3，绿2。', DEFAULT_ATOMIC_PRINCIPLES);
    expect(out).toMatchObject({ matched: true, answer: 14, retried: true });
  });

  it('escalates honestly when retry still emits ungrounded numbers', async () => {
    const rt = createFakeRuntime({
      noul: (_state, prompt) => noulForPrompt(prompt),
      generate: () =>
        JSON.stringify({ g1_name: '木球', g1_targetA: 99, g1_targetB: 88, g1_other: 77, g2_name: '金属球', g2_targetA: 4, g2_targetB: 3, g2_other: 2, distinguishable: true }),
    });
    const out = await routeAndVerifyPrinciple(rt, '木球：红5，蓝8，绿6；金属球：红4，蓝3，绿2。', DEFAULT_ATOMIC_PRINCIPLES);
    expect(out).toMatchObject({
      matched: false,
      escalated: true,
      reason: 'ungrounded_extraction',
      ungroundedValues: [99, 88, 77],
    });
  });

  it('escalates cleanly when no principle gate matches', async () => {
    const rt = createFakeRuntime({
      noul: () => 0.05,
      generate: () => '{}',
    });
    const out = await routeAndVerifyPrinciple(rt, '帮我写一首关于春天的诗。', DEFAULT_ATOMIC_PRINCIPLES);
    expect(out).toMatchObject({ matched: false, reason: 'no_principle_matched' });
  });
});
