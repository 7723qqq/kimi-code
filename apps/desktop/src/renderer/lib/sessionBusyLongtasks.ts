import { track } from './track';

export interface BusyLongtaskSample {
  readonly sessionId: string;
  readonly longtaskCount: number;
  readonly longtaskTotalMs: number;
  readonly longtaskMaxMs: number;
  readonly busyDurationMs: number;
}

interface LongTaskEntry {
  readonly duration: number;
}

interface LongTaskEntryList {
  getEntries(): LongTaskEntry[];
}

interface LongTaskObserver {
  observe(options: { type: string; buffered?: boolean }): void;
  disconnect(): void;
}

type LongTaskObserverCtor = new (
  callback: (list: LongTaskEntryList) => void,
) => LongTaskObserver;

export interface BusyLongtaskWatcher {
  start(sessionId: string): void;
  stop(): void;
}

function longTaskObserverCtor(): LongTaskObserverCtor | undefined {
  const candidate = (globalThis as { PerformanceObserver?: unknown }).PerformanceObserver;
  return typeof candidate === 'function' ? (candidate as LongTaskObserverCtor) : undefined;
}

export function createBusyLongtaskWatcher(
  emit: (sample: BusyLongtaskSample) => void = (sample) => {
    track('session_busy_longtasks', {
      session_id: sample.sessionId,
      longtask_count: sample.longtaskCount,
      longtask_total_ms: sample.longtaskTotalMs,
      longtask_max_ms: sample.longtaskMaxMs,
      busy_duration_ms: sample.busyDurationMs,
    });
  },
): BusyLongtaskWatcher {
  let observer: LongTaskObserver | null = null;
  let sessionId = '';
  let startedAtMs = 0;
  let count = 0;
  let totalMs = 0;
  let maxMs = 0;

  const stop = (): void => {
    if (observer === null) return;
    observer.disconnect();
    observer = null;
    if (sessionId.length === 0) return;
    emit({
      sessionId,
      longtaskCount: count,
      longtaskTotalMs: totalMs,
      longtaskMaxMs: maxMs,
      busyDurationMs: Math.max(0, Date.now() - startedAtMs),
    });
  };

  const start = (nextSessionId: string): void => {
    stop();
    const Ctor = longTaskObserverCtor();
    if (Ctor === undefined) return;
    sessionId = nextSessionId;
    startedAtMs = Date.now();
    count = 0;
    totalMs = 0;
    maxMs = 0;
    try {
      observer = new Ctor((list) => {
        for (const entry of list.getEntries()) {
          count += 1;
          totalMs += entry.duration;
          if (entry.duration > maxMs) maxMs = entry.duration;
        }
      });
      observer.observe({ type: 'longtask', buffered: false });
    } catch {
      try {
        observer?.disconnect();
      } catch {
        observer = null;
      }
      observer = null;
    }
  };

  return { start, stop };
}
