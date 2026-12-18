import { TestkitError } from '#/errors';

const encoder = new TextEncoder();

export interface ChunkingOptions {
  readonly seed: number;
  readonly maxBytes?: number;
}

export type Splitter = (data: string) => readonly Uint8Array[];

export function validateChunking(options: ChunkingOptions): void {
  const { seed, maxBytes } = options;
  if (!Number.isSafeInteger(seed)) throw new TestkitError(`chunking.seed must be an integer, got ${String(seed)}`);
  if (maxBytes !== undefined && (!Number.isSafeInteger(maxBytes) || maxBytes < 1)) {
    throw new TestkitError(`chunking.maxBytes must be a positive integer, got ${String(maxBytes)}`);
  }
}

export function byteSplitter(options: ChunkingOptions, lane: string, laneIndex: number): Splitter {
  const maxBytes = options.maxBytes ?? 16;
  const next = mulberry32(seedFor(options.seed, `${lane}#${laneIndex}`));
  return (data) => {
    const bytes = encoder.encode(data);
    const pieces: Uint8Array[] = [];
    for (let start = 0; start < bytes.length;) {
      const size = 1 + Math.floor(next() * maxBytes);
      pieces.push(bytes.subarray(start, start + size));
      start += size;
    }
    return pieces;
  };
}

function uint32(value: number): number {
  return value < 0 ? value + 4294967296 : value;
}

function seedFor(seed: number, key: string): number {
  let hash = uint32(seed ^ 0x811c9dc5);
  for (const character of key) hash = uint32(Math.imul(hash ^ (character.codePointAt(0) ?? 0), 0x01000193));
  return hash;
}

function mulberry32(seed: number): () => number {
  let state = seed;
  return () => {
    state = uint32(state + 0x6d2b79f5);
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return uint32(value ^ (value >>> 14)) / 4294967296;
  };
}
