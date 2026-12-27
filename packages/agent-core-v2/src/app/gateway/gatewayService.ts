import { type IAgentScopeHandle, ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { IAgentLoopService } from '#/agent/loop/loop';
import { loopUserEntry } from '#/agent/loop/userEntry';
import { LifecycleScope } from '#/app/scopes';
import { ISessionManager } from '#/app/sessionManager/sessionManager';
import { Error2, ErrorCodes } from '#/errors';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';

import { IRestGateway, IWSGateway, type PromptSubmissionAck } from './gateway';

export class RestGateway implements IRestGateway {
  declare readonly _serviceBrand: undefined;

  constructor(
    @ISessionManager private readonly sessions: ISessionManager,
    @ILogService private readonly log: ILogService,
  ) {}

  private agent(sessionId: string, agentId: string): IAgentScopeHandle {
    const session = this.liveSession(sessionId);
    if (session === undefined) {
      throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `unknown session '${sessionId}'`, {
        details: { sessionId },
      });
    }
    const agents = session.accessor.get(IAgentLifecycleService);
    const agent = agents.handleOf(agentId);
    if (agent === undefined) {
      throw new Error2(ErrorCodes.AGENT_NOT_FOUND, `unknown agent '${agentId}'`, {
        details: { agentId, sessionId },
      });
    }
    return agent;
  }

  private liveSession(sessionId: string) {
    return this.sessions.get(sessionId);
  }

  async prompt(
    sessionId: string,
    agentId: string,
    input: string,
  ): Promise<PromptSubmissionAck> {
    const loop = this.agent(sessionId, agentId).accessor.get(IAgentLoopService);
    await loop.ready();
    const { id, acceptedAs } = loop.submit(
      loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: input }] },
        meta: { origin: { kind: 'user' }, tracked: true },
      }),
    );
    return {
      promptId: id,
      submitted: true,
      acceptedAs,
      steered: acceptedAs === 'steer',
    };
  }
  async steer(
    sessionId: string,
    agentId: string,
    content: string,
  ): Promise<PromptSubmissionAck> {
    const service = this.agent(sessionId, agentId).accessor.get(IAgentLoopService);
    const { id, acceptedAs } = service.submit(
      loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: content }] },
        meta: { origin: { kind: 'user' }, tracked: true },
      }),
      { steerIfActive: true },
    );
    return {
      promptId: id,
      submitted: true,
      acceptedAs,
      steered: acceptedAs === 'steer',
    };
  }
  cancel(sessionId: string, agentId: string, reason?: string): Promise<void> {
    this.agent(sessionId, agentId).accessor.get(IAgentLoopService).cancel(undefined, reason);
    return Promise.resolve();
  }
  getStatus(sessionId: string): Promise<unknown> {
    return Promise.resolve(this.liveSession(sessionId) !== undefined);
  }

  async flushLogs(sessionId: string): Promise<void> {
    const session = this.liveSession(sessionId);
    if (session === undefined) return;
    await session.accessor.get(ILogService).flush();
  }

  flushGlobalLogs(): Promise<void> {
    return this.log.flush();
  }
}

export class WSGateway implements IWSGateway {
  declare readonly _serviceBrand: undefined;
  private readonly connections = new Set<string>();

  connect(connectionId: string): void {
    this.connections.add(connectionId);
  }
  broadcast(_sessionId: string, _event: unknown): void {}
}

registerScopedService(
  LifecycleScope.App,
  IRestGateway,
  RestGateway,
  ScopeActivation.OnScopeCreated,
  'gateway',
);
registerScopedService(
  LifecycleScope.App,
  IWSGateway,
  WSGateway,
  ScopeActivation.OnScopeCreated,
  'gateway',
);
