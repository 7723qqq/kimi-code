import type { IFlagService } from '#/app/flag/flag';
import {
  getInProcessEdgeNativeRuntime,
  type InProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';
import { PROMPT_PREDICTION_MAX_CHARS } from '#/features/promptPrediction/promptPrediction';

import { applyWriteRules, codeAllowsEmbeddings } from './code';
import { ASSOCIATIVE_MEMORY_FLAG_ID, ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID } from './flag';
import type { MemoryCode } from './types';

const PREFETCH_TTL_MS = 60_000;
const MAX_EMBEDDING_DIMENSION = 4096;

interface Prediction {
  readonly cue: string;
  readonly runtime: InProcessEdgeNativeRuntime;
  readonly expiresAt: number;
  readonly signal?: AbortSignal;
  vector?: readonly number[];
}

export class CuePrefetch {
  private current: Prediction | undefined;
  private expiry: ReturnType<typeof setTimeout> | undefined;
  private loading = false;
  private disposed = false;

  constructor(
    private readonly flags: IFlagService,
    private readonly now: () => number,
    private readonly loadCode: () => Promise<MemoryCode>,
    private readonly isPromptPredictionEnabled: () => boolean = () => true,
  ) {}

  private enabled(): boolean {
    return (
      !this.disposed &&
      this.flags.enabled(ASSOCIATIVE_MEMORY_FLAG_ID) &&
      this.isPromptPredictionEnabled() &&
      this.flags.enabled(ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID)
    );
  }

  async prepare(cue: string, signal?: AbortSignal): Promise<void> {
    const runtime = getInProcessEdgeNativeRuntime();
    if (runtime === undefined || this.loading || !this.enabled() || signal?.aborted) return;
    if (cue.length > PROMPT_PREDICTION_MAX_CHARS || cue.trim().length === 0) return;
    this.clear();
    const entry: Prediction = { cue, runtime, expiresAt: this.now() + PREFETCH_TTL_MS, signal };
    this.current = entry;
    this.loading = true;
    this.expiry = setTimeout(this.clear, PREFETCH_TTL_MS);
    this.expiry.unref();
    signal?.addEventListener('abort', this.clear, { once: true });
    try {
      const code = await this.loadCode();
      if (
        !this.usable(entry) ||
        !codeAllowsEmbeddings(code) ||
        !applyWriteRules(cue, code.rules).allowed
      ) {
        return;
      }
      const vectors = await runtime.embed([cue]);
      const vector = vectors[0];
      if (
        this.usable(entry) &&
        vectors.length === 1 &&
        vector !== undefined &&
        vector.length > 0 &&
        vector.length <= MAX_EMBEDDING_DIMENSION &&
        vector.every(Number.isFinite) &&
        vector.some((value) => value !== 0)
      ) {
        entry.vector = vector;
      }
    } finally {
      this.loading = false;
      if (this.current === entry && entry.vector === undefined) this.clear();
    }
  }

  private usable(entry: Prediction): boolean {
    return (
      this.current === entry &&
      this.now() < entry.expiresAt &&
      entry.runtime === getInProcessEdgeNativeRuntime() &&
      this.enabled()
    );
  }

  take(cue: string, runtime: InProcessEdgeNativeRuntime | undefined): readonly number[] | undefined {
    const entry = this.current;
    if (entry === undefined) return undefined;
    const hit = entry.cue === cue && entry.runtime === runtime && this.usable(entry);
    this.clear();
    return hit ? entry.vector : undefined;
  }

  readonly clear = (): void => {
    this.current?.signal?.removeEventListener('abort', this.clear);
    this.current = undefined;
    clearTimeout(this.expiry);
    this.expiry = undefined;
  };

  dispose(): void {
    this.disposed = true;
    this.clear();
  }
}
