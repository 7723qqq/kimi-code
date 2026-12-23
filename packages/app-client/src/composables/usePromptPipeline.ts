import { reactive } from 'vue';
import { findPromptMessage } from '@moonshot-ai/app-core/conversation';
import type { ExtendedState } from '../client/types';
import { usePromptPipeline as createPromptPipeline } from '../client/usePromptPipeline';
import { sessionsStore } from '../stores/sessions';
import { useMainConversation } from './useMainConversation';
import { useChatGate, useModelProvider } from './useModelProvider';
import { useOptimisticPrompts } from './useOptimisticPrompts';
import { useSessionActivity } from './useSessionActivity';
import { useSessionProfile } from './useSessionProfile';
import { useSessionRoute, useSessionSelection } from './useSessionSelection';
import { useSideChat } from './useSideChat';

function createSharedPromptPipeline() {
  const { upsertSessionSorted } = sessionsStore();
  const {
    mainConversationOf,
    mainTurnRunning,
    isMainCompactingOrStarting,
    mainWaitForWaiting,
  } = useMainConversation();
  const { nextOptimisticMsgId, unechoedOptimisticMessages, mainPromptIdToAbort } =
    useOptimisticPrompts();
  const { activity } = useSessionActivity();
  const { persistSessionProfile, whenSessionProfileSettled } = useSessionProfile();
  const { mapSendAuthFailure } = useChatGate();
  const { selectSession } = useSessionSelection();
  const { watchDraftEntry } = useSessionRoute();
  return createPromptPipeline(reactive({}) as ExtendedState, {
    sideChat: useSideChat(),
    modelProvider: useModelProvider(),
    activity,
    nextOptimisticMsgId,
    persistSessionProfile,
    whenSessionProfileSettled,
    mapSendAuthFailure,
    isMainTurnRunning: mainTurnRunning,
    hasUnechoedPrompt: (sessionId) => unechoedOptimisticMessages(sessionId).length > 0,
    transcriptHasPrompt: (sessionId, promptId) => {
      const entry = mainConversationOf(sessionId);
      return entry !== undefined && findPromptMessage(entry.view.turns, promptId) !== undefined;
    },
    isCompacting: isMainCompactingOrStarting,
    isMainWaitForWaiting: mainWaitForWaiting,
    promptIdToAbort: mainPromptIdToAbort,
    selectSession,
    upsertSessionSorted,
    watchDraftEntry,
  });
}

let sharedPipeline: ReturnType<typeof createSharedPromptPipeline> | undefined;

export function usePromptPipeline() {
  sharedPipeline ??= createSharedPromptPipeline();
  return sharedPipeline;
}
