import { createHash } from 'node:crypto';

import type { Message } from '@moonshot-ai/core/llm/message';

export interface PrefixHashDiff {
   
  readonly firstChangedIndex: number;
  readonly unchangedPrefixLength: number;
  readonly prevLength: number;
  readonly nextLength: number;
}

function stableStringify(value: unknown): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => stableStringify(item)).join(',')}]`;
  }
  const obj = value as Record<string, unknown>;
  const keys = Object.keys(obj).toSorted();
  const entries: string[] = [];
  for (const key of keys) {
    const v = obj[key];
    if (v === undefined) continue;
    entries.push(`${JSON.stringify(key)}:${stableStringify(v)}`);
  }
  return `{${entries.join(',')}}`;
}





export function computeMessagePrefixHashes(messages: readonly Message[]): string[] {
  const hashes: string[] = [];
  for (const msg of messages) {
    const canonical = stableStringify({
      role: msg.role,
      content: msg.content,
      toolCalls: msg.role === 'assistant' ? msg.toolCalls : undefined,
      toolCallId: msg.role === 'tool' ? msg.toolCallId : undefined,
    });
    hashes.push(createHash('sha256').update(canonical).digest('hex').slice(0, 16));
  }
  return hashes;
}

export function diffPrefixHashes(
  prev: readonly string[],
  next: readonly string[],
): PrefixHashDiff {
  const minLen = Math.min(prev.length, next.length);
  for (let i = 0; i < minLen; i += 1) {
    if (prev[i] !== next[i]) {
      return {
        firstChangedIndex: i,
        unchangedPrefixLength: i,
        prevLength: prev.length,
        nextLength: next.length,
      };
    }
  }
  const firstChangedIndex = prev.length === next.length ? -1 : minLen;
  return {
    firstChangedIndex,
    unchangedPrefixLength: minLen,
    prevLength: prev.length,
    nextLength: next.length,
  };
}

export interface PrefixDriftObservation {
  readonly step: number;
  readonly diff: PrefixHashDiff;
  readonly cacheReadTokens: number | undefined;
  readonly totalPromptTokens: number | undefined;
  readonly mutatedInsideFrozenWindow: boolean;
}

export class PrefixByteHashTracker {
  private lastHashes: string[] = [];
  private readonly history: PrefixDriftObservation[] = [];

  observe(params: {
    readonly step: number;
    readonly messages: readonly Message[];
    readonly frozenWatermarkIndex?: number;
    readonly cacheReadTokens?: number;
    readonly totalPromptTokens?: number;
  }): PrefixDriftObservation {
    const nextHashes = computeMessagePrefixHashes(params.messages);
    const diff = diffPrefixHashes(this.lastHashes, nextHashes);
    const frozenLimit = params.frozenWatermarkIndex ?? 0;
    const mutatedInsideFrozenWindow =
      this.lastHashes.length > 0 &&
      diff.firstChangedIndex >= 0 &&
      diff.firstChangedIndex < frozenLimit;
    this.lastHashes = nextHashes;
    const obs: PrefixDriftObservation = {
      step: params.step,
      diff,
      cacheReadTokens: params.cacheReadTokens,
      totalPromptTokens: params.totalPromptTokens,
      mutatedInsideFrozenWindow,
    };
    this.history.push(obs);
    if (this.history.length > 64) {
      this.history.splice(0, this.history.length - 64);
    }
    return obs;
  }

  getLastHashes(): readonly string[] {
    return this.lastHashes;
  }

  restoreHashes(hashes: readonly string[]): void {
    this.lastHashes = [...hashes];
  }

  recentObservations(limit = 16): readonly PrefixDriftObservation[] {
    return this.history.slice(-limit);
  }

  clear(): void {
    this.lastHashes = [];
    this.history.length = 0;
  }
}
