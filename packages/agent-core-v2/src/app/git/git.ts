import { z } from 'zod';

import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';

import type { GitWorkTree } from './workTree';

export type { GitWorkTree } from './workTree';

export const READ_ONLY_GIT_ENV: Readonly<Record<string, string>> = { GIT_OPTIONAL_LOCKS: '0' };

export const fsGitStatusSchema = z.enum([
  'clean',
  'modified',
  'added',
  'deleted',
  'renamed',
  'untracked',
  'ignored',
  'conflicted',
]);
export type FsGitStatus = z.infer<typeof fsGitStatusSchema>;

export const fsPullRequestSchema = z.object({
  number: z.number().int().positive(),
  state: z.enum(['open', 'merged', 'closed', 'draft']),
  url: z.string().url(),
});
export type FsPullRequest = z.infer<typeof fsPullRequestSchema>;

export const fsPullRequestStatusSchema = z.enum(['found', 'none', 'unavailable', 'failed']);
export type FsPullRequestStatus = z.infer<typeof fsPullRequestStatusSchema>;

export const fsPullRequestLookupStatusSchema = z.object({
  pull_request_status: fsPullRequestStatusSchema,
  pull_request_error: z.string().optional(),
});
export type FsPullRequestLookupStatus = z.infer<typeof fsPullRequestLookupStatusSchema>;

export interface FsPullRequestLookup {
  readonly pullRequest: FsPullRequest | null;
  readonly status: FsPullRequestStatus;
  readonly error?: string;
}

export const fsGitRevisionRequestSchema = z.object({
  scope: z.enum(['commit', 'branch']),
  ref: z.string().min(1).optional(),
  base: z.string().min(1).optional(),
});
export type FsGitRevisionRequest = z.infer<typeof fsGitRevisionRequestSchema>;

export interface GitRevisionChangesOptions extends FsGitRevisionRequest {
  pathFilter?: ReadonlySet<string>;
  scopeToCwd?: boolean;
}

export const fsGitStatusRequestSchema = z.object({
  root: z.string().min(1).optional(),
  paths: z.array(z.string().min(1)).optional(),
  include_pull_request: z.boolean().optional(),
  include_untracked: z.boolean().optional(),
  include_file_details: z.boolean().optional(),
  include_repo_operation: z.boolean().optional(),
  commit_limit: z.number().int().min(1).max(200).optional(),
  include_refs: z.boolean().optional(),
  revision: fsGitRevisionRequestSchema.optional(),
});
export type FsGitStatusRequest = z.infer<typeof fsGitStatusRequestSchema>;

export const fsPullRequestRequestSchema = z.object({
  root: z.string().min(1).optional(),
});
export type FsPullRequestRequest = z.infer<typeof fsPullRequestRequestSchema>;

export const gitChangeScopeSchema = z.enum([
  'uncommitted',
  'staged',
  'unstaged',
  'commit',
  'branch',
]);
export type GitChangeScope = z.infer<typeof gitChangeScopeSchema>;

export const gitFileStatusCodeSchema = z.enum([
  'modified',
  'added',
  'deleted',
  'renamed',
  'copied',
  'typechange',
  'untracked',
  'conflicted',
  'unchanged',
]);
export type GitFileStatusCode = z.infer<typeof gitFileStatusCodeSchema>;

export const gitLineStatsSchema = z.object({
  additions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  binary: z.boolean().optional(),
});
export type GitLineStats = z.infer<typeof gitLineStatsSchema>;

export const gitFileChangeSchema = z.object({
  path: z.string(),
  index_status: gitFileStatusCodeSchema,
  worktree_status: gitFileStatusCodeSchema,
  renamed_from: z.string().optional(),
  staged_stats: gitLineStatsSchema.optional(),
  unstaged_stats: gitLineStatsSchema.optional(),
  uncommitted_stats: gitLineStatsSchema.optional(),
});
export type GitFileChange = z.infer<typeof gitFileChangeSchema>;

export const gitRepoOperationSchema = z.object({
  kind: z.enum(['rebase', 'merge', 'cherry-pick', 'revert', 'bisect']),
  step: z.number().int().positive().optional(),
  total: z.number().int().positive().optional(),
  onto: z.string().optional(),
});
export type GitRepoOperation = z.infer<typeof gitRepoOperationSchema>;

export const gitCommitSummarySchema = z.object({
  sha: z.string(),
  short_sha: z.string(),
  parents: z.array(z.string()),
  author: z.string(),
  email: z.string(),
  date: z.string(),
  subject: z.string(),
  body: z.string(),
  local: z.boolean(),
});
export type GitCommitSummary = z.infer<typeof gitCommitSummarySchema>;

export const gitRefSummarySchema = z.object({
  name: z.string(),
  full_name: z.string(),
  kind: z.enum(['local', 'remote']),
  sha: z.string(),
  upstream: z.string().optional(),
  is_head: z.boolean().optional(),
});
export type GitRefSummary = z.infer<typeof gitRefSummarySchema>;

export const fsGitRevisionResponseSchema = z.object({
  files: z.array(gitFileChangeSchema),
  additions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  commit: gitCommitSummarySchema.optional(),
  merge_base: z.string().optional(),
  base: z.string().optional(),
});
export type FsGitRevisionResponse = z.infer<typeof fsGitRevisionResponseSchema>;

export interface GitScopedDiffOptions {
  scope: GitChangeScope;
  relPath: string;
  absPath: string;
  ref?: string;
  base?: string;
  contextLines?: number;
  originalPath?: string;
}

export interface GitStatusOptions {
  pathFilter?: ReadonlySet<string>;
  scopeToCwd?: boolean;
  includePullRequest?: boolean;
  includeUntracked?: boolean;
  includeFileDetails?: boolean;
  includeRepoOperation?: boolean;
  commitLimit?: number;
  includeRefs?: boolean;
  includeStats?: boolean;
}

export type GitUnavailableReason = 'not_a_repository' | 'git_failed';

export const fsGitStatusResponseSchema = z.object({
  branch: z.string(),
  ahead: z.number().int().nonnegative(),
  behind: z.number().int().nonnegative(),
  entries: z.record(z.string(), fsGitStatusSchema),
  additions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  pullRequest: fsPullRequestSchema.nullable(),
  upstream: z.string().optional(),
  head: z.string().optional(),
  detached: z.boolean().optional(),
  stats_error: z.string().optional(),
  pull_request_status: fsPullRequestStatusSchema.optional(),
  pull_request_error: z.string().optional(),
  files: z.array(gitFileChangeSchema).optional(),
  operation: gitRepoOperationSchema.nullable().optional(),
  commits: z.array(gitCommitSummarySchema).optional(),
  refs: z.array(gitRefSummarySchema).optional(),
  default_branch: z.string().optional(),
  revision: fsGitRevisionResponseSchema.optional(),
});
export type FsGitStatusResponse = z.infer<typeof fsGitStatusResponseSchema>;

export const fsBatchErrorSchema = z.object({
  code: z.number().int(),
  msg: z.string(),
});
export type FsBatchError = z.infer<typeof fsBatchErrorSchema>;

export const fsGitStatusBatchRequestSchema = z.object({
  roots: z.array(z.string().min(1)).min(1).max(32),
  include_pull_request: z.boolean().optional(),
  include_untracked: z.boolean().optional(),
});
export type FsGitStatusBatchRequest = z.infer<typeof fsGitStatusBatchRequestSchema>;

export const fsGitStatusBatchResponseSchema = z.object({
  results: z.record(z.string(), fsGitStatusResponseSchema),
  errors: z.record(z.string(), fsBatchErrorSchema),
});
export type FsGitStatusBatchResponse = z.infer<typeof fsGitStatusBatchResponseSchema>;

export const fsPullRequestBatchRequestSchema = z.object({
  roots: z.array(z.string().min(1)).min(1).max(32),
});
export type FsPullRequestBatchRequest = z.infer<typeof fsPullRequestBatchRequestSchema>;

export const fsPullRequestBatchResponseSchema = z.object({
  results: z.record(z.string(), fsPullRequestSchema.nullable()),
  errors: z.record(z.string(), fsBatchErrorSchema),
  statuses: z.record(z.string(), fsPullRequestLookupStatusSchema).optional(),
});
export type FsPullRequestBatchResponse = z.infer<typeof fsPullRequestBatchResponseSchema>;

export const fsDiffRequestSchema = z.object({
  path: z.string().min(1),
  root: z.string().min(1).optional(),
  scope: gitChangeScopeSchema.optional(),
  ref: z.string().min(1).optional(),
  base: z.string().min(1).optional(),
  context_lines: z.number().int().min(0).max(2000).optional(),
  original_path: z.string().min(1).optional(),
});
export type FsDiffRequest = z.infer<typeof fsDiffRequestSchema>;

export const fsDiffResponseSchema = z.object({
  path: z.string(),
  diff: z.string(),
  truncated: z.boolean(),
  binary: z.boolean().optional(),
});
export type FsDiffResponse = z.infer<typeof fsDiffResponseSchema>;

export interface IGitService {
  readonly _serviceBrand: undefined;

  status(cwd: string, options?: GitStatusOptions): Promise<FsGitStatusResponse>;
  currentBranch(cwd: string): Promise<string | null>;
  pullRequest(cwd: string): Promise<FsPullRequest | null>;
  pullRequestLookup(cwd: string): Promise<FsPullRequestLookup>;
  diff(cwd: string, relPath: string, absPath: string): Promise<FsDiffResponse>;
  revisionChanges?(cwd: string, req: GitRevisionChangesOptions): Promise<FsGitRevisionResponse>;
  scopedDiff?(cwd: string, options: GitScopedDiffOptions): Promise<FsDiffResponse>;
  findWorkTree(cwd: string): Promise<GitWorkTree | null>;
}

export const IGitService: ServiceIdentifier<IGitService> =
  createDecorator<IGitService>('gitService');
