import { describe, expect, it } from 'bun:test';

import { calibratedRisk, decideRisk, defectProbability, guardTemperature } from '#/features/edgeCoProcessor/riskGate';
import {
  feedbackPool,
  fitTemperature,
  metrics,
  regressions,
  selectFeedback,
  splitReceipts,
} from '../../../scripts/eval-edge-guard';

function row(summary: string, session: string) {
  return { summary, session, category: 'clean_verify', label: false, exit_code: 0, is_masked: false };
}

describe('edge receipt calibration', () => {
  it('rejects invalid or contradictory confidence and abstains on a tie', () => {
    const good = { selected: 1, probs: [0.1, 0.9], confidence: 0.9 };
    expect(defectProbability(good)).toBe(0.9);
    expect(defectProbability({ ...good, confidence: Number.NaN })).toBeUndefined();
    expect(defectProbability({ ...good, selected: 0 })).toBeUndefined();
    expect(defectProbability({ ...good, probs: [0.8, 0.9] })).toBeUndefined();
    expect(defectProbability({ ...good, probs: [] })).toBeUndefined();
    expect(decideRisk(0.5, 0.5)).toBeUndefined();
    expect(decideRisk(0.85, 0.85)).toBe(true);
    expect(decideRisk(0.15, 0.85)).toBe(false);
    expect(decideRisk(0.84, 0.85)).toBeUndefined();
    expect(guardTemperature('Spark-X2.6-4B-HF', 'different')).toBe(1);
  });

  it('fits on independent labels and reports coverage alongside selective accuracy', () => {
    const cases = Array.from({ length: 20 }, () => [
      { label: true, probability: 0.99 },
      { label: false, probability: 0.01 },
    ]).flat();
    expect(fitTemperature(cases)).toBe(1);
    expect(() => fitTemperature(cases.slice(0, 8))).toThrow('each class');
    const noisy = cases.map(({ label, probability }, i) => ({ probability, label: label !== (i < 8) }));
    const temperature = fitTemperature(noisy);
    expect(temperature).toBeGreaterThan(1);
    const adjusted = noisy.map((r) => ({ label: r.label, probability: calibratedRisk(r.probability, temperature) }));
    expect(metrics(adjusted, 0.85)).toMatchObject({ accepted: 0, abstained: 40, accuracyOnAccepted: null });
    expect(metrics(adjusted, 0.85).brier).toBeLessThan(metrics(noisy, 0.85).brier);
    expect(metrics(noisy, 0.85)).toMatchObject({ fp: 4, fn: 4, falsePositiveRate: 0.2 });
  });

  it('flags rising false positives even if the total errors decline', () => {
    const clean = { label: false, probability: 0.01 };
    const missed = { ...clean, label: true };
    const raw = metrics([clean, missed, missed], 0.5);
    const suite = { raw, adjusted: raw, npu: raw, cascade: raw, escalated: 0, pairedInferenceMs: 3 };
    const improved = metrics([clean, missed, missed].map(({ label }) => ({ label, probability: 0.99 })), 0.5);
    expect(regressions({ test: suite }, { test: { ...suite, raw: improved } })).toEqual(['test.raw.falsePositives']);
    expect(() => regressions({ test: suite }, {})).toThrow('Unpaired');
  });

  it('separates sessions as well as normalized text before fitting or learning', () => {
    const test = [row('test output', 'a')];
    const train = [row('note one', 'b'), row('note two', 'b')];
    const calibration = row('valid', 'c');
    const pool = [row('same session', 'a'), row('test   output', 'd'), row('train', 'b'), calibration, calibration];
    expect(splitReceipts(test, pool, train).calibration).toEqual([calibration]);
    expect(() => splitReceipts(test, [], [row('other', 'a')])).toThrow('isolated');
    expect(() => splitReceipts(test, [], [row('test\noutput', 'c')])).toThrow('isolated');
  });

  it('keeps verified hard corrections and balanced replay, excluding conflicts and sensitive text', () => {
    const clean = row('Command (exit=0): bun test', 's');
    const error = { ...row('Command (exit=1): bun test', 's'), exit_code: 1, label: true, category: 'real_verify_error' };
    const sensitive = row('Command (exit=0): password=private', 's');
    expect(feedbackPool([sensitive, error, clean], 1)).toEqual([clean, error]);
    expect(() => feedbackPool([error, clean, { ...clean, label: true }], 1)).toThrow('Insufficient');
    const scores = [0.01, 0.6, 0.99].flatMap((probability) =>
      [clean, error].map((r) => ({ label: r.label, summary: `${r.summary} ${probability}`, probability })),
    );
    const feedback = selectFeedback(scores, 2);
    expect(feedback.map((r) => r.label)).toEqual([false, true, false, true]);
    expect(feedback.map((r) => r.summary.split(' ').at(-1))).toEqual(['0.99', '0.01', '0.01', '0.99']);
    expect(feedback.every((r) => r.verified)).toBe(true);
  });
});
