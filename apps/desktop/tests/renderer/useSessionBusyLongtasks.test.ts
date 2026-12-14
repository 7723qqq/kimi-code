import { describe, expect, it } from 'bun:test';

import { effectScope, nextTick, ref, type Ref } from 'vue';

import {
  useSessionBusyLongtasks,
  type SessionBusySource,
} from '../../src/renderer/composables/useSessionBusyLongtasks';
import type { BusyLongtaskWatcher } from '../../src/renderer/lib/sessionBusyLongtasks';

function fakeWatcher(): { watcher: BusyLongtaskWatcher; calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    watcher: {
      start: (sessionId) => {
        calls.push(`start:${sessionId}`);
      },
      stop: () => {
        calls.push('stop');
      },
    },
  };
}

function fakeSource(
  activeSessionId: Ref<string | undefined>,
  busyBySession: Ref<Record<string, boolean>>,
): SessionBusySource {
  return {
    activeSessionId: () => activeSessionId.value,
    isBusy: (sessionId) => busyBySession.value[sessionId] ?? false,
  };
}

describe('useSessionBusyLongtasks', () => {
  it('starts on busy, stops on idle, switches sessions, and stops on scope dispose', async () => {
    const activeSessionId = ref<string | undefined>(undefined);
    const busyBySession = ref<Record<string, boolean>>({});
    const { watcher, calls } = fakeWatcher();
    const scope = effectScope();
    scope.run(() => {
      useSessionBusyLongtasks(watcher, fakeSource(activeSessionId, busyBySession));
    });

    await nextTick();
    expect(calls).toEqual([]);

    activeSessionId.value = 's1';
    busyBySession.value = { s1: true };
    await nextTick();
    expect(calls).toEqual(['start:s1']);

    activeSessionId.value = 's2';
    busyBySession.value = { s1: true, s2: true };
    await nextTick();
    expect(calls).toEqual(['start:s1', 'stop', 'start:s2']);

    busyBySession.value = {};
    await nextTick();
    expect(calls).toEqual(['start:s1', 'stop', 'start:s2', 'stop']);

    busyBySession.value = { s2: true };
    await nextTick();
    expect(calls).toEqual(['start:s1', 'stop', 'start:s2', 'stop', 'start:s2']);

    scope.stop();
    expect(calls.at(-1)).toBe('stop');
  });

  it('does not restart the watcher while the same session stays busy', async () => {
    const activeSessionId = ref<string | undefined>('s1');
    const busyBySession = ref<Record<string, boolean>>({ s1: true });
    const { watcher, calls } = fakeWatcher();
    const scope = effectScope();
    scope.run(() => {
      useSessionBusyLongtasks(watcher, fakeSource(activeSessionId, busyBySession));
    });

    await nextTick();
    expect(calls).toEqual(['start:s1']);

    busyBySession.value = { s1: true, other: true };
    await nextTick();
    busyBySession.value = { s1: true };
    await nextTick();
    expect(calls).toEqual(['start:s1']);

    activeSessionId.value = undefined;
    await nextTick();
    expect(calls).toEqual(['start:s1', 'stop']);
    scope.stop();
  });
});
