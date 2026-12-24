import { join } from 'node:path';

import {
  IBootstrapService,
  getOrRestoreAgent,
  IAgentLoopService,
  IAgentPermissionModeService,
  IAgentProfileService,
  IAgentEnvironmentBindingService,
  IAgentEnvironmentService,
  IAgentToolPolicyService,
  IAgentSkillService,
  IEventBus,
  IEventService,
  IFileService,
  IAgentModeMutexService,
  ISessionMediaStore,
  ISessionMetadata,
  ISessionSkillCatalog,
  isUserActivatableSkillType,
  promptMetadataTextFromContentParts,
  ProfileError,
  type ContextMessage,
  type PromptOrigin,
  type PromptState,
  type PromptWithSkillsResult,
  newMessageId,
  ISessionContext,
  reloadOnStale,
  resumeSessionById,
  ITelemetryService,
  applyPromptMetadataUpdate,
  visibilityClientKind,
  Error2,
  ErrorCodes,
  isError2,
  IImageLimitsService,
  sessionMediaOriginalsDir,
  type ClientKind,
  type ISessionScopeHandle,
  type Scope,
} from '@moonshot-ai/agent-core-v2';
import { IAgentSwarmService } from '@moonshot-ai/agent-core-v2';
import { isUserPromptSubmitHookPart } from '@moonshot-ai/agent-core-v2/agent/contextMemory/hookParts';
import {
  annotateBundledSkillParts,
  isSkillActivationPart,
} from '@moonshot-ai/agent-core-v2/human/agent/origin';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { sendEnvironmentError } from '../lib/environmentError';
import {
  assertPromptFileRefs,
  assertPromptPathRefs,
  contentHasPathRefs,
  contentToCoreParts,
  resolvePromptMediaFiles,
  resolvePromptSessionMediaRefs,
  environmentMediaTargets,
  type PromptMediaPreparation,
} from '../lib/promptMedia';
import { callerClientKind } from '../lib/requestClientKind';
import { requestLog } from '../lib/requestLog';
import { defineRoute, type RouteDefinition } from '../middleware/defineRoute';
import { sessionIdParamSchema } from '../protocol/common';
import { ErrorCode } from '../protocol/error-codes';
import {
  legacyPromptSubmissionSchema,
  promptAbortResponseSchema,
  promptIdSchema,
  promptItemSchema,
  promptListResponseSchema,
  promptSteerResultSchema,
  promptSteerRequestSchema,
  promptSubmissionSchema,
  promptSubmitResultSchema,
  queueMoveRequestSchema,
  steerSubmissionSchema,
  type PromptItem,
  type PromptSkillActivation,
  type PromptSubmission,
  type PromptSubmitResult,
  type QueueMoveRequest,
  type LegacyPromptSubmission,
} from '../protocol/rest-prompt';
import { projectPromptContentParts } from '../services/messages/messageProjection';
import type { TranscriptService } from '../services/transcript/transcriptService';
import { withdrawHeldPrompt } from '../services/worktrees/heldPrompts';
import { ensureMainAgent, MAIN_AGENT_ID } from '../transport/mainAgent';
import { type ActionTable, resolveActionTarget, runAction } from './action-dispatch';
import { skillsForCheckout } from './checkoutSkillPaths';
import { applyThinking, applyAgentConfigToSession } from './sessionAgentConfig';
import { sendMappedError as sendSessionMappedError, sessionConflictErrors } from './sessionErrors';
import { holdSubmissionForWorktree } from './worktreeHold';

interface PromptRouteHost {
  get(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; params: unknown },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
  post(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown>; bodyLimit?: number },
    handler: (
      req: { id: string; body: unknown; params: unknown },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
  put(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown>; bodyLimit?: number },
    handler: (
      req: { id: string; body: unknown; params: unknown; headers: Record<string, unknown> },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
}

const validationDetailsSchema = z.array(z.object({ path: z.string(), message: z.string() }));

export const PROMPT_BODY_MAX_BYTES = 8 * 1024 * 1024;

const promptParamsSchema = z.object({
  session_id: z.string().min(1),
  prompt_id: promptIdSchema,
});

const queueParamsSchema = z.object({
  session_id: z.string().min(1),
  agent_id: z.string().min(1),
  tail: z.string().min(1),
});

async function resolveSession(core: Scope, sessionId: string): Promise<ISessionScopeHandle> {
  const session = await resumeSessionById(core.accessor, sessionId);
  if (session === undefined) {
    throw new Error2('session.not_found', `session ${sessionId} does not exist`);
  }
  return session;
}

async function resolvePrompt(core: Scope, sessionId: string, agentId?: string) {
  return resolvePromptFromSession(await resolveSession(core, sessionId), agentId);
}

async function resolvePromptFromSession(session: ISessionScopeHandle, agentId?: string) {
  const agent =
    agentId === undefined || agentId === MAIN_AGENT_ID
      ? await ensureMainAgent(session)
      : await getOrRestoreAgent(session, agentId);
  if (agent === undefined) {
    throw new Error2('agent.not_found', `agent ${agentId} does not exist`);
  }
  return {
    agentId: agent.id,
    prompt: agent.accessor.get(IAgentLoopService),
    skill: agent.accessor.get(IAgentSkillService),
    events: agent.accessor.get(IEventBus),
    profile: agent.accessor.get(IAgentProfileService),
    toolPolicy: agent.accessor.get(IAgentToolPolicyService),
    permissionMode: agent.accessor.get(IAgentPermissionModeService),
    binding: agent.accessor.get(IAgentEnvironmentBindingService),
    environment: agent.accessor.get(IAgentEnvironmentService),
    swarm: agent.accessor.get(IAgentSwarmService),
    modeMutex: agent.accessor.get(IAgentModeMutexService),
  };
}

async function assertActivatableSkills(
  catalog: ISessionSkillCatalog,
  skills: readonly PromptSkillActivation[],
): Promise<void> {
  await catalog.ready;
  for (const skill of skills) {
    const definition = catalog.catalog.getSkill(skill.name, skill.path);
    if (definition === undefined) {
      if (catalog.catalog.isDisabled(skill.name, skill.path)) {
        throw new Error2(ErrorCodes.SKILL_NOT_FOUND, `Skill "${skill.name}" is disabled`);
      }
      throw new Error2(ErrorCodes.SKILL_NOT_FOUND, `Skill "${skill.name}" was not found`);
    }
    if (!isUserActivatableSkillType(definition.metadata.type)) {
      throw new Error2(
        ErrorCodes.SKILL_TYPE_UNSUPPORTED,
        `Skill "${definition.name}" cannot be activated by the user`,
      );
    }
  }
}

export function registerPromptsRoutes(
  app: PromptRouteHost,
  core: Scope,
  transcriptService: TranscriptService,
): void {
  const attempts = new Map<
    string,
    {
      fingerprint: string;
      response: Promise<unknown>;
      settledAt?: number;
      beforeHandOff?: { stopped: boolean };
    }
  >();
  const stopBeforeHandOff = (sessionId: string, promptId: string): boolean => {
    const attempt = attempts.get(`${sessionId}\0${promptId}`);
    if (attempt?.beforeHandOff === undefined || attempt.settledAt !== undefined) return false;
    attempt.beforeHandOff.stopped = true;
    return true;
  };
  const listRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/prompts',
      params: sessionIdParamSchema,
      success: { data: promptListResponseSchema },
      errors: { [ErrorCode.SESSION_NOT_FOUND]: {} },
      description: 'List the active prompt and queued prompts for a session',
      tags: ['prompts'],
      operationId: 'listPrompts',
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const result = projectPromptList((await resolvePrompt(core, session_id)).prompt);
        reply.send(okEnvelope(result, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    listRoute.path,
    listRoute.options,
    listRoute.handler as Parameters<PromptRouteHost['get']>[2],
  );

  type PromptSubmissionHandler = RouteDefinition<
    typeof legacyPromptSubmissionSchema,
    typeof sessionIdParamSchema,
    undefined
  >['handler'];

  interface SubmissionRequest {
    readonly id: string;
    readonly headers: Record<string, unknown>;
    readonly params: { readonly session_id: string };
    readonly body: LegacyPromptSubmission;
  }

  interface SubmissionReply {
    send(payload: unknown): unknown;
  }

  const runSubmit = async (
    req: SubmissionRequest,
    actualReply: SubmissionReply,
    directSteer: boolean,
    legacy: boolean,
  ): Promise<void> => {
    const { session_id } = req.params;
    const key =
      req.body.prompt_id === undefined ? undefined : `${session_id}\0${req.body.prompt_id}`;
    const fingerprint = new Bun.CryptoHasher('sha256')
      .update(
        JSON.stringify({ route: directSteer, body: req.body }, (key, value: unknown) =>
          value !== null && typeof value === 'object' && !Array.isArray(value)
            ? Object.fromEntries(Object.entries(value).toSorted(([a], [b]) => a.localeCompare(b)))
            : value,
        ),
      )
      .digest('hex');
    for (const [id, attempt] of attempts)
      if (attempt.settledAt !== undefined && Date.now() - attempt.settledAt > 10 * 60 * 1000)
        attempts.delete(id);
    const previous = key === undefined ? undefined : attempts.get(key);
    if (previous !== undefined) {
      if (previous.fingerprint !== fingerprint) {
        actualReply.send(
          errEnvelope(
            ErrorCode.PROMPT_ID_CONFLICT,
            'prompt_id is already used by a different request',
            req.id,
          ),
        );
        return;
      }
      const cached = (await previous.response) as { code: number; data: unknown; msg: string };
      actualReply.send({ ...cached, request_id: req.id });
      return;
    }
    let settle: ((payload: unknown) => void) | undefined;
    const beforeHandOff =
      key === undefined || directSteer ? undefined : { stopped: false };
    let record:
      | {
          fingerprint: string;
          response: Promise<unknown>;
          settledAt?: number;
          beforeHandOff?: { stopped: boolean };
        }
      | undefined;
    if (key !== undefined) {
      if (attempts.size >= 1024) {
        const oldest = [...attempts].find(([, entry]) => entry.settledAt !== undefined)?.[0];
        if (oldest !== undefined) attempts.delete(oldest);
        else {
          actualReply.send(
            errEnvelope(ErrorCode.SESSION_BUSY, 'too many pending prompt submissions', req.id),
          );
          return;
        }
      }
      const response = new Promise<unknown>((resolve) => {
        settle = resolve;
      });
      record = { fingerprint, response, beforeHandOff };
      attempts.set(key, record);
    }
    const reply = {
      send: (payload: unknown): unknown => {
        const result = payload as { code: number };
        const attempt = key === undefined ? undefined : attempts.get(key);
        if (attempt !== undefined) {
          attempt.beforeHandOff = undefined;
          if (result.code === 0) attempt.settledAt = Date.now();
          else attempts.delete(key!);
        }
        settle?.(payload);
        return actualReply.send(payload);
      },
    };
    let reservation: PromptIdReservation | undefined;
    const clientKind = callerClientKind(core, req.headers);
    const handOff: PromptHandOff = {
      handOff: () => {
        if (record !== undefined) record.beforeHandOff = undefined;
        return beforeHandOff?.stopped === true;
      },
      reopenHandOff: () => {
        if (record !== undefined) record.beforeHandOff = beforeHandOff;
      },
      enqueued: () => {
        reservation?.submit();
      },
    };
    try {
      reservation = reservePromptId(session_id, req.body.prompt_id);
      const held = directSteer
        ? undefined
        : await holdSubmissionForWorktree(
            core,
            session_id,
            reservation.id,
            req.body,
            clientKind,
            () => handOff.handOff(),
          );
      if (held !== undefined) handOff.enqueued();
      const outcome =
        held !== undefined
          ? { item: held, acceptedAs: 'queue' as const }
          : await executePromptSubmission(
              core,
              session_id,
              req.body,
              reservation.id,
              directSteer,
              handOff,
              { transcriptService, clientKind },
            );
      reply.send(okEnvelope(legacy ? outcome.item : projectSubmissionAck(outcome), req.id));
    } catch (error) {
      sendMappedError(reply, req, error);
    } finally {
      reservation?.dispose();
    }
  };

  const submit =
    (directSteer: boolean): PromptSubmissionHandler =>
    (req, reply) =>
      runSubmit(req as SubmissionRequest, reply, directSteer, true);

  const promptSubmissionErrors = {
    [ErrorCode.VALIDATION_FAILED]: { detailsSchema: validationDetailsSchema },
    [ErrorCode.SKILL_NOT_FOUND]: {},
    [ErrorCode.SKILL_NOT_ACTIVATABLE]: {},
    [ErrorCode.SESSION_NOT_FOUND]: {},
    [ErrorCode.FILE_NOT_FOUND]: {},
    [ErrorCode.PROMPT_ID_CONFLICT]: {},
    [ErrorCode.AUTH_MODEL_NOT_RESOLVED]: {},
    [ErrorCode.ENVIRONMENT_NOT_FOUND]: {},
    [ErrorCode.ENVIRONMENT_UNAVAILABLE]: {},
    [ErrorCode.REQUEST_BODY_TOO_LARGE]: {},
  };
  const putRoute = defineRoute(
    {
      method: 'PUT',
      path: '/sessions/{session_id}/prompts/{prompt_id}',
      body: promptSubmissionSchema,
      params: promptParamsSchema,
      success: { data: promptSubmitResultSchema },
      errors: {
        ...promptSubmissionErrors,
        [ErrorCode.WORKTREE_STATE_INVALID]: {},
        ...sessionConflictErrors,
      },
      description: 'Submit a prompt to a session with a caller-chosen prompt_id',
      tags: ['prompts'],
      operationId: 'putPrompt',
    },
    async (req, reply) => {
      const { session_id, prompt_id } = req.params;
      await runSubmit(
        {
          id: req.id,
          headers: req.headers,
          params: { session_id },
          body: { ...req.body, prompt_id },
        },
        reply,
        req.body.delivery === 'steer',
        false,
      );
    },
  );
  app.put(
    putRoute.path,
    { ...putRoute.options, bodyLimit: PROMPT_BODY_MAX_BYTES },
    putRoute.handler as Parameters<PromptRouteHost['put']>[2],
  );

  const submitRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/prompts',
      body: legacyPromptSubmissionSchema,
      params: sessionIdParamSchema,
      success: { data: promptItemSchema },
      errors: {
        ...promptSubmissionErrors,
        [ErrorCode.WORKTREE_STATE_INVALID]: {},
        ...sessionConflictErrors,
      },
      description: 'Submit a prompt to a session',
      tags: ['prompts'],
      operationId: 'submitPrompt',
    },
    submit(false),
  );
  app.post(
    submitRoute.path,
    { ...submitRoute.options, bodyLimit: PROMPT_BODY_MAX_BYTES },
    submitRoute.handler as Parameters<PromptRouteHost['post']>[2],
  );

  const directSteerRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/steer',
      body: steerSubmissionSchema,
      params: sessionIdParamSchema,
      success: { data: promptItemSchema },
      errors: { ...promptSubmissionErrors, ...sessionConflictErrors },
      description: 'Steer a message into the active turn',
      tags: ['prompts'],
      operationId: 'steerPromptContent',
    },
    submit(true),
  );
  app.post(
    directSteerRoute.path,
    { ...directSteerRoute.options, bodyLimit: PROMPT_BODY_MAX_BYTES },
    directSteerRoute.handler as Parameters<PromptRouteHost['post']>[2],
  );

  const steerManyRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/prompts::steer',
      body: promptSteerRequestSchema,
      params: sessionIdParamSchema,
      success: { data: promptSteerResultSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.PROMPT_NOT_FOUND]: {},
      },
      description: 'Steer queued prompts into the active turn',
      tags: ['prompts'],
      operationId: 'steerPrompts',
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const resolved = await resolvePrompt(core, session_id);
        await resolved.prompt.steer(req.body.prompt_ids);
        reply.send(okEnvelope({ steered: true, prompt_ids: [...req.body.prompt_ids] }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    steerManyRoute.path,
    steerManyRoute.options,
    steerManyRoute.handler as Parameters<PromptRouteHost['post']>[2],
  );

  const actionRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/prompts/{tail}',
      success: { data: promptAbortResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.PROMPT_NOT_FOUND]: {},
      },
      description: 'Abort a prompt by prompt_id',
      tags: ['prompts'],
      operationId: 'promptAction',
    },
    async (req, reply) => {
      const { session_id, tail } = req.params as { session_id: string; tail: string };
      try {
        const target = resolveActionTarget({
          tail,
          actions: promptActions,
          resourceLabel: 'prompt',
        });
        if ('message' in target) {
          reply.send(errEnvelope(ErrorCode.VALIDATION_FAILED, target.message, req.id));
          return;
        }
        const resolved = await resolvePrompt(core, session_id);
        await runAction({
          action: target.action,
          id: target.id,
          actions: promptActions,
          extra: {
            core,
            resolved,
            session_id,
            req,
            reply,
            stopBeforeHandOff: (promptId: string) => stopBeforeHandOff(session_id, promptId),
          },
        });
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    actionRoute.path,
    actionRoute.options,
    actionRoute.handler as Parameters<PromptRouteHost['post']>[2],
  );

  const queueActionRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/agents/{agent_id}/queue/{tail}',
      params: queueParamsSchema,
      body: queueMoveRequestSchema.default({}),
      success: { data: promptAbortResponseSchema.partial() },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.PROMPT_NOT_FOUND]: {},
        ...sessionConflictErrors,
      },
      description: 'Move or abort a queued prompt by prompt_id',
      tags: ['prompts'],
      operationId: 'queueAction',
    },
    async (req, reply) => {
      const { session_id, agent_id, tail } = req.params;
      try {
        const target = resolveActionTarget({
          tail,
          actions: queueActions,
          resourceLabel: 'queued prompt',
        });
        if ('message' in target) {
          reply.send(errEnvelope(ErrorCode.VALIDATION_FAILED, target.message, req.id));
          return;
        }
        await runAction({
          action: target.action,
          id: target.id,
          actions: queueActions,
          extra: {
            core,
            resolved: await resolvePrompt(core, session_id, agent_id),
            session_id,
            req,
            reply,
          },
          body: req.body,
        });
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    queueActionRoute.path,
    queueActionRoute.options,
    queueActionRoute.handler as Parameters<PromptRouteHost['post']>[2],
  );
}

type PromptActionExtra = {
  readonly core: Scope;
  readonly resolved: Awaited<ReturnType<typeof resolvePrompt>>;
  readonly session_id: string;
  readonly req: { readonly id: string };
  readonly reply: { readonly send: (payload: unknown) => unknown };
  readonly stopBeforeHandOff: (promptId: string) => boolean;
};

type PromptActionCtx = PromptActionExtra & { readonly id: string; readonly body: unknown };

const promptActions: ActionTable<'abort', PromptActionExtra> = {
  abort: { handle: abortPromptAction },
};

type QueueActionExtra = {
  readonly core: Scope;
  readonly resolved: Awaited<ReturnType<typeof resolvePrompt>>;
  readonly session_id: string;
  readonly req: { readonly id: string };
  readonly reply: { readonly send: (payload: unknown) => unknown };
};

type QueueActionCtx = QueueActionExtra & { readonly id: string; readonly body: unknown };

const queueActions: ActionTable<'move' | 'abort', QueueActionExtra> = {
  move: { body: queueMoveRequestSchema, handle: moveQueuedAction },
  abort: { handle: abortQueuedAction },
};

function moveQueuedAction(ctx: QueueActionCtx): void {
  const { resolved, req, reply, id, body } = ctx;
  const move = body as QueueMoveRequest;
  if (!resolved.prompt.loop.moveQueued(id, move.before_prompt_id)) {
    throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${id} is not queued`);
  }
  reply.send(okEnvelope({}, req.id));
}

function abortQueuedAction(ctx: QueueActionCtx): void {
  const { resolved, session_id, req, reply, id } = ctx;
  if (resolved.prompt.loop.cancel(id)?.canceled !== true) {
    throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${id} is not queued`);
  }
  requestLog(req)?.info({ session_id, agent_id: resolved.agentId, prompt_id: id }, 'queued prompt aborted');
  reply.send(okEnvelope({ aborted: true }, req.id));
}

async function abortPromptAction(ctx: PromptActionCtx): Promise<void> {
  const { core, resolved, session_id, req, reply, id, stopBeforeHandOff } = ctx;
  if (!(await withdrawHeldPrompt(core, session_id, id))) {
    try {
      resolved.prompt.cancel({ promptId: id });
    } catch (error) {
      if (
        !isError2(error) ||
        error.code !== ErrorCodes.PROMPT_NOT_FOUND ||
        !stopBeforeHandOff(id)
      ) {
        throw error;
      }
    }
  }
  requestLog(req)?.info({ session_id, prompt_id: id }, 'prompt aborted');
  reply.send(okEnvelope({ aborted: true }, req.id));
}

function projectPromptList(loop: IAgentLoopService) {
  const snapshot = loop.snapshot();
  const active =
    snapshot.activePromptId === undefined
      ? undefined
      : loop.promptSnapshot(snapshot.activePromptId);
  return {
    active: active === undefined ? null : projectPromptSnapshot(active),
    queued: snapshot.queue
      .filter((item) => {
        const attributes = item.attributes as { readonly tracked?: boolean } | undefined;
        return attributes?.tracked === true;
      })
      .map((item) => {
        const attributes = item.attributes as
          | { readonly promptId?: string; readonly origin?: PromptOrigin }
          | undefined;
        const prompt =
          attributes?.promptId === undefined ? undefined : loop.promptSnapshot(attributes.promptId);
        return projectPromptSnapshot({
          id: attributes?.promptId ?? '',
          userMessageId: prompt?.userMessageId ?? attributes?.promptId ?? '',
          createdAt: prompt?.createdAt ?? '',
          state: 'pending',
          message: {
            role: 'user',
            content: [...(prompt?.message.content ?? item.content)],
            toolCalls: [],
            origin: (attributes?.origin as PromptOrigin | undefined) ?? prompt?.message.origin,
          },
        });
      }),
  };
}

export function projectPromptSnapshot(prompt: {
  readonly id: string;
  readonly userMessageId: string;
  readonly createdAt: string;
  readonly state: PromptState;
  readonly message: ContextMessage;
}) {
  const status: PromptItem['status'] =
    prompt.state === 'running' || prompt.state === 'steered'
      ? 'running'
      : prompt.state === 'blocked' || prompt.state === 'failed'
        ? prompt.state
        : 'queued';
  const origin = prompt.message.origin;
  const bundled = origin?.kind === 'user' ? (origin.skillActivations ?? []) : [];
  const content = annotateBundledSkillParts(prompt.message.content, bundled).filter(
    (part) => !isSkillActivationPart(part) && !isUserPromptSubmitHookPart(part),
  );
  return {
    prompt_id: prompt.id,
    user_message_id: prompt.userMessageId,
    status,
    content: projectPromptContentParts(content),
    created_at: prompt.createdAt,
    metadata:
      origin?.kind === 'user' || origin?.kind === 'skill_activation'
        ? origin.clientMetadata?.[0]
        : undefined,
  };
}

function cancelHandedOffPrompt(prompt: IAgentLoopService, promptId: string): void {
  try {
    prompt.cancel({ promptId });
  } catch (error) {
    if (!isError2(error) || error.code !== ErrorCodes.PROMPT_NOT_FOUND) throw error;
  }
}

export interface PromptHandOff {
  handOff(): boolean;
  reopenHandOff(): void;
  enqueued(): void;
}

const UNSTOPPABLE_HAND_OFF: PromptHandOff = {
  handOff: () => false,
  reopenHandOff: () => {
    return;
  },
  enqueued: () => {
    return;
  },
};

export interface PromptSubmissionOutcome {
  readonly item: PromptItem;
  readonly acceptedAs: 'turn' | 'steer' | 'queue';
}

function projectSubmissionAck(outcome: PromptSubmissionOutcome): PromptSubmitResult {
  const { status: _status, ...rest } = outcome.item;
  return {
    ...rest,
    ...(outcome.acceptedAs === 'queue' ? { status: 'queued' as const } : {}),
    accepted_as: outcome.acceptedAs,
    submitted: true,
  };
}

export async function runPromptSubmission(
  core: Scope,
  session_id: string,
  submission: PromptSubmission,
  promptId: string,
  directSteer: boolean,
  attempt: PromptHandOff = UNSTOPPABLE_HAND_OFF,
  options?: { readonly transcriptService?: TranscriptService; readonly clientKind?: ClientKind },
): Promise<unknown> {
  return (
    await executePromptSubmission(
      core,
      session_id,
      submission,
      promptId,
      directSteer,
      attempt,
      options,
    )
  ).item;
}

async function executePromptSubmission(
  core: Scope,
  session_id: string,
  submission: PromptSubmission,
  promptId: string,
  directSteer: boolean,
  attempt: PromptHandOff = UNSTOPPABLE_HAND_OFF,
  options?: { readonly transcriptService?: TranscriptService; readonly clientKind?: ClientKind },
): Promise<PromptSubmissionOutcome> {
  const skills = await skillsForCheckout(core, session_id, submission.skills);
  const body: PromptSubmission = skills === undefined ? submission : { ...submission, skills };
  const submitOnce = async (): Promise<PromptSubmissionOutcome> => {
    let preparedMedia: PromptMediaPreparation | undefined;
    let enqueued = false;
    try {
      const session = await resolveSession(core, session_id);
      let resolved: Awaited<ReturnType<typeof resolvePromptFromSession>> | undefined;
      if (contentHasPathRefs(body.content)) {
        resolved = await resolvePromptFromSession(session, body.agent_id);
        if (resolved.binding.current.environmentId !== 'local') {
          throw new Error2(
            ErrorCodes.REQUEST_INVALID,
            'file attachments by server-local path require the local environment',
          );
        }
      }
      await assertPromptFileRefs(body.content, core.accessor.get(IFileService));
      await assertPromptPathRefs(body.content);
      if (body.skills !== undefined) {
        await assertActivatableSkills(
          session.accessor.get(ISessionSkillCatalog),
          body.skills,
        );
      }
      const resolvedSessionMedia = await resolvePromptSessionMediaRefs(
        body.content,
        session.accessor.get(ISessionMediaStore),
        core.accessor.get(IFileService),
      );
      resolved ??= await resolvePromptFromSession(session, body.agent_id);
      if (
        options?.transcriptService !== undefined &&
        body.agent_id !== undefined &&
        body.agent_id !== MAIN_AGENT_ID
      ) {
        await options.transcriptService.ensureAgentHistory(session_id, body.agent_id);
      }

      const telemetry = core.accessor.get(ITelemetryService).withContext({ session_id });
      const environmentMedia = environmentMediaTargets(
        resolved.binding.current,
        resolved.environment,
      );
      try {
        preparedMedia = await resolvePromptMediaFiles(
          resolvedSessionMedia,
          core.accessor.get(IFileService),
          core.accessor.get(IBootstrapService).cacheDir,
          {
            telemetry,
            providerType: resolved.profile.getModelProviderType(body.model),
            maxImageEdgePx: core.accessor.get(IImageLimitsService).maxEdgePx(),
            resolveOriginalsTarget:
              environmentMedia.resolveOriginalsTarget ??
              (async () => {
                try {
                  const session = await resumeSessionById(core.accessor, session_id);
                  return session === undefined
                    ? undefined
                    : {
                        dir: sessionMediaOriginalsDir(
                          session.accessor.get(ISessionContext).sessionDir,
                        ),
                      };
                } catch {
                  return undefined;
                }
              }),
            resolveAttachmentsTarget:
              environmentMedia.resolveAttachmentsTarget ??
              (async () => {
                try {
                  const session = await resumeSessionById(core.accessor, session_id);
                  return session === undefined
                    ? undefined
                    : {
                        dir: join(
                          session.accessor.get(ISessionContext).sessionDir,
                          'attachments',
                        ),
                      };
                } catch {
                  return undefined;
                }
              }),
          },
        );
      } finally {
        environmentMedia.dispose();
      }
      const resolvedContent = preparedMedia.content;
      const promptAttachments =
        preparedMedia.attachments.length > 0 ? preparedMedia.attachments : undefined;

      if (
        body.plan_mode !== undefined ||
        body.goal_objective !== undefined ||
        body.goal_completion_criterion !== undefined ||
        body.goal_control !== undefined
      ) {
        if (body.agent_id !== undefined && body.agent_id !== MAIN_AGENT_ID) {
          throw new Error2(
            ErrorCodes.REQUEST_INVALID,
            'plan and goal prompt overrides require the main agent',
          );
        }
        await applyAgentConfigToSession(session, {
          plan_mode: body.plan_mode,
          goal_objective: body.goal_objective,
          goal_completion_criterion: body.goal_completion_criterion,
          goal_control: body.goal_control,
        });
      }
      if (body.model !== undefined) await resolved.profile.setModel(body.model);
      if (body.thinking !== undefined) {
        applyThinking(resolved.profile, body.thinking);
      }
      if (body.permission_mode !== undefined)
        resolved.permissionMode.setMode(body.permission_mode);
      if (
        body.swarm_mode !== undefined &&
        resolved.swarm.isActive !== body.swarm_mode
      ) {
        if (body.swarm_mode) await resolved.modeMutex.switchTo('swarm');
        else resolved.swarm.exit();
      }
      if (body.disabled_tools !== undefined) {
        try {
          await resolved.toolPolicy.setSessionDisabledTools(body.disabled_tools);
        } catch (error) {
          if (error instanceof ProfileError) {
            throw new Error2(ErrorCodes.REQUEST_INVALID, error.message);
          }
          throw error;
        }
      }
      await resolved.prompt.ready();
      const parts = contentToCoreParts(resolvedContent);
      const clientMetadata =
        body.metadata === undefined ? undefined : [structuredClone(body.metadata)];
      if (body.skills !== undefined) {
        if (body.agent_id !== undefined && body.agent_id !== MAIN_AGENT_ID) {
          await applyPromptMetadataUpdate(
            {
              metadata: session.accessor.get(ISessionMetadata),
              eventService: core.accessor.get(IEventService),
              sessionId: session_id,
            },
            promptMetadataTextFromContentParts(parts, clientMetadata),
          );
        }
        const settlement = watchPromptSettlements(resolved.events);
        let result: PromptWithSkillsResult;
        try {
          const launching = resolved.skill.promptWithSkills({
            input: parts,
            promptId: promptId,
            clientMetadata,
            skills: body.skills,
            attachments: promptAttachments,
            steerIfActive: directSteer || undefined,
          });
          if (attempt.handOff()) cancelHandedOffPrompt(resolved.prompt, promptId);
          result = await launching;
        } catch (error) {
          settlement.dispose();
          throw error;
        }
        attempt.enqueued();
        enqueued = true;
        settlement.settle(result.prompt_id, () => preparedMedia?.discard());
        return {
          item: {
            prompt_id: result.prompt_id,
            user_message_id: result.prompt_id,
            status: result.state,
            content: projectPromptContentParts(parts),
            created_at: result.created_at,
            metadata: clientMetadata?.[0],
          },
          acceptedAs:
            result.steered === true
              ? 'steer'
              : result.state === 'queued'
                ? 'queue'
                : 'turn',
        };
      }
      await applyPromptMetadataUpdate(
        {
          metadata: session.accessor.get(ISessionMetadata),
          eventService: core.accessor.get(IEventService),
          sessionId: session_id,
          clientKind:
            body.agent_id === undefined || body.agent_id === MAIN_AGENT_ID
              ? visibilityClientKind(options?.clientKind ?? core.accessor.get(IBootstrapService).clientKind)
              : undefined,
        },
        promptMetadataTextFromContentParts(parts, clientMetadata),
      );
      const status = resolved.prompt.snapshot();
      const acceptedAs: 'turn' | 'steer' | 'queue' =
        directSteer && status.state === 'running'
          ? 'steer'
          : status.state === 'running' || status.paused || status.queue.length > 0
            ? 'queue'
            : 'turn';
      const { id } = resolved.prompt.submit(
        {
          role: 'user',
          content: parts,
          attributes: {
            promptId: promptId,
            origin: {
              kind: 'user',
              attachments: promptAttachments,
              clientMetadata,
            } as PromptOrigin,
            tracked: true,
          },
        },
        { steerIfActive: directSteer || undefined },
      );
      if (attempt.handOff()) cancelHandedOffPrompt(resolved.prompt, id);
      attempt.enqueued();
      enqueued = true;
      if (
        (directSteer && status.state === 'running') ||
        (status.state === 'idle' && !status.paused && status.queue.length === 0)
      ) {
        await resolved.prompt.waitPrompt(id, 'launched-or-completed');
      }
      const staging = preparedMedia;
      void resolved.prompt.waitPrompt(id, 'launched-or-completed').then(
        () => staging?.discard(),
        () => staging?.discard(),
      );
      return {
        item: projectPromptSnapshot(resolved.prompt.promptSnapshot(id)!),
        acceptedAs,
      };
    } catch (error) {
      if (!enqueued) {
        attempt.reopenHandOff();
        await preparedMedia?.discardStaged();
      }
      throw error;
    }
  };
  return reloadOnStale(core.accessor, session_id, submitOnce);
}


export interface PromptIdReservation {
  readonly id: string;
  submit(): void;
  dispose(): void;
}

const reservedPromptIds = new Map<string, Set<string>>();

export function reservePromptId(sessionId: string, promptId?: string): PromptIdReservation {
  if (promptId !== undefined && promptId.length === 0) {
    throw new Error2(ErrorCodes.REQUEST_INVALID, 'prompt_id must not be empty');
  }
  let reserved = reservedPromptIds.get(sessionId);
  if (reserved === undefined) {
    reserved = new Set<string>();
    reservedPromptIds.set(sessionId, reserved);
  }
  if (promptId !== undefined && reserved.has(promptId)) {
    throw new Error2(ErrorCodes.PROMPT_ID_CONFLICT, `prompt_id '${promptId}' is already in use`);
  }
  const id = promptId ?? newMessageId();
  if (promptId !== undefined) reserved.add(promptId);
  let submitted = false;
  return {
    id,
    submit: () => {
      submitted = true;
    },
    dispose: () => {
      if (!submitted && promptId !== undefined) reserved.delete(promptId);
    },
  };
}

export function watchPromptSettlements(events: IEventBus): {
  settle(promptId: string, discard: () => void | Promise<void>): void;
  dispose(): void;
} {
  const settledIds = new Set<string>();
  const parentOf = new Map<string, string>();
  let armed: { id: string; discard: () => void | Promise<void> } | undefined;
  const subscription = events.subscribe((event) => {
    if (event.type === 'prompt.steered') {
      const steered = event as {
        readonly promptIds?: unknown;
        readonly activePromptId?: unknown;
      };
      if (Array.isArray(steered.promptIds) && typeof steered.activePromptId === 'string') {
        for (const childId of steered.promptIds) {
          if (typeof childId === 'string') parentOf.set(childId, steered.activePromptId);
        }
        if (armed !== undefined && steered.promptIds.includes(armed.id)) {
          armed = { id: steered.activePromptId, discard: armed.discard };
        }
      }
      return;
    }
    if (event.type !== 'prompt.completed' && event.type !== 'prompt.aborted') return;
    const id = (event as { readonly promptId?: unknown }).promptId;
    if (typeof id !== 'string') return;
    settledIds.add(id);
    if (armed !== undefined && armed.id === id) {
      const { discard } = armed;
      armed = undefined;
      subscription.dispose();
      void discard();
    }
  });
  return {
    settle(promptId: string, discard: () => void | Promise<void>): void {
      if (settledIds.has(promptId) || settledIds.has(parentOf.get(promptId) ?? '')) {
        subscription.dispose();
        void discard();
        return;
      }
      armed = { id: promptId, discard };
    },
    dispose(): void {
      armed = undefined;
      subscription.dispose();
    },
  };
}

function sendMappedError(
  reply: { send(payload: unknown): unknown },
  req: { id: string },
  error: unknown,
): void {
  if (sendEnvironmentError(reply, req.id, error)) return;
  sendSessionMappedError(reply, req, error);
}
