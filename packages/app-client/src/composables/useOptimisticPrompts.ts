import type { AppMessage } from '@moonshot-ai/app-core/api';
import { findPromptMessage } from '@moonshot-ai/app-core/conversation';
import { promptStore } from '../stores/prompt';
import { useMainConversation } from './useMainConversation';

let optimisticMsgSeq = 0;

function promptIdOf(message: AppMessage): string | undefined {
  const promptId = message.metadata?.['kimiWeb.promptId'];
  return typeof promptId === 'string' ? promptId : undefined;
}

export function useOptimisticPrompts() {
  const { mainConversationOf, mainTurnsOf, openerPromptId } = useMainConversation();

  function nextOptimisticMsgId(): string {
    optimisticMsgSeq += 1;
    return `msg_opt_${Date.now().toString(36)}_${optimisticMsgSeq}`;
  }

  function unechoedOptimisticMessages(sid: string): AppMessage[] {
    const optimistic = promptStore().optimisticMessagesBySession[sid] ?? [];
    if (optimistic.length === 0) return optimistic;
    const entry = mainConversationOf(sid);
    void entry?.version.value;
    const turns = entry?.view.turns ?? [];
    return optimistic.filter((message) => {
      const promptId = promptIdOf(message);
      return promptId === undefined || findPromptMessage(turns, promptId) === undefined;
    });
  }

  function pruneEchoedPrompts(sid: string): void {
    const unechoed = unechoedOptimisticMessages(sid);
    if (unechoed.length !== (promptStore().optimisticMessagesBySession[sid]?.length ?? 0)) {
      promptStore().setOptimisticMessages(sid, unechoed);
    }
  }

  function mainPromptIdToAbort(sessionId: string): string | undefined {
    const tail = mainTurnsOf(sessionId).at(-1);
    if (tail?.status === 'running') return openerPromptId(tail);
    const pending = unechoedOptimisticMessages(sessionId).at(-1);
    return pending === undefined ? undefined : promptIdOf(pending);
  }

  return {
    promptIdOf,
    nextOptimisticMsgId,
    unechoedOptimisticMessages,
    pruneEchoedPrompts,
    mainPromptIdToAbort,
  };
}
