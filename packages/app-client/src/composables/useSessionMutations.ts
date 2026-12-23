import type { AppSession } from '@moonshot-ai/app-core/api';
import { getKimiWebApi } from '../client/deps';
import { consumeDraftPromotionOnSessionChange } from '../client/draftPromotion';
import { sessionReadScope } from '../client/observationScope';
import { permissionsStore } from '../stores/permissions';
import { promptStore } from '../stores/prompt';
import { sessionsStore } from '../stores/sessions';
import { workspacesStore } from '../stores/workspaces';
import { settleDraftInputHistory } from './useInputHistory';

const externalOwnerEpochBySession = new Map<string, number>();
const sessionRowRefreshBySession = new Map<string, Promise<void>>();
const forcedSessionRowRefresh = new Set<string>();

export function bumpExternalOwnerEpoch(sessionId: string): number {
  const next = (externalOwnerEpochBySession.get(sessionId) ?? 0) + 1;
  externalOwnerEpochBySession.set(sessionId, next);
  return next;
}

export function clearExternalOwnerEpoch(sessionId: string): void {
  externalOwnerEpochBySession.delete(sessionId);
}

function mergeSessionRowDurable(
  sessionId: string,
  row: Partial<AppSession>,
  ownerEpoch: number,
  before: AppSession | undefined,
): void {
  sessionsStore().updateSession(sessionId, (s) => {
    const ownerCurrent = (externalOwnerEpochBySession.get(sessionId) ?? 0) === ownerEpoch;
    const externalOwner = ownerCurrent ? row.externalOwner : s.externalOwner;
    const followsExternal = externalOwner !== undefined || s.externalOwner !== undefined;
    const adoptWork =
      ownerCurrent && followsExternal && !(promptStore().inFlightBySession[sessionId] ?? false);
    return {
      ...s,
      title: s.title === before?.title ? (row.title ?? s.title) : s.title,
      archived: row.archived ?? s.archived,
      archivedAt: row.archivedAt ?? s.archivedAt,
      updatedAt:
        row.updatedAt !== undefined && row.updatedAt > s.updatedAt ? row.updatedAt : s.updatedAt,
      lastPrompt: s.lastPrompt === before?.lastPrompt ? (row.lastPrompt ?? s.lastPrompt) : s.lastPrompt,
      messageCount: row.messageCount ?? s.messageCount,
      externalOwner,
      ...(adoptWork
        ? {
            busy: row.busy ?? s.busy,
            mainTurnActive: row.mainTurnActive ?? s.mainTurnActive,
            pendingInteraction: row.pendingInteraction ?? s.pendingInteraction,
            lastTurnReason: row.lastTurnReason,
          }
        : {}),
    };
  });
}

export function useSessionMutations() {
  function setActiveSessionId(id: string | undefined): void {
    sessionReadScope.activate(id);
    consumeDraftPromotionOnSessionChange(id);
    settleDraftInputHistory(id, {
      workspaceId: workspacesStore().activeWorkspaceId ?? undefined,
      starting: promptStore().isStartingFirstPrompt,
    });
    if (id === undefined) permissionsStore().enterDraft();
    sessionsStore().setActiveSessionId(id);
  }

  function scheduleSessionRowRefresh(sessionId: string, options: { force?: boolean } = {}): void {
    if (sessionRowRefreshBySession.has(sessionId)) {
      if (options.force === true) forcedSessionRowRefresh.add(sessionId);
      return;
    }
    const ownerEpoch = externalOwnerEpochBySession.get(sessionId) ?? 0;
    const task = (async () => {
      try {
        const before = sessionsStore().sessions.find((s) => s.id === sessionId);
        const row: Partial<AppSession> | undefined = await getKimiWebApi().getSession(sessionId);
        if (row != null) mergeSessionRowDurable(sessionId, row, ownerEpoch, before);
      } catch (error) {
        void error;
      } finally {
        sessionRowRefreshBySession.delete(sessionId);
        if (forcedSessionRowRefresh.delete(sessionId)) scheduleSessionRowRefresh(sessionId);
      }
    })();
    sessionRowRefreshBySession.set(sessionId, task);
  }

  return { setActiveSessionId, scheduleSessionRowRefresh };
}
