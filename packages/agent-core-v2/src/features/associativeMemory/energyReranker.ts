import { Buffer } from 'node:buffer';

import { tokenize } from '#/_base/textIndex/tokenize';

import { ENERGY_MODEL_EN_BASE64, ENERGY_MODEL_ZH_BASE64 } from './energyModelWeights';
import type { RecallRerankCandidate, RecallReranker } from './types';

interface EnergyModel {
  readonly embeddingDimension: number;
  readonly pcaDim: number;
  readonly hidden: number;
  readonly featDim: number;
  readonly pcaScales: Float32Array;
  readonly pcaComponents: Int8Array;
  readonly pcaMean: Float32Array;
  readonly featMean: Float32Array;
  readonly featInvStd: Float32Array;
  readonly fc1Scales: Float32Array;
  readonly fc1Weight: Int8Array;
  readonly fc1Bias: Float32Array;
  readonly fc2Scales: Float32Array;
  readonly fc2Weight: Int8Array;
  readonly fc2Bias: Float32Array;
  readonly fc3Scale: number;
  readonly fc3Weight: Int8Array;
  readonly fc3Bias: number;
}

interface ProjectedVector {
  readonly normalized: Float32Array;
  readonly projected: Float32Array;
}

const encodedModels = new Map<number, string>([
  [384, ENERGY_MODEL_EN_BASE64],
  [512, ENERGY_MODEL_ZH_BASE64],
]);

const modelCache = new Map<number, EnergyModel>();

function parseEnergyModel(base64: string): EnergyModel {
  const bytes = new Uint8Array(Buffer.from(base64, 'base64'));
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let offset = 0;
  const readUint32 = (): number => {
    const value = view.getUint32(offset, true);
    offset += 4;
    return value;
  };
  const readFloat32 = (count: number): Float32Array => {
    const out = new Float32Array(count);
    for (let index = 0; index < count; index += 1) {
      out[index] = view.getFloat32(offset, true);
      offset += 4;
    }
    return out;
  };
  const readInt8 = (count: number): Int8Array => {
    const out = new Int8Array(count);
    out.set(new Int8Array(bytes.buffer, bytes.byteOffset + offset, count));
    offset += count;
    return out;
  };

  const embeddingDimension = readUint32();
  const pcaDim = readUint32();
  const hidden = readUint32();
  const featDim = readUint32();
  if (featDim !== 2 * pcaDim + 3 || hidden % 2 !== 0) {
    throw new Error('invalid energy model header');
  }
  const pcaScales = readFloat32(pcaDim);
  const pcaComponents = readInt8(pcaDim * embeddingDimension);
  const pcaMean = readFloat32(embeddingDimension);
  const featMean = readFloat32(featDim);
  const featStd = readFloat32(featDim);
  const featInvStd = new Float32Array(featDim);
  for (let index = 0; index < featDim; index += 1) {
    featInvStd[index] = 1 / (featStd[index] ?? 1);
  }
  const fc1Scales = readFloat32(hidden);
  const fc1Weight = readInt8(hidden * featDim);
  const fc1Bias = readFloat32(hidden);
  const half = hidden / 2;
  const fc2Scales = readFloat32(half);
  const fc2Weight = readInt8(half * hidden);
  const fc2Bias = readFloat32(half);
  const fc3Scale = readFloat32(1)[0] ?? 0;
  const fc3Weight = readInt8(half);
  const fc3Bias = readFloat32(1)[0] ?? 0;
  if (offset !== bytes.byteLength) {
    throw new Error('invalid energy model byte length');
  }
  return {
    embeddingDimension,
    pcaDim,
    hidden,
    featDim,
    pcaScales,
    pcaComponents,
    pcaMean,
    featMean,
    featInvStd,
    fc1Scales,
    fc1Weight,
    fc1Bias,
    fc2Scales,
    fc2Weight,
    fc2Bias,
    fc3Scale,
    fc3Weight,
    fc3Bias,
  };
}

function erf(value: number): number {
  const sign = value < 0 ? -1 : 1;
  const absolute = Math.abs(value);
  const t = 1 / (1 + 0.3275911 * absolute);
  const polynomial =
    ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) *
    t;
  return sign * (1 - polynomial * Math.exp(-absolute * absolute));
}

function gelu(value: number): number {
  return 0.5 * value * (1 + erf(value / Math.SQRT2));
}

function overlapFeatures(
  cueTerms: ReadonlySet<string>,
  candidateTerms: ReadonlySet<string>,
): { cosine: number; jaccard: number } {
  const [small, large] =
    cueTerms.size <= candidateTerms.size ? [cueTerms, candidateTerms] : [candidateTerms, cueTerms];
  let shared = 0;
  for (const term of small) {
    if (large.has(term)) shared += 1;
  }
  const denominator = Math.sqrt(cueTerms.size * candidateTerms.size);
  const union = cueTerms.size + candidateTerms.size - shared;
  return {
    cosine: denominator === 0 ? 0 : shared / denominator,
    jaccard: union === 0 ? 0 : shared / union,
  };
}

class EnergyModelReranker implements RecallReranker {
  readonly embeddingDimension: number;
  private readonly projections = new WeakMap<object, ProjectedVector>();

  constructor(private readonly model: EnergyModel) {
    this.embeddingDimension = model.embeddingDimension;
  }

  private project(raw: readonly number[]): ProjectedVector | undefined {
    if (raw.length !== this.model.embeddingDimension) return undefined;
    const cached = this.projections.get(raw);
    if (cached !== undefined) return cached;
    const dim = this.model.embeddingDimension;
    const normalized = new Float32Array(dim);
    let squared = 0;
    for (let index = 0; index < dim; index += 1) {
      const value = raw[index] ?? 0;
      squared += value * value;
    }
    const scale = squared > 0 ? 1 / Math.sqrt(squared) : 0;
    for (let index = 0; index < dim; index += 1) {
      normalized[index] = (raw[index] ?? 0) * scale;
    }
    const centered = new Float32Array(dim);
    for (let index = 0; index < dim; index += 1) {
      centered[index] = (normalized[index] ?? 0) - (this.model.pcaMean[index] ?? 0);
    }
    const projected = new Float32Array(this.model.pcaDim);
    for (let row = 0; row < this.model.pcaDim; row += 1) {
      const base = row * dim;
      let sum = 0;
      for (let index = 0; index < dim; index += 1) {
        sum += (centered[index] ?? 0) * (this.model.pcaComponents[base + index] ?? 0);
      }
      projected[row] = sum * (this.model.pcaScales[row] ?? 0);
    }
    const entry = { normalized, projected };
    this.projections.set(raw, entry);
    return entry;
  }

  private probability(
    cue: ProjectedVector,
    candidate: ProjectedVector,
    cueTerms: ReadonlySet<string>,
    candidateTerms: ReadonlySet<string>,
  ): number {
    const model = this.model;
    const dim = model.embeddingDimension;
    const pcaDim = model.pcaDim;
    let cosine = 0;
    for (let index = 0; index < dim; index += 1) {
      cosine += (cue.normalized[index] ?? 0) * (candidate.normalized[index] ?? 0);
    }
    const features = new Float32Array(model.featDim);
    for (let index = 0; index < pcaDim; index += 1) {
      const left = cue.projected[index] ?? 0;
      const right = candidate.projected[index] ?? 0;
      features[index] = left * right;
      features[pcaDim + index] = Math.abs(left - right);
    }
    const overlap = overlapFeatures(cueTerms, candidateTerms);
    features[2 * pcaDim] = cosine;
    features[2 * pcaDim + 1] = overlap.cosine;
    features[2 * pcaDim + 2] = overlap.jaccard;
    for (let index = 0; index < model.featDim; index += 1) {
      features[index] =
        ((features[index] ?? 0) - (model.featMean[index] ?? 0)) *
        (model.featInvStd[index] ?? 0);
    }
    const hidden = new Float64Array(model.hidden);
    for (let row = 0; row < model.hidden; row += 1) {
      const base = row * model.featDim;
      let sum = 0;
      for (let index = 0; index < model.featDim; index += 1) {
        sum += (features[index] ?? 0) * (model.fc1Weight[base + index] ?? 0);
      }
      hidden[row] = gelu((model.fc1Bias[row] ?? 0) + sum * (model.fc1Scales[row] ?? 0));
    }
    const half = model.hidden / 2;
    const second = new Float64Array(half);
    for (let row = 0; row < half; row += 1) {
      const base = row * model.hidden;
      let sum = 0;
      for (let index = 0; index < model.hidden; index += 1) {
        sum += (hidden[index] ?? 0) * (model.fc2Weight[base + index] ?? 0);
      }
      second[row] = gelu((model.fc2Bias[row] ?? 0) + sum * (model.fc2Scales[row] ?? 0));
    }
    let total = 0;
    for (let index = 0; index < half; index += 1) {
      total += (second[index] ?? 0) * (model.fc3Weight[index] ?? 0);
    }
    const logit = model.fc3Bias + total * model.fc3Scale;
    return 1 / (1 + Math.exp(-logit));
  }

  scoreCandidates(
    cue: string,
    cueDense: readonly number[],
    candidates: readonly RecallRerankCandidate[],
  ): ReadonlyMap<string, number> {
    const scores = new Map<string, number>();
    const cueVector = this.project(cueDense);
    if (cueVector === undefined) return scores;
    const cueTerms = new Set(tokenize(cue));
    for (const candidate of candidates) {
      const candidateVector = this.project(candidate.denseVector);
      if (candidateVector === undefined) continue;
      const candidateTerms = new Set(tokenize(candidate.text));
      scores.set(
        candidate.id,
        this.probability(cueVector, candidateVector, cueTerms, candidateTerms),
      );
    }
    return scores;
  }
}

const modelMarkers = new Map<number, string>([
  [384, 'bge-small-en'],
  [512, 'bge-small-zh'],
]);

export function resolveEnergyReranker(
  modelName: string | undefined,
  embeddingDimension: number,
): RecallReranker | undefined {
  const marker = modelMarkers.get(embeddingDimension);
  if (marker === undefined || modelName === undefined) return undefined;
  if (!modelName.trim().toLowerCase().includes(marker)) return undefined;
  return createEnergyReranker(embeddingDimension);
}

export function createEnergyReranker(embeddingDimension: number): RecallReranker | undefined {
  const encoded = encodedModels.get(embeddingDimension);
  if (encoded === undefined) return undefined;
  let model = modelCache.get(embeddingDimension);
  if (model === undefined) {
    model = parseEnergyModel(encoded);
    if (model.embeddingDimension !== embeddingDimension) {
      throw new Error('energy model dimension mismatch');
    }
    modelCache.set(embeddingDimension, model);
  }
  return new EnergyModelReranker(model);
}
