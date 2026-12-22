import { createHash } from 'node:crypto';

import {
  EnvironmentError,
  IAtomicDocumentStore,
  IBootstrapService,
  IEnvironmentService,
  IMPORTABLE_CLIENT_KINDS,
  importSessionsBatch,
  InvalidGroupCursorError,
  isVisibleToClient,
  visibilityClientKind,
  ISessionIndex,
  ISessionIndexMirror,
  IProjectAliases,
  environmentBindingId,
  LOCAL_ENVIRONMENT_ID,
  readSessionImportHint,
  setSessionArchivedBatch,
  type Scope,
  type SessionSummary,
  type VisibilityClientKind,
} from '@moonshot-ai/agent-core-v2';
import { IGitService, type FsPullRequest } from '@moonshot-ai/agent-core-v2/app/git/git';
import { GitService } from '@moonshot-ai/agent-core-v2/app/git/gitService';
import type { SessionWorktreeService } from '../services/worktrees/sessionWorktreeService';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { callerClientKind } from '../lib/requestClientKind';
import { defineRoute, type GetRouteHost, type PostRouteHost } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import {
  batchSessionsRequestSchema,
  batchSessionsResponseSchema,
  importableSessionsQuerySchema,
  importableSessionsResponseSchema,
  importSessionsRequestSchema,
  listSessionsQuerySchema,
  listSessionsResponseSchema,
  parseSessionFields,
  parseSessionIncludeDomains,
  sessionImportHintQuerySchema,
  sessionImportHintResponseSchema,
  type BatchSessionsResponse,
  type ListSessionsQuery,
  type SessionIdProjection,
  type SessionsArchivedFilter,
  type SessionsSort,
  type SessionsView,
} from '../protocol/rest-session';
import type { Session, SessionActivity, SessionGit } from '../protocol/session';
import { loadWorkspaceVisibility } from '../services/workspaceVisibility';
import { publishSessionUpdated } from '../services/worktrees/sessionUpdates';
import { withTimeout } from '../transport/errors';
import type { HostSources } from '../services/hosts/hostFanout';
import {
  resolveSessionFactsAsync,
  toWireSession,
  type SessionFacts,
} from './sessions';
import { listAllSessionsAcrossHosts, listSessionsAcrossHosts, type SessionsListOutcome } from './sessionsAcrossHosts';

type SessionListRouteHost = GetRouteHost & PostRouteHost;

const DEFAULT_PAGE_SIZE = 50;
const DEFAULT_GROUP_PAGE_SIZE = 5;
const GIT_DOMAIN_TTL_MS = 60_000;
const REMOTE_GIT_DOMAIN_TIMEOUT_MS = 3_000;
const GIT_DOMAIN_UNAVAILABLE: SessionGit = {};
const PAGE_TOKEN_VERSION = 1;
const SUPERAGENT_ROLE_META_KEY = 'superagentRole';
const includeSuperAgentQuery = z.enum(['true', 'false', '1', '0']).optional();
const listSessionsQuery = listSessionsQuerySchema.extend({
  include_superagent: includeSuperAgentQuery,
});

type SessionListQuery = z.infer<typeof listSessionsQuery>;

function isSuperAgentSession(summary: SessionSummary): boolean {
  return summary.custom?.[SUPERAGENT_ROLE_META_KEY] !== undefined;
}

function includeSuperAgentValue(raw: SessionListQuery['include_superagent']): boolean {
  return raw === 'true' || raw === '1';
}

const detailsSchema = z.array(z.object({ path: z.string(), message: z.string() }));

type BatchItemResult = BatchSessionsResponse['results'][number];

function asArray<T>(value: T | T[] | undefined): T[] | undefined {
  if (value === undefined) return undefined;
  return Array.isArray(value) ? value : [value];
}

interface NormalizedQuery {
  readonly workspaceFilter?: readonly string[];
  readonly busy?: boolean;
  readonly activities?: readonly SessionActivity[];
  readonly updatedAfter?: number;
  readonly updatedBefore?: number;
  readonly archived: SessionsArchivedFilter;
  readonly hasPrompt?: boolean;
  readonly view: SessionsView;
  readonly groupPageSize: number;
  readonly sort: SessionsSort;
  readonly includeGit: boolean;
  readonly includeSuperAgent: boolean;
  readonly pageSize: number;
  readonly projection: boolean;
}

class PageTokenMismatchError extends Error {}

export function mapSessionActivity(facts: SessionFacts): SessionActivity {
  if (facts.mainTurnActive) return 'turn';
  if (facts.busy) return 'background';
  return 'idle';
}

function sortKeyOf(sort: SessionsSort): (summary: SessionSummary) => number {
  return sort === 'created_at_desc'
    ? (summary) => summary.createdAt
    : (summary) => summary.updatedAt;
}

function makeComparator(sort: SessionsSort): (a: SessionSummary, b: SessionSummary) => number {
  const keyOf = sortKeyOf(sort);
  const ascending = sort === 'updated_at_asc';
  return (a, b) => {
    const ka = keyOf(a);
    const kb = keyOf(b);
    if (ka !== kb) return ascending ? ka - kb : kb - ka;
    const order = a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
    return ascending ? order : -order;
  };
}

function queryFingerprint(query: NormalizedQuery): string {
  const canonical = [
    query.workspaceFilter === undefined ? null : [...query.workspaceFilter].toSorted(),
    query.busy ?? null,
    query.activities === undefined ? null : [...query.activities].toSorted(),
    query.updatedAfter ?? null,
    query.updatedBefore ?? null,
    query.archived,
    query.hasPrompt ?? null,
    query.view,
    query.groupPageSize,
    query.sort,
    query.includeGit,
    query.includeSuperAgent,
    query.pageSize,
    query.projection,
  ];
  return createHash('sha256').update(JSON.stringify(canonical)).digest('base64url').slice(0, 16);
}

function encodePageToken(fingerprint: string, key: number, id: string): string {
  return Buffer.from(
    JSON.stringify({ v: PAGE_TOKEN_VERSION, f: fingerprint, k: [key, id] }),
  ).toString('base64url');
}

function decodePageToken(raw: string, fingerprint: string): readonly [number, string] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(Buffer.from(raw, 'base64url').toString('utf8'));
  } catch {
    throw new PageTokenMismatchError(
      'page_token is corrupted; discard it and restart from the first page',
    );
  }
  const token = parsed as { v?: unknown; f?: unknown; k?: unknown };
  const key = Array.isArray(token.k) ? token.k : undefined;
  if (
    token.v !== PAGE_TOKEN_VERSION ||
    typeof token.f !== 'string' ||
    key === undefined ||
    key.length !== 2 ||
    typeof key[0] !== 'number' ||
    typeof key[1] !== 'string'
  ) {
    throw new PageTokenMismatchError(
      'page_token is malformed or from an incompatible version; discard it and restart from the first page',
    );
  }
  if (token.f !== fingerprint) {
    throw new PageTokenMismatchError(
      'page_token does not match the query conditions; discard it and restart from the first page',
    );
  }
  return [key[0], key[1]];
}

function mapPullRequest(pr: FsPullRequest | null): SessionGit['pull_request'] {
  if (pr === null) return undefined;
  return { number: pr.number, state: pr.state === 'draft' ? 'open' : pr.state, url: pr.url };
}

interface GitTarget {
  readonly key: string;
  readonly environmentId: string;
  readonly cwd: string;
}

function gitTarget(summary: SessionSummary, workspaceCwd: string): GitTarget | undefined {
  const environmentId = summary.environmentId ?? LOCAL_ENVIRONMENT_ID;
  const cwd = environmentId === LOCAL_ENVIRONMENT_ID ? workspaceCwd : summary.environmentCwd;
  if (cwd === undefined || cwd.length === 0) return undefined;
  return { key: environmentBindingId(environmentId, cwd), environmentId, cwd };
}

class GitDomainResolver {
  private readonly cache = new Map<string, { value: SessionGit; fetchedAt: number }>();
  private readonly inflight = new Map<string, Promise<SessionGit | undefined>>();

  constructor(private readonly core: Scope) {}

  async resolveAll(
    summaries: readonly SessionSummary[],
    cwdOf: (summary: SessionSummary) => string,
  ): Promise<ReadonlyMap<string, SessionGit>> {
    const targets = summaries.flatMap((summary) => {
      const target = gitTarget(summary, cwdOf(summary));
      return target === undefined ? [] : [{ sessionId: summary.id, target }];
    });
    const now = Date.now();
    const resolvedByKey = new Map<string, SessionGit>();
    const misses = new Map<string, GitTarget>();
    for (const { target } of targets) {
      const hit = this.cache.get(target.key);
      if (hit !== undefined && now - hit.fetchedAt < GIT_DOMAIN_TTL_MS) {
        resolvedByKey.set(target.key, hit.value);
      } else {
        misses.set(target.key, target);
      }
    }
    await Promise.all(
      [...misses].map(async ([key, target]) => {
        const value = await this.load(key, target);
        if (value !== undefined) resolvedByKey.set(key, value);
      }),
    );
    return new Map(
      targets.map(({ sessionId, target }) => [
        sessionId,
        resolvedByKey.get(target.key) ?? GIT_DOMAIN_UNAVAILABLE,
      ]),
    );
  }

  private async load(key: string, target: GitTarget): Promise<SessionGit | undefined> {
    let pending = this.inflight.get(key);
    if (pending === undefined) {
      const fetchedAt = Date.now();
      pending = this.fetch(target)
        .then((value) => {
          if (value !== undefined) this.cache.set(key, { value, fetchedAt });
          return value;
        })
        .finally(() => this.inflight.delete(key));
      this.inflight.set(key, pending);
    }
    if (target.environmentId === LOCAL_ENVIRONMENT_ID) return pending;
    return withTimeout(pending, REMOTE_GIT_DOMAIN_TIMEOUT_MS).catch(() => undefined);
  }

  private async fetch(target: GitTarget): Promise<SessionGit | undefined> {
    try {
      if (target.environmentId === LOCAL_ENVIRONMENT_ID) {
        return await readSessionGit(this.core.accessor.get(IGitService), target.cwd);
      }
      const environments = this.core.accessor.get(IEnvironmentService);
      const lease = environments.acquire({ environmentId: target.environmentId }, ['fs']);
      try {
        return await readSessionGit(
          new GitService(environments, lease.environment.fs!, target.environmentId),
          target.cwd,
        );
      } finally {
        lease.dispose();
      }
    } catch (error) {
      return error instanceof EnvironmentError ? undefined : GIT_DOMAIN_UNAVAILABLE;
    }
  }
}

async function readSessionGit(git: IGitService, cwd: string): Promise<SessionGit> {
  const branch = await git.currentBranch(cwd);
  if (branch === null) return GIT_DOMAIN_UNAVAILABLE;
  const { pullRequest } = await git.pullRequestLookup(cwd);
  return {
    branch: branch.length === 0 ? undefined : branch,
    pull_request: mapPullRequest(pullRequest),
  };
}

async function runBatchArchive(
  core: Scope,
  action: 'archive' | 'restore',
  rawIds: readonly string[],
  requestId: string,
  reply: { send(payload: unknown): unknown },
): Promise<void> {
  const archived = action === 'archive';
  const ids = [...new Set(rawIds)];
  const outcomes = await setSessionArchivedBatch(core.accessor, ids, archived);
  const results: BatchItemResult[] = outcomes.map((outcome) =>
    outcome.ok
      ? { id: outcome.id, ok: true }
      : {
          id: outcome.id,
          ok: false,
          error:
            outcome.reason === 'not_found'
              ? { code: ErrorCode.SESSION_NOT_FOUND, message: outcome.message }
              : { code: ErrorCode.INTERNAL_ERROR, message: outcome.message },
        },
  );
  await core.accessor.get(ISessionIndexMirror).drain();
  const succeeded = results.filter((result) => result.ok).length;
  reply.send(
    okEnvelope({ results, succeeded, failed: results.length - succeeded }, requestId),
  );
}

async function listSessionsHere(
  core: Scope,
  worktrees: Pick<SessionWorktreeService, 'refreshFacts'>,
  gitResolver: GitDomainResolver,
  raw: Omit<SessionListQuery, 'hosts'>,
  clientKind: VisibilityClientKind | undefined,
  options: { readonly remoteHosts?: boolean } = {},
): Promise<SessionsListOutcome> {
      const query: NormalizedQuery = {
        workspaceFilter: asArray(raw.workspace_id),
        busy: raw.busy,
        activities: asArray(raw.activity),
        updatedAfter: raw.updated_after === undefined ? undefined : Date.parse(raw.updated_after),
        updatedBefore: raw.updated_before === undefined ? undefined : Date.parse(raw.updated_before),
        archived: raw.archived ?? (raw.archived_only === true ? 'true' : raw.include_archive === true ? 'all' : 'false'),
        hasPrompt: raw.exclude_empty === true ? true : raw.has_prompt,
        view: raw.view ?? 'flat',
        groupPageSize: raw.group_page_size ?? DEFAULT_GROUP_PAGE_SIZE,
        sort: raw.sort ?? 'updated_at_desc',
        includeGit: parseSessionIncludeDomains(raw.include).includes('git'),
        includeSuperAgent: includeSuperAgentValue(raw.include_superagent),
        pageSize: raw.page_size ?? DEFAULT_PAGE_SIZE,
        projection: parseSessionFields(raw.fields).length > 0,
      };

      const fingerprint = queryFingerprint(query);
      let cursor: readonly [number, string] | undefined;
      if (raw.page_token !== undefined) {
        try {
          cursor = decodePageToken(raw.page_token, fingerprint);
        } catch (error) {
          if (error instanceof PageTokenMismatchError) {
            return { ok: false, code: ErrorCode.PAGE_TOKEN_MISMATCH, message: error.message };
          }
          throw error;
        }
      }

      const { roots, registeredWorkspaceIds, visibleWorkspaceIds } =
        await loadWorkspaceVisibility(core, clientKind);

      let workspaceIds: string[] | undefined;
      if (query.workspaceFilter !== undefined) {
        const aliases = core.accessor.get(IProjectAliases);
        const sets = await Promise.all(
          query.workspaceFilter.map((id) => aliases.resolveAliasIds(id)),
        );
        if (options.remoteHosts !== true) {
          for (const id of query.workspaceFilter) {
            if (!visibleWorkspaceIds.has(id)) {
              return {
                ok: false,
                code: ErrorCode.WORKSPACE_NOT_FOUND,
                message: `workspace ${id} does not exist`,
              };
            }
          }
        }
        workspaceIds = [...new Set(sets.flat())];
      }
      const index = core.accessor.get(ISessionIndex);
      const page = await index.listRecent({
        projectIds:
          workspaceIds === undefined
            ? [...visibleWorkspaceIds]
            : workspaceIds.filter((id) => visibleWorkspaceIds.has(id)),
        includeArchived: query.archived !== 'false',
        visibility: clientKind,
      });

      const factsById = new Map<string, SessionFacts>();

      const cwdOf = (summary: SessionSummary): string | undefined => {
        const candidate = summary.cwd ?? roots.get(summary.projectId);
        return candidate !== undefined && candidate.length > 0 ? candidate : undefined;
      };

      const candidates = page.items.filter((summary) => {
        if (!isVisibleToClient(summary.visibility, clientKind)) return false;
        if (cwdOf(summary) === undefined) return false;
        if (!query.includeSuperAgent && isSuperAgentSession(summary)) return false;
        if (query.archived === 'true' && !summary.archived) return false;
        if (
          query.hasPrompt !== undefined &&
          ((summary.lastPrompt ?? '').length > 0) !== query.hasPrompt
        ) {
          return false;
        }
        if (query.updatedAfter !== undefined && summary.updatedAt < query.updatedAfter) {
          return false;
        }
        if (query.updatedBefore !== undefined && summary.updatedAt > query.updatedBefore) {
          return false;
        }
        return true;
      });

      if (query.busy !== undefined || query.activities !== undefined) {
        const missing = candidates.filter((summary) => !factsById.has(summary.id));
        for (let start = 0; start < missing.length; start += 16) {
          await Promise.all(
            missing.slice(start, start + 16).map(async (summary) => {
              factsById.set(summary.id, await resolveSessionFactsAsync(core, summary.id));
            }),
          );
        }
      }

      const filtered = candidates.filter((summary) => {
        const facts = factsById.get(summary.id);
        if (facts === undefined) return true;
        if (query.busy !== undefined && facts.busy !== query.busy) {
          return false;
        }
        if (
          query.activities !== undefined &&
          !query.activities.includes(mapSessionActivity(facts))
        ) {
          return false;
        }
        return true;
      });

      const comparator = makeComparator(query.sort);
      const sorted = filtered.toSorted(comparator);
      const keyOf = sortKeyOf(query.sort);
      const ascending = query.sort === 'updated_at_asc';
      const requiredCwdOf = (summary: SessionSummary): string => cwdOf(summary)!;

      const buildItems = async (summaries: readonly SessionSummary[]): Promise<Session[]> => {
        await worktrees.refreshFacts(summaries);
        let gitBySession: ReadonlyMap<string, SessionGit> | undefined;
        if (query.includeGit) {
          gitBySession = await gitResolver.resolveAll(summaries, requiredCwdOf);
        }
        return Promise.all(
          summaries.map(async (summary) => {
            const facts = factsById.get(summary.id) ?? (await resolveSessionFactsAsync(core, summary.id));
            factsById.set(summary.id, facts);
            return toWireSession(
              { ...summary, workspaceRoot: roots.get(summary.projectId) },
              requiredCwdOf(summary),
              facts,
              gitBySession === undefined
                ? undefined
                : (gitBySession.get(summary.id) ?? GIT_DOMAIN_UNAVAILABLE),
            );
          }),
        );
      };

      const projectIds = (summaries: readonly SessionSummary[]): SessionIdProjection[] =>
        summaries.map((summary) => ({ id: summary.id, archived: summary.archived }));

      if (query.view === 'by_workspace') {
        interface SessionGroup {
          readonly projectId: string;
          readonly rep: SessionSummary;
          readonly items: SessionSummary[];
        }
        const aliasService = core.accessor.get(IProjectAliases);
        const canonicalById = new Map<string, string>();
        const canonicalIdOf = async (workspaceId: string): Promise<string> => {
          let canonical = canonicalById.get(workspaceId);
          if (canonical === undefined) {
            const set = await aliasService.resolveAliasIds(workspaceId);
            const sortedSet = set.toSorted();
            canonical =
              sortedSet.length === 0
                ? workspaceId
                : (sortedSet.find((candidate) => registeredWorkspaceIds.has(candidate)) ??
                  (sortedSet[0] as string));
            for (const id of set) canonicalById.set(id, canonical);
          }
          return canonical;
        };
        const byWorkspace = new Map<string, SessionGroup>();
        for (const summary of sorted) {
          const groupId = await canonicalIdOf(summary.projectId);
          const group = byWorkspace.get(groupId);
          if (group === undefined) {
            byWorkspace.set(groupId, {
              projectId: groupId,
              rep: summary,
              items: [summary],
            });
          } else {
            group.items.push(summary);
          }
        }
        const groupList = [...byWorkspace.values()];
        const groupComparator = (a: SessionGroup, b: SessionGroup): number => {
          const ka = keyOf(a.rep);
          const kb = keyOf(b.rep);
          if (ka !== kb) return ascending ? ka - kb : kb - ka;
          return a.projectId < b.projectId ? -1 : a.projectId > b.projectId ? 1 : 0;
        };
        groupList.sort(groupComparator);

        let start = 0;
        if (raw.page !== undefined) {
          start = (raw.page - 1) * query.pageSize;
        } else if (cursor !== undefined) {
          const [cursorKey, cursorId] = cursor;
          const cursorGroup: SessionGroup = {
            projectId: cursorId,
            rep: { id: cursorId, updatedAt: cursorKey, createdAt: cursorKey } as SessionSummary,
            items: [],
          };
          start = groupList.findIndex((group) => groupComparator(group, cursorGroup) > 0);
          if (start === -1) start = groupList.length;
        }

        const windowGroups = groupList.slice(start, start + query.pageSize);
        const hasMore = start + query.pageSize < groupList.length;
        const lastGroup = windowGroups.at(-1);
        const nextPageToken =
          raw.page === undefined && hasMore && lastGroup !== undefined
            ? encodePageToken(fingerprint, keyOf(lastGroup.rep), lastGroup.projectId)
            : undefined;

        const groups = await Promise.all(
          windowGroups.map(async (group) => {
            const served = group.items.slice(0, query.groupPageSize);
            return {
              workspace_id: group.projectId,
              sessions: query.projection ? projectIds(served) : await buildItems(served),
              total: group.items.length,
            };
          }),
        );

        return {
          ok: true,
          data: { groups, total: groupList.length, has_more: hasMore, next_page_token: nextPageToken },
        };
      }

      let window: SessionSummary[];
      let hasMore: boolean;
      const usesIdCursor = raw.before_id !== undefined || raw.after_id !== undefined;

      if (raw.before_id !== undefined) {
        const anchor = await index.get(raw.before_id);
        if (anchor === undefined) {
          window = [];
          hasMore = false;
        } else {
          const start = sorted.findIndex((item) => comparator(item, anchor) > 0);
          if (start === -1) {
            window = [];
            hasMore = false;
          } else {
            window = sorted.slice(start, start + query.pageSize);
            hasMore = start + query.pageSize < sorted.length;
          }
        }
      } else if (raw.after_id !== undefined) {
        const anchor = await index.get(raw.after_id);
        if (anchor === undefined) {
          window = [];
          hasMore = false;
        } else {
          const end = sorted.findIndex((item) => comparator(item, anchor) >= 0);
          const candidates = end === -1 ? sorted : sorted.slice(0, end);
          window = candidates.slice(0, query.pageSize);
          hasMore = candidates.length > query.pageSize;
        }
      } else {
        let start = 0;
        if (raw.page !== undefined) {
          start = (raw.page - 1) * query.pageSize;
        } else if (cursor !== undefined) {
          const [cursorKey, cursorId] = cursor;
          const cursorItem = {
            id: cursorId,
            updatedAt: cursorKey,
            createdAt: cursorKey,
          } as SessionSummary;
          start = sorted.findIndex((item) => comparator(item, cursorItem) > 0);
          if (start === -1) start = sorted.length;
        }
        window = sorted.slice(start, start + query.pageSize);
        hasMore = start + query.pageSize < sorted.length;
      }

      const lastServed = window.at(-1);
      const nextPageToken =
        raw.page === undefined && !usesIdCursor && hasMore && lastServed !== undefined
          ? encodePageToken(fingerprint, keyOf(lastServed), lastServed.id)
          : undefined;

      const items = query.projection ? projectIds(window) : await buildItems(window);

      return {
        ok: true,
        data: {
          items,
          total: sorted.length,
          has_more: hasMore,
          next_page_token: nextPageToken,
        },
      };
}

export function registerSessionListAndBatchRoutes(
  app: SessionListRouteHost,
  core: Scope,
  worktrees: Pick<SessionWorktreeService, 'refreshFacts'>,
  hosts?: HostSources,
): void {
  const gitResolver = new GitDomainResolver(core);
  const listRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions',
      querystring: listSessionsQuery,
      success: { data: listSessionsResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.PAGE_TOKEN_MISMATCH]: {},
        [ErrorCode.HOST_UNAVAILABLE]: {},
      },
      description:
        "List sessions with filtering, sorting, optional workspace grouping (view=by_workspace), optional git branch/PR metadata (include=git), or lightweight id projection (fields=id,archived; page_size ceiling relaxed to 10000). Paginate with page_token, 1-based page, or flat before_id/after_id cursors. SuperAgent router and worker sessions are hidden unless include_superagent=true. hosts=include merges sessions from the app-created projects on every SSH host.",
      tags: ['sessions'],
    },
    async (req, reply) => {
      const raw = req.query;
      const { hosts: includeHosts, include_superagent: includeSuperAgent, ...query } = raw;
      const hostClientKind = callerClientKind(core, req.headers);
      const view = visibilityClientKind(hostClientKind);
      const local = (next: Omit<ListSessionsQuery, 'hosts'>) =>
        listSessionsHere(
          core,
          worktrees,
          gitResolver,
          { ...next, include_superagent: includeSuperAgent },
          view,
          { remoteHosts: includeHosts === 'include' && hosts !== undefined },
        );
      const outcome = includeHosts === 'include' && hosts !== undefined
        ? query.view !== 'by_workspace' && query.page_size === undefined && query.page_token === undefined && query.page === undefined && query.before_id === undefined && query.after_id === undefined
          ? await listAllSessionsAcrossHosts(query, hosts, local, { clientKind: hostClientKind })
          : await listSessionsAcrossHosts(query, hosts, local, { clientKind: hostClientKind })
        : await local(query);
      reply.send(outcome.ok ? okEnvelope(outcome.data, req.id) : errEnvelope(outcome.code, outcome.message, req.id));
    },
  );

  app.get(
    listRoute.path,
    listRoute.options,
    listRoute.handler as Parameters<SessionListRouteHost['get']>[2],
  );

  const importHintRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions::import-hint',
      querystring: sessionImportHintQuerySchema,
      success: { data: sessionImportHintResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
      },
      description:
        'List the client kinds that have created sessions hidden from the target client. Reads a cached hint without scanning session directories, so a kind stays listed after its sessions are imported.',
      tags: ['sessions'],
      operationId: 'getSessionImportHint',
    },
    async (req, reply) => {
      const clientKinds = await readSessionImportHint(
        core.accessor.get(IAtomicDocumentStore),
        core.accessor.get(IBootstrapService),
        req.query.target,
      );
      reply.send(okEnvelope({ client_kinds: clientKinds }, req.id));
    },
  );

  app.get(
    importHintRoute.path,
    importHintRoute.options,
    importHintRoute.handler as Parameters<SessionListRouteHost['get']>[2],
  );

  const importableRoute = defineRoute(
    {
      method: 'GET',
      path: '/sessions::importable',
      querystring: importableSessionsQuerySchema,
      success: { data: importableSessionsResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        [ErrorCode.PAGE_TOKEN_MISMATCH]: {},
      },
      description:
        'Search sessions created by client_kinds (default: every importable kind) that are hidden from the target client and have a prompt, including archived ones, grouped by working directory on the server and paginated by cursor. q matches title, directory, or session id; session_id matches an exact session.',
      tags: ['sessions'],
      operationId: 'listImportableSessions',
    },
    async (req, reply) => {
      const index = core.accessor.get(ISessionIndex);
      try {
        const page = await index.listByDirectory({
          includeArchived: true,
          clientKinds: asArray(req.query.client_kinds) ?? IMPORTABLE_CLIENT_KINDS,
          target: req.query.target,
          limit: req.query.limit ?? 50,
          ...(req.query.q === undefined ? {} : { text: req.query.q }),
          ...(req.query.session_id === undefined ? {} : { sessionId: req.query.session_id }),
          ...(req.query.cursor === undefined ? {} : { cursor: req.query.cursor }),
        });
        const groups = page.groups.map((group) => ({
          key: group.key,
          cwd: group.cwd,
          workspace_id: group.projectId,
          total: group.total,
          items: group.items.map((summary) => ({
            id: summary.id,
            title: summary.title,
            client_kind: summary.clientKind,
            workspace_id: summary.projectId,
            cwd: group.cwd,
            updated_at: new Date(summary.updatedAt).toISOString(),
            archived: summary.archived,
          })),
        }));
        reply.send(
          okEnvelope(
            {
              total: page.total,
              groups,
              ...(page.nextCursor === undefined ? {} : { next_cursor: page.nextCursor }),
            },
            req.id,
          ),
        );
      } catch (error) {
        if (error instanceof InvalidGroupCursorError) {
          reply.send(
            errEnvelope(
              ErrorCode.PAGE_TOKEN_MISMATCH,
              'cursor is invalid; discard it and restart from the first page',
              req.id,
            ),
          );
          return;
        }
        throw error;
      }
    },
  );

  app.get(
    importableRoute.path,
    importableRoute.options,
    importableRoute.handler as Parameters<SessionListRouteHost['get']>[2],
  );

  const importRoute = defineRoute(
    {
      method: 'POST',
      path: '/sessions::import',
      body: importSessionsRequestSchema,
      success: { data: batchSessionsResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
      },
      description:
        'Batch-import sessions into the target client by adding it to their visibility and to their project visibility, without materializing cold sessions. Sessions already visible to the target succeed unchanged.',
      tags: ['sessions'],
      operationId: 'importSessions',
    },
    async (req, reply) => {
      const ids = [...new Set(req.body.ids)];
      const outcomes = await importSessionsBatch(core.accessor, ids, req.body.target);
      await core.accessor.get(ISessionIndexMirror).drain();
      const results: BatchItemResult[] = outcomes.map((outcome) => {
        if (outcome.ok) {
          publishSessionUpdated(core, outcome.id);
          return { id: outcome.id, ok: true };
        }
        return {
          id: outcome.id,
          ok: false,
          error: {
            code: outcome.reason === 'not_found' ? ErrorCode.SESSION_NOT_FOUND : ErrorCode.INTERNAL_ERROR,
            message: outcome.message,
          },
        };
      });
      const succeeded = results.filter((result) => result.ok).length;
      reply.send(
        okEnvelope({ results, succeeded, failed: results.length - succeeded }, req.id),
      );
    },
  );

  app.post(
    importRoute.path,
    importRoute.options,
    importRoute.handler as Parameters<SessionListRouteHost['post']>[2],
  );

  for (const action of ['archive', 'restore'] as const) {
    const batchRoute = defineRoute(
      {
        method: 'POST',
        path: `/sessions::${action}`,
        body: batchSessionsRequestSchema,
        success: { data: batchSessionsResponseSchema },
        errors: {
          [ErrorCode.VALIDATION_FAILED]: { detailsSchema },
        },
        description: `Batch-${action} sessions by id ({ ids }, <= 5000 unique). Per-item results — a missing session folds into its own item; cold sessions are patched without materialization.`,
        tags: ['sessions'],
      },
      async (req, reply) => {
        await runBatchArchive(core, action, req.body.ids, req.id, reply);
      },
    );
    app.post(
      batchRoute.path,
      batchRoute.options,
      batchRoute.handler as Parameters<SessionListRouteHost['post']>[2],
    );
  }
}
