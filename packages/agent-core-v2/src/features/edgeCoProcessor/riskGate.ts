import type { NativeNoulResult } from './nativeRuntime';

export const DEFECT_QUESTION = 'Does this diff contain a defect, rule violation, or failing check?';

const CORE_V3_SHA256 = '399b0b9491a1c8454b8b12598c8a34ff29d2f5d91bff90566f9cd351ada674cf';

export function guardTemperature(modelName: string, adapterHash: string): number {
  if (adapterHash !== CORE_V3_SHA256) return 1;
  if (modelName === 'Spark-X2.6-4B-Q4_K_M.gguf') return 1.4;
  if (modelName === 'Spark-X2.6-4B-HF') return 1.8;
  return 1;
}

export function isProbability(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 1;
}

export function defectProbability(gate: NativeNoulResult): number | undefined {
  const probs: readonly unknown[] = gate.probs;
  if (!Array.isArray(probs) || probs.length !== 2) return undefined;
  const clean: unknown = probs[0];
  const risky: unknown = probs[1];
  if (!isProbability(clean) || !isProbability(risky) || !isProbability(gate.confidence)) {
    return undefined;
  }
  if (gate.selected !== 0 && gate.selected !== 1) return undefined;
  const expected = gate.selected === 1 ? risky : clean;
  if (
    Math.abs(clean + risky - 1) > 1e-5 ||
    expected < 0.5 ||
    Math.abs(gate.confidence - expected) > 1e-5
  ) {
    return undefined;
  }
  return risky;
}

export function calibratedRisk(probability: number, temperature: number): number {
  if (!isProbability(probability) || !Number.isFinite(temperature) || temperature < 1) {
    throw new RangeError('Risk calibration requires a probability and temperature >= 1');
  }
  if (temperature === 1) return probability;
  const p = Math.max(1e-12, Math.min(1 - 1e-12, probability));
  return 1 / (1 + Math.exp((Math.log1p(-p) - Math.log(p)) / temperature));
}

export function decideRisk(probability: number, minimum: number): boolean | undefined {
  if (!isProbability(probability) || !isProbability(minimum) || probability === 0.5) return undefined;
  if (Math.max(probability, 1 - probability) < minimum) return undefined;
  return probability > 0.5;
}
