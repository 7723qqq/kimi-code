import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import type { AppMessage } from '@moonshot-ai/app-core/api';
import type { ConversationTurn } from '@moonshot-ai/app-core/conversation';
import { resetKimiClientDeps, setKimiClientDeps } from '../src/client/deps';
import { setConversationHooks, useConversations } from '../src/composables/useConversations';
import { useMainTranscript } from '../src/composables/useMainTranscript';
import { useOptimisticPrompts } from '../src/composables/useOptimisticPrompts';
import { usePromptPipeline } from '../src/composables/usePromptPipeline';
import { promptStore } from '../src/stores/prompt';
import { sessionsStore } from '../src/stores/sessions';
import { createFakeKimiWebApi } from '../src/testing/fakeKimiWebApi';

const AT = '2026-01-01T00:00:00.000Z';
const SID = 's1';

function bubble(id: string, promptId: string): AppMessage {
  return {
    id,
    sessionId: SID,
    role: 'user',
    content: [{ type: 'text', text: id }],
    createdAt: AT,
    metadata: { 'kimiWeb.promptId': promptId },
  } as AppMessage;
}

function endedTurn(promptId: string): ConversationTurn {
  return {
    turn_id: `turn-${promptId}`,
    ordinal: 0,
    turn_number: 1,
    kind: 'agent',
    status: 'ended',
    outcome: 'completed',
    started_at: AT,
    steps: [],
    items: [
      {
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
      },
    ],
  };
}

beforeEach(() => {
  setKimiClientDeps({ api: () => createFakeKimiWebApi({}), t: (key) => key });
});

afterEach(() => {
  useConversations().mainConversations.forget(SID);
  promptStore().clearOptimisticMessages(SID);
  promptStore().clearQueue(SID);
  promptStore().clearWithdrawn(SID);
  promptStore().setQueuedEntries(SID, []);
  promptStore().releaseHeldFirstPrompt(SID);
  sessionsStore().setActiveSessionId(undefined);
  setConversationHooks(null);
  resetKimiClientDeps();
});

describe('useMainTranscript', () => {
  it('keeps an outgoing message visible once across acknowledgement, queue frames and echo', () => {
    setConversationHooks({ connection: () => null });
    sessionsStore().setActiveSessionId(SID);
    const { mainConversations } = useConversations();
    mainConversations.activate(SID, 'main');
    mainConversations.handleFrame(SID, 'main', { type: 'turns', turns: [], has_more: false });
    const store = promptStore();
    const { queued, turns } = useMainTranscript();
    const outgoing = bubble('same text', 'p1');
    store.addOptimisticMessage(SID, outgoing);
    store.patchOptimisticMessage(SID, outgoing.id, { 'kimiWeb.queued': true });
    expect(queued.value.map((q) => [q.id, q.source])).toEqual([['p1', 'sending']]);
    expect(turns.value).toEqual([]);
    store.enqueueForSession(SID, { text: 'same text', attachments: [], skills: [] });
    store.setQueue(SID, [{
      promptId: 'p1', content: outgoing.content, createdAt: AT,
      clientMetadata: { edit_text: '/review same text', display_text: 'display', kimi_code_composer: { version: 1 } },
    }]);
    expect(queued.value.map((q) => q.source)).toEqual(['server', 'local']);
    expect(queued.value[0]).toMatchObject({ id: 'p1', text: 'display', editText: '/review same text', snapshot: { version: 1 } });
    store.setQueue(SID, []);
    expect(queued.value.map((q) => q.source)).toEqual(['local']);
    expect(turns.value.map((turn) => turn.text)).toEqual(['same text']);
    mainConversations.handleFrame(SID, 'main', { type: 'turns', turns: [endedTurn('p1')], has_more: false });
    store.setQueue(SID, [{ promptId: 'p1', content: outgoing.content, createdAt: AT }]);
    expect(queued.value.map((q) => q.source)).toEqual(['local']);
    sessionsStore().setActiveSessionId('other');
    expect(queued.value).toEqual([]);
  });

  it('restores server-only rows and moves a steered row to the transcript without a duplicate', () => {
    setConversationHooks({ connection: () => null });
    sessionsStore().setActiveSessionId(SID);
    const { mainConversations } = useConversations();
    mainConversations.activate(SID, 'main');
    mainConversations.handleFrame(SID, 'main', { type: 'turns', turns: [], has_more: false });
    const { queued, turns } = useMainTranscript();
    const store = promptStore();
    store.setQueue(SID, [
      { promptId: 'p2', content: [], createdAt: AT, skills: [{ name: 'review' }] },
      { promptId: 'p1', content: [{ type: 'image', source: { kind: 'url', url: 'https://example.test/a.png' } }], createdAt: AT },
    ]);
    expect(queued.value.map((q) => [q.id, q.text, q.attachmentCount])).toEqual([
      ['p2', '/review', 0], ['p1', '', 1],
    ]);
    const steer = bubble('insert', 'p2');
    store.addOptimisticMessage(SID, steer);
    store.patchOptimisticMessage(SID, steer.id, { 'kimiWeb.steered': true, 'kimiWeb.steerPhase': 'sending' });
    expect(queued.value.map((q) => q.id)).toEqual(['p1']);
    expect(turns.value[0]).toMatchObject({ text: 'insert', steerPhase: 'sending' });
    store.removeOptimisticMessage(SID, steer.id);
    expect(queued.value.map((q) => q.id)).toEqual(['p2', 'p1']);
  });

  it('keeps an insertion visible when the queue empties and the agent goes idle before the reply', async () => {
    setConversationHooks({ connection: () => null });
    sessionsStore().setActiveSessionId(SID);
    const { mainConversations } = useConversations();
    mainConversations.activate(SID, 'main');
    mainConversations.handleFrame(SID, 'main', { type: 'turns', turns: [], has_more: false });
    const reply = Promise.withResolvers<{ steered: boolean; promptIds: string[] }>();
    setKimiClientDeps({ api: () => createFakeKimiWebApi({ steerPrompts: () => reply.promise }), t: (key) => key });
    const store = promptStore();
    store.setQueue(SID, [{ promptId: 'q1', content: bubble('mine', 'q1').content, createdAt: AT }]);
    const inserting = usePromptPipeline().steerQueued('q1');
    store.setQueue(SID, []);
    useOptimisticPrompts().pruneSettledOptimisticPrompts(SID);
    expect(useMainTranscript().turns.value.map((turn) => turn.steerPhase)).toEqual(['sending']);
    reply.resolve({ steered: true, promptIds: ['q1'] });
    expect(await inserting).toBe('ok');
    expect(useMainTranscript().turns.value.map((turn) => turn.steerPhase)).toEqual(['accepted']);
    mainConversations.handleFrame(SID, 'main', { type: 'turns', turns: [endedTurn('q1')], has_more: false });
    expect(useMainTranscript().turns.value.map((turn) => turn.text)).toEqual(['q1']);
  });

  it('keeps distinct stable ids for identical legacy entries across moves and removal', async () => {
    sessionsStore().setActiveSessionId(SID);
    const store = promptStore();
    const pipeline = usePromptPipeline();
    const { queued } = useMainTranscript();
    store.setQueuedEntries(SID, [
      { text: 'same', attachments: [], skills: [], editText: 'first' },
      { text: 'same', attachments: [], skills: [], editText: 'second' },
    ]);
    const [first, second] = queued.value;
    expect(queued.value).toHaveLength(2);
    expect(first.id).not.toBe(second.id);
    await pipeline.reorderQueue(second.id, first.id);
    expect(queued.value.map((q) => q.id)).toEqual([second.id, first.id]);
    expect(await pipeline.unqueue(second.id)).toBe(true);
    expect(queued.value.map((q) => q.editText)).toEqual(['first']);
  });

  it('retains the server projection when a restored entry waits behind a local queue', () => {
    sessionsStore().setActiveSessionId(SID);
    const { queued } = useMainTranscript();
    const content: AppMessage['content'] = [{ type: 'image', source: { kind: 'url', url: 'https://example.test/a.png' } }];
    const clientMetadata = { display_text: 'preview', edit_text: '/review', kimi_code_composer: { version: 1 } };
    promptStore().setQueuedEntries(SID, [{
      id: 'restored', text: '', attachments: [], skills: [{ name: 'review' }], replay: { content, clientMetadata },
    }]);
    expect(queued.value).toMatchObject([{
      id: 'restored', source: 'local', text: 'preview', attachmentCount: 1,
      editText: '/review', snapshot: { version: 1 },
    }]);
  });

  it('shows nothing until the open session has a loaded conversation', () => {
    const { turns } = useMainTranscript();
    expect(turns.value).toEqual([]);

    sessionsStore().setActiveSessionId(SID);
    expect(turns.value).toEqual([]);
  });

  it('appends the held first prompt and unechoed prompts after the projected transcript', () => {
    setConversationHooks({ connection: () => null });
    sessionsStore().setActiveSessionId(SID);
    const { mainConversations } = useConversations();
    mainConversations.activate(SID, 'main');
    mainConversations.handleFrame(SID, 'main', {
      type: 'turns',
      turns: [endedTurn('p1')],
      has_more: false,
    });
    promptStore().holdFirstPrompt(SID, bubble('held', 'p0'));
    promptStore().setOptimisticMessages(SID, [bubble('echoed', 'p1'), bubble('pending', 'p2')]);
    const { turns } = useMainTranscript();

    const ids = turns.value.map((turn) => turn.id);
    const pending = turns.value.slice(-2);

    expect(ids).not.toContain('echoed');
    expect(pending.map((turn) => [turn.id, turn.role])).toEqual([
      ['held', 'user'],
      ['pending', 'user'],
    ]);
    expect(pending[1].no).toBe(pending[0].no + 1);
    expect(useMainTranscript().turns).toBe(turns);
  });
});
