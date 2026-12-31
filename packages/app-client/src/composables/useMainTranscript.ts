import { computed } from 'vue';
import { pendingPromptTurn } from '@moonshot-ai/app-core/client';
import type { AppMessage } from '@moonshot-ai/app-core/api';
import type { ChatTurn, QueuedPromptView } from '@moonshot-ai/app-core/client/types';
import { findPromptTurn, type ModelContextSnapshot } from '@moonshot-ai/app-core/conversation';
import { promptAttachmentToTurnAttachment } from '../client/attachmentsToContent';
import { getKimiWebApi } from '../client/deps';
import { modeStore } from '../stores/mode';
import { localQueueId, promptStore } from '../stores/prompt';
import { sessionsStore } from '../stores/sessions';
import { useConversations } from './useConversations';
import { useDebugContextOverlay } from './useDebugContextOverlay';
import { useMainConversation } from './useMainConversation';
import { useOptimisticPrompts } from './useOptimisticPrompts';

function createMainTranscript() {
  const { mainConversationProjector } = useConversations();
  const { activeMainConversation } = useMainConversation();
  const { pendingTranscriptOptimisticMessages, promptIdOf, unechoedOptimisticMessages } = useOptimisticPrompts();
  const { showDebugContext } = useDebugContextOverlay();

  const getFileUrl = (fileId: string): string => getKimiWebApi().getFileUrl(fileId);
  const getSessionMediaUrl = (sessionId: string, fileId: string): string =>
    getKimiWebApi().getSessionMediaUrl(sessionId, fileId);

  const turns = computed<ChatTurn[]>(() => {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return [];
    const conversation = activeMainConversation();
    if (conversation === null) return [];
    const options = {
      sessionId: sid,
      getFileUrl,
      getSessionMediaUrl,
      swarmMode: modeStore().swarmModeBySession[sid] ?? false,
      debugContext: showDebugContext.value,
    };
    const base = mainConversationProjector(conversation.view.turns, options);
    const held = promptStore().heldFirstPromptBySession[sid];
    const unechoed = pendingTranscriptOptimisticMessages(sid);
    const uncovered = held === undefined ? unechoed : [held, ...unechoed];
    if (uncovered.length === 0) return base;
    const startNo = base.filter((turn) => turn.role !== 'compaction').length + 1;
    return [
      ...base,
      ...uncovered.map((msg, index) => pendingPromptTurn(msg, startNo + index, options)),
    ];
  });

  const activeModelContext = computed<ModelContextSnapshot | undefined>(() =>
    showDebugContext.value ? activeMainConversation()?.view.modelContext : undefined,
  );

  const queued = computed<QueuedPromptView[]>(() => {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return [];
    const store = promptStore();
    const result: QueuedPromptView[] = [];
    const seen = new Set<string>();
    const pending = new Map<string, AppMessage>();
    for (const message of unechoedOptimisticMessages(sid)) {
      const id = promptIdOf(message);
      if (id !== undefined) pending.set(id, message);
    }
    const append = (
      id: string,
      source: 'server' | 'sending' | 'local',
      message: AppMessage,
      metadata?: Record<string, unknown>,
      skills?: readonly { name: string; args?: string }[],
    ) => {
      if (seen.has(id) || pending.get(id)?.metadata?.['kimiWeb.steered'] === true) return;
      seen.add(id);
      const turn = pendingPromptTurn(message, 0, { sessionId: sid, getFileUrl, getSessionMediaUrl });
      const edit = metadata?.['edit_text'];
      const display = metadata?.['display_text'];
      const text = typeof display === 'string' && display ? display : turn.text;
      const commands = skills ?? turn.skillActivations;
      result.push({
        id,
        source,
        text: text || (commands?.map((s) => `/${s.name} ${s.args ?? ''}`.trim()).join('\n') ?? ''),
        editText: typeof edit === 'string' ? edit : undefined,
        snapshot: metadata?.['kimi_code_composer'] ?? pending.get(id)?.metadata?.['kimiWeb.composerSnapshot'],
        attachments: turn.attachments,
        attachmentCount: turn.attachments?.length ?? 0,
      });
    };
    const server = store.queueBySession[sid] ?? [];
    if (server.length > 0) {
      const history = activeMainConversation()?.view.turns ?? [];
      for (const input of server) {
        if (findPromptTurn(history, input.promptId)) continue;
        append(input.promptId, 'server', {
          id: input.promptId, sessionId: sid, role: 'user', content: input.content, createdAt: input.createdAt,
        }, input.clientMetadata, input.skills);
      }
    }
    for (const [id, message] of pending) {
      const meta = message.metadata;
      if (meta?.['kimiWeb.queued'] !== true || meta['kimiWeb.dequeued'] === true) continue;
      append(id, 'sending', message, meta['kimiWeb.clientMetadata'] as Record<string, unknown> | undefined);
    }
    for (const q of store.queuedBySession[sid] ?? []) {
      const id = localQueueId(q);
      if (seen.has(id) || pending.has(id)) continue;
      if (q.replay) {
        append(id, 'local', {
          id, sessionId: sid, role: 'user', content: q.replay.content,
          createdAt: new Date(q.enqueuedAt ?? 0).toISOString(),
        }, q.replay.clientMetadata, q.skills);
        continue;
      }
      seen.add(id);
      result.push({
        id,
        source: 'local',
        text: q.text,
        attachmentCount: q.attachments?.length ?? 0,
        attachments: q.attachments?.map((a) => promptAttachmentToTurnAttachment(getKimiWebApi(), a)),
        editText: q.editText,
        snapshot: q.snapshot,
        kind: q.kind,
        instruction: q.instruction,
      });
    }
    return result;
  });

  return { turns, queued, activeModelContext, getFileUrl, getSessionMediaUrl };
}

let sharedTranscript: ReturnType<typeof createMainTranscript> | undefined;

export function useMainTranscript() {
  sharedTranscript ??= createMainTranscript();
  return sharedTranscript;
}
