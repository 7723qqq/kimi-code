import { ref } from 'vue';
import { defineStore } from 'pinia';

import { isDaemonApiError, type GitStatusEntry, type ReadRequestOptions, type SessionContextSummary } from '@moonshot-ai/app-core/api';
import { workspaceFolders, type WorkspaceFolder } from '@moonshot-ai/app-core/client';
import { isWorktreeSession } from '@moonshot-ai/app-core/lib';
import { getKimiWebApi } from '../client/deps';
import { sessionsStore } from './sessions';
import { workspacesStore } from './workspaces';
import { clientPinia } from './pinia';

const FS_GIT_UNAVAILABLE_CODE = 40908;
const FS_DIRECTORY_NOT_FOUND_CODE = 40427;

export type SessionFolderGitState =
  | { status: 'loading' }
  | { status: 'ready'; value: GitStatusEntry }
  | { status: 'non-git' }
  | { status: 'missing' }
  | { status: 'error'; output?: string };

export interface SessionFolderInfoRow extends WorkspaceFolder {
  state: SessionFolderGitState;
  statusLoading?: boolean;
  pullRequestLoading?: boolean;
}

export interface SessionInfoRefreshError {
  output: string;
}

export type SessionContextInfoState =
  | { status: 'loading'; value?: SessionContextSummary }
  | { status: 'ready'; value: SessionContextSummary }
  | { status: 'error'; message: string; value?: SessionContextSummary };

export const useSessionInfoStore = defineStore('kimi.sessionInfo', () => {
  const observedBySession = ref<Record<string, readonly WorkspaceFolder[]>>({});
  const foldersBySession = ref<Record<string, readonly WorkspaceFolder[]>>({});
  const stateBySession = ref<Record<string, Record<string, SessionFolderGitState>>>({});
  const pullRequestLoadingBySession = ref<Record<string, Record<string, boolean>>>({});
  const refreshingBySession = ref<Record<string, boolean>>({});
  const statusLoadingBySession = ref<Record<string, boolean>>({});
  const statusRequestBySession = new Map<string, symbol>();
  const refreshErrorBySession = ref<Record<string, SessionInfoRefreshError>>({});
  const observedContextBySession = ref<Record<string, number>>({});
  const contextBySession = ref<Record<string, SessionContextInfoState>>({});
  const generationBySession = new Map<string, number>();
  const folderInFlightBySession = new Map<string, Promise<void>>();
  const folderQueuedRefreshBySession = new Map<string, Promise<void>>();
  const contextGenerationBySession = new Map<string, number>();
  const contextInFlightBySession = new Map<string, Promise<void>>();
  const contextQueuedRefreshBySession = new Map<string, Promise<void>>();

  function foldersForSession(sessionId: string): WorkspaceFolder[] {
    const session = sessionsStore().sessions.find((item) => item.id === sessionId);
    if (!session) return [];
    const { root, roots } = workspacesStore().sessionPanelRoots(session);
    return workspaceFolders({ root, additionalDirs: roots.slice(1) });
  }

  function rows(sessionId: string): SessionFolderInfoRow[] {
    const folders = observedBySession.value[sessionId] ?? foldersBySession.value[sessionId];
    if (!folders) return [];
    return folders.map((folder) => ({
      ...folder,
      state: stateBySession.value[sessionId]?.[folder.path] ?? { status: 'loading' },
      statusLoading: statusLoadingBySession.value[sessionId] === true,
      pullRequestLoading: pullRequestLoadingBySession.value[sessionId]?.[folder.path] === true,
    }));
  }

  function refreshing(sessionId: string): boolean {
    return refreshingBySession.value[sessionId] === true;
  }

  function refreshError(sessionId: string): SessionInfoRefreshError | null {
    return refreshErrorBySession.value[sessionId] ?? null;
  }

  function setRefreshing(sessionId: string, value: boolean): void {
    if (value) refreshingBySession.value[sessionId] = true;
    else delete refreshingBySession.value[sessionId];
  }

  function beginStatusRequest(sessionId: string): symbol {
    const request = Symbol('status');
    statusRequestBySession.set(sessionId, request);
    statusLoadingBySession.value[sessionId] = true;
    return request;
  }

  function endStatusRequest(sessionId: string, request: symbol): void {
    if (statusRequestBySession.get(sessionId) !== request) return;
    statusRequestBySession.delete(sessionId);
    delete statusLoadingBySession.value[sessionId];
  }

  function setPullRequestLoading(sessionId: string, paths: readonly string[], loading: boolean): void {
    const next = { ...pullRequestLoadingBySession.value[sessionId] };
    for (const path of paths) {
      if (loading) next[path] = true;
      else delete next[path];
    }
    pullRequestLoadingBySession.value[sessionId] = next;
  }

  function setRefreshError(sessionId: string, output: string | null): void {
    if (output === null) delete refreshErrorBySession.value[sessionId];
    else refreshErrorBySession.value[sessionId] = { output };
  }

  function folderSignature(folders: readonly WorkspaceFolder[]): string {
    return JSON.stringify(folders.map((folder) => [folder.path, folder.primary]));
  }

  function observedFolders(sessionId: string): readonly WorkspaceFolder[] | undefined {
    return observedBySession.value[sessionId];
  }

  function observedFolderSessionIds(): string[] {
    return Object.keys(observedBySession.value);
  }

  function setFolderState(sessionId: string, path: string, state: SessionFolderGitState): void {
    stateBySession.value[sessionId] = { ...stateBySession.value[sessionId], [path]: state };
  }

  function setObservedFolders(sessionId: string, folders: readonly WorkspaceFolder[]): void {
    const nextFolders = folders.map((folder) => ({ ...folder }));
    const nextSignature = folderSignature(nextFolders);
    const previousFolders = foldersBySession.value[sessionId];
    observedBySession.value[sessionId] = nextFolders;
    foldersBySession.value[sessionId] = nextFolders;
    if (previousFolders === undefined || folderSignature(previousFolders) !== nextSignature) {
      stateBySession.value[sessionId] = {};
      pullRequestLoadingBySession.value[sessionId] = {};
      setRefreshError(sessionId, null);
    }
    const pendingPullRequests: string[] = [];
    for (const folder of nextFolders) {
      if (stateBySession.value[sessionId]?.[folder.path] === undefined) {
        setFolderState(sessionId, folder.path, { status: 'loading' });
        pendingPullRequests.push(folder.path);
      }
    }
    setPullRequestLoading(sessionId, pendingPullRequests, true);
  }

  function folderState(sessionId: string, path: string): SessionFolderGitState | undefined {
    return stateBySession.value[sessionId]?.[path];
  }

  function setFolderLoadError(sessionId: string, path: string, error: { code?: number; output: string }): boolean {
    if (error.code === FS_GIT_UNAVAILABLE_CODE) {
      setFolderState(sessionId, path, { status: 'non-git' });
      return false;
    }
    if (error.code === FS_DIRECTORY_NOT_FOUND_CODE) {
      setFolderState(sessionId, path, { status: 'missing' });
      return false;
    }
    if (stateBySession.value[sessionId]?.[path]?.status === 'ready') return true;
    setFolderState(sessionId, path, { status: 'error', output: error.output });
    return false;
  }

  function nextFolderGeneration(sessionId: string): number {
    const generation = (generationBySession.get(sessionId) ?? 0) + 1;
    generationBySession.set(sessionId, generation);
    return generation;
  }

  function isFolderGenerationCurrent(sessionId: string, generation: number): boolean {
    return generationBySession.get(sessionId) === generation;
  }

  function isFolderLoadCurrent(sessionId: string, generation: number, path: string, options?: ReadRequestOptions): boolean {
    return generationBySession.get(sessionId) === generation &&
      observedBySession.value[sessionId]?.some((folder) => folder.path === path) === true &&
      options?.signal?.aborted !== true;
  }

  function syncWorktreeMissing(sessionId: string, folders: readonly WorkspaceFolder[]): void {
    const primary = folders.find((folder) => folder.primary);
    if (primary === undefined) return;
    const session = sessionsStore().sessions.find((item) => item.id === sessionId);
    if (session === undefined || !isWorktreeSession(session) || session.cwd !== primary.path) return;
    const status = folderState(sessionId, primary.path)?.status;
    const missing = status === 'missing';
    if (status !== 'missing' && status !== 'ready' && status !== 'non-git') return;
    if ((session.worktree?.missing === true) === missing) return;
    sessionsStore().updateSession(sessionId, (current) =>
      current.worktree === undefined ? current : { ...current, worktree: { ...current.worktree, missing } },
    );
  }

  function load(sessionId: string, generation: number, options?: ReadRequestOptions): Promise<void> {
    const folders = observedBySession.value[sessionId] ?? [];
    setRefreshing(sessionId, true);
    const promise = (async () => {
      if (folders.length === 0) return;
      const api = getKimiWebApi();
      const roots = folders.map(folder => folder.path);
      try {
        const request = beginStatusRequest(sessionId);
        const batch = await api
          .getGitStatusBatch(sessionId, { roots, includePullRequest: false }, options)
          .finally(() =>{  endStatusRequest(sessionId, request); });
        let staleOutput: string | null = null;
        for (const folder of folders) {
          if (!isFolderLoadCurrent(sessionId, generation, folder.path, options)) return;
          const value = batch.results[folder.path];
          if (value !== undefined) {
            const previous = folderState(sessionId, folder.path);
            const { pullRequestStatus: _status, pullRequestError: _error, ...status } = value;
            const next: GitStatusEntry = previous?.status === 'ready'
              ? { ...status, pullRequest: previous.value.pullRequest }
              : status;
            if (previous?.status === 'ready') {
              if (previous.value.pullRequestStatus !== undefined) next.pullRequestStatus = previous.value.pullRequestStatus;
              if (previous.value.pullRequestError !== undefined) next.pullRequestError = previous.value.pullRequestError;
            }
            setFolderState(sessionId, folder.path, { status: 'ready', value: next });
          } else {
            const rootError = batch.errors[folder.path];
            const kept = setFolderLoadError(sessionId, folder.path, {
              code: rootError?.code,
              output: rootError?.msg ?? '',
            });
            if (kept) staleOutput = rootError?.msg ?? '';
          }
        }
        setRefreshError(sessionId, staleOutput);
        syncWorktreeMissing(sessionId, folders);
        const prRoots = roots.filter(root => batch.results[root] !== undefined);
        setPullRequestLoading(sessionId, roots.filter((root) => !prRoots.includes(root)), false);
        if (prRoots.length === 0) return;
        let pullRequests;
        try {
          pullRequests = await api.getPullRequestBatch(sessionId, { roots: prRoots }, options);
        } catch {
          if (isFolderGenerationCurrent(sessionId, generation)) setPullRequestLoading(sessionId, prRoots, false);
          return;
        }
        for (const root of prRoots) {
          const current = folderState(sessionId, root);
          if (isFolderLoadCurrent(sessionId, generation, root, options) && current?.status === 'ready' && Object.hasOwn(pullRequests.results, root)) {
            setFolderState(sessionId, root, {
              status: 'ready',
              value: { ...current.value, pullRequest: pullRequests.results[root] ?? null },
            });
          }
        }
        if (isFolderGenerationCurrent(sessionId, generation)) setPullRequestLoading(sessionId, prRoots, false);
      } catch (error) {
        if (error instanceof Error && error.name === 'AbortError') return;
        const output = error instanceof Error ? error.message : String(error);
        const code = isDaemonApiError(error) ? error.code : undefined;
        let stale = false;
        for (const folder of folders) {
          if (!isFolderLoadCurrent(sessionId, generation, folder.path, options)) return;
          if (setFolderLoadError(sessionId, folder.path, { code, output })) stale = true;
        }
        setRefreshError(sessionId, stale ? output : null);
        setPullRequestLoading(sessionId, roots, false);
        syncWorktreeMissing(sessionId, folders);
      }
    })().finally(() => {
      if (folderInFlightBySession.get(sessionId) === promise) {
        folderInFlightBySession.delete(sessionId);
        setRefreshing(sessionId, false);
      }
    });
    folderInFlightBySession.set(sessionId, promise);
    return promise;
  }

  function observe(sessionId: string, folders: readonly WorkspaceFolder[]): Promise<void> {
    if (folders.length === 0) {
      unobserve(sessionId);
      return Promise.resolve();
    }
    for (const observedId of Object.keys(observedBySession.value)) {
      if (observedId !== sessionId) unobserve(observedId);
    }
    const nextSignature = folderSignature(folders);
    if (observedBySession.value[sessionId] !== undefined && folderSignature(observedBySession.value[sessionId]) === nextSignature) {
      return folderInFlightBySession.get(sessionId) ?? Promise.resolve();
    }
    setObservedFolders(sessionId, folders);
    return load(sessionId, nextFolderGeneration(sessionId));
  }

  async function refresh(sessionId: string, options?: ReadRequestOptions): Promise<void> {
    const tasks: Promise<void>[] = [];
    if (observedContextBySession.value[sessionId]) {
      tasks.push(refreshContext(sessionId, options));
    }
    const observed = observedBySession.value[sessionId];
    if (!observed) {
      if (tasks.length > 0) await Promise.all(tasks);
      return;
    }
    const queued = folderQueuedRefreshBySession.get(sessionId);
    if (queued) {
      tasks.push(queued);
      await Promise.all(tasks);
      return;
    }
    const existing = folderInFlightBySession.get(sessionId);
    if (existing) {
      const pending = existing.finally(() => {
        folderQueuedRefreshBySession.delete(sessionId);
        if (!observedBySession.value[sessionId]) return;
        return load(sessionId, nextFolderGeneration(sessionId), options);
      });
      folderQueuedRefreshBySession.set(sessionId, pending);
      tasks.push(pending);
      await Promise.all(tasks);
      return;
    }
    tasks.push(load(sessionId, nextFolderGeneration(sessionId), options));
    await Promise.all(tasks);
  }

  function contextState(sessionId: string): SessionContextInfoState | undefined {
    return contextBySession.value[sessionId];
  }

  function existingContextValue(sessionId: string): SessionContextSummary | undefined {
    return contextBySession.value[sessionId]?.value;
  }

  function isObservingContext(sessionId: string): boolean {
    return (observedContextBySession.value[sessionId] ?? 0) > 0;
  }

  function observedContextSessionIds(): string[] {
    return Object.keys(observedContextBySession.value);
  }

  function markContextObserved(sessionId: string): void {
    observedContextBySession.value[sessionId] = 1;
    const previous = existingContextValue(sessionId);
    contextBySession.value[sessionId] = previous !== undefined
      ? { status: 'loading', value: previous }
      : { status: 'loading' };
  }

  function markContextLoading(sessionId: string): void {
    const previous = existingContextValue(sessionId);
    if (previous !== undefined) {
      contextBySession.value[sessionId] = { status: 'loading', value: previous };
    }
  }

  function setContextState(sessionId: string, state: SessionContextInfoState): void {
    contextBySession.value[sessionId] = state;
  }

  function nextContextGeneration(sessionId: string): number {
    const generation = (contextGenerationBySession.get(sessionId) ?? 0) + 1;
    contextGenerationBySession.set(sessionId, generation);
    return generation;
  }

  function isContextLoadCurrent(sessionId: string, generation: number, options?: ReadRequestOptions): boolean {
    return contextGenerationBySession.get(sessionId) === generation &&
      isObservingContext(sessionId) &&
      options?.signal?.aborted !== true;
  }

  function isContextCurrent(sessionId: string, generation: number, options?: ReadRequestOptions): boolean {
    return isContextLoadCurrent(sessionId, generation, options);
  }

  function loadContext(sessionId: string, generation: number, options?: ReadRequestOptions): Promise<void> {
    const promise = (async () => {
      if (!sessionId) return;
      let getSummary: KimiContextSummaryGetter | undefined;
      try {
        const api = getKimiWebApi() as { getSessionContextSummary?: KimiContextSummaryGetter };
        if (typeof api.getSessionContextSummary === 'function') {
          getSummary = api.getSessionContextSummary.bind(api);
        }
      } catch {
        return;
      }
      if (!getSummary) return;
      try {
        const value = await getSummary(sessionId, undefined, {
          ...options,
          background: options?.background ?? true,
        });
        if (!isContextCurrent(sessionId, generation, options)) return;
        contextBySession.value[sessionId] = { status: 'ready', value };
      } catch (error) {
        if (error instanceof Error && error.name === 'AbortError') return;
        if (!isContextCurrent(sessionId, generation, options)) return;
        contextBySession.value[sessionId] = {
          status: 'error',
          message: error instanceof Error ? error.message : String(error),
          value: existingContextValue(sessionId),
        };
      }
    })().finally(() => {
      if (contextInFlightBySession.get(sessionId) === promise) contextInFlightBySession.delete(sessionId);
    });
    contextInFlightBySession.set(sessionId, promise);
    return promise;
  }

  function observeContext(sessionId: string, options?: ReadRequestOptions): Promise<void> {
    if (!sessionId) return Promise.resolve();
    for (const observedId of Object.keys(observedContextBySession.value)) {
      if (observedId !== sessionId) releaseContext(observedId);
    }
    const observers = observedContextBySession.value[sessionId] ?? 0;
    if (observers > 0) {
      observedContextBySession.value[sessionId] = observers + 1;
      return contextInFlightBySession.get(sessionId) ?? Promise.resolve();
    }
    markContextObserved(sessionId);
    return loadContext(sessionId, nextContextGeneration(sessionId), options);
  }

  function refreshContext(sessionId: string, options?: ReadRequestOptions): Promise<void> {
    if (!observedContextBySession.value[sessionId]) return Promise.resolve();
    const queued = contextQueuedRefreshBySession.get(sessionId);
    if (queued) return queued;
    const existing = contextInFlightBySession.get(sessionId);
    if (!existing) return reloadContext(sessionId, options);
    const reloadQueued = (): Promise<void> => {
      if (contextQueuedRefreshBySession.get(sessionId) !== pending) return Promise.resolve();
      contextQueuedRefreshBySession.delete(sessionId);
      return reloadContext(sessionId, options);
    };
    const pending = existing.then(reloadQueued, reloadQueued);
    contextQueuedRefreshBySession.set(sessionId, pending);
    return pending;
  }

  function reloadContext(sessionId: string, options?: ReadRequestOptions): Promise<void> {
    if (!observedContextBySession.value[sessionId]) return Promise.resolve();
    markContextLoading(sessionId);
    return loadContext(sessionId, nextContextGeneration(sessionId), options);
  }

  function unobserveContext(sessionId: string): void {
    const observers = observedContextBySession.value[sessionId] ?? 0;
    if (observers > 1) {
      observedContextBySession.value[sessionId] = observers - 1;
    } else if (observers === 1) {
      releaseContext(sessionId);
    }
  }

  function releaseContext(sessionId: string): void {
    delete observedContextBySession.value[sessionId];
    contextQueuedRefreshBySession.delete(sessionId);
    nextContextGeneration(sessionId);
    contextInFlightBySession.delete(sessionId);
  }

  function unobserve(sessionId: string): void {
    delete observedBySession.value[sessionId];
    nextFolderGeneration(sessionId);
    folderInFlightBySession.delete(sessionId);
    delete refreshingBySession.value[sessionId];
    statusRequestBySession.delete(sessionId);
    delete statusLoadingBySession.value[sessionId];
  }

  function $resetSession(sessionId: string): void {
    unobserve(sessionId);
    releaseContext(sessionId);
    folderQueuedRefreshBySession.delete(sessionId);
    delete foldersBySession.value[sessionId];
    delete stateBySession.value[sessionId];
    delete pullRequestLoadingBySession.value[sessionId];
    delete refreshErrorBySession.value[sessionId];
    delete contextBySession.value[sessionId];
  }

  function discard(sessionId: string): void {
    $resetSession(sessionId);
  }

  return {
    folderInFlightBySession,
    folderQueuedRefreshBySession,
    contextInFlightBySession,
    contextQueuedRefreshBySession,
    foldersForSession,
    rows,
    refreshing,
    refreshError,
    setRefreshing,
    beginStatusRequest,
    endStatusRequest,
    setPullRequestLoading,
    setRefreshError,
    contextState,
    existingContextValue,
    observedFolders,
    observedFolderSessionIds,
    setObservedFolders,
    folderState,
    setFolderState,
    setFolderLoadError,
    nextFolderGeneration,
    isFolderGenerationCurrent,
    isFolderLoadCurrent,
    isObservingContext,
    observedContextSessionIds,
    markContextObserved,
    markContextLoading,
    setContextState,
    nextContextGeneration,
    isContextLoadCurrent,
    observe,
    observeContext,
    refresh,
    refreshContext,
    unobserve,
    unobserveContext,
    discard,
    $resetSession,
  };
});

type KimiContextSummaryGetter = (
  sessionId: string,
  agentId?: string,
  options?: ReadRequestOptions,
) => Promise<SessionContextSummary>;

export function sessionInfoStore() {
  return useSessionInfoStore(clientPinia);
}
