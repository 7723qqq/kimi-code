import {
  ErrorCodes,
  IAgentChangeNotifierService,
  IAgentHelloWorldService,
  IAgentPlanService,
  IAgentProfileService,
  IAgentSpecService,
  IAgentStateService,
  IAgentFullCompactionService,
  IAgentGoalService,
  IAgentLifecycleService,
  IAgentLoopService,
  IAgentPluginService,
  IAgentShellCommandService,
  IAgentSuperAgentModeService,
  IAgentTaskService,
  IAgentTowerService,
  IAtomicDocumentStore,
  IAuthSummaryService,
  IBootstrapService,
  IConfigService,
  IPluginService,
  ISessionActivityView,
  ISessionBtwService,
  ISessionContext,
  ISessionIndex,
  ISessionInitService,
  ISessionMetadata,
  ISessionLegacyService,
  ISessionRunGate,
  ISessionPromptOptimizerService,
  ISessionGoalOptimizerService,
  ISessionPromptPredictionService,
  ISessionTitleService,
  IEventService,
  IFlagService,
  IWireService,
  ITowerRateLimitService,
  SessionCreated,
  specRunKey,
  ISessionManager,
  patchSessionMetadata,
  IProjectInstanceManager,
  IProjectService,
  LOCAL_ENVIRONMENT_ID,
  closeSessionById,
  drainSessionMetadataWrites,
  followSessionLifecycles,
  getLiveSessionById,
  getOrRestoreAgent,
  isTowerFeatureAssembled,
  programForSession,
  readTowerStatusSummary,
  reloadOnStale,
  resumeSessionById,
  setSessionArchived,
  toDisposable,
  Error2,
  legacySessionMetaScopeOf,
  sessionScopeOf,
  workspacePersistenceScope,
  type IAgentScopeHandle,
  type IDisposable,
  type ISessionScopeHandle,
  type Scope,
  type SessionLockHolder,
  type SessionMeta,
  type SessionSummary,
  wrapSystemReminder,
} from '@moonshot-ai/agent-core-v2';
import { ISessionLockService, sameDir, sessionWorkDir } from '@moonshot-ai/agent-core-v2';
import { historyEntryFromContext } from '@moonshot-ai/agent-core-v2/agent/loop/history';
import { SessionMetaUpdated } from '@moonshot-ai/agent-core-v2';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { t } from '../i18n';
import { requestClientKind } from '../lib/requestClientKind';
import { requestLog } from '../lib/requestLog';
import { defineRoute } from '../middleware/defineRoute';
import { detailsSchema, sessionIdParamSchema } from '../protocol/common';
import { ErrorCode } from '../protocol/error-codes';
import { projectGoalStatus } from '../protocol/goal';
import { booleanQueryParam } from '../protocol/query-params';
import { type PendingInteraction } from '../protocol/interaction';
import { listPendingInteractions } from '../protocol/interaction-wire';
import { watchSessionStopPoint } from '../services/sessionWait/sessionStopPoint';
import {
  advanceHelloWorldRequestSchema,
  archiveSessionResponseSchema,
  cancelPromptPredictionRequestSchema,
  cancelPromptPredictionResponseSchema,
  cancelSessionRequestSchema,
  clearPlanSessionResponseSchema,
  compactSessionRequestSchema,
  sessionContinueResponseSchema,
  compactSessionResponseSchema,
  DEFAULT_SESSION_WAIT_TIMEOUT_MS,
  MAX_SESSION_WAIT_TIMEOUT_MS,
  createSessionChildRequestSchema,
  createSessionRequestSchema,
  deleteSessionResponseSchema,
  editSessionGoalRequestSchema,
  editSessionGoalResponseSchema,
  forkSessionRequestSchema,
  getSessionGoalResponseSchema,
  initSessionResponseSchema,
  listSessionChildrenResponseSchema,
  moveSessionRequestSchema,
  optimizePromptSessionRequestSchema,
  optimizePromptSessionResponseSchema,
  optimizeGoalSessionRequestSchema,
  optimizeGoalSessionResponseSchema,
  shellCommandSessionRequestSchema,
  shellCommandSessionResponseSchema,
  cancelShellCommandSessionRequestSchema,
  cancelShellCommandSessionResponseSchema,
  superAgentModeSessionRequestSchema,
  superAgentModeSessionResponseSchema,
  predictPromptRequestSchema,
  predictPromptResponseSchema,
  sessionAbortResponseSchema,
  sessionCancelResponseSchema,
  sessionHelloWorldResponseSchema,
  sessionSpecResponseSchema,
  sessionTowerStatusResponseSchema,
  type SpecRunWire,
  sessionWarningsResponseSchema,
  startBtwSessionResponseSchema,
  takeoverSessionResponseSchema,
  undoSessionRequestSchema,
  undoSessionResponseSchema,
  updateSessionProfileRequestSchema,
  updateSessionProfileResponseSchema,
  waitSessionRequestSchema,
  waitSessionResponseSchema,
  waiveHelloWorldRequestSchema,
} from '../protocol/rest-session';
import {
  emptySessionUsage,
  sessionSchema,
  type Session,
  type SessionCreate,
  type SessionGit,
  type SessionPendingInteraction,
} from '../protocol/session';
import {
  externalWatcherForCore,
  type ConversationService,
} from '../services/conversation/conversationService';
import { deleteSessionRequestSchema } from '../protocol/rest-worktree';
import type { ExternalLockFacts } from '../services/conversation/externalSessionWatcher';
import { readLegacyStatus } from '../services/legacyStatus/legacyStatus';
import { workspaceRootOf } from '../services/workspaceVisibility';
import { ensureMainAgent, MAIN_AGENT_ID } from '../transport/mainAgent';
import { readAgentState } from '../transport/ws/v1/agentState';
import { type ActionTable, dispatchAction } from './action-dispatch';
import { sendEnvironmentError } from '../lib/environmentError';
import {
  agentConfigErrors,
  applyAgentConfigToSession,
  applySessionAgentConfig,
  creationMainAgentBinding,
} from './sessionAgentConfig';
import { sendMappedError as sendSessionMappedError, sessionConflictErrors } from './sessionErrors';
import { customSessionMetadata, updateSessionProfile } from './sessionProfile';
import type { SessionWorktreeService } from '../services/worktrees/sessionWorktreeService';
import { stateInvalid } from '../services/worktrees/worktreeError';
import {
  SESSION_WORKTREE_METADATA_KEY,
  sessionWorktreeWire,
  storedSessionWorktree,
  withStoredSessionWorktree,
  withoutHeldPrompt,
} from '../services/worktrees/sessionWorktreeState';
import { hostGet, HostSourceError, type HostSources } from '../services/hosts/hostFanout';

interface SessionRouteHost {
  post(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown; params: unknown; headers: Record<string, unknown> },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
  get(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> } | undefined,
    handler: (
      req: { id: string; query: unknown; params: unknown },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
  patch(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown; params: unknown; headers: Record<string, unknown> },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
}

const sessionChildrenListQueryCoercion = z
  .object({
    before_id: z.string().min(1).optional(),
    after_id: z.string().min(1).optional(),
    page_size: z.coerce.number().int().min(1).max(100).optional(),
    busy: booleanQueryParam,
  })
  .superRefine((value, ctx) => {
    if (value.before_id !== undefined && value.after_id !== undefined) {
      ctx.addIssue({
        code: 'custom',
        message: t('serverErrors.paginationMutuallyExclusive'),
        path: ['before_id'],
        params: { code: ErrorCode.VALIDATION_FAILED },
      });
    }
  })
  .strict();

const sessionActionTailParamSchema = z.object({
  tail: z.string().min(1),
});

const sessionActionRequestSchema = z.preprocess(
  (value) => (value === undefined ? {} : value),
  z
    .object({
      title: z.string().min(1).optional(),
      metadata: z.record(z.string(), z.unknown()).optional(),
      turn_index: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
      instruction: z.string().optional(),
      prompt_id: z
        .string()
        .min(1)
        .max(128)
        .regex(/^[A-Za-z0-9_-]+$/)
        .optional(),
      turn_id: z.string().min(1).optional(),
      agent_id: z.string().min(1).optional(),
      include_background: z.boolean().optional(),
      timeout_ms: z.number().int().min(0).max(MAX_SESSION_WAIT_TIMEOUT_MS).optional(),
      count: z.number().int().positive().optional(),
      work_dir: z.string().min(1).optional(),
      page_size: z.number().int().min(1).max(100).optional(),
      text: z.string().optional(),
      recent_turns: z.array(z.string()).optional(),
      objective: z.string().optional(),
      completion_criterion: z.string().optional(),
      answers: z
        .array(
          z
            .object({
              question_id: z.string(),
              answers: z.array(z.string()),
            })
            .strict(),
        )
        .optional(),
      command: z.string().min(1).optional(),
      command_id: z.string().min(1).optional(),
      enabled: z.boolean().optional(),
      prediction_id: z.string().min(1).optional(),
      expected_turn_id: z.number().int().nonnegative().optional(),
      reason: cancelPromptPredictionRequestSchema.shape.reason,
      remove_worktree: z.boolean().optional(),
      delete_branch: z.boolean().optional(),
    })
    .strict(),
);

const getSessionQuerySchema = z
  .object({ hosts: z.literal('include').optional() })
  .strict();

async function loadSessionSummary(
  core: Scope,
  sessionId: string,
): Promise<SessionSummary | undefined> {
  const indexed = await core.accessor.get(ISessionIndex).get(sessionId);
  if (indexed !== undefined) return indexed;
  const handle =
    getLiveSessionById(core.accessor, sessionId) ??
    (await resumeSessionById(core.accessor, sessionId));
  if (handle === undefined) return undefined;
  const meta = await handle.accessor.get(ISessionMetadata).read();
  const context = handle.accessor.get(ISessionContext);
  return {
    id: meta.id,
    projectId: context.workspaceId,
    cwd: meta.cwd ?? context.cwd,
    environmentId: meta.environmentId,
    environmentCwd: meta.environmentCwd,
    title: meta.title,
    lastPrompt: meta.lastPrompt,
    createdAt: meta.createdAt,
    updatedAt: meta.updatedAt,
    archived: meta.archived,
    archivedAt: meta.archivedAt,
    custom: meta.custom,
    lastTurnReason: meta.lastTurnReason,
    clientKind: meta.clientKind,
    visibility: meta.visibility,
  };
}

export function registerSessionsRoutes(
  app: SessionRouteHost,
  core: Scope,
  conversations: ConversationService,
  worktrees: SessionWorktreeService,
  hosts?: HostSources,
): void {
  const createRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions',
      body: createSessionRequestSchema,
      success: { data: sessionSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
        [ErrorCode.FS_PATH_NOT_FOUND]: {},
        [ErrorCode.WORKTREE_UNSUPPORTED]: {},
        ...agentConfigErrors,
      },
      description:
        'Create a new session. With worktree, the session is returned at once at the workspace root with worktree.setup.status "running"; the setup continues in the background and each change is published as a session "updated" event',
      tags: ['sessions'],
    },
    async (req, reply) => {
      const body = req.body;
      const requestedRoots = requestedWorkspaceRoots(body);
      const requestedRoot = requestedRoots.at(-1);
      const conflictingRoot = requestedRoots.find(
        (root) => requestedRoot !== undefined && !sameDir(root.value, requestedRoot.value),
      );
      if (requestedRoot !== undefined && conflictingRoot !== undefined) {
        reply.send(
          buildValidationEnvelope(
            [
              {
                path: conflictingRoot.path,
                message: `${conflictingRoot.path} (${conflictingRoot.value}) must equal ${requestedRoot.path} (${requestedRoot.value})`,
              },
            ],
            req.id,
          ),
        );
        return;
      }
      const rootPath = requestedRoots[0]?.path ?? 'workspace_root';
      const workspaceId = body.workspace_id;

      const registry = core.accessor.get(IProjectService);
      let workDir: string;
      if (workspaceId !== undefined) {
        const workspace = await registry.get(workspaceId);
        if (workspace === undefined) {
          reply.send(
            errEnvelope(
              ErrorCode.WORKSPACE_NOT_FOUND,
              `workspace ${workspaceId} does not exist`,
              req.id,
            ),
          );
          return;
        }
        if (requestedRoot !== undefined && !sameDir(requestedRoot.value, workspace.root)) {
          reply.send(
            buildValidationEnvelope(
              [
                {
                  path: rootPath,
                  message: `${rootPath} (${requestedRoot.value}) must equal workspace root (${workspace.root})`,
                },
              ],
              req.id,
            ),
          );
          return;
        }
        workDir = workspace.root;
      } else if (requestedRoot !== undefined) {
        workDir = requestedRoot.value;
      } else {
        reply.send(
          buildValidationEnvelope(
            [{ path: rootPath, message: 'either workspace_id or workspace_root is required' }],
            req.id,
          ),
        );
        return;
      }

      try {
        const clientKind = requestClientKind(core, req);
        const touched =
          workspaceId === undefined
            ? await registry.resolveImplicit(workDir, clientKind)
            : await registry.touch(workspaceId);
        if (touched === undefined) {
          throw new Error2(
            ErrorCodes.WORKSPACE_NOT_FOUND,
            `workspace ${workspaceId} does not exist`,
          );
        }
        const planned =
          body.worktree === undefined
            ? undefined
            : await worktrees.planCreate(touched, body.worktree);
        const clientCustom = customSessionMetadata(body.metadata);
        const custom =
          planned === undefined
            ? clientCustom
            : withStoredSessionWorktree(clientCustom, planned.stored);
        const agentConfig = body.agent_config ?? {};
        const mainAgentBinding = await creationMainAgentBinding(core, agentConfig);
        const { profile: _profile, model: _model, thinking: _thinking, ...settings } = agentConfig;
        const appliesSettings = Object.keys(settings).some((key) => key !== 'tower_base');
        const handle = await core.accessor.get(ISessionManager).create({
          workspaceId: planned?.workspaceId ?? touched.id,
          workDir,
          environmentId: LOCAL_ENVIRONMENT_ID,
          mainAgentBinding,
          clientKind,
          prepare: async (session) => {
            if (Object.keys(custom).length > 0) {
              await session.accessor.get(ISessionMetadata).update({ custom });
            }
            if (appliesSettings) await applyAgentConfigToSession(session, settings);
          },
        });
        if (typeof body.title === 'string') {
          await handle.accessor.get(ISessionMetadata).update(
            { title: body.title, titleKind: 'custom' },
            { touchUpdatedAt: false },
          );
        }
        const session = await toLiveWireSession(core, handle);
        core.accessor
          .get(IEventService)
          .publish(
            new SessionCreated({ payload: { agentId: 'main', sessionId: session.id, session } }),
          );
        if (planned !== undefined) worktrees.start(session.id, planned);
        reply.send(okEnvelope(session, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    createRoute.path,
    createRoute.options,
    createRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );


  const getRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}',
      params: sessionIdParamSchema,
      querystring: getSessionQuerySchema,
      success: { data: sessionSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.WIRE_VERSION_TOO_LOW]: {},
      },
      description: 'Get a session by ID',
      tags: ['sessions'],
    },
    async (req, reply) => {
      const { session_id } = req.params;
      const session = await readWireSession(core, worktrees, session_id);
      if (session === undefined) {
        if (
          (req.query as { readonly hosts?: string }).hosts === 'include' &&
          hosts !== undefined
        ) {
          let unavailable = false;
          for (const source of hosts.sources()) {
            const session = await source.getSession();
            if (session === undefined) {
              unavailable = true;
              continue;
            }
            try {
              const remote = await hostGet<Session>(
                session,
                `/api/v1/sessions/${encodeURIComponent(session_id)}`,
              );
              reply.send(okEnvelope({ ...remote, host_id: source.id }, req.id));
              return;
            } catch (error) {
              if (error instanceof HostSourceError && error.code === ErrorCode.SESSION_NOT_FOUND) {
                continue;
              }
              unavailable = true;
            }
          }
          if (unavailable) {
            reply.send(
              errEnvelope(
                ErrorCode.HOST_UNAVAILABLE,
                `session ${session_id} could not be found on every host`,
                req.id,
              ),
            );
            return;
          }
        }
        reply.send(
          errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} does not exist`, req.id),
        );
        return;
      }
      reply.send(okEnvelope(session, req.id));
    },
  );
  app.get(
    getRoute.path,
    getRoute.options,
    getRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const getProfileRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/profile',
      params: sessionIdParamSchema,
      success: { data: sessionSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Get session profile',
      tags: ['sessions'],
    },
    async (req, reply) => {
      const { session_id } = req.params;
      const summary = await loadSessionSummary(core, session_id);
      if (summary === undefined) {
        reply.send(
          errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} does not exist`, req.id),
        );
        return;
      }
      const cwd = await sessionCwd(core, summary);
      if (cwd === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.SESSION_NOT_FOUND,
            `session ${session_id} has no recoverable cwd`,
            req.id,
          ),
        );
        return;
      }
      const facts = await resolveSessionFactsAsync(core, session_id);
      reply.send(okEnvelope(toWireSession(summary, cwd, facts), req.id));
    },
  );
  app.get(
    getProfileRoute.path,
    getProfileRoute.options,
    getProfileRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const updateProfileRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/profile',
      params: sessionIdParamSchema,
      body: updateSessionProfileRequestSchema,
      success: { data: updateSessionProfileResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.TOWER_MODE_INVALID]: {},
        ...agentConfigErrors,
        ...sessionConflictErrors,
      },
      description: 'Update session profile (title, metadata, agent_config)',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const { agent_config, ...profileBody } = req.body;
        const fields = await updateSessionProfile(core, session_id, profileBody);
        if (agent_config !== undefined) {
          await applySessionAgentConfig(core, session_id, agent_config);
        }
        const session = toWireSession(
          fields,
          fields.root,
          await resolveSessionFactsAsync(core, fields.id),
        );
        const liveSession = getLiveSessionById(core.accessor, fields.id);
        const agentHandle =
          liveSession === undefined ? undefined : await getOrRestoreAgent(liveSession, MAIN_AGENT_ID);
        const agent =
          agentHandle === undefined
            ? undefined
            : readAgentState(
                agentHandle,
                agentHandle.accessor.get(IAgentLoopService).snapshot().state === 'running',
              );
        if (typeof req.body.title === 'string' && req.body.title.trim().length > 0) {
          core.accessor.get(IEventService).publish(
            new SessionMetaUpdated({
              payload: {
                agentId: 'main',
                sessionId: session_id,
                title: session.title,
                patch: { title: session.title, isCustomTitle: true },
              },
            }),
          );
        }
        reply.send(okEnvelope({ session, agent }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    updateProfileRoute.path,
    updateProfileRoute.options,
    updateProfileRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const generateTitleRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/title/generate',
      params: sessionIdParamSchema,
      body: z.preprocess(
        (value) => (value === undefined ? {} : value),
        z.strictObject({
          force: z.boolean().optional(),
          source: z.enum(['user_prompts', 'first_turn', 'digest']).optional(),
        }),
      ),
      success: { data: z.object({ title: z.string() }) },
      errors: {
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.SESSION_TITLE_UNAVAILABLE]: {},
        ...sessionConflictErrors,
      },
      description: 'Generate the session title via the managed chat_title tool',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const handle = await resumeSessionById(core.accessor, session_id);
        if (handle === undefined) {
          reply.send(
            errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} not found`, req.id),
          );
          return;
        }
        const title = await handle.accessor
          .get(ISessionTitleService)
          .generateTitle({ force: req.body.force === true, source: req.body.source });
        if (title === undefined) {
          reply.send(
            errEnvelope(
              ErrorCode.SESSION_TITLE_UNAVAILABLE,
              'session title generation is unavailable (no managed OAuth login, no prompt yet, or the backend request failed)',
              req.id,
            ),
          );
          return;
        }
        reply.send(okEnvelope({ title }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    generateTitleRoute.path,
    generateTitleRoute.options,
    generateTitleRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const sessionActionRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{tail}',
      params: sessionActionTailParamSchema,
      body: sessionActionRequestSchema,
      success: {
        data: z.union([
          sessionSchema,
          compactSessionResponseSchema,
          undoSessionResponseSchema,
          sessionAbortResponseSchema,
          sessionCancelResponseSchema,
          sessionContinueResponseSchema,
          startBtwSessionResponseSchema,
          optimizePromptSessionResponseSchema,
          optimizeGoalSessionResponseSchema,
          shellCommandSessionResponseSchema,
          cancelShellCommandSessionResponseSchema,
          superAgentModeSessionResponseSchema,
          predictPromptResponseSchema,
          cancelPromptPredictionResponseSchema,
          clearPlanSessionResponseSchema,
          initSessionResponseSchema,
          archiveSessionResponseSchema,
          deleteSessionResponseSchema,
          takeoverSessionResponseSchema,
          waitSessionResponseSchema,
        ]),
      },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.SESSION_BUSY]: {},
        ...sessionConflictErrors,
        [ErrorCode.COMPACTION_UNABLE]: {},
        [ErrorCode.SESSION_UNDO_UNAVAILABLE]: {},
        [ErrorCode.SESSION_INIT_FAILED]: {},
        [ErrorCode.TURN_NOT_FOUND]: {},
        [ErrorCode.TURN_NOT_CONTINUABLE]: {},
        [ErrorCode.WORKTREE_STATE_INVALID]: {},
        [ErrorCode.PROMPT_OPTIMIZER_BUSY]: {},
        [ErrorCode.PROMPT_OPTIMIZER_DISABLED]: {},
        [ErrorCode.PROMPT_OPTIMIZER_EMPTY_DRAFT]: {},
        [ErrorCode.PROMPT_OPTIMIZER_INPUT_TOO_LONG]: {},
        [ErrorCode.PROMPT_OPTIMIZER_NO_OUTPUT]: {},
        [ErrorCode.PROMPT_OPTIMIZER_OUTPUT_TOO_LONG]: {},
        [ErrorCode.PROMPT_OPTIMIZER_TIMEOUT]: {},
        [ErrorCode.GOAL_OPTIMIZER_BUSY]: {},
        [ErrorCode.GOAL_OPTIMIZER_DISABLED]: {},
        [ErrorCode.GOAL_OPTIMIZER_EMPTY_OBJECTIVE]: {},
        [ErrorCode.GOAL_OPTIMIZER_INPUT_TOO_LONG]: {},
        [ErrorCode.GOAL_OPTIMIZER_INVALID_OUTPUT]: {},
        [ErrorCode.GOAL_OPTIMIZER_TIMEOUT]: {},
      },
      description: 'Run a session action',
      tags: ['sessions'],
      operationId: 'runSessionAction',
    },
    async (req, reply) => {
      try {
        await dispatchAction({
          tail: req.params.tail,
          actions: sessionActions,
          resourceLabel: 'session',
          extra: { core, conversations, worktrees, req, reply },
          body: req.body,
          onUnsupported: (message) => {
            reply.send(buildValidationEnvelope([{ path: 'session_id', message }], req.id));
          },
        });
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    sessionActionRoute.path,
    sessionActionRoute.options,
    sessionActionRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const listChildrenRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/children',
      params: sessionIdParamSchema,
      querystring: sessionChildrenListQueryCoercion,
      success: { data: listSessionChildrenResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'List child sessions',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const exists =
          getLiveSessionById(core.accessor, session_id) !== undefined ||
          (await core.accessor.get(ISessionIndex).get(session_id)) !== undefined;
        if (!exists) {
          throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${session_id} does not exist`);
        }

        const pageSize = req.query.page_size ?? 100;
        const wanted = pageSize + 1;
        const matched: SessionSummary[] = [];
        let before = req.query.before_id;
        while (matched.length < wanted) {
          const page = await core.accessor.get(ISessionIndex).listRecent({
            childOf: session_id,
            before,
            after: before === undefined ? req.query.after_id : undefined,
            limit: wanted - matched.length,
          });
          if (page.items.length === 0) break;
          for (const summary of page.items) {
            const { busy } = await resolveSessionFactsAsync(core, summary.id);
            if (req.query.busy !== undefined && busy !== req.query.busy) continue;
            matched.push(summary);
          }
          if (page.nextCursor === undefined) break;
          before = page.nextCursor;
        }

        const roots = new Map(
          (await core.accessor.get(IProjectService).list()).map((w) => [w.id, w.root]),
        );
        const items = await Promise.all(
          matched
            .slice(0, pageSize)
            .map(async (summary) =>
              toWireSession(
                summary,
                summary.cwd ?? roots.get(summary.projectId) ?? '',
                await resolveSessionFactsAsync(core, summary.id),
              ),
            ),
        );
        reply.send(okEnvelope({ items, has_more: matched.length > pageSize }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    listChildrenRoute.path,
    listChildrenRoute.options,
    listChildrenRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const createChildRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/children',
      params: sessionIdParamSchema,
      body: createSessionChildRequestSchema,
      success: { data: sessionSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.SESSION_BUSY]: {},
        ...sessionConflictErrors,
      },
      description: 'Create a child session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const lease = await programForSession(core.accessor, session_id);
        if (lease === undefined) {
          throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${session_id} does not exist`);
        }
        try {
          const meta = await core.accessor.get(ISessionManager).createChild({
            sourceSessionId: session_id,
            title: req.body.title,
            metadata: req.body.metadata,
            clientKind: requestClientKind(core, req),
          });
          const session = toWireSession(
            { ...meta, projectId: lease.instance.program.workspaceId },
            meta.cwd ?? '',
            resolveSessionFacts(core, meta.id),
          );
          core.accessor
            .get(IEventService)
            .publish(
              new SessionCreated({ payload: { agentId: 'main', sessionId: session.id, session } }),
            );
          reply.send(okEnvelope(session, req.id));
        } finally {
          lease.dispose();
        }
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    createChildRoute.path,
    createChildRoute.options,
    createChildRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const goalRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/goal',
      params: sessionIdParamSchema,
      success: { data: getSessionGoalResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Get the current session goal (null when none is active)',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const goal = await core.accessor.get(ISessionLegacyService).goal(session_id);
        reply.send(
          okEnvelope(
            goal === null ? null : { ...goal, status: projectGoalStatus(goal.status) },
            req.id,
          ),
        );
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    goalRoute.path,
    goalRoute.options,
    goalRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const editGoalRoute = defineRoute(
    {
      method: 'PATCH',
      path: '/sessions/{session_id}/goal',
      params: sessionIdParamSchema,
      body: editSessionGoalRequestSchema,
      success: { data: editSessionGoalResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.GOAL_NOT_FOUND]: {},
        [ErrorCode.GOAL_STATUS_INVALID]: {},
        [ErrorCode.GOAL_OBJECTIVE_EMPTY]: {},
        [ErrorCode.GOAL_OBJECTIVE_TOO_LONG]: {},
      },
      description: 'Edit the objective of the current session goal in place',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const { session_id } = req.params;
        const session = await resumeSessionById(core.accessor, session_id);
        if (session === undefined) {
          throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${session_id} does not exist`);
        }
        const agent = await ensureMainAgent(session);
        const goal = await agent.accessor
          .get(IAgentGoalService)
          .editGoalObjective({
            objective: req.body.objective,
            ...(req.body.completion_criterion === undefined
              ? {}
              : { completionCriterion: req.body.completion_criterion }),
          });
        reply.send(
          okEnvelope(
            goal === null ? null : { ...goal, status: projectGoalStatus(goal.status) },
            req.id,
          ),
        );
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.patch(
    editGoalRoute.path,
    editGoalRoute.options,
    editGoalRoute.handler as Parameters<SessionRouteHost['patch']>[2],
  );

  const sessionWarningsRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/warnings',
      params: sessionIdParamSchema,
      success: { data: sessionWarningsResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Get session-level warnings (e.g. oversized AGENTS.md)',
      tags: ['sessions'],
    },
    async (req, reply) => {
      const { session_id } = req.params;
      const session = await resumeSessionById(core.accessor, session_id);
      if (session === undefined) {
        reply.send(
          errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} does not exist`, req.id),
        );
        return;
      }
      try {
        const agent = await ensureMainAgent(session);
        const profile = agent.accessor.get(IAgentProfileService);
        const agentsMdWarning = profile.getAgentsMdWarning();
        const warnings = [
          ...(agentsMdWarning === undefined
            ? []
            : [{ code: 'agents-md-oversized', message: agentsMdWarning, severity: 'warning' as const }]),
          ...profile.getManagedFallbackWarnings().map((message) => ({
            code: 'managed-policy-fallback',
            message,
            severity: 'warning' as const,
          })),
        ];
        reply.send(okEnvelope({ warnings }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    sessionWarningsRoute.path,
    sessionWarningsRoute.options,
    sessionWarningsRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const sessionSpecRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/spec',
      params: sessionIdParamSchema,
      success: { data: sessionSpecResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Get the current spec workflow status for a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveMainAgent(core, req.params.session_id);
        reply.send(okEnvelope(await readSessionSpec(agent), req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    sessionSpecRoute.path,
    sessionSpecRoute.options,
    sessionSpecRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const sessionSpecResumeRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/spec::resume',
      params: sessionIdParamSchema,
      success: { data: sessionSpecResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Resume a blocked spec-goal run for a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveMainAgent(core, req.params.session_id);
        await agent.accessor.get(IAgentSpecService).resume();
        reply.send(okEnvelope(await readSessionSpec(agent), req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    sessionSpecResumeRoute.path,
    sessionSpecResumeRoute.options,
    sessionSpecResumeRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const sessionTowerStatusRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/tower',
      params: sessionIdParamSchema,
      success: { data: sessionTowerStatusResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.TOWER_MODE_INVALID]: {},
      },
      description: 'Get the Tower status summary for a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        if (!isTowerFeatureAssembled(core.accessor.get(IFlagService))) {
          throw new Error2(
            ErrorCodes.SESSION_TOWER_MODE_INVALID,
            'the tower experiment is disabled',
          );
        }
        const agent = await resolveMainAgent(core, req.params.session_id);
        const status = await readTowerStatusSummary({
          active: agent.accessor.get(IAgentTowerService).isActive,
          cwd: agent.accessor.get(ISessionContext).cwd,
          agentId: MAIN_AGENT_ID,
          tasks: agent.accessor.get(IAgentTaskService),
          concurrency: () => agent.accessor.get(ITowerRateLimitService).snapshot(),
        });
        reply.send(okEnvelope({ status }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    sessionTowerStatusRoute.path,
    sessionTowerStatusRoute.options,
    sessionTowerStatusRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const sessionHelloWorldRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions/{session_id}/hello-world',
      params: sessionIdParamSchema,
      success: { data: sessionHelloWorldResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Get the current Hello World workflow run state for a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveMainAgent(core, req.params.session_id);
        const hw = agent.accessor.get(IAgentHelloWorldService);
        reply.send(
          okEnvelope(
            {
              active: hw.isActive,
              run: hw.run
                ? {
                    ...hw.run,
                    items: [...hw.run.items],
                    waivers: [...hw.run.waivers],
                  }
                : null,
            },
            req.id,
          ),
        );
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    sessionHelloWorldRoute.path,
    sessionHelloWorldRoute.options,
    sessionHelloWorldRoute.handler as Parameters<SessionRouteHost['get']>[2],
  );

  const advanceHelloWorldRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/hello-world::stage',
      params: sessionIdParamSchema,
      body: advanceHelloWorldRequestSchema,
      success: { data: sessionHelloWorldResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Advance the Hello World workflow stage in a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveMainAgent(core, req.params.session_id);
        const hw = agent.accessor.get(IAgentHelloWorldService);
        hw.advance(req.body.stage);
        reply.send(
          okEnvelope(
            {
              active: hw.isActive,
              run: hw.run
                ? {
                    ...hw.run,
                    items: [...hw.run.items],
                    waivers: [...hw.run.waivers],
                  }
                : null,
            },
            req.id,
          ),
        );
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    advanceHelloWorldRoute.path,
    advanceHelloWorldRoute.options,
    advanceHelloWorldRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );

  const waiveHelloWorldRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/hello-world::waive',
      params: sessionIdParamSchema,
      body: waiveHelloWorldRequestSchema,
      success: { data: sessionHelloWorldResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.SESSION_NOT_FOUND]: {},
      },
      description: 'Waive a checklist item in the Hello World workflow for a session',
      tags: ['sessions'],
    },
    async (req, reply) => {
      try {
        const agent = await resolveMainAgent(core, req.params.session_id);
        const hw = agent.accessor.get(IAgentHelloWorldService);
        hw.waive(req.body.item);
        reply.send(
          okEnvelope(
            {
              active: hw.isActive,
              run: hw.run
                ? {
                    ...hw.run,
                    items: [...hw.run.items],
                    waivers: [...hw.run.waivers],
                  }
                : null,
            },
            req.id,
          ),
        );
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    waiveHelloWorldRoute.path,
    waiveHelloWorldRoute.options,
    waiveHelloWorldRoute.handler as Parameters<SessionRouteHost['post']>[2],
  );
}

type SessionAction =
  | 'fork'
  | 'compact'
  | 'undo'
  | 'abort'
  | 'cancel'
  | 'wait'
  | 'continue'
  | 'btw'
  | 'optimize'
  | 'optimize-goal'
  | 'shell'
  | 'cancel-shell'
  | 'superagent-mode'
  | 'predict-prompt'
  | 'cancel-prompt-prediction'
  | 'clear-plan'
  | 'init'
  | 'restore'
  | 'archive'
  | 'delete'
  | 'reload'
  | 'move'
  | 'takeover';

interface SessionActionExtra {
  readonly core: Scope;
  readonly conversations: ConversationService;
  readonly worktrees: SessionWorktreeService;
  readonly req: { readonly id: string; readonly headers: Record<string, unknown> };
  readonly reply: { readonly send: (payload: unknown) => unknown };
}

interface DisconnectObservableReply {
  readonly raw?: {
    readonly writableFinished?: boolean;
    readonly destroyed?: boolean;
    once(event: 'close', listener: () => void): unknown;
    off(event: 'close', listener: () => void): unknown;
  };
}

type SessionActionCtx<TBody = unknown> = SessionActionExtra & {
  readonly id: string;
  readonly body: TBody;
};

const sessionActions: ActionTable<SessionAction, SessionActionExtra> = {
  fork: { body: forkSessionRequestSchema, handle: forkSessionAction },
  compact: { body: compactSessionRequestSchema, handle: compactSessionAction },
  undo: { body: undoSessionRequestSchema, handle: undoSessionAction },
  abort: { handle: abortSessionAction },
  cancel: { body: cancelSessionRequestSchema, handle: cancelSessionAction },
  wait: { body: waitSessionRequestSchema, handle: waitSessionAction },
  continue: { handle: continueSessionAction },
  btw: { handle: btwSessionAction },
  optimize: { body: optimizePromptSessionRequestSchema, handle: optimizePromptSessionAction },
  'optimize-goal': {
    body: optimizeGoalSessionRequestSchema,
    handle: optimizeGoalSessionAction,
  },
  shell: { body: shellCommandSessionRequestSchema, handle: shellCommandSessionAction },
  'cancel-shell': {
    body: cancelShellCommandSessionRequestSchema,
    handle: cancelShellCommandSessionAction,
  },
  'superagent-mode': {
    body: superAgentModeSessionRequestSchema,
    handle: superAgentModeSessionAction,
  },
  'predict-prompt': {
    body: predictPromptRequestSchema,
    handle: predictPromptAction,
  },
  'cancel-prompt-prediction': {
    body: cancelPromptPredictionRequestSchema,
    handle: cancelPromptPredictionAction,
  },
  'clear-plan': { handle: clearPlanSessionAction },
  init: { handle: initSessionAction },
  restore: { handle: restoreSessionAction },
  archive: { handle: archiveSessionAction },
  delete: { body: deleteSessionRequestSchema, handle: deleteSessionAction },
  reload: { handle: reloadSessionAction },
  move: { body: moveSessionRequestSchema, handle: moveSessionAction },
  takeover: { handle: takeoverSessionAction },
};

async function forkSessionAction(
  ctx: SessionActionCtx<z.infer<typeof forkSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body, worktrees } = ctx;
  const lease = await programForSession(core.accessor, id);
  if (lease === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  try {
    if ((await worktrees.read(id))?.setup.status === 'running') {
      throw stateInvalid('wait for worktree setup to finish before forking this session');
    }
    const forked = await core.accessor.get(ISessionManager).fork({
      sourceSessionId: id,
      title: body.title,
      metadata: body.metadata,
      turnIndex: body.turn_index,
      clientKind: requestClientKind(core, req),
    });
    const inherited = storedSessionWorktree(forked.custom);
    const meta =
      inherited?.held_prompt === undefined
        ? forked
        : ((await patchSessionMetadata(core.accessor, forked.id, (current) => ({
            custom: withStoredSessionWorktree(current.custom, withoutHeldPrompt(inherited)),
          }))) ?? forked);
    const workspaceId = lease.instance.program.workspaceId;
    const session = toWireSession(
      { ...meta, projectId: workspaceId, workspaceRoot: await workspaceRootOf(core, workspaceId) },
      meta.cwd ?? '',
      resolveSessionFacts(core, meta.id),
    );
    core.accessor
      .get(IEventService)
      .publish(
        new SessionCreated({ payload: { agentId: 'main', sessionId: session.id, session } }),
      );
    requestLog(req)?.info(
      { session_id: id, action: 'fork', new_session_id: session.id },
      'session action completed',
    );
    reply.send(okEnvelope(session, req.id));
  } finally {
    lease.dispose();
  }
}

async function compactSessionAction(
  ctx: SessionActionCtx<z.infer<typeof compactSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const ack = await reloadOnStale(core.accessor, id, async () => {
    const agent = await resolveMainAgent(core, id);
    return agent.accessor
      .get(IAgentFullCompactionService)
      .submitManual({
        ...(body.prompt_id === undefined ? {} : { promptId: body.prompt_id }),
        instruction: normalizeOptional(body.instruction),
      });
  });
  requestLog(req)?.info(
    { session_id: id, action: 'compact', accepted_as: ack.acceptedAs },
    'session action completed',
  );
  reply.send(okEnvelope({ accepted_as: ack.acceptedAs, prompt_id: ack.promptId }, req.id));
}

async function undoSessionAction(
  ctx: SessionActionCtx<z.infer<typeof undoSessionRequestSchema>>,
): Promise<void> {
  const { core, conversations, req, reply, id, body } = ctx;
  const removed = await reloadOnStale(
    core.accessor,
    id,
    async () => (await conversations.feed(id, body.agent_id ?? MAIN_AGENT_ID)).undo(body.turn_id),
    { retry: false },
  );
  requestLog(req)?.info({ session_id: id, action: 'undo' }, 'session action completed');
  reply.send(okEnvelope({ removed_turn_ids: removed }, req.id));
}

async function abortSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const agent = await resolveMainAgent(core, id);
  agent.accessor.get(IAgentLoopService).cancel();
  requestLog(req)?.info({ session_id: id, action: 'abort' }, 'session action completed');
  reply.send(okEnvelope({ aborted: true }, req.id));
}

async function cancelSessionAction(
  ctx: SessionActionCtx<z.infer<typeof cancelSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const targetAgentId = body.agent_id ?? MAIN_AGENT_ID;
  let live = getLiveSessionById(core.accessor, id);
  if (live === undefined) {
    try {
      await core.accessor.get(ISessionManager).whenResumeSettled(id);
    } catch {}
    live = getLiveSessionById(core.accessor, id);
  }
  if (live === undefined) {
    const summary = await core.accessor.get(ISessionIndex).get(id);
    if (summary === undefined) {
      throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
    }
    if (targetAgentId !== MAIN_AGENT_ID) {
      const docs = core.accessor.get(IAtomicDocumentStore);
      const metaScope = sessionScopeOf(
        workspacePersistenceScope(
          core.accessor.get(IBootstrapService).scope('sessions'),
          summary.projectId,
        ),
        id,
      );
      const raw =
        (await docs.get<SessionMeta>(metaScope, 'state.json')) ??
        (await docs.get<SessionMeta>(legacySessionMetaScopeOf(metaScope), 'state.json'));
      if (raw?.agents?.[targetAgentId] === undefined) {
        throw new Error2(ErrorCodes.AGENT_NOT_FOUND, `agent ${targetAgentId} does not exist`);
      }
    }
    requestLog(req)?.info(
      { session_id: id, action: 'cancel', cancelled: false },
      'session action completed',
    );
    reply.send(okEnvelope({ cancelled: false }, req.id));
    return;
  }

  const lifecycle = live.accessor.get(IAgentLifecycleService);
  const agent = lifecycle.handleOf(targetAgentId);
  if (targetAgentId !== MAIN_AGENT_ID && agent === undefined) {
    const persisted = (await live.accessor.get(ISessionMetadata).read()).agents?.[targetAgentId];
    if (persisted === undefined) {
      throw new Error2(ErrorCodes.AGENT_NOT_FOUND, `agent ${targetAgentId} does not exist`);
    }
    requestLog(req)?.info(
      {
        session_id: id,
        action: 'cancel',
        agent_id: targetAgentId,
        include_background: body.include_background === true,
        cancelled: false,
      },
      'session action completed',
    );
    reply.send(okEnvelope({ cancelled: false }, req.id));
    return;
  }

  let cancelled = agent !== undefined ? agent.accessor.get(IAgentLoopService).cancel() : false;
  if (body.include_background === true) {
    const handles: IAgentScopeHandle[] = [];
    if (body.agent_id !== undefined) {
      if (agent !== undefined) handles.push(agent);
    } else {
      for (const context of lifecycle.list()) {
        const handle = lifecycle.handleOf(context.agentId);
        if (handle !== undefined) handles.push(handle);
      }
    }
    for (const handle of handles) {
      const taskService = handle.accessor.get(IAgentTaskService);
      for (const task of taskService.list(true)) {
        if (task.detached) {
          await taskService.stopByUser(task.taskId);
          cancelled = true;
        }
      }
    }
  }

  requestLog(req)?.info(
    {
      session_id: id,
      action: 'cancel',
      agent_id: targetAgentId,
      include_background: body.include_background === true,
      cancelled,
    },
    'session action completed',
  );
  reply.send(okEnvelope({ cancelled }, req.id));
}

async function readWaitSnapshot(
  core: Scope,
  id: string,
): Promise<{
  session: Session;
  pendingInteractions: PendingInteraction[];
  live: ISessionScopeHandle | undefined;
}> {
  const live = getLiveSessionById(core.accessor, id);
  const pendingInteractions = listPendingInteractions(id);
  let baseSession: Session;
  if (live !== undefined) {
    baseSession = await toLiveWireSession(core, live);
  } else {
    const summary = await core.accessor.get(ISessionIndex).get(id);
    if (summary === undefined) {
      throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
    }
    const cwd =
      summary.cwd ?? (await core.accessor.get(IProjectService).get(summary.projectId))?.root;
    if (cwd === undefined) {
      throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} has no recoverable cwd`);
    }
    baseSession = toWireSession(
      { ...summary, workspaceRoot: await workspaceRootOf(core, summary.projectId) },
      cwd,
      await resolveSessionFactsAsync(core, id),
    );
  }
  const session =
    pendingInteractions.length > 0 && baseSession.pending_interaction === 'none'
      ? { ...baseSession, pending_interaction: pendingInteractions[0]!.kind }
      : baseSession;
  return { session, pendingInteractions, live };
}

async function persistSessionWrites(live: ISessionScopeHandle | undefined): Promise<void> {
  if (live === undefined) return;
  const agents = live.accessor.get(IAgentLifecycleService);
  for (const agent of agents.list()) {
    await agents.handleOf(agent.agentId)?.accessor.get(IWireService).flush();
  }
  await drainSessionMetadataWrites();
}

async function waitSessionAction(
  ctx: SessionActionCtx<z.infer<typeof waitSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const timeoutMs = body.timeout_ms ?? DEFAULT_SESSION_WAIT_TIMEOUT_MS;
  let onStopPoint: () => void = () => undefined;
  const watchedSession = getLiveSessionById(core.accessor, id);
  const stopPoint =
    watchedSession === undefined
      ? undefined
      : watchSessionStopPoint(watchedSession, id, () => onStopPoint());
  const atStopPoint = (
    session: Session,
    pendingInteractions: readonly PendingInteraction[],
  ): boolean =>
    pendingInteractions.length > 0 ||
    (stopPoint?.reached() ?? (!session.busy || session.pending_interaction !== 'none'));
  try {
    const initial = await readWaitSnapshot(core, id);
    if (atStopPoint(initial.session, initial.pendingInteractions)) {
      await persistSessionWrites(initial.live);
      reply.send(
        okEnvelope(
          {
            session: initial.session,
            pending_interactions: initial.pendingInteractions,
            timed_out: false,
          },
          req.id,
        ),
      );
      return;
    }
    const external =
      initial.live === undefined
        ? externalWatcherForCore(core)?.inspectExternalHolder(id)
        : undefined;
    if (timeoutMs === 0 || (initial.live === undefined && external === undefined)) {
      reply.send(
        okEnvelope(
          {
            session: initial.session,
            pending_interactions: initial.pendingInteractions,
            timed_out: initial.live !== undefined || external !== undefined,
          },
          req.id,
        ),
      );
      return;
    }

    const raw = (reply as unknown as DisconnectObservableReply).raw;
    let outcome: 'settled' | 'timeout' | 'aborted';
    if (initial.live === undefined) {
      outcome = await waitForExternalSession(core, id, timeoutMs, raw);
    } else {
      outcome = await new Promise<'settled' | 'timeout' | 'aborted'>((resolve) => {
        let done = false;
        const disposables: IDisposable[] = [];
        const onClose = (): void => {
          if (raw?.writableFinished === true) return;
          finish('aborted');
        };
        const finish = (result: 'settled' | 'timeout' | 'aborted'): void => {
          if (done) return;
          done = true;
          onStopPoint = () => undefined;
          raw?.off('close', onClose);
          for (const disposable of disposables.splice(0)) disposable.dispose();
          resolve(result);
        };
        raw?.once('close', onClose);
        if (raw?.destroyed === true && !raw.writableFinished) {
          finish('aborted');
          return;
        }
        onStopPoint = () => finish('settled');
        disposables.push(
          followSessionLifecycles(core.accessor, (service) => {
            const closeSub = service.onDidCloseSession((event) => {
              if (event.sessionId === id) finish('settled');
            });
            const archiveSub = service.onDidArchiveSession((event) => {
              if (event.sessionId === id) finish('settled');
            });
            return {
              dispose: () => {
                closeSub.dispose();
                archiveSub.dispose();
              },
            };
          }),
        );
        const deleteSub = core.accessor.get(ISessionManager).onWillDeleteSession?.((event) => {
          if (event.sessionId === id) finish('settled');
        });
        if (deleteSub !== undefined) disposables.push(deleteSub);
        const timer = setTimeout(() => finish('timeout'), timeoutMs);
        disposables.push(toDisposable(() => clearTimeout(timer)));
        if (atStopPoint(initial.session, listPendingInteractions(id))) finish('settled');
      });
    }

    if (outcome === 'aborted') return;
    const after = await readWaitSnapshot(core, id);
    const settled = outcome === 'settled' || atStopPoint(after.session, after.pendingInteractions);
    if (settled) await persistSessionWrites(after.live);
    reply.send(
      okEnvelope(
        {
          session: after.session,
          pending_interactions: after.pendingInteractions,
          timed_out: !settled,
        },
        req.id,
      ),
    );
  } finally {
    stopPoint?.dispose();
  }
}

const EXTERNAL_WAIT_POLL_MS = 200;

async function waitForExternalSession(
  core: Scope,
  id: string,
  timeoutMs: number,
  raw: DisconnectObservableReply['raw'],
): Promise<'settled' | 'timeout' | 'aborted'> {
  const watcher = externalWatcherForCore(core);
  if (watcher === undefined) return 'settled';
  let aborted = false;
  const onClose = (): void => {
    if (raw?.writableFinished === true) return;
    aborted = true;
  };
  raw?.once('close', onClose);
  try {
    if (raw?.destroyed === true && !raw.writableFinished) return 'aborted';
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      if (aborted) return 'aborted';
      const facts = await watcher.resolveFacts(id);
      if (facts === undefined) return 'settled';
      if (!facts.busy || facts.pendingInteraction !== 'none') return 'settled';
      const remaining = deadline - Date.now();
      if (remaining <= 0) return 'timeout';
      await new Promise<void>((resolve) => {
        setTimeout(resolve, Math.min(EXTERNAL_WAIT_POLL_MS, remaining));
      });
    }
  } finally {
    raw?.off('close', onClose);
  }
}

const CONTINUE_INTERRUPTED_REMINDER =
  'No new user message was sent. Continue the interrupted work from where it stopped; do not repeat steps that already completed.';

async function continueSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, conversations, req, reply, id } = ctx;
  await reloadOnStale(core.accessor, id, async () => {
    const session = await resumeSessionById(core.accessor, id);
    if (session === undefined) {
      throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
    }
    const agent = await ensureMainAgent(session);
    const loop = agent.accessor.get(IAgentLoopService);
    await loop.ready();

    const assertIdle = (): void => {
      const snap = loop.snapshot();
      const compaction = agent.accessor.get(IAgentFullCompactionService);
      const compacting = compaction.compacting !== null || compaction.pendingManual !== null;
      if (snap.state === 'running' || snap.paused || snap.hasPendingRequests || compacting) {
        throw new Error2(ErrorCodes.SESSION_BUSY, `session ${id} is currently busy`);
      }
    };

    assertIdle();
    session.accessor.get(ISessionRunGate).begin();
    const feed = await conversations.feed(id, MAIN_AGENT_ID);

    const resolveContinuableState = (): {
      continuable: boolean;
      ownerPromptId?: string;
    } => {
      if (feed.hasTrailingRejectedPrompt()) {
        return { continuable: false };
      }
      const turns = feed.turns();
      const latestTurn = turns.findLast((turn) => turn.kind === 'agent');
      if (latestTurn === undefined) {
        return { continuable: false };
      }
      let ownerPromptId = feed.latestPromptId();
      if (ownerPromptId === undefined) {
        const firstItem = latestTurn.items[0];
        if (firstItem?.type === 'notification') {
          ownerPromptId = firstItem.item_id;
        }
      }
      if (ownerPromptId === undefined) {
        for (let i = turns.length - 1; i >= 0; i -= 1) {
          for (let j = turns[i]!.items.length - 1; j >= 0; j -= 1) {
            const item = turns[i]!.items[j]!;
            if (item.type === 'user_message' && item.prompt_ids.length > 0) {
              ownerPromptId = item.prompt_ids.at(-1);
              break;
            }
          }
          if (ownerPromptId !== undefined) break;
        }
      }
      return {
        continuable:
          latestTurn.status === 'ended' &&
          (latestTurn.outcome === 'interrupted' ||
            (latestTurn.outcome === 'failed' && latestTurn.end_reason !== 'blocked')),
        ownerPromptId,
      };
    };

    if (!resolveContinuableState().continuable) {
      throw new Error2(
        ErrorCodes.TURN_NOT_CONTINUABLE,
        `session ${id} has no interrupted or failed turn to continue`,
      );
    }

    const sessionModel = loop.getModel();
    await core.accessor.get(IAuthSummaryService).ensureReady(sessionModel || undefined);

    assertIdle();
    session.accessor.get(ISessionRunGate).begin();
    const finalState = resolveContinuableState();
    if (!finalState.continuable) {
      throw new Error2(
        ErrorCodes.TURN_NOT_CONTINUABLE,
        `session ${id} has no interrupted or failed turn to continue`,
      );
    }

    loop.continueTurn([
      historyEntryFromContext({
        role: 'user',
        content: [{ type: 'text', text: wrapSystemReminder(CONTINUE_INTERRUPTED_REMINDER) }],
        toolCalls: [],
        origin: {
          kind: 'injection',
          variant: 'turn_continue',
          ownerPromptId: finalState.ownerPromptId,
        },
      }),
    ]);
    requestLog(req)?.info({ session_id: id, action: 'continue' }, 'session action completed');
    reply.send(okEnvelope({ continued: true }, req.id));
  });
}

async function btwSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const session = await resumeSessionById(core.accessor, id);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  const agent = await ensureMainAgent(session);
  const sessionModel = agent.accessor.get(IAgentProfileService).getModel();
  await core.accessor.get(IAuthSummaryService).ensureReady(sessionModel || undefined);
  const agentId = await session.accessor.get(ISessionBtwService).start();
  reply.send(okEnvelope({ agent_id: agentId }, req.id));
}

function loadedPromptPredictionService(core: Scope, id: string): ISessionPromptPredictionService | undefined {
  const session = getLiveSessionById(core.accessor, id);
  return session?.accessor.get(ISessionPromptPredictionService);
}

async function predictPromptAction(
  ctx: SessionActionCtx<z.infer<typeof predictPromptRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const service = loadedPromptPredictionService(core, id);
  if (service === undefined) {
    reply.send(okEnvelope(predictPromptResponseSchema.parse({ prediction: null }), req.id));
    return;
  }
  const raw = (reply as unknown as DisconnectObservableReply).raw;
  let disconnected = false;
  const onClose = (): void => {
    if (raw?.writableFinished === true) return;
    disconnected = true;
    service.cancel(body.prediction_id, 'disconnect');
  };
  raw?.once('close', onClose);
  try {
    if (disconnected || raw?.destroyed === true) return;
    const prediction = await service.predict({
      predictionId: body.prediction_id,
      expectedTurnId: body.expected_turn_id,
    });
    if (!disconnected) {
      reply.send(okEnvelope(predictPromptResponseSchema.parse({ prediction }), req.id));
    }
  } finally {
    raw?.off('close', onClose);
  }
}

async function cancelPromptPredictionAction(
  ctx: SessionActionCtx<z.infer<typeof cancelPromptPredictionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const service = loadedPromptPredictionService(core, id);
  const cancelled = service?.cancel(body.prediction_id, body.reason) ?? false;
  reply.send(okEnvelope(cancelPromptPredictionResponseSchema.parse({ cancelled }), req.id));
}

async function optimizePromptSessionAction(
  ctx: SessionActionCtx<z.infer<typeof optimizePromptSessionRequestSchema>>,
): Promise<void> {  const { core, req, reply, id, body } = ctx;
  const session = await resumeSessionById(core.accessor, id);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  await ensureMainAgent(session);
  const abort = new AbortController();
  const raw = (reply as unknown as DisconnectObservableReply).raw;
  const onClose = (): void => {
    if (raw?.writableFinished === true) return;
    abort.abort();
  };
  raw?.once('close', onClose);
  try {
    const prompt = await session.accessor.get(ISessionPromptOptimizerService).optimize(
      body.text,
      {
        cwd: session.accessor.get(ISessionContext).cwd,
        recentTurns: body.recent_turns,
        sessionKey: id,
        timeoutMs: body.timeout_ms,
        thinking: body.thinking,
      },
      abort.signal,
    );
    requestLog(req)?.info({ session_id: id, action: 'optimize' }, 'session action completed');
    reply.send(okEnvelope({ prompt }, req.id));
  } finally {
    raw?.off('close', onClose);
  }
}

async function optimizeGoalSessionAction(
  ctx: SessionActionCtx<z.infer<typeof optimizeGoalSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const session = await resumeSessionById(core.accessor, id);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  await ensureMainAgent(session);
  const abort = new AbortController();
  const raw = (reply as unknown as DisconnectObservableReply).raw;
  const onClose = (): void => {
    if (raw?.writableFinished === true) return;
    abort.abort();
  };
  raw?.once('close', onClose);
  try {
    const result = await session.accessor.get(ISessionGoalOptimizerService).optimize(
      {
        objective: body.objective,
        ...(body.completion_criterion === undefined
          ? {}
          : { completionCriterion: body.completion_criterion }),
        ...(body.answers === undefined
          ? {}
          : {
              answers: body.answers.map((answer) => ({
                questionId: answer.question_id,
                answers: answer.answers,
              })),
            }),
      },
      {
        cwd: session.accessor.get(ISessionContext).cwd,
        sessionKey: id,
        timeoutMs: body.timeout_ms,
        thinking: body.thinking,
      },
      abort.signal,
    );
    requestLog(req)?.info({ session_id: id, action: 'optimize-goal' }, 'session action completed');
    reply.send(
      okEnvelope(
        result.kind === 'questions'
          ? {
              kind: 'questions',
              questions: result.questions.map((question) => ({
                id: question.id,
                question: question.question,
                ...(question.header === undefined ? {} : { header: question.header }),
                ...(question.multiSelect === undefined ? {} : { multi_select: question.multiSelect }),
                ...(question.allowOther === undefined ? {} : { allow_other: question.allowOther }),
                options: question.options.map((option) => ({
                  id: option.id,
                  label: option.label,
                  ...(option.description === undefined ? {} : { description: option.description }),
                })),
              })),
            }
          : {
              kind: 'result',
              objective: result.objective,
              ...(result.completionCriterion === undefined
                ? {}
                : { completion_criterion: result.completionCriterion }),
            },
        req.id,
      ),
    );
  } finally {
    raw?.off('close', onClose);
  }
}

async function shellCommandSessionAction(
  ctx: SessionActionCtx<z.infer<typeof shellCommandSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const agent = await resolveMainAgent(core, id);
  const result = await agent.accessor.get(IAgentShellCommandService).run({
    command: body.command,
    commandId: body.command_id,
  });
  requestLog(req)?.info({ session_id: id, action: 'shell' }, 'session action completed');
  reply.send(
    okEnvelope(
      {
        stdout: result.stdout,
        stderr: result.stderr,
        is_error: result.isError,
        backgrounded: result.backgrounded,
      },
      req.id,
    ),
  );
}

async function cancelShellCommandSessionAction(
  ctx: SessionActionCtx<z.infer<typeof cancelShellCommandSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const agent = await resolveMainAgent(core, id);
  agent.accessor.get(IAgentShellCommandService).cancel(body.command_id);
  requestLog(req)?.info({ session_id: id, action: 'cancel-shell' }, 'session action completed');
  reply.send(okEnvelope({ cancelled: true as const }, req.id));
}

async function superAgentModeSessionAction(
  ctx: SessionActionCtx<z.infer<typeof superAgentModeSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const agent = await resolveMainAgent(core, id);
  const mode = agent.accessor.get(IAgentSuperAgentModeService);
  if (body.enabled === undefined) {
    reply.send(okEnvelope({ enabled: mode.isActive }, req.id));
    return;
  }
  let reason: string | undefined;
  if (body.enabled) {
    const result = await mode.enter();
    reason = result.reason;
  } else {
    await mode.exit();
  }
  requestLog(req)?.info({ session_id: id, action: 'superagent-mode' }, 'session action completed');
  reply.send(
    okEnvelope(
      {
        enabled: mode.isActive,
        ...(reason === undefined ? {} : { reason }),
      },
      req.id,
    ),
  );
}

async function clearPlanSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const agent = await resolveMainAgent(core, id);
  await agent.accessor.get(IAgentPlanService).clear();
  requestLog(req)?.info({ session_id: id, action: 'clear-plan' }, 'session action completed');
  reply.send(okEnvelope({ cleared: true as const }, req.id));
}

async function initSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const session = await resumeSessionById(core.accessor, id);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  await ensureMainAgent(session);
  await session.accessor.get(ISessionInitService).generateAgentsMd();
  requestLog(req)?.info({ session_id: id, action: 'init' }, 'session action completed');
  reply.send(okEnvelope({ initialized: true as const }, req.id));
}

async function restoreSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const restored = await core.accessor.get(ISessionManager).restore(id);
  if (restored === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  const session = await toLiveWireSession(core, restored);
  requestLog(req)?.info({ session_id: id, action: 'restore' }, 'session action completed');
  reply.send(okEnvelope(session, req.id));
}

async function archiveSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const summary = await core.accessor.get(ISessionManager).status(id);
  if (summary === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  await setSessionArchived(core.accessor, id, true);
  requestLog(req)?.info({ session_id: id, action: 'archive' }, 'session action completed');
  reply.send(okEnvelope({ archived: true }, req.id));
}

async function moveSessionAction(
  ctx: SessionActionCtx<z.infer<typeof moveSessionRequestSchema>>,
): Promise<void> {
  const { core, req, reply, id, body } = ctx;
  const manager = core.accessor.get(ISessionManager);
  const summary = await manager.status(id);
  if (summary === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  const handle = await manager.moveToWorkDir({
    sessionId: id,
    workDir: body.work_dir,
    workspaceId: summary.projectId,
  });
  const session = await toLiveWireSession(core, handle);
  requestLog(req)?.info({ session_id: id, action: 'move' }, 'session action completed');
  reply.send(okEnvelope(session, req.id));
}

async function takeoverSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const summary = await core.accessor.get(ISessionManager).status(id);
  if (summary === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  core.accessor.get(ISessionLockService).takeover(id);
  externalWatcherForCore(core)?.notifyLockReleased(id);
  requestLog(req)?.info({ session_id: id, action: 'takeover' }, 'session action completed');
  reply.send(okEnvelope({ taken_over: true }, req.id));
}

async function deleteSessionAction(
  ctx: SessionActionCtx<z.infer<typeof deleteSessionRequestSchema>>,
): Promise<void> {
  const { core, worktrees, req, reply, id, body } = ctx;
  await worktrees.stopSetup(id);
  const directory =
    body.remove_worktree === true
      ? (await core.accessor.get(ISessionIndex).get(id))?.cwd
      : undefined;
  await core.accessor.get(ISessionManager).delete(id);
  const worktree =
    directory === undefined
      ? undefined
      : await worktrees.inventory.removeAfterSessionDeletion(directory, body.delete_branch === true);
  requestLog(req)?.info(
    { session_id: id, action: 'delete', worktree: worktree?.outcome },
    'session action completed',
  );
  reply.send(okEnvelope({ deleted: true, worktree }, req.id));
}

async function reloadSessionAction(ctx: SessionActionCtx): Promise<void> {
  const { core, req, reply, id } = ctx;
  const live = getLiveSessionById(core.accessor, id);
  const indexEntry =
    live === undefined ? await core.accessor.get(ISessionIndex).get(id) : undefined;
  if (live !== undefined) {
    const agentLifecycle = live.accessor.get(IAgentLifecycleService);
    for (const agent of agentLifecycle.list()) {
      const agentHandle = agentLifecycle.handleOf(agent.agentId);
      if (agentHandle === undefined) continue;
      if (agentHandle.accessor.get(IAgentLoopService).snapshot().state === 'running') {
        throw new Error2(
          ErrorCodes.SESSION_BUSY,
          `Session "${id}" cannot be reloaded while a turn is running`,
          { details: { sessionId: id } },
        );
      }
      const compaction = agentHandle.accessor.get(IAgentFullCompactionService);
      if (compaction.compacting !== null || compaction.pendingManual !== null) {
        throw new Error2(
          ErrorCodes.SESSION_BUSY,
          `Session "${id}" cannot be reloaded while compaction is scheduled or running`,
          { details: { sessionId: id } },
        );
      }
    }
  } else if (indexEntry === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  const workspaceId = live?.accessor.get(ISessionContext).workspaceId ?? indexEntry?.projectId;
  const reloadGuard = live
    ?.accessor.get(IAgentLifecycleService)
    .handleOf(MAIN_AGENT_ID)
    ?.accessor.get(IAgentChangeNotifierService)
    .prepareForReload();
  try {
    await core.accessor.get(IConfigService).reload();
    await core.accessor.get(IPluginService).reloadPlugins();
    await refreshWorkspaceCatalogs(core, workspaceId, id);
  } catch (error) {
    await reloadGuard?.restoreAfterFailure();
    throw error;
  }
  if (live !== undefined) {
    await closeSessionById(core.accessor, id);
  }
  const handle = await resumeSessionById(core.accessor, id);
  if (handle === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${id} does not exist`);
  }
  const main = handle.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID);
  await main?.accessor.get(IAgentPluginService).refreshSessionStart();
  if (main !== undefined) {
    await main
      .accessor.get(IAgentChangeNotifierService)
      .notifyAllChanges({ previousSubagentNames: reloadGuard?.previousSubagentNames });
    main.accessor.get(IAgentLoopService).flushReminders();
  }
  const session = await toLiveWireSession(core, handle);
  requestLog(req)?.info({ session_id: id, action: 'reload' }, 'session action completed');
  reply.send(okEnvelope(session, req.id));
}

async function refreshWorkspaceCatalogs(
  core: Scope,
  workspaceId: string | undefined,
  excludedSessionId: string,
): Promise<void> {
  if (workspaceId !== undefined) {
    const target = core.accessor.get(IProjectInstanceManager).get(workspaceId);
    if (target !== undefined) {
      await target.program.reload();
    }
  }
  const sessions = core.accessor.get(ISessionManager).list();
  await Promise.all(
    sessions.map(async (session) => {
      if (session.id === excludedSessionId) return;
      const main = session.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID);
      if (main === undefined) return;
      await main.accessor.get(IAgentPluginService).refreshSessionStart();
    }),
  );
}

async function sessionCwd(core: Scope, summary: SessionSummary): Promise<string | undefined> {
  const workspace = await core.accessor.get(IProjectService).get(summary.projectId);
  return sessionWorkDir(summary, workspace?.root);
}

export interface SessionWireFields extends Omit<SessionSummary, 'cwd'> {
  readonly workspaceRoot?: string;
}

export function toWireSession(
  fields: SessionWireFields,
  cwd: string,
  facts: SessionFacts,
  git?: SessionGit,
): Session {
  const lastTurnReason =
    facts.lastTurnReason ??
    (facts.live === false && facts.externalHolder === undefined ? fields.lastTurnReason : undefined);
  return {
    id: fields.id,
    workspace_id: fields.projectId,
    workspace_root: fields.workspaceRoot,
    cwd,
    title: fields.title ?? '',
    created_at: new Date(fields.createdAt).toISOString(),
    updated_at: new Date(fields.updatedAt).toISOString(),
    archived_at:
      fields.archivedAt === undefined ? undefined : new Date(fields.archivedAt).toISOString(),
    busy: facts.busy,
    activity: facts.mainTurnActive ? 'turn' : facts.busy ? 'background' : 'idle',
    main_turn_active: facts.mainTurnActive,
    pending_interaction: facts.pendingInteraction,
    last_turn_reason: lastTurnReason,
    last_turn_outcome:
      lastTurnReason === 'cancelled' ? 'interrupted' : lastTurnReason,
    archived: fields.archived,
    last_prompt: fields.lastPrompt,
    ...(git === undefined ? {} : { git }),
    worktree: sessionWorktreeWire(fields.custom),
    metadata: buildWireMetadata(fields.custom, cwd, facts.externalHolder),
    agent_config: { model: facts.model ?? '' },
    usage: emptySessionUsage(),
    permission_rules: [],
    message_count: 0,
    client_kind: fields.clientKind,
    visibility: fields.visibility === undefined ? undefined : [...fields.visibility],
  };
}

export async function readWireSession(
  core: Scope,
  worktrees: Pick<SessionWorktreeService, 'refreshFacts'>,
  sessionId: string,
): Promise<Session | undefined> {
  const summary = await loadSessionSummary(core, sessionId);
  if (summary === undefined) return undefined;
  const cwd = await sessionCwd(core, summary);
  if (cwd === undefined) return undefined;
  await worktrees.refreshFacts([summary]);
  const workspaceRoot = await workspaceRootOf(core, summary.projectId);
  return toWireSession(
    { ...summary, workspaceRoot },
    cwd,
    await resolveSessionFactsAsync(core, sessionId),
  );
}

async function toLiveWireSession(core: Scope, session: ISessionScopeHandle): Promise<Session> {
  const metadata = session.accessor.get(ISessionMetadata);
  const meta = await metadata.read();
  const ctx = session.accessor.get(ISessionContext);
  const workspaceRoot = await workspaceRootOf(core, ctx.workspaceId);
  return toWireSession(
    { ...meta, projectId: ctx.workspaceId, workspaceRoot },
    metadata.effectiveCwd,
    resolveSessionFacts(core, meta.id),
  );
}

export interface SessionFacts {
  readonly busy: boolean;
  readonly mainTurnActive: boolean;
  readonly pendingInteraction: SessionPendingInteraction;
  readonly lastTurnReason?: 'completed' | 'cancelled' | 'failed';
  readonly live?: boolean;
  readonly model?: string;
  readonly externalHolder?: ExternalLockFacts;
}

export const CLOSED_SESSION_FACTS: SessionFacts = {
  busy: false,
  mainTurnActive: false,
  pendingInteraction: 'none',
  live: false,
};

export function resolveSessionFacts(core: Scope, sessionId: string): SessionFacts {
  const handle = getLiveSessionById(core.accessor, sessionId);
  if (handle !== undefined) {
    return {
      ...handle.accessor.get(ISessionActivityView).state(),
      live: true,
      model: readLiveSessionModel(handle),
    };
  }
  const external = externalWatcherForCore(core)?.getCachedFacts(sessionId);
  if (external !== undefined) {
    return {
      busy: external.busy,
      mainTurnActive: external.mainTurnActive,
      pendingInteraction: external.pendingInteraction,
      lastTurnReason: external.lastTurnReason,
      live: false,
      externalHolder: external.externalHolder,
    };
  }
  let holder: SessionLockHolder | undefined;
  try {
    holder = core.accessor.get(ISessionLockService).inspect?.(sessionId);
  } catch {
    holder = undefined;
  }
  if (holder !== undefined) {
    return {
      busy: false,
      mainTurnActive: false,
      pendingInteraction: 'none',
      live: false,
      externalHolder: {
        clientIdentity: holder.clientIdentity,
        clientDisplayName: holder.clientDisplayName,
        pid: holder.pid,
      },
    };
  }
  return CLOSED_SESSION_FACTS;
}

export async function resolveSessionFactsAsync(
  core: Scope,
  sessionId: string,
): Promise<SessionFacts> {
  const handle = getLiveSessionById(core.accessor, sessionId);
  if (handle !== undefined) {
    return {
      ...handle.accessor.get(ISessionActivityView).state(),
      live: true,
      model: readLiveSessionModel(handle),
    };
  }
  const watcher = externalWatcherForCore(core);
  if (watcher !== undefined) {
    const external = await watcher.resolveFacts(sessionId);
    if (external !== undefined) {
      return {
        busy: external.busy,
        mainTurnActive: external.mainTurnActive,
        pendingInteraction: external.pendingInteraction,
        lastTurnReason: external.lastTurnReason,
        live: false,
        externalHolder: external.externalHolder,
      };
    }
  }
  return resolveSessionFacts(core, sessionId);
}

function readLiveSessionModel(session: ISessionScopeHandle): string | undefined {
  const main = session.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID);
  if (main === undefined) return undefined;
  return readLegacyStatus(main)?.model;
}

async function resolveMainAgent(core: Scope, sessionId: string): Promise<IAgentScopeHandle> {
  const session = await resumeSessionById(core.accessor, sessionId);
  if (session === undefined) {
    throw new Error2(ErrorCodes.SESSION_NOT_FOUND, `session ${sessionId} does not exist`);
  }
  return ensureMainAgent(session);
}

function normalizeOptional(value: string | undefined): string | undefined {
  if (value === undefined) return undefined;
  const trimmed = value.trim();
  return trimmed.length === 0 ? undefined : trimmed;
}

interface RequestedWorkspaceRoot {
  readonly path: string;
  readonly value: string;
}

function requestedWorkspaceRoots(body: SessionCreate): RequestedWorkspaceRoot[] {
  const metadataCwd = body.metadata?.cwd;
  return [
    { path: 'cwd', value: body.cwd },
    { path: 'metadata.cwd', value: typeof metadataCwd === 'string' ? metadataCwd : undefined },
    { path: 'workspace_root', value: body.workspace_root },
  ].filter((root): root is RequestedWorkspaceRoot => root.value !== undefined);
}

function buildWireMetadata(
  custom: Record<string, unknown> | undefined,
  cwd: string,
  externalHolder?: ExternalLockFacts,
): { cwd: string; [key: string]: unknown } {
  const base =
    custom === undefined
      ? { cwd }
      : (() => {
          const {
            goal: _goal,
            [SESSION_WORKTREE_METADATA_KEY]: _worktree,
            ...rest
          } = custom as { goal?: unknown; [key: string]: unknown };
          return { ...rest, cwd };
        })();
  if (externalHolder === undefined) return base;
  return {
    ...base,
    external_lock: {
      client_identity: externalHolder.clientIdentity,
      ...(externalHolder.clientDisplayName === undefined
        ? {}
        : { client_display_name: externalHolder.clientDisplayName }),
      pid: externalHolder.pid,
    },
  };
}

function buildValidationEnvelope(
  details: { path: string; message: string }[],
  requestId: string,
): {
  code: number;
  msg: string;
  data: null;
  request_id: string;
  details: { path: string; message: string }[];
} {
  const first = details[0];
  const msg =
    first === undefined
      ? 'validation failed'
      : first.path === ''
        ? first.message
        : `${first.path}: ${first.message}`;
  return {
    code: ErrorCode.VALIDATION_FAILED,
    msg,
    data: null,
    request_id: requestId,
    details,
  };
}

async function readSessionSpec(agent: IAgentScopeHandle) {
  const spec = await agent.accessor.get(IAgentSpecService).status();
  const states = agent.accessor.get(IAgentStateService);
  const run = states.has(specRunKey) ? states.get(specRunKey) : undefined;
  const wireRun: SpecRunWire | null =
    run === undefined || run.phase === 'idle'
      ? null
      : {
          phase: run.phase,
          round: run.round,
          blockedKind: run.blockedKind,
          blockedReason: run.blockedReason,
          lastVerdict:
            run.lastVerdict === undefined
              ? undefined
              : { ...run.lastVerdict, missing: [...run.lastVerdict.missing] },
        };
  return {
    active: spec !== null,
    spec: spec === null ? null : { ...spec, missing: [...spec.missing] },
    run: wireRun,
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




