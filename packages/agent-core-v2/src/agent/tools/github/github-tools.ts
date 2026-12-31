import { z } from 'zod';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import { createDecorator } from '#/_base/di/instantiation';
import type { FetchLike } from '#/_base/utils/fetchLike';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  failedToolReturn,
  syntheticToolFailure,
  type AgentToolPrepared,
  type AgentToolResultFields,
} from '#/agent/toolExecutor/toolPrepared';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { IConfigService } from '#/app/config/config';
import { toInputJsonSchema } from '#/tool/input-schema';
import { ToolOutputAccumulator } from '#/tool/output-accumulator';
import { literalRulePattern, matchesGlobRuleSubject } from '#/tool/rule-match';
import {
  RepoMutations,
  ToolAccesses,
  ToolSideEffects,
  type RepoMutation,
  type ToolSideEffect,
} from '#/tool/toolContract';

import {
  hasGitHubToken,
  resolveGitHubBaseUrl,
  resolveGitHubProxyConfig,
  resolveGitHubToken,
} from './configSection';
import type { GitHubToolSpec, IGitHubTool } from './github';
import { githubRequest, type GitHubRequestOptions } from './github-request';
import { createGitHubFetch, type GitHubProxySettings } from './github-proxy';
import {
  projectBranch,
  projectCheckRun,
  projectCodeSearch,
  projectComment,
  projectCommit,
  projectCommitDetail,
  projectFileContents,
  projectIssue,
  projectIssueDetail,
  projectIssueSearch,
  projectPull,
  projectPullDetail,
  projectPullFile,
  projectRelease,
  projectRepoDetail,
  projectRepoSearch,
  projectTreeListing,
  projectUser,
  projectWorkflowJob,
  projectWorkflowRun,
  shapeArray,
  shapeObject,
  shapeSearch,
  shapeWrappedList,
} from './github-shape';

const owner = z.string().min(1).describe('Repository owner (user or organization login).');
const repo = z.string().min(1).describe('Repository name.');
const perPage = z.number().int().min(1).max(100).optional().describe('Results per page (1–100).');
const page = z.number().int().min(1).optional().describe('Page number (1-based).');

export interface GitHubToolDeps {
  readonly config: IConfigService;
  readonly fetchImpl?: FetchLike;
}

export abstract class GitHubToolBase implements IGitHubTool {
  declare readonly _serviceBrand: undefined;
  readonly name: string;
  readonly sideEffect: ToolSideEffect;
  readonly repoMutation: RepoMutation;
  readonly description: string;
  readonly parameters: Record<string, unknown>;

  protected constructor(
    private readonly spec: GitHubToolSpec,
    private readonly deps: GitHubToolDeps,
  ) {
    this.name = spec.name;
    this.description = spec.description;
    this.parameters = toInputJsonSchema(spec.schema);
    const mutating = spec.mutating === true;
    this.sideEffect = mutating ? ToolSideEffects.write : ToolSideEffects.read;
    this.repoMutation = mutating ? RepoMutations.possible : RepoMutations.none;
  }

  prepare({ args }: ToolPrepareContext): ToolPreparation<AgentToolPrepared> {
    const parsed = this.spec.schema.safeParse(args);
    const base: AgentToolPrepared = {
      accesses: ToolAccesses.none(),
      description: this.spec.name,
      approvalRule: this.spec.name,
    };
    if (!parsed.success) {
      return syntheticToolFailure(
        `Invalid arguments for ${this.spec.name}: ${parsed.error.message}`,
        base,
      );
    }
    const subject = this.spec.subject(parsed.data);
    return {
      type: 'execute',
      prepared: {
        ...base,
        approvalRule: literalRulePattern(this.spec.name, subject),
        matchesRule: (ruleArgs, decision) => matchesGlobRuleSubject(ruleArgs, subject, decision),
      },
    };
  }

  execute(
    ctx: ToolExecuteContext<unknown, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): ToolReturn | Promise<ToolReturn> {
    const parsed = this.spec.schema.safeParse(ctx.args);
    if (!parsed.success) {
      return failedToolReturn(`Invalid arguments for ${this.spec.name}: ${parsed.error.message}`);
    }
    return this.run(this.spec, parsed.data, ctx);
  }

  private routedCache: { key: string; impl: ReturnType<typeof createGitHubFetch> } | undefined;

  private routedFetch(): ReturnType<typeof createGitHubFetch> {
    const settings: GitHubProxySettings = resolveGitHubProxyConfig(this.deps.config);
    const key = [
      settings.proxy ?? '',
      settings.mirror ?? '',
      String(settings.fallback),
      settings.domains.join(','),
      settings.mirrorHosts.join(','),
    ].join('|');
    const cached = this.routedCache;
    if (cached !== undefined && cached.key === key) return cached.impl;
    const impl = createGitHubFetch(settings, {
      fetchImpl: (input, init) => globalThis.fetch(input, init),
    });
    this.routedCache = { key, impl };
    return impl;
  }

  private async run(
    spec: GitHubToolSpec,
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    args: any,
    ctx: { readonly signal: AbortSignal; set(fields: Partial<AgentToolResultFields>): void },
  ): Promise<ToolReturn> {
    const query = spec.query?.(args);
    const body = spec.body !== undefined ? spec.body(args) : undefined;
    const token = resolveGitHubToken(this.deps.config);
    const baseUrl = resolveGitHubBaseUrl(this.deps.config);
    const options: GitHubRequestOptions = {
      ...(query !== undefined ? { query } : {}),
      ...(body !== undefined ? { body } : {}),
      ...(spec.accept !== undefined ? { accept: spec.accept } : {}),
      ...(token !== undefined ? { token } : {}),
      ...(baseUrl !== undefined ? { baseUrl } : {}),
      ...(spec.maxBytes !== undefined ? { maxBytes: spec.maxBytes } : {}),
    };

    const res = await githubRequest(spec.method, spec.path(args), options, {
      fetchImpl: this.deps.fetchImpl ?? this.routedFetch(),
      signal: ctx.signal,
    });
    if (!res.ok) {
      const detailLimit = res.status >= 500 ? 2000 : 400;
      const detail = res.body ? `\n${res.body.slice(0, detailLimit)}` : '';
      const status = res.status > 0 ? ` (status ${String(res.status)})` : '';
      const resetNote = res.rateReset !== undefined ? ` (rate limit resets at ${res.rateReset})` : '';
      return failedToolReturn(`${res.error ?? 'GitHub request failed'}${status}${resetNote}${detail}`);
    }
    const builder = new ToolOutputAccumulator();
    const shaped = spec.shape?.({ body: res.body, nextPage: res.nextPage }, args) ?? res.body;
    const rate = rateNotice(res.rateRemaining);
    builder.write((shaped || '(empty response)') + rate);
    return builder.toToolReturn(ctx);
  }
}

function rateNotice(remaining: number | undefined): string {
  if (typeof remaining !== 'number') return '';
  const warning = remaining < 100 ? ' — the GitHub API budget is nearly exhausted' : '';
  return `\n\n(GitHub rate limit remaining: ${String(remaining)}${warning})`;
}

function defineGitHubSpec<Input extends z.ZodType>(spec: GitHubToolSpec<Input>): GitHubToolSpec {
  return spec;
}

export function makeGitHubToolCtor<Input extends z.ZodType>(
  spec: GitHubToolSpec<Input>,
): new (config: IConfigService) => GitHubToolBase {
  class GitHubAgentTool extends GitHubToolBase {
    constructor(@IConfigService config: IConfigService) {
      super(spec, {
        config,
      });
    }
  }
  return GitHubAgentTool;
}

const repoBase = (a: { owner: string; repo: string }): string => `${a.owner}/${a.repo}`;
const repoPath = (a: { owner: string; repo: string }): string =>
  `/repos/${encodeURIComponent(a.owner)}/${encodeURIComponent(a.repo)}`;
const encodePathSegments = (value: string): string => {
  const stripped = value.replace(/^\/+/, '');
  if (stripped.length === 0) return '';
  return stripped.split('/').map(encodeURIComponent).join('/');
};
const normalizeRefPath = (value: string): string =>
  encodePathSegments(value.replace(/^\/+/, '').replace(/^refs\//, ''));
const normalizeBranchName = (value: string): string =>
  value.replace(/^\/+/, '').replace(/^refs\/heads\//, '');

const GITHUB_SPEC_BASE: GitHubToolSpec[] = [
  defineGitHubSpec({
    name: 'GitHubGetRepo',
    description: 'Get metadata for a repository (description, default branch, stars, visibility).',
    schema: z.object({ owner, repo }),
    method: 'GET',
    path: (a) => repoPath(a),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListBranches',
    description: 'List branches in a repository.',
    schema: z.object({ owner, repo, perPage, page }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/branches`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListCommits',
    description: 'List commits on a repository, optionally filtered by branch/sha or path.',
    schema: z.object({
      owner,
      repo,
      sha: z.string().optional().describe('Branch name or commit SHA to start from.'),
      path: z.string().optional().describe('Only commits touching this file path.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/commits`,
    query: (a) => ({ sha: a.sha, path: a.path, per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetCommit',
    description: 'Get a single commit, including its diff stats and changed files.',
    schema: z.object({
      owner,
      repo,
      ref: z.string().min(1).describe('Commit SHA, branch, or tag.'),
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/commits/${encodeURIComponent(a.ref)}`,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetFileContents',
    description:
      'Get a file or directory listing. Text files are returned decoded to UTF-8 (truncated to `maxChars`); binary files return metadata only.',
    schema: z.object({
      owner,
      repo,
      path: z
        .string()
        .default('')
        .describe('Path to the file or directory in the repo (empty or `/` for repository root).'),
      ref: z
        .string()
        .optional()
        .describe('Branch, tag, or commit SHA (defaults to the default branch).'),
      maxChars: z
        .number()
        .int()
        .min(1)
        .max(40_000)
        .optional()
        .describe('Maximum characters of decoded text to return (default 40000).'),
    }),
    method: 'GET',
    path: (a) => {
      const encoded = encodePathSegments(a.path);
      return encoded.length > 0 ? `${repoPath(a)}/contents/${encoded}` : `${repoPath(a)}/contents`;
    },
    query: (a) => ({ ref: a.ref }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreateOrUpdateFile',
    description:
      'Create or update a file. Provide plain-text `content` (encoded to base64 automatically). Pass `sha` when updating an existing file.',
    schema: z.object({
      owner,
      repo,
      path: z.string().min(1).describe('Path to the file in the repo.'),
      message: z.string().min(1).describe('Commit message.'),
      content: z.string().describe('Plain (UTF-8) file content.'),
      branch: z.string().optional().describe('Target branch (defaults to the default branch).'),
      sha: z
        .string()
        .optional()
        .describe('Blob SHA of the file being replaced (required when updating).'),
    }),
    method: 'PUT',
    path: (a) => `${repoPath(a)}/contents/${encodePathSegments(a.path)}`,
    body: (a) => ({
      message: a.message,
      content: Buffer.from(a.content, 'utf8').toString('base64'),
      branch: a.branch,
      sha: a.sha,
    }),
    mutating: true,
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubGetRef',
    description:
      'Get a Git reference (branch or tag head). Returns the current SHA for ref names like `heads/main`.',
    schema: z.object({
      owner,
      repo,
      ref: z
        .string()
        .min(1)
        .describe('Ref name relative to `refs/`, e.g. `heads/main` or `tags/v1`.'),
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/git/ref/${normalizeRefPath(a.ref)}`,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreateTree',
    description:
      'Create a Git tree from file entries. Pair with GitHubCreateCommit and GitHubUpdateRef to push commits via the API without a local clone.',
    schema: z.object({
      owner,
      repo,
      baseTree: z
        .string()
        .optional()
        .describe('SHA of an existing tree to apply the entries on top of.'),
      tree: z
        .array(
          z.object({
            path: z.string().min(1).describe('Path relative to the repository root.'),
            mode: z
              .enum(['100644', '100755', '040000', '160000', '120000'])
              .optional()
              .describe('Entry mode; defaults to 100644 (regular file).'),
            type: z
              .enum(['blob', 'tree', 'commit'])
              .optional()
              .describe('Entry type; defaults to blob.'),
            content: z
              .string()
              .optional()
              .describe('Plain UTF-8 file content (creates a new blob).'),
            sha: z
              .string()
              .optional()
              .describe('SHA of an existing blob/tree to point the entry at.'),
          }),
        )
        .min(1)
        .describe('Tree entries to write.'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/git/trees`,
    body: (a) => ({ base_tree: a.baseTree, tree: a.tree }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreateCommit',
    description: 'Create a commit object for a tree SHA with parent commit SHAs.',
    schema: z.object({
      owner,
      repo,
      message: z.string().min(1).describe('Commit message.'),
      tree: z.string().min(1).describe('Git tree SHA the commit points to.'),
      parents: z.array(z.string()).min(1).describe('Parent commit SHAs (one for a normal commit).'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/git/commits`,
    body: (a) => ({ message: a.message, tree: a.tree, parents: a.parents }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubUpdateRef',
    description:
      'Point a Git reference at a new commit SHA — the final step of pushing commits via the API.',
    schema: z.object({
      owner,
      repo,
      ref: z.string().min(1).describe('Ref name relative to `refs/`, e.g. `heads/main`.'),
      sha: z.string().min(1).describe('Commit SHA the ref should point to.'),
      force: z.boolean().optional().describe('Overwrite the ref even when not a fast-forward.'),
    }),
    method: 'PATCH',
    path: (a) => `${repoPath(a)}/git/refs/${normalizeRefPath(a.ref)}`,
    body: (a) => ({ sha: a.sha, force: a.force }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreateBranch',
    description: 'Create a new branch pointing at an existing commit SHA.',
    schema: z.object({
      owner,
      repo,
      branch: z.string().min(1).describe('New branch name.'),
      sha: z.string().min(1).describe('Commit SHA the new branch points to.'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/git/refs`,
    body: (a) => ({ ref: `refs/heads/${normalizeBranchName(a.branch)}`, sha: a.sha }),
    mutating: true,
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubListIssues',
    description:
      'List issues in a repository (excludes pull requests unless combined with search).',
    schema: z.object({
      owner,
      repo,
      state: z.enum(['open', 'closed', 'all']).optional().describe('Issue state filter.'),
      labels: z.string().optional().describe('Comma-separated label names.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/issues`,
    query: (a) => ({ state: a.state, labels: a.labels, per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetIssue',
    description: 'Get a single issue by number.',
    schema: z.object({ owner, repo, issueNumber: z.number().int().describe('Issue number.') }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/issues/${String(a.issueNumber)}`,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreateIssue',
    description: 'Create a new issue.',
    schema: z.object({
      owner,
      repo,
      title: z.string().min(1).describe('Issue title.'),
      body: z.string().optional().describe('Issue body (Markdown).'),
      labels: z.array(z.string()).optional().describe('Label names to apply.'),
      assignees: z.array(z.string()).optional().describe('User logins to assign.'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/issues`,
    body: (a) => ({ title: a.title, body: a.body, labels: a.labels, assignees: a.assignees }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubUpdateIssue',
    description: 'Update an issue (title, body, state, labels, assignees).',
    schema: z.object({
      owner,
      repo,
      issueNumber: z.number().int().describe('Issue number.'),
      title: z.string().optional(),
      body: z.string().optional(),
      state: z.enum(['open', 'closed']).optional(),
      labels: z.array(z.string()).optional(),
      assignees: z.array(z.string()).optional(),
    }),
    method: 'PATCH',
    path: (a) => `${repoPath(a)}/issues/${String(a.issueNumber)}`,
    body: (a) => ({
      title: a.title,
      body: a.body,
      state: a.state,
      labels: a.labels,
      assignees: a.assignees,
    }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubAddIssueComment',
    description: 'Add a comment to an issue or pull request.',
    schema: z.object({
      owner,
      repo,
      issueNumber: z.number().int().describe('Issue or PR number.'),
      body: z.string().min(1).describe('Comment body (Markdown).'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/issues/${String(a.issueNumber)}/comments`,
    body: (a) => ({ body: a.body }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListIssueComments',
    description: 'List comments on an issue or pull request.',
    schema: z.object({
      owner,
      repo,
      issueNumber: z.number().int().describe('Issue or PR number.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/issues/${String(a.issueNumber)}/comments`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubListPRs',
    description: 'List pull requests in a repository.',
    schema: z.object({
      owner,
      repo,
      state: z.enum(['open', 'closed', 'all']).optional(),
      head: z.string().optional().describe('Filter by head branch (user:ref).'),
      base: z.string().optional().describe('Filter by base branch name.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls`,
    query: (a) => ({
      state: a.state,
      head: a.head,
      base: a.base,
      per_page: a.perPage,
      page: a.page,
    }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetPR',
    description: 'Get a single pull request by number.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}`,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetPRDiff',
    description: 'Get the unified diff for a pull request.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}`,
    accept: 'application/vnd.github.diff',
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetPRFiles',
    description: 'List the files changed in a pull request.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}/files`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreatePR',
    description: 'Open a new pull request.',
    schema: z.object({
      owner,
      repo,
      title: z.string().min(1).describe('PR title.'),
      head: z.string().min(1).describe('Source branch (or user:branch for cross-repo).'),
      base: z.string().min(1).describe('Target branch to merge into.'),
      body: z.string().optional().describe('PR description (Markdown).'),
      draft: z.boolean().optional().describe('Open as a draft PR.'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/pulls`,
    body: (a) => ({ title: a.title, head: a.head, base: a.base, body: a.body, draft: a.draft }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubUpdatePR',
    description: 'Update a pull request (title, body, state, base branch).',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      title: z.string().optional(),
      body: z.string().optional(),
      state: z.enum(['open', 'closed']).optional(),
      base: z.string().optional().describe('New base branch.'),
    }),
    method: 'PATCH',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}`,
    body: (a) => ({ title: a.title, body: a.body, state: a.state, base: a.base }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubMergePR',
    description: 'Merge a pull request.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      commitTitle: z.string().optional().describe('Title for the merge commit.'),
      mergeMethod: z.enum(['merge', 'squash', 'rebase']).optional().describe('Merge strategy.'),
    }),
    method: 'PUT',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}/merge`,
    body: (a) => ({ commit_title: a.commitTitle, merge_method: a.mergeMethod }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubCreatePRReview',
    description: 'Submit a review on a pull request (APPROVE, REQUEST_CHANGES, or COMMENT).',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      event: z.enum(['APPROVE', 'REQUEST_CHANGES', 'COMMENT']).describe('Review action.'),
      body: z.string().optional().describe('Review summary comment.'),
    }),
    method: 'POST',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}/reviews`,
    body: (a) => ({ event: a.event, body: a.body }),
    mutating: true,
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListPRReviewComments',
    description: 'List review comments (inline code comments) on a pull request.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}/comments`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubSearchCode',
    description:
      'Search code across GitHub. Use qualifiers like `repo:owner/name`, `path:`, `language:`.',
    schema: z.object({ q: z.string().min(1).describe('Search query.'), perPage, page }),
    method: 'GET',
    path: () => '/search/code',
    query: (a) => ({ q: a.q, per_page: a.perPage, page: a.page }),
    accept: 'application/vnd.github.text-match+json',
    subject: (a) => a.q,
  }),
  defineGitHubSpec({
    name: 'GitHubSearchRepos',
    description:
      'Search repositories. Supports qualifiers like `language:`, `stars:>100`, `user:`.',
    schema: z.object({
      q: z.string().min(1).describe('Search query.'),
      sort: z.enum(['stars', 'forks', 'updated']).optional(),
      perPage,
      page,
    }),
    method: 'GET',
    path: () => '/search/repositories',
    query: (a) => ({ q: a.q, sort: a.sort, per_page: a.perPage, page: a.page }),
    subject: (a) => a.q,
  }),
  defineGitHubSpec({
    name: 'GitHubSearchIssues',
    description:
      'Search issues and pull requests. Supports qualifiers like `repo:`, `is:pr`, `author:`, `state:`.',
    schema: z.object({
      q: z.string().min(1).describe('Search query.'),
      sort: z.enum(['comments', 'created', 'updated']).optional(),
      perPage,
      page,
    }),
    method: 'GET',
    path: () => '/search/issues',
    query: (a) => ({ q: a.q, sort: a.sort, per_page: a.perPage, page: a.page }),
    subject: (a) => a.q,
  }),

  defineGitHubSpec({
    name: 'GitHubListWorkflowRuns',
    description: 'List GitHub Actions workflow runs for a repository.',
    schema: z.object({
      owner,
      repo,
      branch: z.string().optional().describe('Filter by branch.'),
      status: z
        .string()
        .optional()
        .describe('Filter by status/conclusion (e.g. success, failure, in_progress).'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/actions/runs`,
    query: (a) => ({ branch: a.branch, status: a.status, per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetRepoTree',
    description:
      'List a repository tree recursively (paths, types, sizes, SHAs) without cloning it.',
    schema: z.object({
      owner,
      repo,
      treeSha: z
        .string()
        .min(1)
        .describe('Tree SHA, branch name, or tag to list. Use GitHubGetRef to resolve a branch.'),
      recursive: z.boolean().optional().describe('Descend into subdirectories (default true).'),
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/git/trees/${encodeURIComponent(a.treeSha)}`,
    query: (a) => ({ recursive: a.recursive === false ? undefined : '1' }),
    shape: ({ body }) => projectTreeListing(body),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListPRCommits',
    description: 'List the commits in a pull request.',
    schema: z.object({
      owner,
      repo,
      pullNumber: z.number().int().describe('Pull request number.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/pulls/${String(a.pullNumber)}/commits`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetCheckRuns',
    description: 'List CI check runs for a commit ref (status and conclusion per check).',
    schema: z.object({
      owner,
      repo,
      ref: z.string().min(1).describe('Commit SHA, branch, or tag.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/commits/${encodeURIComponent(a.ref)}/check-runs`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubListWorkflowRunJobs',
    description: 'List the jobs of a GitHub Actions workflow run.',
    schema: z.object({
      owner,
      repo,
      runId: z.number().int().describe('Workflow run id.'),
      perPage,
      page,
    }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/actions/runs/${String(a.runId)}/jobs`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetWorkflowRun',
    description: 'Get a single GitHub Actions workflow run.',
    schema: z.object({ owner, repo, runId: z.number().int().describe('Workflow run id.') }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/actions/runs/${String(a.runId)}`,
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubListReleases',
    description: 'List releases for a repository.',
    schema: z.object({ owner, repo, perPage, page }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/releases`,
    query: (a) => ({ per_page: a.perPage, page: a.page }),
    subject: repoBase,
  }),
  defineGitHubSpec({
    name: 'GitHubGetLatestRelease',
    description: 'Get the latest published release for a repository.',
    schema: z.object({ owner, repo }),
    method: 'GET',
    path: (a) => `${repoPath(a)}/releases/latest`,
    subject: repoBase,
  }),

  defineGitHubSpec({
    name: 'GitHubGetMe',
    description: 'Get the authenticated user (verifies the configured token).',
    schema: z.object({}),
    method: 'GET',
    path: () => '/user',
    subject: () => 'me',
  }),
];

type GitHubSpecExtra = Pick<GitHubToolSpec, 'shape' | 'maxBytes'>;

const GITHUB_SPEC_EXTRAS: Readonly<Record<string, GitHubSpecExtra>> = {
  GitHubGetRepo: { shape: ({ body }) => shapeObject(body, projectRepoDetail) },
  GitHubListBranches: { shape: ({ body, nextPage }) => shapeArray(body, projectBranch, { nextPage }) },
  GitHubListCommits: { shape: ({ body, nextPage }) => shapeArray(body, projectCommit, { nextPage }) },
  GitHubGetCommit: { shape: ({ body }) => shapeObject(body, projectCommitDetail) },
  GitHubListIssues: { shape: ({ body, nextPage }) => shapeArray(body, projectIssue, { nextPage }) },
  GitHubGetIssue: { shape: ({ body }) => shapeObject(body, projectIssueDetail) },
  GitHubListIssueComments: {
    shape: ({ body, nextPage }) => shapeArray(body, projectComment, { nextPage }),
  },
  GitHubListPRs: { shape: ({ body, nextPage }) => shapeArray(body, projectPull, { nextPage }) },
  GitHubGetPR: { shape: ({ body }) => shapeObject(body, projectPullDetail) },
  GitHubGetPRDiff: { maxBytes: 200_000 },
  GitHubGetPRFiles: {
    shape: ({ body, nextPage }) => shapeArray(body, projectPullFile, { nextPage }),
  },
  GitHubListPRReviewComments: {
    shape: ({ body, nextPage }) => shapeArray(body, projectComment, { nextPage }),
  },
  GitHubSearchCode: { shape: ({ body, nextPage }) => shapeSearch(body, projectCodeSearch, { body, nextPage }) },
  GitHubSearchRepos: { shape: ({ body, nextPage }) => shapeSearch(body, projectRepoSearch, { body, nextPage }) },
  GitHubSearchIssues: { shape: ({ body, nextPage }) => shapeSearch(body, projectIssueSearch, { body, nextPage }) },
  GitHubListPRCommits: {
    shape: ({ body, nextPage }) => shapeArray(body, projectCommit, { nextPage }),
  },
  GitHubGetCheckRuns: {
    shape: ({ body, nextPage }) =>
      shapeWrappedList(body, 'check_runs', projectCheckRun, { body, nextPage }),
  },
  GitHubListWorkflowRunJobs: {
    shape: ({ body, nextPage }) =>
      shapeWrappedList(body, 'jobs', projectWorkflowJob, { body, nextPage }),
  },
  GitHubListWorkflowRuns: {
    shape: ({ body, nextPage }) =>
      shapeWrappedList(body, 'workflow_runs', projectWorkflowRun, { body, nextPage }),
  },
  GitHubGetWorkflowRun: { shape: ({ body }) => shapeObject(body, projectWorkflowRun) },
  GitHubListReleases: {
    shape: ({ body, nextPage }) => shapeArray(body, projectRelease, { nextPage }),
  },
  GitHubGetLatestRelease: { shape: ({ body }) => shapeObject(body, projectRelease) },
  GitHubGetFileContents: {
    shape: ({ body }, args: unknown) => {
      const maxChars = (args as { readonly maxChars?: number }).maxChars ?? 40_000;
      return projectFileContents(body, Number(maxChars));
    },
  },
  GitHubGetMe: { shape: ({ body }) => shapeObject(body, projectUser) },
};

export const GITHUB_SPECS: GitHubToolSpec[] = [];
for (const spec of GITHUB_SPEC_BASE) {
  const extra = GITHUB_SPEC_EXTRAS[spec.name];
  GITHUB_SPECS.push(extra === undefined ? spec : { ...spec, ...extra });
}

export const GITHUB_READONLY_TOOL_NAMES: readonly string[] = GITHUB_SPECS.filter(
  (spec) => spec.mutating !== true,
).map((spec) => spec.name);

export const GITHUB_MUTATING_TOOL_NAMES: readonly string[] = GITHUB_SPECS.filter(
  (spec) => spec.mutating === true,
).map((spec) => spec.name);

for (const spec of GITHUB_SPECS) {
  const id = createDecorator<IGitHubTool>(`gitHubTool:${spec.name}`);
  registerAgentToolService(id, makeGitHubToolCtor(spec), {
    name: spec.name,
    domain: 'github',
    when: (accessor) => hasGitHubToken(accessor.get(IConfigService)),
  });
}
