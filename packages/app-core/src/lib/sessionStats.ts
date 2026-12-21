import type { ConversationTurn, ConversationUsage } from '../conversation/types';

const MIN_SAMPLE_TOKENS = 2;
const MIN_STEP_WINDOW_MS = 500;

export interface SessionStats {
  readonly turnCount: number;
  readonly stepCount: number;
  readonly llmTotalMs: number;
  readonly toolTotalMs: number;
  readonly firstTokenTotalMs: number;
  readonly firstTokenSampleCount: number;
  readonly inputTokens: number;
  readonly outputTokens: number;
  readonly cacheReadTokens: number;
  readonly cacheMissTokens: number;
  readonly cacheOtherTokens: number;
  readonly decodeMs: number;
  readonly decodeTokens: number;
  readonly tokenSpeedStep: number | null;
  readonly tokenSpeedAverage: number | null;
}

export const EMPTY_SESSION_STATS: SessionStats = {
  turnCount: 0,
  stepCount: 0,
  llmTotalMs: 0,
  toolTotalMs: 0,
  firstTokenTotalMs: 0,
  firstTokenSampleCount: 0,
  inputTokens: 0,
  outputTokens: 0,
  cacheReadTokens: 0,
  cacheMissTokens: 0,
  cacheOtherTokens: 0,
  decodeMs: 0,
  decodeTokens: 0,
  tokenSpeedStep: null,
  tokenSpeedAverage: null,
};

export function computeSessionStats(turns: readonly ConversationTurn[]): SessionStats {
  let turnCount = 0;
  let stepCount = 0;
  let llmTotalMs = 0;
  let toolTotalMs = 0;
  let firstTokenTotalMs = 0;
  let firstTokenSampleCount = 0;
  let inputTokens = 0;
  let outputTokens = 0;
  let cacheReadTokens = 0;
  let cacheMissTokens = 0;
  let cacheOtherTokens = 0;
  let decodeMs = 0;
  let decodeTokens = 0;
  let lastStepSpeed: number | null = null;

  for (const turn of turns) {
    if (turn.kind !== 'agent') continue;
    turnCount += 1;
    for (const item of turn.items) {
      if (item.type !== 'tool_call' || item.ended_at === undefined) continue;
      const startedAt = Date.parse(item.started_at);
      const endedAt = Date.parse(item.ended_at);
      if (!Number.isFinite(startedAt) || !Number.isFinite(endedAt)) continue;
      const delta = endedAt - startedAt;
      if (delta > 0) toolTotalMs += delta;
    }
    for (const step of turn.steps) {
      stepCount += 1;
      const timing = step.timing;
      if (timing !== undefined) {
        if (isDuration(timing.stream_ms)) llmTotalMs += timing.stream_ms;
        if (isDuration(timing.first_token_ms)) {
          firstTokenTotalMs += timing.first_token_ms;
          firstTokenSampleCount += 1;
        }
      }
      const usage = step.usage;
      if (usage !== undefined) {
        const input = usageTokens(usage);
        inputTokens += input;
        outputTokens += usage.output;
        cacheReadTokens += usage.input_cache_read;
        cacheMissTokens += usage.input_cache_creation;
        cacheOtherTokens += usage.input_other;
        const measurement = measureStep(
          timing?.first_token_offset_ms,
          timing?.last_token_offset_ms,
          usage.output,
        );
        if (measurement !== null) {
          decodeMs += measurement.windowMs;
          decodeTokens += measurement.windowTokens;
          if (measurement.windowMs >= MIN_STEP_WINDOW_MS) {
            lastStepSpeed = (measurement.windowTokens / measurement.windowMs) * 1000;
          }
        }
      }
    }
  }

  return {
    turnCount,
    stepCount,
    llmTotalMs,
    toolTotalMs,
    firstTokenTotalMs,
    firstTokenSampleCount,
    inputTokens,
    outputTokens,
    cacheReadTokens,
    cacheMissTokens,
    cacheOtherTokens,
    decodeMs,
    decodeTokens,
    tokenSpeedStep: lastStepSpeed,
    tokenSpeedAverage: decodeMs > 0 && decodeTokens > 0 ? (decodeTokens / decodeMs) * 1000 : null,
  };
}

interface StepMeasurement {
  readonly outputTokens: number;
  readonly windowTokens: number;
  readonly windowMs: number;
}

function measureStep(
  firstTokenAtMs: number | undefined,
  lastTokenAtMs: number | undefined,
  outputTokens: number,
): StepMeasurement | null {
  if (firstTokenAtMs === undefined || lastTokenAtMs === undefined) return null;
  if (!Number.isFinite(outputTokens) || outputTokens < MIN_SAMPLE_TOKENS) return null;
  const windowMs = lastTokenAtMs - firstTokenAtMs;
  if (!Number.isFinite(windowMs) || windowMs <= 0) return null;
  return { outputTokens, windowTokens: outputTokens - 1, windowMs };
}

function isDuration(value: number | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0;
}

function usageTokens(usage: ConversationUsage): number {
  return usage.input_other + usage.input_cache_read + usage.input_cache_creation;
}

export function firstTokenAverageMs(stats: SessionStats): number | null {
  if (stats.firstTokenSampleCount === 0) return null;
  return stats.firstTokenTotalMs / stats.firstTokenSampleCount;
}

export function cacheHitRatePercent(
  cacheRead: number,
  cacheCreation: number,
  inputOther: number,
): number {
  if (cacheCreation > 0) {
    return Math.round((cacheRead / (cacheRead + cacheCreation)) * 100);
  }
  if (cacheRead > 0) {
    const inputTotal = cacheRead + inputOther;
    return inputTotal > 0 ? Math.round((cacheRead / inputTotal) * 100) : 0;
  }
  return 0;
}

export function sessionCacheHitRate(stats: SessionStats): number | null {
  if (stats.cacheReadTokens === 0 && stats.cacheMissTokens === 0 && stats.cacheOtherTokens === 0) {
    return null;
  }
  return cacheHitRatePercent(stats.cacheReadTokens, stats.cacheMissTokens, stats.cacheOtherTokens);
}

export function formatStatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return '0s';
  const totalSeconds = ms / 1000;
  const rounded = Math.round(totalSeconds * 10) / 10;
  if (rounded < 60) return `${formatOneDecimal(rounded)}s`;
  let wholeMinutes = Math.floor(totalSeconds / 60);
  let remSeconds = Math.round(totalSeconds - wholeMinutes * 60);
  if (remSeconds >= 60) {
    wholeMinutes += 1;
    remSeconds -= 60;
  }
  if (wholeMinutes < 60) {
    return remSeconds > 0 ? `${wholeMinutes}m${remSeconds}s` : `${wholeMinutes}m`;
  }
  const hours = Math.floor(wholeMinutes / 60);
  return `${hours}h${wholeMinutes % 60}m`;
}

export function formatOneDecimal(v: number): string {
  const s = v.toFixed(1);
  return s.endsWith('.0') ? s.slice(0, -2) : s;
}

export function formatTokenSpeed(speed: number): string {
  if (!Number.isFinite(speed) || speed <= 0) return '0';
  return speed >= 100 ? String(Math.round(speed)) : formatOneDecimal(speed);
}