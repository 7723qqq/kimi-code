import { MANAGED_KIMI_CODE_PROVIDER_ID } from '@moonshot-ai/app-core/api';
import { authStore } from '../stores/auth';
import { modelsStore } from '../stores/models';
import { sessionsStore } from '../stores/sessions';
import { workspacesStore } from '../stores/workspaces';

export function useSessionHost() {
  function chatHostId(sessionId = sessionsStore().activeSessionId): string | undefined {
    const session = sessionsStore().sessions.find((row) => row.id === sessionId);
    const workspaces = workspacesStore();
    const workspaceId =
      session === undefined
        ? workspaces.activeWorkspaceId
        : workspaces.workspaceIdForSession(session);
    return (
      session?.hostId ??
      (workspaceId === null ? undefined : workspaces.workspaceById.get(workspaceId)?.hostId)
    );
  }

  function isLocalManagedSession(sessionId: string): boolean {
    if (!authStore().signedIn || chatHostId(sessionId) !== undefined) return false;
    const session = sessionsStore().sessions.find((row) => row.id === sessionId);
    const store = modelsStore();
    const modelId = session?.model ?? store.defaultModel;
    if (!modelId) return false;
    const entry = store.models.find((m) => m.id === modelId || m.model === modelId);
    return entry?.provider === MANAGED_KIMI_CODE_PROVIDER_ID;
  }

  return { chatHostId, isLocalManagedSession };
}
