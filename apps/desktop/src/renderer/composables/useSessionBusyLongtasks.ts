import { promptStore, sessionsStore } from '@moonshot-ai/app-client/stores';
import { onScopeDispose, watch } from 'vue';

import {
  createBusyLongtaskWatcher,
  type BusyLongtaskWatcher,
} from '../lib/sessionBusyLongtasks';

export interface SessionBusySource {
  readonly activeSessionId: () => string | undefined;
  readonly isBusy: (sessionId: string) => boolean;
}

function defaultSessionBusySource(): SessionBusySource {
  return {
    activeSessionId: () => sessionsStore().activeSessionId,
    isBusy: (sessionId) => {
      const prompts = promptStore();
      return (
        sessionsStore().sessions.find((session) => session.id === sessionId)?.mainTurnActive ===
          true ||
        prompts.inFlightBySession[sessionId] ||
        (prompts.queuedBySession[sessionId]?.length ?? 0) > 0
      );
    },
  };
}

export function useSessionBusyLongtasks(
  watcher: BusyLongtaskWatcher = createBusyLongtaskWatcher(),
  source: SessionBusySource = defaultSessionBusySource(),
): void {
  let watchingId: string | undefined;
  const stopWatching = (): void => {
    if (watchingId === undefined) return;
    watchingId = undefined;
    watcher.stop();
  };
  watch(
    () => {
      const sessionId = source.activeSessionId();
      return sessionId === undefined ? undefined : ([sessionId, source.isBusy(sessionId)] as const);
    },
    (next) => {
      if (next === undefined) {
        stopWatching();
        return;
      }
      const [sessionId, busy] = next;
      if (watchingId !== undefined && watchingId !== sessionId) {
        stopWatching();
      }
      if (busy) {
        if (watchingId !== sessionId) {
          watchingId = sessionId;
          watcher.start(sessionId);
        }
      } else {
        stopWatching();
      }
    },
    { immediate: true },
  );
  onScopeDispose(stopWatching);
}
