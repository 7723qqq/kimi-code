import {
  Error2,
  ErrorCodes,
  IAgentEnvironmentBindingService,
  IAgentFullCompactionService,
  IAgentLoopService,
  ISessionContext,
  isError2,
  resumeSessionById,
  type EnvironmentBinding,
  type IAgentScopeHandle,
  type Scope,
} from '@moonshot-ai/agent-core-v2';

import { errEnvelope, okEnvelope } from '../envelope';
import { sendEnvironmentError } from '../lib/environmentError';
import { defineRoute } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import {
  runtimeBindingResponseSchema,
  sessionRuntimeParamsSchema,
  switchRuntimeRequestSchema,
  type RuntimeBindingResponse,
} from '../protocol/rest-runtime';
import { ensureMainAgent } from '../transport/mainAgent';

interface SessionRuntimeRouteHost {
  get(
    path: string,
    options: { schema?: Record<string, unknown> },
    handler: (
      req: { id: string; params: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
  post(
    path: string,
    options: { schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown; params: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
}

export function registerSessionRuntimeRoutes(app: SessionRuntimeRouteHost, core: Scope): void {
  const readRuntimeRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/runtime',
      params: sessionRuntimeParamsSchema,
      success: { data: runtimeBindingResponseSchema },
      errors: {
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.WIRE_VERSION_TOO_LOW]: {},
      },
      description: "Read the main agent's runtime binding",
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveEnvironmentAgent(core, req.params.session_id);
        reply.send(
          okEnvelope(
            toRuntimeResponse(
              agent.accessor.get(IAgentEnvironmentBindingService).current,
              agent.accessor.get(ISessionContext).workspaceId,
            ),
            req.id,
          ),
        );
      } catch (error) {
        sendEnvironmentRouteError(reply, req.id, error);
      }
    },
  );
  app.get(readRuntimeRoute.path, readRuntimeRoute.options, readRuntimeRoute.handler as Parameters<SessionRuntimeRouteHost['get']>[2]);

  const switchRuntimeRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/runtime',
      params: sessionRuntimeParamsSchema,
      body: switchRuntimeRequestSchema,
      success: { data: runtimeBindingResponseSchema },
      errors: {
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.SESSION_BUSY]: {},
        [ErrorCode.ENVIRONMENT_NOT_FOUND]: {},
        [ErrorCode.ENVIRONMENT_UNAVAILABLE]: {},
        [ErrorCode.WIRE_VERSION_TOO_LOW]: {},
      },
      description: "Switch the main agent's runtime binding",
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveEnvironmentAgent(core, req.params.session_id);
        assertRuntimeSwitchIdle(agent, req.params.session_id);
        const binding = agent.accessor.get(IAgentEnvironmentBindingService).bind(req.body.runtime_id);
        reply.send(
          okEnvelope(
            toRuntimeResponse(binding, agent.accessor.get(ISessionContext).workspaceId),
            req.id,
          ),
        );
      } catch (error) {
        sendEnvironmentRouteError(reply, req.id, error);
      }
    },
  );
  app.post(switchRuntimeRoute.path, switchRuntimeRoute.options, switchRuntimeRoute.handler as Parameters<SessionRuntimeRouteHost['post']>[2]);
}

async function resolveEnvironmentAgent(core: Scope, sessionId: string): Promise<IAgentScopeHandle> {
  const session = await resumeSessionById(core.accessor, sessionId);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${sessionId} does not exist`);
  }
  return ensureMainAgent(session);
}

function assertRuntimeSwitchIdle(agent: IAgentScopeHandle, sessionId: string): void {
  const snapshot = agent.accessor.get(IAgentLoopService).snapshot();
  const compacting = agent.accessor.get(IAgentFullCompactionService).compacting !== null;
  if (snapshot.state === 'running' || snapshot.paused || snapshot.hasPendingRequests || compacting) {
    throw new Error2(ErrorCodes.SESSION_BUSY, `session ${sessionId} is currently busy`);
  }
}

function toRuntimeResponse(binding: EnvironmentBinding, workspaceId: string): RuntimeBindingResponse {
  return {
    workspace_id: workspaceId,
    runtime_id: binding.environmentId,
  };
}

function sendEnvironmentRouteError(
  reply: { send(payload: unknown): void },
  requestId: string,
  error: unknown,
): void {
  if (sendEnvironmentError(reply, requestId, error)) return;
  if (isError2(error)) {
    switch (error.code) {
      case ErrorCodes.SESSION_NOT_FOUND:
        reply.send(errEnvelope(ErrorCode.SESSION_NOT_FOUND, error.message, requestId));
        return;
      case ErrorCodes.SESSION_BUSY:
        reply.send(errEnvelope(ErrorCode.SESSION_BUSY, error.message, requestId));
        return;
      case ErrorCodes.WORKSPACE_NOT_FOUND:
        reply.send(errEnvelope(ErrorCode.WORKSPACE_NOT_FOUND, error.message, requestId));
        return;
      case ErrorCodes.CONFIG_INVALID:
        reply.send(errEnvelope(ErrorCode.VALIDATION_FAILED, error.message, requestId));
        return;
    }
  }
  throw error;
}
