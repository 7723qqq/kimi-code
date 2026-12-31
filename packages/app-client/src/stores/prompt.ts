import { computed, reactive, ref, shallowRef, toRaw } from 'vue';
import { defineStore } from 'pinia';
import type { AppMessage, AppQueuedInput, PendingCompaction } from '@moonshot-ai/app-core/api';
import type { PromptEnvelope, QueuedPrompt } from '../client/types';
import { clientPinia } from './pinia';

export function movedQueue(
  entries: readonly AppQueuedInput[],
  promptId: string,
  beforePromptId: string | undefined,
): readonly AppQueuedInput[] | undefined {
  const moved = entries.find((entry) => entry.promptId === promptId);
  if (moved === undefined || promptId === beforePromptId) return undefined;
  const rest = entries.filter((entry) => entry.promptId !== promptId);
  const index =
    beforePromptId === undefined ? rest.length : rest.findIndex((entry) => entry.promptId === beforePromptId);
  if (index < 0) return undefined;
  return [...rest.slice(0, index), moved, ...rest.slice(index)];
}

const legacyQueueIds = new WeakMap<object, string>();
let legacyQueueSeq = 0;

export function localQueueId(entry: { id?: string; text: string }): string {
  if (entry.id) return entry.id;
  const raw = toRaw(entry);
  let id = legacyQueueIds.get(raw);
  if (id === undefined) {
    id = `local-${++legacyQueueSeq}`;
    legacyQueueIds.set(raw, id);
  }
  return id;
}

const steerChainBySession = new Map<string, Promise<unknown>>();

export function chainSteer<T>(sid: string, fn: () => Promise<T>): Promise<T> {
  const prev = steerChainBySession.get(sid) ?? Promise.resolve();
  const run = prev
    .catch((error) => {
      void error;
    })
    .then(fn);
  steerChainBySession.set(sid, run);
  return run;
}

export function isCurrentSteerChain(sid: string, promise: Promise<unknown>): boolean {
  return steerChainBySession.get(sid) === promise;
}

const MAX_WITHDRAWN_PER_SESSION = 10;
const MAX_WITHDRAWN_TOTAL = 50;

type WithdrawnPrompt = { sessionId: string; id: string; prompt: QueuedPrompt; local: boolean };

export const usePromptStore = defineStore('kimi.prompt', () => {
  const withdrawn = shallowRef<readonly WithdrawnPrompt[]>([]);

  function withdrawnForSession(sid: string): WithdrawnPrompt[] {
    return withdrawn.value.filter((row) => row.sessionId === sid);
  }

  function clearWithdrawn(sid: string, id?: string): void {
    withdrawn.value = withdrawn.value.filter((row) =>
      row.sessionId !== sid || (id !== undefined && row.id !== id),
    );
  }

  function rememberWithdrawal(sid: string, id: string, prompt: QueuedPrompt, local = false): void {
    const previous = withdrawnForSession(sid).filter((row) => row.id !== id);
    const oldest = previous.length >= MAX_WITHDRAWN_PER_SESSION ? previous[0] : undefined;
    const kept = withdrawn.value.filter((row) =>
      row !== oldest && (row.sessionId !== sid || row.id !== id),
    );
    withdrawn.value = [...kept, { sessionId: sid, id, prompt, local }].slice(-MAX_WITHDRAWN_TOTAL);
  }

  const queueBySession = ref<Record<string, readonly AppQueuedInput[]>>({});
  const confirmedQueueBySession = new Map<string, readonly AppQueuedInput[]>();
  const queueSnapshotWaiters = new Map<string, Set<string>>();
  const pendingCompactionBySession = ref<Record<string, PendingCompaction>>({});
  const queuedBySession = ref<Record<string, QueuedPrompt[]>>({});
  const inFlightBySession = ref<Record<string, boolean>>({});
  const optimisticMessagesBySession = ref<Record<string, AppMessage[]>>({});
  const heldFirstPromptBySession = ref<Record<string, AppMessage>>({});
  const draftEntry = ref<'newChat' | 'workspace'>('newChat');
  const draftEntryNonce = ref(0);

  const queueFlushFailures = new Map<string, { key: string; count: number }>();
  const compactFlushHeldSessions = new Set<string>();
  const unsettledCompactionSessions = new Set<string>();
  const autoCompactedAtBySession = new Map<string, number>();
  const steerInFlightCounts = new Map<string, number>();
  const startingFirstPromptWorkspaces = reactive(new Set<string>());
  const continueStartingSessions = reactive(new Set<string>());
  const continueStartingTimers = new Map<string, ReturnType<typeof setTimeout>>();
  const compactStartingSessions = reactive(new Set<string>());
  const compactStartingTimers = new Map<string, ReturnType<typeof setTimeout>>();
  let queueEntryCounter = 0;

  const isStartingFirstPrompt = computed(() => startingFirstPromptWorkspaces.size > 0);

  type QueueMove = { promptId: string; beforePromptId?: string };
  const pendingMoves = new Map<string, Set<QueueMove>>();

  function showQueue(sid: string, inputs: readonly AppQueuedInput[]): void {
    let shown = inputs;
    for (const move of pendingMoves.get(sid) ?? []) {
      shown = movedQueue(shown, move.promptId, move.beforePromptId) ?? shown;
    }
    queueBySession.value = { ...queueBySession.value, [sid]: shown };
  }

  function beginQueueMove(sid: string, promptId: string, beforePromptId?: string) {
    const shown = queueBySession.value[sid] ?? [];
    const next = movedQueue(shown, promptId, beforePromptId);
    if (!next || next.every((entry, index) => entry === shown[index])) return;
    const move = { promptId, beforePromptId };
    const moves = pendingMoves.get(sid) ?? new Set<QueueMove>();
    moves.add(move);
    pendingMoves.set(sid, moves);
    const confirmed = confirmedQueueBySession.get(sid) ?? shown;
    confirmedQueueBySession.set(sid, confirmed);
    showQueue(sid, confirmed);
    return (accepted: boolean) => {
      if (!pendingMoves.get(sid)?.delete(move)) return;
      if (moves.size === 0) pendingMoves.delete(sid);
      const latest = confirmedQueueBySession.get(sid) ?? [];
      const updated = accepted ? movedQueue(latest, promptId, beforePromptId) ?? latest : latest;
      confirmedQueueBySession.set(sid, updated);
      showQueue(sid, updated);
    };
  }

  function awaitQueueSnapshots(): void {
    queueSnapshotWaiters.clear();
    for (const [sid, messages] of Object.entries(optimisticMessagesBySession.value)) {
      const accepted = messages.flatMap((message) =>
        message.metadata?.['kimiWeb.queued'] === true &&
        message.metadata['kimiWeb.dequeued'] !== true &&
        message.metadata['kimiWeb.steered'] !== true
          ? [message.metadata['kimiWeb.promptId'] as string]
          : [],
      );
      if (accepted.length > 0) queueSnapshotWaiters.set(sid, new Set(accepted));
    }
  }

  function setQueue(
    sid: string,
    inputs: readonly AppQueuedInput[],
    canceledPromptIds: readonly string[] = [],
  ): void {
    const withdrawn = queueSnapshotWaiters.get(sid);
    queueSnapshotWaiters.delete(sid);
    const previous = queueBySession.value[sid] ?? [];
    const listed = new Set<string>();
    const unique = inputs.filter(({ promptId }) => {
      if (listed.has(promptId)) return false;
      listed.add(promptId);
      return true;
    });
    if (unique.length === 0) clearQueue(sid);
    else {
      const moves = pendingMoves.get(sid);
      const head = moves?.values().next().value;
      if (moves && head) {
        const index = unique.findIndex((entry) => entry.promptId === head.promptId);
        if (index >= 0 && unique[index + 1]?.promptId === head.beforePromptId) {
          moves.delete(head);
          if (moves.size === 0) pendingMoves.delete(sid);
        }
      }
      confirmedQueueBySession.set(sid, unique);
      showQueue(sid, unique);
    }
    const local = queuedBySession.value[sid];
    if (local?.some((entry) => listed.has(localQueueId(entry)))) setQueuedEntries(sid, local);
    const current = optimisticMessagesBySession.value[sid];
    if (current === undefined) return;
    const dequeued = new Set(
      previous.flatMap((input) => (listed.has(input.promptId) ? [] : [input.promptId])),
    );
    const canceled = new Set(canceledPromptIds.filter((id) => !listed.has(id)));
    let changed = false;
    const remaining: AppMessage[] = [];
    for (const message of current) {
      const promptId = message.metadata?.['kimiWeb.promptId'] as string;
      if (!listed.has(promptId) && (canceled.has(promptId) || withdrawn?.has(promptId) === true)) {
        changed = true;
        if (!canceled.has(promptId) && message.metadata?.['kimiWeb.unanswered'] === true) {
          remaining.push({
            ...message,
            metadata: { ...message.metadata, 'kimiWeb.missingFromQueue': true },
          });
        }
        continue;
      }
      if (listed.has(promptId) && (
        message.metadata?.['kimiWeb.missingFromQueue'] === true ||
        message.metadata?.['kimiWeb.dequeued'] === true
      )) {
        changed = true;
        remaining.push({
          ...message,
          metadata: { ...message.metadata, 'kimiWeb.missingFromQueue': undefined, 'kimiWeb.dequeued': undefined },
        });
        continue;
      }
      if (dequeued.has(promptId) && message.metadata?.['kimiWeb.dequeued'] !== true) {
        changed = true;
        remaining.push({ ...message, metadata: { ...message.metadata, 'kimiWeb.dequeued': true } });
        continue;
      }
      remaining.push(message);
    }
    if (changed) setOptimisticMessages(sid, remaining);
  }

  function dropQueueEntry(sid: string, promptId: string): void {
    const confirmed = confirmedQueueBySession.get(sid) ?? queueBySession.value[sid];
    if (!confirmed) return;
    const remaining = confirmed.filter((entry) => entry.promptId !== promptId);
    confirmedQueueBySession.set(sid, remaining);
    showQueue(sid, remaining);
  }

  function clearQueue(sid: string): void {
    pendingMoves.delete(sid);
    queueSnapshotWaiters.delete(sid);
    confirmedQueueBySession.delete(sid);
    if (queueBySession.value[sid] === undefined) return;
    const next = { ...queueBySession.value };
    delete next[sid];
    queueBySession.value = next;
  }

  function setPendingCompaction(sid: string, pending: PendingCompaction | undefined): void {
    const next = { ...pendingCompactionBySession.value };
    if (pending === undefined) delete next[sid];
    else next[sid] = pending;
    pendingCompactionBySession.value = next;
  }

  function nextQueueEntryId(): string {
    queueEntryCounter += 1;
    return `${Date.now().toString(36)}-${queueEntryCounter}`;
  }

  function enqueueForSession(sid: string, prompt: PromptEnvelope, editText?: string): void {
    const current = queuedBySession.value[sid] ?? [];
    const entry = {
      ...prompt,
      editText,
      enqueuedAt: Date.now(),
      id: nextQueueEntryId(),
    };
    queuedBySession.value = {
      ...queuedBySession.value,
      [sid]: [...current, entry],
    };
  }

  function enqueueCompactForSession(sid: string, instruction?: string): void {
    const current = queuedBySession.value[sid] ?? [];
    const entry: QueuedPrompt = {
      text: instruction === undefined || instruction === '' ? '/compact' : `/compact ${instruction}`,
      attachments: [],
      skills: [],
      kind: 'compact',
      instruction,
      enqueuedAt: Date.now(),
      id: nextQueueEntryId(),
    };
    queuedBySession.value = {
      ...queuedBySession.value,
      [sid]: [...current, entry],
    };
  }

  function hasQueuedCompact(sid: string): boolean {
    return (queuedBySession.value[sid] ?? []).some((entry) => entry.kind === 'compact');
  }

  function removeQueuedAt(
    sid: string,
    index: number,
  ): { previousHead: QueuedPrompt | undefined; nextHead: QueuedPrompt | undefined } | null {
    const current = queuedBySession.value[sid] ?? [];
    if (index < 0 || index >= current.length) return null;
    const next = [...current];
    next.splice(index, 1);
    queuedBySession.value = { ...queuedBySession.value, [sid]: next };
    return { previousHead: current[0], nextHead: next[0] };
  }

  function moveQueued(
    sid: string,
    from: number,
    to: number,
  ): { previousHead: QueuedPrompt | undefined; nextHead: QueuedPrompt | undefined } | null {
    const current = queuedBySession.value[sid] ?? [];
    if (from === to) return null;
    if (from < 0 || from >= current.length || to < 0 || to >= current.length) return null;
    const next = [...current];
    const [moved] = next.splice(from, 1);
    if (moved === undefined) return null;
    next.splice(to, 0, moved);
    queuedBySession.value = { ...queuedBySession.value, [sid]: next };
    return { previousHead: current[0], nextHead: next[0] };
  }

  function setQueuedEntries(sid: string, entries: QueuedPrompt[]): void {
    const seen = new Set(queueBySession.value[sid]?.map((input) => input.promptId));
    const unique = entries.filter((entry) => {
      const id = localQueueId(entry);
      if (seen.has(id)) return false;
      seen.add(id);
      return true;
    });
    queuedBySession.value = { ...queuedBySession.value, [sid]: unique };
  }

  function dropQueueHead(sid: string): QueuedPrompt | undefined {
    const [next, ...rest] = queuedBySession.value[sid] ?? [];
    if (next === undefined) return undefined;
    queuedBySession.value = { ...queuedBySession.value, [sid]: rest };
    return next;
  }

  function restoreQueueEntry(sid: string, entry: QueuedPrompt, index = 0): void {
    const current = queuedBySession.value[sid] ?? [];
    const restored = [...current];
    restored.splice(Math.min(index, restored.length), 0, entry);
    setQueuedEntries(sid, restored);
  }

  function queueFlushFailureFor(sid: string): { key: string; count: number } | undefined {
    return queueFlushFailures.get(sid);
  }

  function noteQueueFlushFailure(sid: string, key: string, count: number): void {
    queueFlushFailures.set(sid, { key, count });
  }

  function clearQueueFlushFailure(sid: string): void {
    queueFlushFailures.delete(sid);
  }

  function holdCompactFlush(sid: string): void {
    compactFlushHeldSessions.add(sid);
  }

  function releaseCompactFlush(sid: string): boolean {
    return compactFlushHeldSessions.delete(sid);
  }

  function isCompactFlushHeld(sid: string): boolean {
    return compactFlushHeldSessions.has(sid);
  }

  function noteCompactionStarted(sid: string): void {
    settleCompactStart(sid);
    unsettledCompactionSessions.add(sid);
  }

  function noteCompactionSettled(sid: string): void {
    settleCompactStart(sid);
    unsettledCompactionSessions.delete(sid);
  }

  function hasUnsettledCompaction(sid: string): boolean {
    return unsettledCompactionSessions.has(sid);
  }

  function noteAutoCompacted(sid: string): void {
    autoCompactedAtBySession.set(sid, Date.now());
  }

  function autoCompactedAt(sid: string): number | undefined {
    return autoCompactedAtBySession.get(sid);
  }

  function noteSteerStart(sid: string): void {
    steerInFlightCounts.set(sid, (steerInFlightCounts.get(sid) ?? 0) + 1);
  }

  function noteSteerSettled(sid: string): void {
    const count = steerInFlightCounts.get(sid) ?? 0;
    if (count <= 1) steerInFlightCounts.delete(sid);
    else steerInFlightCounts.set(sid, count - 1);
  }

  function isSteerInFlight(sid: string): boolean {
    return (steerInFlightCounts.get(sid) ?? 0) > 0;
  }

  function setInFlight(sid: string, value: boolean): void {
    inFlightBySession.value = { ...inFlightBySession.value, [sid]: value };
  }

  function addOptimisticMessage(sid: string, message: AppMessage): void {
    optimisticMessagesBySession.value = {
      ...optimisticMessagesBySession.value,
      [sid]: [...(optimisticMessagesBySession.value[sid] ?? []), message],
    };
  }

  function setOptimisticMessages(sid: string, messages: AppMessage[]): void {
    const next = { ...optimisticMessagesBySession.value };
    if (messages.length > 0) next[sid] = messages;
    else delete next[sid];
    optimisticMessagesBySession.value = next;
  }

  function removeOptimisticMessage(sid: string, id: string): void {
    const remaining = (optimisticMessagesBySession.value[sid] ?? []).filter((m) => m.id !== id);
    const next = { ...optimisticMessagesBySession.value };
    if (remaining.length > 0) next[sid] = remaining;
    else delete next[sid];
    optimisticMessagesBySession.value = next;
  }

  function patchOptimisticMessage(sid: string, id: string, patch: Record<string, unknown>): void {
    const current = optimisticMessagesBySession.value[sid];
    if (current === undefined) return;
    optimisticMessagesBySession.value = {
      ...optimisticMessagesBySession.value,
      [sid]: current.map((m) => (m.id === id ? { ...m, metadata: { ...m.metadata, ...patch } } : m)),
    };
  }

  function clearOptimisticMessages(sid: string): void {
    if (optimisticMessagesBySession.value[sid] === undefined) return;
    const next = { ...optimisticMessagesBySession.value };
    delete next[sid];
    optimisticMessagesBySession.value = next;
  }

  function holdFirstPrompt(sid: string, message: AppMessage): void {
    heldFirstPromptBySession.value = { ...heldFirstPromptBySession.value, [sid]: message };
  }

  function releaseHeldFirstPrompt(sid: string): AppMessage | undefined {
    const held = heldFirstPromptBySession.value[sid];
    if (held === undefined) return undefined;
    const next = { ...heldFirstPromptBySession.value };
    delete next[sid];
    heldFirstPromptBySession.value = next;
    return held;
  }

  function hasHeldFirstPrompt(sid: string): boolean {
    return heldFirstPromptBySession.value[sid] !== undefined;
  }

  function tryBeginStartingFirstPrompt(workspaceId: string): boolean {
    if (startingFirstPromptWorkspaces.has(workspaceId)) return false;
    startingFirstPromptWorkspaces.add(workspaceId);
    return true;
  }

  function endStartingFirstPrompt(workspaceId: string): void {
    startingFirstPromptWorkspaces.delete(workspaceId);
  }

  function clearTimedSession(
    sessions: Set<string>,
    timers: Map<string, ReturnType<typeof setTimeout>>,
    sid: string,
  ): void {
    const existing = timers.get(sid);
    if (existing !== undefined) {
      clearTimeout(existing);
      timers.delete(sid);
    }
    sessions.delete(sid);
  }

  function armTimedSession(
    sessions: Set<string>,
    timers: Map<string, ReturnType<typeof setTimeout>>,
    sid: string,
    ms: number,
  ): void {
    const existing = timers.get(sid);
    if (existing !== undefined) clearTimeout(existing);
    sessions.add(sid);
    timers.set(
      sid,
      setTimeout(() => {
        timers.delete(sid);
        sessions.delete(sid);
      }, ms),
    );
  }

  function beginContinueTurnStart(sid: string): void {
    armTimedSession(continueStartingSessions, continueStartingTimers, sid, 2000);
  }

  function settleContinueTurnStart(sid: string): void {
    clearTimedSession(continueStartingSessions, continueStartingTimers, sid);
  }

  function isContinueTurnStarting(sid: string): boolean {
    return continueStartingSessions.has(sid);
  }

  function cancelCompactStartTimer(sid: string): void {
    const existing = compactStartingTimers.get(sid);
    if (existing !== undefined) {
      clearTimeout(existing);
      compactStartingTimers.delete(sid);
    }
  }

  function beginCompactStart(sid: string): void {
    cancelCompactStartTimer(sid);
    compactStartingSessions.add(sid);
  }

  function holdCompactStartGrace(sid: string): void {
    if (!compactStartingSessions.has(sid)) return;
    cancelCompactStartTimer(sid);
    compactStartingTimers.set(
      sid,
      setTimeout(() => {
        compactStartingTimers.delete(sid);
        compactStartingSessions.delete(sid);
      }, 500),
    );
  }

  function settleCompactStart(sid: string): void {
    cancelCompactStartTimer(sid);
    compactStartingSessions.delete(sid);
  }

  function isCompactStarting(sid: string): boolean {
    return compactStartingSessions.has(sid);
  }

  function setDraftEntry(entry: 'newChat' | 'workspace'): void {
    draftEntry.value = entry;
    draftEntryNonce.value += 1;
  }

  function forgetPromptState(sid: string): void {
    clearWithdrawn(sid);
    queueFlushFailures.delete(sid);
    compactFlushHeldSessions.delete(sid);
    unsettledCompactionSessions.delete(sid);
    autoCompactedAtBySession.delete(sid);
    steerInFlightCounts.delete(sid);
    steerChainBySession.delete(sid);
    releaseHeldFirstPrompt(sid);
    settleContinueTurnStart(sid);
    clearQueue(sid);
    setPendingCompaction(sid, undefined);
    settleCompactStart(sid);
  }

  function forgetLocalTurnState(sid: string): void {
    forgetPromptState(sid);
  }

  function clearQueued(sid: string): void {
    if (queuedBySession.value[sid] === undefined) return;
    const next = { ...queuedBySession.value };
    delete next[sid];
    queuedBySession.value = next;
  }

  function clearInFlight(sid: string): void {
    if (inFlightBySession.value[sid] === undefined) return;
    const next = { ...inFlightBySession.value };
    delete next[sid];
    inFlightBySession.value = next;
  }

  return {
    withdrawn,
    withdrawnForSession,
    rememberWithdrawal,
    clearWithdrawn,
    queueBySession,
    pendingCompactionBySession,
    queuedBySession,
    inFlightBySession,
    optimisticMessagesBySession,
    heldFirstPromptBySession,
    draftEntry,
    draftEntryNonce,
    isStartingFirstPrompt,
    beginQueueMove,
    awaitQueueSnapshots,
    setQueue,
    dropQueueEntry,
    clearQueue,
    setPendingCompaction,
    beginContinueTurnStart,
    settleContinueTurnStart,
    isContinueTurnStarting,
    enqueueForSession,
    enqueueCompactForSession,
    hasQueuedCompact,
    removeQueuedAt,
    moveQueued,
    setQueuedEntries,
    dropQueueHead,
    restoreQueueEntry,
    queueFlushFailureFor,
    noteQueueFlushFailure,
    clearQueueFlushFailure,
    holdCompactFlush,
    releaseCompactFlush,
    isCompactFlushHeld,
    noteCompactionStarted,
    noteCompactionSettled,
    hasUnsettledCompaction,
    noteAutoCompacted,
    autoCompactedAt,
    noteSteerStart,
    noteSteerSettled,
    isSteerInFlight,
    setInFlight,
    addOptimisticMessage,
    setOptimisticMessages,
    removeOptimisticMessage,
    patchOptimisticMessage,
    clearOptimisticMessages,
    holdFirstPrompt,
    releaseHeldFirstPrompt,
    hasHeldFirstPrompt,
    tryBeginStartingFirstPrompt,
    endStartingFirstPrompt,
    beginCompactStart,
    holdCompactStartGrace,
    settleCompactStart,
    isCompactStarting,
    setDraftEntry,
    forgetPromptState,
    forgetLocalTurnState,
    clearQueued,
    clearInFlight,
  };
});

export function promptStore() {
  return usePromptStore(clientPinia);
}
