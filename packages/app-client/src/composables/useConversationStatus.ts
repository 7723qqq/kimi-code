import { computed } from 'vue';
import type { ConversationStatus } from '@moonshot-ai/app-core/client/types';
import { filesStore } from '../stores/files';
import { modelsStore } from '../stores/models';
import { permissionsStore } from '../stores/permissions';
import { sessionRuntimeStore } from '../stores/sessionRuntime';
import { sessionsStore } from '../stores/sessions';
import { useModelProvider } from './useModelProvider';

function createConversationStatus() {
  const { models } = useModelProvider();

  const gitStatus = computed(() => {
    const sid = sessionsStore().activeSessionId;
    return sid ? filesStore().gitStatusBySession[sid] : undefined;
  });

  const gitInfo = computed(() => {
    const gs = gitStatus.value;
    if (!gs) return null;
    return { branch: gs.branch, ahead: gs.ahead, behind: gs.behind };
  });

  const gitDiffStats = computed(() => {
    const gs = gitStatus.value;
    if (!gs || gs.statsError !== undefined) return null;
    const { additions, deletions } = gs;
    if (!Number.isSafeInteger(additions) || additions < 0) return null;
    if (!Number.isSafeInteger(deletions) || deletions < 0) return null;
    return { totalAdditions: additions, totalDeletions: deletions };
  });

  const changes = computed<{ path: string; status: string }[]>(() => {
    const gs = gitStatus.value;
    if (!gs) return [];
    return Object.entries(gs.entries)
      .map(([path, status]) => ({ path, status }))
      .toSorted((a, b) => a.path.localeCompare(b.path));
  });

  const status = computed<ConversationStatus>(() => {
    const activeSession = sessionsStore().sessions.find(
      (s) => s.id === sessionsStore().activeSessionId,
    );
    const branch =
      gitInfo.value?.branch ??
      (activeSession ? (activeSession.cwd.split('/').pop() ?? activeSession.cwd) : 'main');
    const unavailable =
      activeSession !== undefined &&
      sessionRuntimeStore().unavailableModelBySession[activeSession.id] !== undefined;
    const rawModel = unavailable
      ? '—'
      : (modelsStore().resolveSendModel(activeSession?.model, {
          includeDraft: activeSession === undefined,
        }) ?? '—');

    const matched =
      models.value.find((m) => m.id === rawModel) ??
      models.value.find((m) => m.model === rawModel);
    const matchedTitle = matched?.displayName ? matched.displayName : matched?.model;
    const displayModel = matchedTitle
      ? matchedTitle
      : rawModel.includes('/')
        ? (rawModel.split('/').pop() ?? rawModel)
        : rawModel;

    return {
      model: displayModel,
      modelId: matched?.id ?? rawModel,
      ctxUsed: activeSession?.usage.contextTokens ?? 0,
      ctxMax: activeSession?.usage.contextLimit ?? 0,
      permission: permissionsStore().forActive(),
      branch,
      cwd: activeSession?.cwd ?? '',
      isGitRepo: gitInfo.value !== null,
    };
  });

  return { gitInfo, gitDiffStats, changes, status };
}

let sharedStatus: ReturnType<typeof createConversationStatus> | undefined;

export function useConversationStatus() {
  sharedStatus ??= createConversationStatus();
  return sharedStatus;
}
