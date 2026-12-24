import { titleFromPromptMetadataText } from '#/agent/prompt/promptMetadataText';
import type { VisibilityClientKind } from '#/app/clientKind/clientKind';
import type { IEventService } from '#/app/event/event';

import type { ISessionMetadata, SessionMetaPatch } from './sessionMetadata';
import { SessionMetaUpdated } from './sessionMetaEvents';

export const DEFAULT_SESSION_TITLE = 'New Session';

export function isUntitled(title: string | undefined): boolean {
  return title === undefined || title.trim().length === 0 || title === DEFAULT_SESSION_TITLE;
}

export interface PromptMetadataUpdateTarget {
  readonly metadata: ISessionMetadata;
  readonly eventService: IEventService;
  readonly sessionId: string;
  readonly clientKind?: VisibilityClientKind;
}

export async function applyPromptMetadataUpdate(
  target: PromptMetadataUpdateTarget,
  text: string | undefined,
): Promise<void> {
  const visibility =
    target.clientKind === undefined
      ? undefined
      : await target.metadata.addVisibleClients([target.clientKind]);
  if (text === undefined) {
    if (visibility !== undefined) {
      target.eventService.publish(
        new SessionMetaUpdated({
          payload: {
            agentId: 'main',
            sessionId: target.sessionId,
            patch: { visibility },
          },
        }),
      );
    }
    return;
  }
  const title = titleFromPromptMetadataText(text);
  const applied = await target.metadata.applyPromptMetadata(text, title);
  target.eventService.publish(
    new SessionMetaUpdated({
      payload: {
        agentId: 'main',
        sessionId: target.sessionId,
        title: applied ? title : undefined,
        patch: {
          title: applied ? title : undefined,
          isCustomTitle: applied ? false : undefined,
          lastPrompt: text,
          visibility,
        },
      },
    }),
  );
}

export function publishPromptMetadata(
  eventService: IEventService,
  sessionId: string,
  patch: SessionMetaPatch,
): void {
  eventService.publish(
    new SessionMetaUpdated({
      payload: {
        agentId: 'main',
        sessionId,
        title: patch.title,
        patch: {
          title: patch.title,
          isCustomTitle: patch.title === undefined ? undefined : false,
          lastPrompt: patch.lastPrompt,
        },
      },
    }),
  );
}
