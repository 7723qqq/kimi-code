import { afterEach, describe, expect, it } from 'bun:test';

import {
  createBusyLongtaskWatcher,
  type BusyLongtaskSample,
} from '../../src/renderer/lib/sessionBusyLongtasks';

interface FakeObserverState {
  disconnected: number;
  observed: number;
  emit: (durations: number[]) => void;
}

const originalPerformanceObserver = (globalThis as { PerformanceObserver?: unknown })
  .PerformanceObserver;

function installFakeObserver(): FakeObserverState {
  const state: FakeObserverState = { disconnected: 0, observed: 0, emit: () => {} };
  class FakeObserver {
    constructor(callback: (list: { getEntries(): { duration: number }[] }) => void) {
      state.emit = (durations) => {
        callback({ getEntries: () => durations.map((duration) => ({ duration })) });
      };
    }

    observe(): void {
      state.observed += 1;
    }

    disconnect(): void {
      state.disconnected += 1;
    }
  }
  (globalThis as { PerformanceObserver?: unknown }).PerformanceObserver = FakeObserver;
  return state;
}

afterEach(() => {
  (globalThis as { PerformanceObserver?: unknown }).PerformanceObserver = originalPerformanceObserver;
});

describe('createBusyLongtaskWatcher', () => {
  it('emits the accumulated long tasks when the busy window ends', () => {
    const state = installFakeObserver();
    const samples: BusyLongtaskSample[] = [];
    const watcher = createBusyLongtaskWatcher((sample) => samples.push(sample));

    watcher.start('session-1');
    state.emit([120, 900, 300]);
    watcher.stop();

    expect(state.observed).toBe(1);
    expect(state.disconnected).toBe(1);
    expect(samples).toHaveLength(1);
    expect(samples[0]?.sessionId).toBe('session-1');
    expect(samples[0]?.longtaskCount).toBe(3);
    expect(samples[0]?.longtaskTotalMs).toBe(1320);
    expect(samples[0]?.longtaskMaxMs).toBe(900);
  });

  it('does not emit when the observer never started', () => {
    (globalThis as { PerformanceObserver?: unknown }).PerformanceObserver = undefined;
    const samples: BusyLongtaskSample[] = [];
    const watcher = createBusyLongtaskWatcher((sample) => samples.push(sample));

    watcher.start('session-2');
    watcher.stop();

    expect(samples).toHaveLength(0);
  });

  it('closes the previous window before starting the next one', () => {
    const state = installFakeObserver();
    const samples: BusyLongtaskSample[] = [];
    const watcher = createBusyLongtaskWatcher((sample) => samples.push(sample));

    watcher.start('session-1');
    state.emit([200]);
    watcher.start('session-2');
    watcher.stop();

    expect(samples).toHaveLength(2);
    expect(samples[0]?.sessionId).toBe('session-1');
    expect(samples[1]?.sessionId).toBe('session-2');
    expect(samples[1]?.longtaskCount).toBe(0);
  });
});
