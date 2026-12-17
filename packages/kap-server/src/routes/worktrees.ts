import {
  Error2,
  ErrorCodes,
  IHostFileSystem,
  ISessionIndex,
  IProjectService,
  IWorktreeService,
  sameDir,
  visibilityClientKind,
  type CreatedWorktree,
  type KimiWorktree,
  type Scope,
  type WorktreeListing,
  type WorktreeRemovalCheck,
} from '@moonshot-ai/agent-core-v2';
import { toAbsoluteDir } from '@moonshot-ai/agent-core-v2/_base/utils/workdir-slug';
import { locateCheckout } from '@moonshot-ai/agent-core-v2/app/git/workTree';
import { canonicalPath } from '@moonshot-ai/agent-core-v2/features/worktree/app/worktreeCheckout';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { callerClientKind } from '../lib/requestClientKind';
import { requestLog } from '../lib/requestLog';
import { defineRoute } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import { workspaceIdParamSchema } from '../protocol/rest-workspace';
import {
  inspectWorktreesRequestSchema,
  inspectWorktreesResponseSchema,
  listWorktreesQuerySchema,
  listWorktreesResponseSchema,
  lookupWorktreeRequestSchema,
  lookupWorktreeResponseSchema,
  removeWorktreeRequestSchema,
  removeWorktreeResponseSchema,
  sessionWorktreeActionSchema,
  sessionWorktreeRetryRequestSchema,
  workspaceGitBranchesResponseSchema,
  worktreeRemoveFailedDetailsSchema,
  type SessionWorktreeAction,
} from '../protocol/rest-worktree';
import { sessionSchema } from '../protocol/session';
import { isDirty, listLocalBranches } from '../services/worktrees/gitRefs';
import type { SessionWorktreeService } from '../services/worktrees/sessionWorktreeService';
import { loadWorkspaceVisibility, workspaceRootOf } from '../services/workspaceVisibility';
import { sendMappedError, sessionConflictErrors } from './sessionErrors';
import { resolveSessionFactsAsync, toWireSession } from './sessions';
import { toWireWorkspace } from './workspaces';

type WorktreeRouteHandler = (
  req: { id: string; query: unknown; body: unknown; params: unknown; headers: Record<string, unknown> },
  reply: { send(payload: unknown): unknown },
) => Promise<void> | void;

type WorktreeRouteOptions = { preHandler: unknown[]; schema?: Record<string, unknown> };

interface WorktreeRouteHost {
  get(path: string, options: WorktreeRouteOptions | undefined, handler: WorktreeRouteHandler): unknown;
  post(path: string, options: WorktreeRouteOptions, handler: WorktreeRouteHandler): unknown;
}

const sessionIdParamSchema = z.object({ session_id: z.string().min(1) });

const optionalBody = <T extends z.ZodType>(schema: T) =>
  z.preprocess((value) => value ?? {}, schema);

const SESSION_WORKTREE_ACTION_DESCRIPTIONS: Readonly<Record<SessionWorktreeAction, string>> = {
  retry: 'Start a fresh worktree setup after a failed or stopped one; the body may override use_remote and include_local_changes',
  cancel: 'Stop the running worktree setup and remove what it created',
  use_local: 'Give up the worktree and keep working in the workspace root',
  recreate: 'Recreate a missing worktree directory from its recorded branch',
};

const workspaceWorktreeSchema = z.object({
  path: z.string().min(1),
  name: z.string(),
  head: z.string().optional(),
  branch: z.string().optional(),
  missing: z.boolean(),
  managed: z.boolean(),
});
type WorkspaceWorktreeWire = z.infer<typeof workspaceWorktreeSchema>;

const workspaceWorktreeListingSchema = z.object({
  repo_root: z.string().min(1),
  current_checkout_root: z.string().min(1),
  bare: z.boolean(),
  repo_branch: z.string().optional(),
  repo_head: z.string().optional(),
  worktrees: z.array(workspaceWorktreeSchema),
});
type WorkspaceWorktreeListingWire = z.infer<typeof workspaceWorktreeListingSchema>;

const createWorkspaceWorktreeRequestSchema = z
  .object({
    name: z.string().min(1).optional(),
    base: z.string().min(1).optional(),
    branch: z.string().min(1).optional(),
  })
  .strict();

const createdWorkspaceWorktreeSchema = z.object({
  worktree: workspaceWorktreeSchema,
  repo_root: z.string().min(1),
  source_root: z.string().min(1),
  cwd: z.string().min(1),
  cwd_fallback: z.boolean(),
  copied_files: z.array(z.string()),
  source_dirty: z.boolean(),
});
type CreatedWorkspaceWorktreeWire = z.infer<typeof createdWorkspaceWorktreeSchema>;

const inspectWorktreeRemovalRequestSchema = z
  .object({
    path: z.string().min(1),
    delete_branch: z.boolean().optional(),
    exclude_session_id: z.string().min(1).optional(),
  })
  .strict();

const workspaceWorktreeRemovalCheckSchema = z.object({
  path: z.string().min(1),
  missing: z.boolean(),
  branch: z.string().optional(),
  uncommitted_files: z.number().int().nonnegative(),
  unique_commits: z.number().int().nonnegative(),
  open_session_ids: z.array(z.string()),
  closed_session_count: z.number().int().nonnegative(),
  has_submodules: z.boolean().optional(),
  locked: z.boolean().optional(),
});
type WorkspaceWorktreeRemovalCheckWire = z.infer<typeof workspaceWorktreeRemovalCheckSchema>;

const discardCountsSchema = z
  .object({
    uncommitted_files: z.number().int().nonnegative(),
    unique_commits: z.number().int().nonnegative(),
  })
  .strict();

const removeWorkspaceWorktreeRequestSchema = z
  .object({
    path: z.string().min(1),
    delete_branch: z.boolean().optional(),
    exclude_session_id: z.string().min(1).optional(),
    discard: z.union([z.literal('all'), discardCountsSchema]),
    force: z.boolean().optional(),
  })
  .strict();

const removeWorkspaceWorktreeResponseSchema = z.object({
  deleted: z.literal(true),
});

function toWireWorktree(worktree: KimiWorktree): WorkspaceWorktreeWire {
  return {
    path: worktree.path,
    name: worktree.name,
    head: worktree.head,
    branch: worktree.branch,
    missing: worktree.missing,
    managed: worktree.managed,
  };
}

function toWireListing(listing: WorktreeListing): WorkspaceWorktreeListingWire {
  return {
    repo_root: listing.repoRoot,
    current_checkout_root: listing.currentCheckoutRoot,
    bare: listing.bare,
    repo_branch: listing.repoBranch,
    repo_head: listing.repoHead,
    worktrees: listing.worktrees.map(toWireWorktree),
  };
}

function toWireCreated(created: CreatedWorktree): CreatedWorkspaceWorktreeWire {
  return {
    worktree: toWireWorktree(created.worktree),
    repo_root: created.repoRoot,
    source_root: created.sourceRoot,
    cwd: created.cwd,
    cwd_fallback: created.cwdFallback,
    copied_files: [...created.copiedFiles],
    source_dirty: created.sourceDirty,
  };
}

function toWireCheck(check: WorktreeRemovalCheck): WorkspaceWorktreeRemovalCheckWire {
  return {
    path: check.path,
    missing: check.missing,
    branch: check.branch,
    uncommitted_files: check.uncommittedFiles,
    unique_commits: check.uniqueCommits,
    open_session_ids: [...check.openSessionIds],
    closed_session_count: check.closedSessionCount,
    has_submodules: check.hasSubmodules,
    locked: check.locked,
  };
}

async function readSessionWire(core: Scope, worktrees: SessionWorktreeService, sessionId: string) {
  const summary = await core.accessor.get(ISessionIndex).get(sessionId);
  if (summary === undefined) return undefined;
  const cwd =
    summary.cwd ?? (await core.accessor.get(IProjectService).get(summary.workspaceId))?.root;
  if (cwd === undefined) return undefined;
  await worktrees.refreshFacts([summary]);
  const workspaceRoot = await workspaceRootOf(core, summary.workspaceId);
  const facts = await resolveSessionFactsAsync(core, sessionId);
  return toWireSession({ ...summary, workspaceRoot }, cwd, facts);
}

export function registerWorktreeRoutes(
  app: WorktreeRouteHost,
  core: Scope,
  worktrees: SessionWorktreeService,
): void {
  for (const action of sessionWorktreeActionSchema.options) {
    const actionRoute = defineRoute(
      {
        method: 'POST',
        path: `/sessions/{session_id}/worktree::${action}`,
        params: sessionIdParamSchema,
        body: optionalBody(
          action === 'retry' ? sessionWorktreeRetryRequestSchema.strict() : z.strictObject({}),
        ),
        success: { data: sessionSchema },
        errors: {
          [ErrorCode.VALIDATION_FAILED]: {},
          [ErrorCode.SESSION_NOT_FOUND]: {},
          [ErrorCode.SESSION_BUSY]: {},
          [ErrorCode.WORKSPACE_NOT_FOUND]: {},
          [ErrorCode.WORKTREE_STATE_INVALID]: {},
          [ErrorCode.WORKTREE_UNSUPPORTED]: {},
          ...sessionConflictErrors,
        },
        description: `${SESSION_WORKTREE_ACTION_DESCRIPTIONS[action]}. Returns the updated session`,
        tags: ['worktrees'],
        operationId: `runSessionWorktree${action.split('_').map((part) => part.charAt(0).toUpperCase() + part.slice(1)).join('')}Action`,
      },
      async (req, reply) => {
        const { session_id } = req.params;
        try {
          await worktrees.act(session_id, action, req.body);
          const session = await readSessionWire(core, worktrees, session_id);
          if (session === undefined) {
            reply.send(
              errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} does not exist`, req.id),
            );
            return;
          }
          requestLog(req)?.info({ session_id, action: `worktree:${action}` }, 'session action completed');
          reply.send(okEnvelope(session, req.id));
        } catch (error) {
          sendMappedError(reply, req, error);
        }
      },
    );
    app.post(
      actionRoute.path,
      actionRoute.options,
      actionRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
    );
  }

  const branchesRoute = defineRoute(
    {
      method: 'GET',
      path: '/workspaces/{workspace_id}/git/branches',
      params: workspaceIdParamSchema,
      success: { data: workspaceGitBranchesResponseSchema },
      errors: {
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
      },
      description:
        'List the local branches of the workspace root, newest commit first, each with the remote branch a worktree would fetch. Never touches the network; is_repo is false when the root is not the root of a git repository',
      tags: ['worktrees'],
    },
    async (req, reply) => {
      const workspace = await core.accessor.get(IProjectService).get(req.params.workspace_id);
      if (workspace === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.WORKSPACE_NOT_FOUND,
            `workspace ${req.params.workspace_id} does not exist`,
            req.id,
          ),
        );
        return;
      }
      const hostFs = core.accessor.get(IHostFileSystem);
      const rootDir = toAbsoluteDir(workspace.root);
      const location = rootDir === undefined ? undefined : await locateCheckout(hostFs, rootDir);
      if (rootDir === undefined || location?.kind !== 'grouped') {
        const reason =
          location !== undefined &&
          (location.kind === 'rejected' || (location.kind === 'own' && location.reason !== 'not-a-repo'))
            ? 'invalid_git_metadata'
            : 'not_git_repo';
        reply.send(
          okEnvelope(
            { is_repo: false, dirty: false, remotes: [], branches: [], worktree_unavailable_reason: reason },
            req.id,
          ),
        );
        return;
      }
      if (!sameDir(await canonicalPath(hostFs, location.checkoutRoot), await canonicalPath(hostFs, rootDir))) {
        reply.send(
          okEnvelope(
            {
              is_repo: false,
              dirty: false,
              remotes: [],
              branches: [],
              worktree_unavailable_reason: 'repo_subdirectory',
            },
            req.id,
          ),
        );
        return;
      }
      const [listed, dirty] = await Promise.all([
        listLocalBranches(workspace.root),
        isDirty(workspace.root),
      ]);
      reply.send(
        okEnvelope(
          {
            is_repo: true,
            head_branch: listed.headBranch,
            dirty,
            remotes: listed.remotes,
            branches: listed.branches.map((branch) => ({
              name: branch.name,
              committed_at: branch.committedAt,
              remote_ref: branch.remote?.ref,
              remote: branch.remote?.remote,
              remote_source: branch.remote?.source,
            })),
            ...(listed.unavailableReason === undefined
              ? {}
              : { worktree_unavailable_reason: listed.unavailableReason }),
          },
          req.id,
        ),
      );
    },
  );
  app.get(
    branchesRoute.path,
    branchesRoute.options,
    branchesRoute.handler as Parameters<WorktreeRouteHost['get']>[2],
  );

  const listRoute = defineRoute(
    {
      method: 'GET',
      path: '/worktrees',
      querystring: listWorktreesQuerySchema.strict(),
      success: { data: listWorktreesResponseSchema },
      description:
        'List the linked git worktrees of every registered workspace: the ones created for sessions (origin "product") and any other (origin "external"), each with the sessions working in it. size_bytes is computed in the background and omitted until known; refresh=sizes recomputes every size before answering',
      tags: ['worktrees'],
    },
    async (req, reply) => {
      const clientKind = visibilityClientKind(callerClientKind(core, req.headers));
      const { visibleWorkspaceIds } = await loadWorkspaceVisibility(core, clientKind);
      reply.send(
        okEnvelope(
          await worktrees.inventory.list(req.query.refresh === 'sizes', {
            clientKind,
            visibleWorkspaceIds,
          }),
          req.id,
        ),
      );
    },
  );
  app.get(
    listRoute.path,
    listRoute.options,
    listRoute.handler as Parameters<WorktreeRouteHost['get']>[2],
  );

  const inspectRoute = defineRoute(
    {
      method: 'POST',
      path: '/worktrees::inspect',
      body: inspectWorktreesRequestSchema.strict(),
      success: { data: inspectWorktreesResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description:
        'Report what removing each worktree would lose: uncommitted files and commits that are on no remote, plus the sessions working in it. Paths that are not known worktrees fold into errors',
      tags: ['worktrees'],
    },
    async (req, reply) => {
      const clientKind = visibilityClientKind(callerClientKind(core, req.headers));
      const { visibleWorkspaceIds } = await loadWorkspaceVisibility(core, clientKind);
      reply.send(
        okEnvelope(
          await worktrees.inventory.inspect(req.body.paths, { clientKind, visibleWorkspaceIds }),
          req.id,
        ),
      );
    },
  );
  app.post(
    inspectRoute.path,
    inspectRoute.options,
    inspectRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );

  const removeRoute = defineRoute(
    {
      method: 'POST',
      path: '/worktrees::remove',
      body: removeWorktreeRequestSchema.strict(),
      success: { data: removeWorktreeResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.WORKTREE_NOT_FOUND]: {},
        [ErrorCode.WORKTREE_REMOVE_FAILED]: { detailsSchema: worktreeRemoveFailedDetailsSchema },
      },
      description:
        'Remove a worktree directory and its git registration, even with uncommitted changes, and optionally its local branch. Refused while a session that uses it is running or still setting it up; sessions that used it then report worktree.missing',
      tags: ['worktrees'],
    },
    async (req, reply) => {
      try {
        const removed = await worktrees.inventory.remove(
          req.body.path,
          req.body.delete_branch === true,
          req.body.batch_count,
        );
        requestLog(req)?.info({ path: req.body.path, action: 'worktree:remove' }, 'worktree removed');
        reply.send(okEnvelope(removed, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    removeRoute.path,
    removeRoute.options,
    removeRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );

  const lookupRoute = defineRoute(
    {
      method: 'POST',
      path: '/worktrees::lookup',
      body: lookupWorktreeRequestSchema.strict(),
      success: { data: lookupWorktreeResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description:
        'Tell whether a directory is a linked git worktree, and of which repository, branch and registered workspace. worktree is null for anything else. enclosing_repo_root is the top folder of the git repository the directory sits in when the directory is below that folder, and null otherwise',
      tags: ['worktrees'],
    },
    async (req, reply) => {
      const [found, enclosing] = await Promise.all([
        worktrees.inventory.lookup(req.body.path),
        worktrees.inventory.enclosingRepoRoot(req.body.path),
      ]);
      reply.send(
        okEnvelope(
          {
            worktree:
              found === undefined
                ? null
                : {
                    repo_root: found.repoRoot,
                    branch: found.branch,
                    workspace:
                      found.workspace === undefined
                        ? undefined
                        : await toWireWorkspace(core, found.workspace),
                    session_count: found.sessionCount,
                  },
            enclosing_repo_root: enclosing ?? null,
          },
          req.id,
        ),
      );
    },
  );
  app.post(
    lookupRoute.path,
    lookupRoute.options,
    lookupRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );

  const worktreeService = (): IWorktreeService => core.accessor.get(IWorktreeService);
  const registry = (): IProjectService => core.accessor.get(IProjectService);

  const workspaceListRoute = defineRoute(
    {
      method: 'GET',
      path: '/workspaces/{workspace_id}/worktrees',
      params: workspaceIdParamSchema,
      success: { data: workspaceWorktreeListingSchema },
      errors: {
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description: 'List the git worktrees of a workspace repository',
      tags: ['workspaces'],
      operationId: 'listWorktrees',
    },
    async (req, reply) => {
      const { workspace_id } = req.params;
      const workspace = await registry().get(workspace_id);
      if (workspace === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.WORKSPACE_NOT_FOUND,
            `workspace ${workspace_id} does not exist`,
            req.id,
          ),
        );
        return;
      }
      try {
        reply.send(okEnvelope(toWireListing(await worktreeService().list(workspace.root)), req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.get(
    workspaceListRoute.path,
    workspaceListRoute.options,
    workspaceListRoute.handler as Parameters<WorktreeRouteHost['get']>[2],
  );

  const workspaceCreateRoute = defineRoute(
    {
      method: 'POST',
      path: '/workspaces/{workspace_id}/worktrees',
      params: workspaceIdParamSchema,
      body: createWorkspaceWorktreeRequestSchema,
      success: { data: createdWorkspaceWorktreeSchema },
      errors: {
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description: 'Create a git worktree for a workspace repository',
      tags: ['workspaces'],
      operationId: 'createWorktree',
    },
    async (req, reply) => {
      const { workspace_id } = req.params;
      const workspace = await registry().get(workspace_id);
      if (workspace === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.WORKSPACE_NOT_FOUND,
            `workspace ${workspace_id} does not exist`,
            req.id,
          ),
        );
        return;
      }
      try {
        const created = await worktreeService().create({
          cwd: workspace.root,
          name: req.body.name,
          base: req.body.base,
          branch: req.body.branch,
        });
        reply.send(okEnvelope(toWireCreated(created), req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    workspaceCreateRoute.path,
    workspaceCreateRoute.options,
    workspaceCreateRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );

  const workspaceInspectRoute = defineRoute(
    {
      method: 'POST',
      path: '/workspaces/{workspace_id}/worktrees::inspect-removal',
      params: workspaceIdParamSchema,
      body: inspectWorktreeRemovalRequestSchema,
      success: { data: workspaceWorktreeRemovalCheckSchema },
      errors: {
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description: 'Inspect what removing a git worktree would discard',
      tags: ['workspaces'],
      operationId: 'inspectWorktreeRemoval',
    },
    async (req, reply) => {
      const { workspace_id } = req.params;
      const workspace = await registry().get(workspace_id);
      if (workspace === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.WORKSPACE_NOT_FOUND,
            `workspace ${workspace_id} does not exist`,
            req.id,
          ),
        );
        return;
      }
      try {
        const checkout = await worktreeService().resolveCheckout(workspace.root);
        if (checkout === undefined) {
          throw new Error2(
            ErrorCodes.WORKTREE_NOT_GIT_REPO,
            `workspace ${workspace_id} is not a git repository`,
          );
        }
        const check = await worktreeService().inspectRemoval({
          repoRoot: checkout.repoRoot,
          path: req.body.path,
          deleteBranch: req.body.delete_branch ?? false,
          excludeSessionId: req.body.exclude_session_id,
        });
        reply.send(okEnvelope(toWireCheck(check), req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    workspaceInspectRoute.path,
    workspaceInspectRoute.options,
    workspaceInspectRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );

  const workspaceRemoveRoute = defineRoute(
    {
      method: 'POST',
      path: '/workspaces/{workspace_id}/worktrees::remove',
      params: workspaceIdParamSchema,
      body: removeWorkspaceWorktreeRequestSchema,
      success: { data: removeWorkspaceWorktreeResponseSchema },
      errors: {
        [ErrorCode.WORKSPACE_NOT_FOUND]: {},
        [ErrorCode.VALIDATION_FAILED]: {},
      },
      description: 'Remove a git worktree from a workspace repository',
      tags: ['workspaces'],
      operationId: 'removeWorktree',
    },
    async (req, reply) => {
      const { workspace_id } = req.params;
      const workspace = await registry().get(workspace_id);
      if (workspace === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.WORKSPACE_NOT_FOUND,
            `workspace ${workspace_id} does not exist`,
            req.id,
          ),
        );
        return;
      }
      try {
        const checkout = await worktreeService().resolveCheckout(workspace.root);
        if (checkout === undefined) {
          throw new Error2(
            ErrorCodes.WORKTREE_NOT_GIT_REPO,
            `workspace ${workspace_id} is not a git repository`,
          );
        }
        const discard =
          req.body.discard === 'all'
            ? 'all'
            : {
                uncommittedFiles: req.body.discard.uncommitted_files,
                uniqueCommits: req.body.discard.unique_commits,
              };
        await worktreeService().remove({
          repoRoot: checkout.repoRoot,
          path: req.body.path,
          deleteBranch: req.body.delete_branch ?? false,
          excludeSessionId: req.body.exclude_session_id,
          discard,
          force: req.body.force,
        });
        reply.send(okEnvelope({ deleted: true as const }, req.id));
      } catch (error) {
        sendMappedError(reply, req, error);
      }
    },
  );
  app.post(
    workspaceRemoveRoute.path,
    workspaceRemoveRoute.options,
    workspaceRemoveRoute.handler as Parameters<WorktreeRouteHost['post']>[2],
  );
}
