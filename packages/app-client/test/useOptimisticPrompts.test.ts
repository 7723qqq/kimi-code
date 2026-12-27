import { afterEach, describe, expect, it } from 'vitest';

import type { AppMessage } from '@moonshot-ai/app-core/api';
import type { ConversationTurn, UserMessageItem } from '@moonshot-ai/app-core/conversation';
import { setConversationHooks, useConversations } from '../src/composables/useConversations';
import { useOptimisticPrompts } from '../src/composables/useOptimisticPrompts';
import { promptStore } from '../src/stores/prompt';

const AT = '2026-01-01T00:00:00.000Z';
const SID = 's1';

function bubble(promptId: string | undefined, metadata: Record<string, unknown> = {}): AppMessage {
  return {
    id: `opt-${promptId ?? 'none'}`,
    sessionId: SID,
    role: 'user',
    content: [{ type: 'text', text: `text of ${promptId}` }],
    createdAt: AT,
    metadata: promptId === undefined ? metadata : { 'kimiWeb.promptId': promptId, ...metadata },
  } as AppMessage;
}

function opener(promptId: string): UserMessageItem {
  return {
    type: 'user_message',
    item_id: `item-${promptId}`,
    status: 'ended',
    outcome: 'completed',
    created_at: AT,
    placement: 'opener',
    prompt_ids: [promptId],
    origin: { kind: 'user' },
    text: promptId,
    attachments: [],
    skills: [],
  };
}

function agentTurn(promptId: string, status: 'running' | 'ended'): ConversationTurn {
  return {
    turn_id: `turn-${promptId}`,
    ordinal: 0,
    turn_number: 1,
    kind: 'agent',
    status,
    outcome: status === 'ended' ? 'completed' : undefined,
    started_at: AT,
    steps: [],
    items: [opener(promptId)],
  };
}

function showTranscript(turns: ConversationTurn[]): void {
  setConversationHooks({ connection: () => null });
  const { mainConversations } = useConversations();
  mainConversations.activate(SID, 'main');
  mainConversations.handleFrame(SID, 'main', { type: 'turns', turns, has_more: false });
}

function optimisticIds(): (string | undefined)[] {
  return (promptStore().optimisticMessagesBySession[SID] ?? []).map(
    (message) => message.metadata?.['kimiWeb.promptId'] as string | undefined,
  );
}

afterEach(() => {
  useConversations().mainConversations.forget(SID);
  promptStore().clearOptimisticMessages(SID);
  setConversationHooks(null);
});

describe('useOptimisticPrompts', () => {
  it('drops prompts once the transcript echoes them', () => {
    showTranscript([agentTurn('p1', 'ended')]);
    promptStore().setOptimisticMessages(SID, [bubble('p1'), bubble('p2')]);
    const { unechoedOptimisticMessages, pruneEchoedPrompts } = useOptimisticPrompts();

    expect(unechoedOptimisticMessages(SID).map((message) => message.id)).toEqual(['opt-p2']);

    pruneEchoedPrompts(SID);

    expect(optimisticIds()).toEqual(['p2']);
  });

  it('aborts the running turn opener, otherwise the latest pending prompt', () => {
    const { mainPromptIdToAbort } = useOptimisticPrompts();
    showTranscript([agentTurn('p0', 'running')]);
    promptStore().setOptimisticMessages(SID, [bubble('p1')]);

    expect(mainPromptIdToAbort(SID)).toBe('p0');

    showTranscript([agentTurn('p0', 'ended')]);
    promptStore().setOptimisticMessages(SID, [bubble('p1'), bubble('p2')]);

    expect(mainPromptIdToAbort(SID)).toBe('p2');
  });

  it('hands out distinct optimistic message ids across callers', () => {
    const first = useOptimisticPrompts().nextOptimisticMsgId();
    const second = useOptimisticPrompts().nextOptimisticMsgId();

    expect(first).toMatch(/^msg_opt_/);
    expect(second).not.toBe(first);
  });
});

describe('useOptimisticPrompts deferred behavior', () => {
  it('filters queued non-steered prompts and keeps steered ones in the transcript', () => {
    showTranscript([]);
    promptStore().setQueue(SID, [{ promptId: 'p1' } as never]);
    promptStore().setOptimisticMessages(SID, [
      bubble('p1'),
      bubble('p2', { 'kimiWeb.steered': true }),
      bubble('p2', { 'kimiWeb.steered': true }),
    ]);
    try {
      const { pendingTranscriptOptimisticMessages } = useOptimisticPrompts();
      expect(pendingTranscriptOptimisticMessages(SID).map((message) => message.id)).toEqual([
        'opt-p2',
      ]);
    } finally {
      promptStore().clearQueue(SID);
    }
  });

  it('waits for a pending compaction before pruning settled prompts', () => {
    showTranscript([agentTurn('p0', 'ended')]);
    promptStore().setPendingCompaction(SID, { promptId: 'p0' } as never);
    promptStore().setOptimisticMessages(SID, [bubble('p0'), bubble('p9')]);
    try {
      const { pruneSettledOptimisticPrompts } = useOptimisticPrompts();
      pruneSettledOptimisticPrompts(SID);
      expect(optimisticIds()).toEqual(['p0', 'p9']);

      promptStore().setPendingCompaction(SID, undefined);
      pruneSettledOptimisticPrompts(SID);
      expect(optimisticIds()).toEqual(['p0']);
    } finally {
      promptStore().setPendingCompaction(SID, undefined);
    }
  });

  it('keeps an accepted steer while pruning queued prompts', () => {
    showTranscript([]);
    promptStore().setOptimisticMessages(SID, [
      bubble('p1'),
      bubble('p2', { 'kimiWeb.steered': true, 'kimiWeb.steerPhase': 'accepted' }),
    ]);
    useOptimisticPrompts().keepQueuedOptimisticPrompts(SID);
    expect(optimisticIds()).toEqual(['p2']);
  });

  it('does not abort a pending prompt while a compaction is starting', () => {
    showTranscript([agentTurn('p0', 'ended')]);
    promptStore().setOptimisticMessages(SID, [bubble('p1')]);
    promptStore().beginCompactStart(SID);
    try {
      expect(useOptimisticPrompts().mainPromptIdToAbort(SID)).toBeUndefined();
    } finally {
      promptStore().settleCompactStart(SID);
    }
    expect(useOptimisticPrompts().mainPromptIdToAbort(SID)).toBe('p1');
  });
});
