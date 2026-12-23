import { reactive } from 'vue';
import type { AppSession } from '@moonshot-ai/app-core/api';
import type { MainView } from '@moonshot-ai/app-core/lib';
import { createSessionRoute } from '../client/sessionRoute';
import { createSessionSelection } from '../client/sessionSelection';
import type { ExtendedState } from '../client/types';
import { sessionShellStore } from '../stores/sessionShell';
import { sessionsStore } from '../stores/sessions';
import { useConversations } from './useConversations';
import { useMainAgentState } from './useMainAgentState';
import { useMainConversation } from './useMainConversation';
import { useModelProvider } from './useModelProvider';
import { useSessionMutations } from './useSessionMutations';
import type { WorkspaceNavigation } from './useWorkspaceNavigation';

const MAIN_AGENT_ID = 'main';

export interface SessionSelectionHooks {
  onPrefetch?: (sessionId: string) => void;
}

let sessionSelectionHooks: SessionSelectionHooks | null = null;

export function setSessionSelectionHooks(next: SessionSelectionHooks | null): void {
  sessionSelectionHooks = next;
}

function createSessionRouteStateAdapter(): ExtendedState {
  return reactive({
    get activeSessionId() {
      return sessionsStore().activeSessionId;
    },
    set activeSessionId(id: string | undefined) {
      sessionsStore().setActiveSessionId(id);
    },
    get sessions() {
      return sessionsStore().sessions;
    },
    set sessions(next: AppSession[]) {
      sessionsStore().setSessions(next);
    },
    get mainView() {
      return sessionShellStore().mainView;
    },
    set mainView(next: MainView) {
      sessionShellStore().mainView = next;
    },
    get sessionLoading() {
      return sessionShellStore().sessionLoading;
    },
    set sessionLoading(next: boolean) {
      sessionShellStore().sessionLoading = next;
    },
  }) as unknown as ExtendedState;
}

function createSharedSessionSelection() {
  const { appendSession } = sessionsStore();
  const { mainConversations } = useConversations();
  const { hasLoadedMessages, whenMainConversationLoaded } = useMainConversation();
  const { markSessionStatusSettled } = useMainAgentState();
  const { setActiveSessionId } = useSessionMutations();
  return createSessionSelection({
    modelProvider: useModelProvider(),
    hasLoadedMessages,
    whenMainConversationLoaded,
    prefetchMainConversation: (sessionId) => {
      mainConversations.prefetch(sessionId, MAIN_AGENT_ID);
      sessionSelectionHooks?.onPrefetch?.(sessionId);
    },
    markSessionStatusSettled,
    appendSession,
    setActiveSessionId,
    writeSessionUrl: (sessionId, mode) => useSessionRoute().writeSessionUrl(sessionId, mode),
    setMainView: (view) => {
      sessionShellStore().mainView = view;
    },
    setSessionLoading: (loading) => {
      sessionShellStore().sessionLoading = loading;
    },
  });
}

function createSharedSessionRoute() {
  const { selectSession, fetchSessionIntoList, beginNavigation, isCurrentNavigation } =
    useSessionSelection();
  const { setActiveSessionId } = useSessionMutations();
  return createSessionRoute(createSessionRouteStateAdapter(), {
    selectSession,
    fetchSessionIntoList,
    setActiveSessionId,
    beginNavigation,
    isCurrentNavigation,
  });
}

let sharedSelection: ReturnType<typeof createSharedSessionSelection> | undefined;
let sharedRoute: ReturnType<typeof createSharedSessionRoute> | undefined;

export function useSessionSelection() {
  sharedSelection ??= createSharedSessionSelection();
  return sharedSelection;
}

export function useSessionRoute() {
  sharedRoute ??= createSharedSessionRoute();
  return sharedRoute;
}

const sessionNavigation: WorkspaceNavigation = {
  selectSession: (sessionId, opts) => {
    const { selectSession } = useSessionSelection();
    return selectSession(sessionId, opts);
  },
  openDraft: (entry) => {
    const { openDraft } = useSessionRoute();
    openDraft(entry);
  },
  leaveToDraft: () => {
    const { leaveToDraft } = useSessionRoute();
    leaveToDraft();
  },
};

export function useSessionNavigation(): WorkspaceNavigation {
  return sessionNavigation;
}
