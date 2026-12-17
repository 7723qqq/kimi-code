import {
  isSessionAdminLocation,
  readSessionIdFromLocation,
  SESSION_ADMIN_PATH,
  sessionUrl,
  stripRcDevicePrefix,
  withRcQuery,
  type SessionUrlMode,
} from '@moonshot-ai/app-core/lib';
import { v4 as randomUUID } from 'uuid';
import { filesStore } from '../stores/files';
import { hostsStore } from '../stores/hosts';
import { promptStore } from '../stores/prompt';
import { warningsStore } from '../stores/warnings';
import { workspacesStore } from '../stores/workspaces';
import { t } from './deps';
import type { ExtendedState } from './types';

type DraftEntry = 'newChat' | 'workspace';

interface DraftHistoryState {
  draftWorkspaceId?: string;
  draftEntry?: DraftEntry;
  draftKey?: string;
}

interface HistoryEntryState extends DraftHistoryState {
  position?: number;
}

interface HistoryListenerInfo {
  delta: number;
}

type HistoryListener = (to: string, from: string, info: HistoryListenerInfo) => void;

export interface SessionHistory {
  readonly location: string;
  push(to: string, data?: DraftHistoryState): void;
  replace(to: string, data?: DraftHistoryState): void;
  go(delta: number, triggerListeners?: boolean): void;
  listen(listener: HistoryListener): () => void;
  destroy(): void;
}

function currentLocation(): string {
  return `${window.location.pathname}${window.location.search}${window.location.hash}`;
}

function pathOf(location: string): string {
  const end = location.search(/[?#]/);
  return end < 0 ? location : location.slice(0, end);
}

function isDraftPathname(pathname: string): boolean {
  const location = { pathname: stripRcDevicePrefix(pathname) };
  return !isSessionAdminLocation(location) && readSessionIdFromLocation(location) === undefined;
}

function createSessionHistory(): SessionHistory {
  let state = (window.history.state ?? null) as HistoryEntryState | null;
  let location = currentLocation();
  let listeners: HistoryListener[] = [];
  let pauseState: string | null = null;
  let destroyed = false;

  function write(nextState: HistoryEntryState, url: string, replace: boolean): void {
    try {
      if (replace) window.history.replaceState(nextState, '', url);
      else window.history.pushState(nextState, '', url);
      state = nextState;
    } catch {
    }
  }

  if (!state) {
    const seeded: HistoryEntryState = { position: window.history.length - 1 };
    write(seeded, location, true);
  }

  function replace(to: string, data?: DraftHistoryState): void {
    const existing = isDraftPathname(pathOf(to))
      ? (window.history.state as HistoryEntryState | null | undefined)
      : undefined;
    const position = typeof state?.position === 'number' ? state.position : window.history.length - 1;
    const nextState: HistoryEntryState = { ...existing, ...data, position };
    write(nextState, to, true);
    location = to;
  }

  function push(to: string, data?: DraftHistoryState): void {
    const position = typeof state?.position === 'number' ? state.position : window.history.length - 1;
    const nextState: HistoryEntryState = { ...data, position: position + 1 };
    write(nextState, to, false);
    location = to;
  }

  function go(delta: number, triggerListeners = true): void {
    if (!triggerListeners) pauseState = location;
    window.history.go(delta);
  }

  function onPopState(event: PopStateEvent): void {
    if (destroyed) return;
    const to = currentLocation();
    const from = location;
    const fromState = state;
    const incoming = event.state as HistoryEntryState | null | undefined;
    let delta = 0;
    if (incoming) {
      location = to;
      state = incoming;
      if (pauseState !== null && pauseState === from) {
        pauseState = null;
        return;
      }
      if (typeof incoming.position === 'number' && typeof fromState?.position === 'number') {
        delta = incoming.position - fromState.position;
      }
    } else {
      replace(to);
    }
    const info: HistoryListenerInfo = { delta };
    for (const listener of listeners) listener(location, from, info);
  }

  function listen(listener: HistoryListener): () => void {
    listeners.push(listener);
    return () => {
      const index = listeners.indexOf(listener);
      if (index > -1) listeners.splice(index, 1);
    };
  }

  function destroy(): void {
    if (destroyed) return;
    destroyed = true;
    listeners = [];
    window.removeEventListener('popstate', onPopState);
  }

  window.addEventListener('popstate', onPopState);

  return {
    get location() {
      return location;
    },
    push,
    replace,
    go,
    listen,
    destroy,
  };
}

export function routeLocation(): Pick<Location, 'pathname'> {
  return { pathname: stripRcDevicePrefix(window.location.pathname) };
}

function currentDraftState(): DraftHistoryState | undefined {
  const workspaceId = workspacesStore().activeWorkspaceId;
  return typeof workspaceId === 'string'
    ? { draftWorkspaceId: workspaceId, draftEntry: promptStore().draftEntry, draftKey: randomUUID() }
    : undefined;
}

function landedDraftState(): DraftHistoryState {
  const state = window.history.state as DraftHistoryState | null | undefined;
  return {
    draftWorkspaceId: typeof state?.draftWorkspaceId === 'string' ? state.draftWorkspaceId : undefined,
    draftEntry: state?.draftEntry === 'newChat' || state?.draftEntry === 'workspace' ? state.draftEntry : undefined,
    draftKey: typeof state?.draftKey === 'string' ? state.draftKey : undefined,
  };
}

function onDraftPath(): boolean {
  if (typeof window === 'undefined') return false;
  return isDraftPathname(routeLocation().pathname);
}

export interface SessionRouteDeps {
  selectSession: (
    sessionId: string,
    opts?: { urlMode?: SessionUrlMode; skipTrack?: boolean },
  ) => Promise<void>;
  fetchSessionIntoList: (sessionId: string) => Promise<'ok' | 'not-found' | 'error'>;
  setActiveSessionId: (id: string | undefined) => void;
  beginNavigation: () => number;
  isCurrentNavigation: (navigation: number) => boolean;
}

export function createSessionRoute(rawState: ExtendedState, deps: SessionRouteDeps) {
  let router: SessionHistory | undefined;
  let binding: Promise<void> | undefined;
  let listening = false;
  let stepNavigation = 0;
  let stepDelta = 0;
  let navigationSeq = 0;
  let activeNavigation = 0;
  const goneSessions = new Set<string>();

  function isCurrentStep(step: number, navigation: number): boolean {
    return navigation === activeNavigation && deps.isCurrentNavigation(step);
  }

  function sessionRouter(): SessionHistory {
    if (router) return router;
    const history = createSessionHistory();
    history.listen((_to, _from, info) => {
      stepDelta = info.delta;
    });
    history.listen((to) => {
      if (!listening) return;
      stepNavigation = deps.beginNavigation();
      const step = stepNavigation;
      const navigation = ++navigationSeq;
      activeNavigation = navigation;
      void runGuard(pathOf(to), stepDelta, step, navigation);
    });
    router = history;
    return history;
  }

  function warnLoadFailure(outcome: 'not-found' | 'error'): void {
    warningsStore().pushWarning({
      severity: 'warning',
      title: t(outcome === 'not-found' ? 'sessions.notFound' : 'sessions.openFailed'),
    });
  }

  function redirectReplaceWith(targetSessionId: string | undefined, overridePath?: string): void {
    const targetPath = overridePath ?? sessionUrl(targetSessionId);
    const state = overridePath === undefined && targetSessionId === undefined ? { ...currentDraftState() } : undefined;
    const url = withRcQuery(targetPath, window.location.search);
    const step = deps.beginNavigation();
    const navigation = ++navigationSeq;
    activeNavigation = navigation;
    sessionRouter().replace(url, state);
    if (isCurrentStep(step, navigation)) applyLocation(targetPath);
  }

  async function runGuard(pathname: string, delta: number, step: number, navigation: number): Promise<void> {
    const id = readSessionIdFromLocation({ pathname: stripRcDevicePrefix(pathname) });
    if (id === undefined || rawState.sessions.some((s) => s.id === id)) {
      if (isCurrentStep(step, navigation)) applyLocation(pathname);
      return;
    }
    if (goneSessions.delete(id)) {
      redirectReplaceWith(rawState.sessions[0]?.id);
      return;
    }
    if (delta) {
      const reverted = new Promise<void>((resolve) => {
        window.addEventListener('popstate', () => { resolve(); }, { once: true });
      });
      void loadThenRetry(id, step, navigation, delta, reverted);
      sessionRouter().go(-delta, false);
      return;
    }
    const outcome = await deps.fetchSessionIntoList(id);
    if (!isCurrentStep(step, navigation) || outcome === 'ok') {
      if (isCurrentStep(step, navigation)) applyLocation(pathname);
      return;
    }
    warnLoadFailure(outcome);
    if (outcome === 'not-found') {
      redirectReplaceWith(rawState.sessions[0]?.id);
      return;
    }
    if (rawState.mainView === 'sessionAdmin') {
      redirectReplaceWith(undefined, SESSION_ADMIN_PATH);
      return;
    }
    redirectReplaceWith(rawState.activeSessionId);
  }

  async function loadThenRetry(
    id: string,
    step: number,
    navigation: number,
    delta: number,
    reverted: Promise<void>,
  ): Promise<void> {
    const [outcome] = await Promise.all([deps.fetchSessionIntoList(id), reverted]);
    if (!isCurrentStep(step, navigation)) return;
    if (outcome !== 'ok') warnLoadFailure(outcome);
    if (outcome === 'error') return;
    if (outcome === 'not-found') goneSessions.add(id);
    sessionRouter().go(delta);
  }

  function applyLocation(pathname: string): void {
    const location = { pathname: stripRcDevicePrefix(pathname) };
    if (isSessionAdminLocation(location)) {
      rawState.mainView = 'sessionAdmin';
      return;
    }
    rawState.mainView = 'chat';
    const id = readSessionIdFromLocation(location);
    if (id === undefined) {
      restoreDraft();
      showDraft();
    } else if (id !== rawState.activeSessionId) {
      void deps.selectSession(id, { urlMode: 'none', skipTrack: true });
    }
  }

  function showDraft(): void {
    deps.setActiveSessionId(undefined);
    rawState.sessionLoading = false;
    filesStore().clearFileDiff();
  }

  function openDraft(entry?: DraftEntry): void {
    if (entry !== undefined) promptStore().setDraftEntry(entry);
    rawState.mainView = 'chat';
    showDraft();
    writeSessionUrl(undefined, 'push');
  }

  function leaveToDraft(): void {
    showDraft();
    writeSessionUrl(undefined, 'replace');
  }

  async function leaveSession(): Promise<void> {
    const next = rawState.sessions[0];
    if (next) await deps.selectSession(next.id, { urlMode: 'replace', skipTrack: true });
    else leaveToDraft();
  }

  function restoreDraft(): void {
    const { draftWorkspaceId, draftEntry } = landedDraftState();
    if (draftWorkspaceId === undefined) return;
    if (draftWorkspaceId !== workspacesStore().activeWorkspaceId) {
      const workspace = workspacesStore().mergedWorkspaces.find((candidate) => candidate.id === draftWorkspaceId);
      if (workspace === undefined || hostsStore().blocked(workspace.hostId)) return;
      workspacesStore().selectWorkspace(draftWorkspaceId);
    }
    if (draftEntry !== undefined && draftEntry !== promptStore().draftEntry) promptStore().setDraftEntry(draftEntry);
  }

  function watchDraftEntry(): () => boolean {
    if (!onDraftPath()) return () => false;
    const key = landedDraftState().draftKey ?? keyDraftEntry();
    return () => onDraftPath() && landedDraftState().draftKey === key;
  }

  function keyDraftEntry(): string {
    const draftKey = randomUUID();
    const history = sessionRouter();
    history.replace(history.location, { draftKey });
    return draftKey;
  }

  function writeUrl(target: string, mode: SessionUrlMode, state?: DraftHistoryState): void {
    if (mode === 'none') return;
    if (typeof window === 'undefined' || !window.history) return;
    deps.beginNavigation();
    const sameEntry = routeLocation().pathname === target;
    if (sameEntry && state === undefined) return;
    const history = sessionRouter();
    const url = withRcQuery(target, window.location.search);
    if (mode === 'push' && !sameEntry) history.push(url, { ...state });
    else history.replace(url, { ...state });
  }

  function writeSessionUrl(sessionId: string | undefined, mode: SessionUrlMode): void {
    if (rawState.mainView !== 'chat') return;
    writeUrl(sessionUrl(sessionId), mode, sessionId === undefined ? currentDraftState() : undefined);
  }

  function openSessionAdmin(): void {
    rawState.mainView = 'sessionAdmin';
    writeUrl(SESSION_ADMIN_PATH, 'push');
  }

  function closeSessionAdmin(opts?: { urlMode?: 'push' | 'replace' }): void {
    if (rawState.mainView !== 'sessionAdmin') return;
    rawState.mainView = 'chat';
    writeSessionUrl(rawState.activeSessionId, opts?.urlMode ?? 'push');
  }

  function bindSessionRoute(): Promise<void> {
    if (typeof window === 'undefined' || !window.history) return Promise.resolve();
    if (binding === undefined) {
      const history = sessionRouter();
      try {
        history.replace(history.location);
      } catch {
      }
      listening = true;
      binding = Promise.resolve();
    }
    return binding;
  }

  return {
    writeSessionUrl,
    openDraft,
    leaveToDraft,
    leaveSession,
    watchDraftEntry,
    openSessionAdmin,
    closeSessionAdmin,
    bindSessionRoute,
    sessionRouter,
  };
}
