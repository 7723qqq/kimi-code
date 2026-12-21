import { describe, expect, it } from 'bun:test';
import type { ConversationTurn } from '../src/conversation/types';
import {
  cacheHitRatePercent,
  computeSessionStats,
  formatStatDuration,
  formatTokenSpeed,
  sessionCacheHitRate,
} from '../src/lib/sessionStats';

function turn(overrides: Partial<ConversationTurn> = {}): ConversationTurn {
  return {
    turn_id: 'turn-1',
    ordinal: 0,
    kind: 'agent',
    status: 'ended',
    started_at: '2026-01-01T00:00:00.000Z',
    steps: [],
    items: [],
    ...overrides,
  };
}

describe('computeSessionStats', () => {
  it('accumulates turns, steps, timing, cache and token totals from steps', () => {
    const stats = computeSessionStats([
      turn({
        steps: [
          {
            index: 1,
            outcome: 'completed',
            started_at: '2026-01-01T00:00:00.000Z',
            ended_at: '2026-01-01T00:00:05.000Z',
            usage: { input_other: 100, output: 50, input_cache_read: 300, input_cache_creation: 100 },
            timing: {
              first_token_ms: 800,
              stream_ms: 4000,
              first_token_offset_ms: 1000,
              last_token_offset_ms: 3000,
            },
          },
        ],
      }),
      turn({
        turn_id: 'turn-2',
        ordinal: 1,
        steps: [
          {
            index: 1,
            outcome: 'completed',
            started_at: '2026-01-01T00:00:10.000Z',
            ended_at: '2026-01-01T00:00:12.000Z',
            usage: { input_other: 0, output: 21, input_cache_read: 900, input_cache_creation: 0 },
            timing: {
              first_token_ms: 400,
              stream_ms: 1500,
              first_token_offset_ms: 500,
              last_token_offset_ms: 1500,
            },
          },
        ],
      }),
      turn({
        turn_id: 'turn-3',
        ordinal: 2,
        kind: 'system',
        steps: [
          {
            index: 1,
            outcome: 'completed',
            started_at: '2026-01-01T00:00:20.000Z',
            usage: { input_other: 10, output: 10, input_cache_read: 0, input_cache_creation: 0 },
          },
        ],
      }),
    ]);

    expect(stats.turnCount).toBe(2);
    expect(stats.stepCount).toBe(2);
    expect(stats.llmTotalMs).toBe(5500);
    expect(stats.firstTokenTotalMs).toBe(1200);
    expect(stats.firstTokenSampleCount).toBe(2);
    expect(stats.inputTokens).toBe(1400);
    expect(stats.outputTokens).toBe(71);
    expect(stats.cacheReadTokens).toBe(1200);
    expect(stats.cacheMissTokens).toBe(100);
    expect(stats.cacheOtherTokens).toBe(100);
    expect(sessionCacheHitRate(stats)).toBe(92);
    expect(stats.decodeMs).toBe(3000);
    expect(stats.decodeTokens).toBe(69);
    expect(stats.tokenSpeedStep).toBe(20);
    expect(stats.tokenSpeedAverage).toBeCloseTo(23, 5);
  });

  it('sums ended tool call durations and skips open calls', () => {
    const stats = computeSessionStats([
      turn({
        items: [
          {
            type: 'tool_call',
            item_id: 't1',
            name: 'Bash',
            status: 'ended',
            created_at: '2026-01-01T00:00:00.000Z',
            started_at: '2026-01-01T00:00:00.000Z',
            ended_at: '2026-01-01T00:00:01.500Z',
          },
          {
            type: 'tool_call',
            item_id: 't2',
            name: 'Read',
            status: 'running',
            created_at: '2026-01-01T00:00:02.000Z',
            started_at: '2026-01-01T00:00:02.000Z',
          },
        ],
      }),
    ]);
    expect(stats.toolTotalMs).toBe(1500);
  });

  it('gates the step rate on the minimum decode window while keeping the average', () => {
    const stats = computeSessionStats([
      turn({
        steps: [
          {
            index: 1,
            outcome: 'completed',
            started_at: '2026-01-01T00:00:00.000Z',
            usage: { input_other: 0, output: 11, input_cache_read: 0, input_cache_creation: 0 },
            timing: { first_token_offset_ms: 100, last_token_offset_ms: 300 },
          },
        ],
      }),
    ]);
    expect(stats.tokenSpeedStep).toBeNull();
    expect(stats.tokenSpeedAverage).toBeCloseTo(50, 5);
  });
});

describe('session stat formatting', () => {
  it('formats cache hit rate with and without cache writes', () => {
    expect(cacheHitRatePercent(900, 100, 500)).toBe(90);
    expect(cacheHitRatePercent(300, 0, 700)).toBe(30);
    expect(cacheHitRatePercent(0, 0, 0)).toBe(0);
  });

  it('formats durations and speeds like the status strip', () => {
    expect(formatStatDuration(900)).toBe('0.9s');
    expect(formatStatDuration(0)).toBe('0s');
    expect(formatStatDuration(186_000)).toBe('3m6s');
    expect(formatStatDuration(3_720_000)).toBe('1h2m');
    expect(formatTokenSpeed(49.34)).toBe('49.3');
    expect(formatTokenSpeed(4957)).toBe('4957');
    expect(formatTokenSpeed(0)).toBe('0');
  });
});