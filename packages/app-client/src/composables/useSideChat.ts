import { reactive } from 'vue';
import type { AppSession } from '@moonshot-ai/app-core/api';
import { getKimiWebApi } from '../client/deps';
import type { ExtendedState } from '../client/types';
import { useSideChat as createSideChat } from '../client/useSideChat';
import { approvalsStore } from '../stores/approvals';
import { modeStore } from '../stores/mode';
import { sessionsStore } from '../stores/sessions';
import { useConversations } from './useConversations';
import { useChatGate, useModelProvider } from './useModelProvider';
import { useOptimisticPrompts } from './useOptimisticPrompts';
import { useWarningActions } from './useWarningActions';

function createSideChatStateAdapter(): ExtendedState {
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
    get swarmModeBySession() {
      return modeStore().swarmModeBySession;
    },
    set swarmModeBySession(next: Record<string, boolean>) {
      modeStore().swarmModeBySession = next;
    },
  }) as unknown as ExtendedState;
}

function createSharedSideChat() {
  const { auxiliaryConversations } = useConversations();
  const { pushOperationFailure } = useWarningActions();
  const { nextOptimisticMsgId } = useOptimisticPrompts();
  const { mapSendAuthFailure, ensureSideChatReady } = useChatGate();
  return createSideChat(createSideChatStateAdapter(), {
    api: getKimiWebApi(),
    conversations: auxiliaryConversations,
    pushOperationFailure,
    nextOptimisticMsgId,
    resolveThinkingForPrompt: (sessionId, modelId) =>
      useModelProvider().resolveThinkingForPrompt(sessionId, modelId),
    mapSendAuthFailure,
    ensureSideChatReady,
    onSideChatClosed: (sessionId, agentId) => {
      const approvals = approvalsStore();
      for (const approval of approvals.approvalsBySession[sessionId] ?? []) {
        if (approval.agentId === agentId) {
          approvals.removePendingApproval(sessionId, approval.approvalId);
        }
      }
      for (const question of approvals.questionsBySession[sessionId] ?? []) {
        if (question.agentId === agentId) {
          approvals.removePendingQuestion(sessionId, question.questionId);
        }
      }
    },
  });
}

let sharedSideChat: ReturnType<typeof createSharedSideChat> | undefined;

export function useSideChat() {
  sharedSideChat ??= createSharedSideChat();
  return sharedSideChat;
}
