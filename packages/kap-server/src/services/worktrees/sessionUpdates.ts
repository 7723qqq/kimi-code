import { IEventService, SessionMetaUpdated, type Scope } from '@moonshot-ai/agent-core-v2';

export function publishSessionUpdated(core: Scope, sessionId: string): void {
  core.accessor
    .get(IEventService)
    .publish(new SessionMetaUpdated({ payload: { agentId: 'main', sessionId, patch: {} } }));
}
