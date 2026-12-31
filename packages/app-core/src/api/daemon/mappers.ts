import type {
  AppCapabilityInstallProgress,
  AppCapabilityStatus,
  AppCatalogProvider,
  AppConfig,
  AppEvent,
  AppHost,
  AppAgentState,
  AppGoal,
  AppGoalJudge,
  AppUpcomingGoal,
  AppMcpAuthBeginResult,
  AppMcpAuthStatus,
  AppMcpServerLocator,
  AppModel,
  ApprovalReviewDetail,
  AppPluginCapabilities,
  AppPluginInfo,
  AppPluginMarketplaceEntry,
  AppPluginMcpServerInfo,
  AppPluginSkillInfo,
  AppPluginSummary,
  AppProvider,
  AppQueuedInput,
  FsEntry,
  ImageSource,
  AppMessageContent,
  AppSession,
  AppSessionRatingReport,
  AppSessionRatingOffer,
  AppSessionUsage,
  AppSessionWorktree,
  AppWorkspace,
  AppWorktree,
  AppWorktreeHeldPrompt,
  AppWorktreeManaged,
  AppWorktreeRisk,
  AppWorktreeSessionRef,
  AppWorktreeSetupRequest,
  AppWorktreeListing,
  AppCreatedWorktree,
  AppWorktreeRemovalCheck,
  ApprovalResponse,
  DeleteSessionResult,
  ExternalSessionOwner,
  GitCommitSummary,
  GitFileChange,
  GitRefSummary,
  GitRevisionChanges,
  GitStatusBatchResult,
  GitStatusEntry,
  PromptSubmission,
  PullRequestBatchResult,
  PullRequestResult,
  SessionWorktreeAction,
  SessionWorktreeRetryInput,
  WorkspaceGitBranches,
  WorktreeInspection,
  WorktreeList,
  WorktreeLookup,
  QuestionAnswer,
  QuestionItem,
  QuestionOption,
  QuestionResponse,
  SessionTask,
} from '../types';
import type {
  WireApprovalResponse,
  WireCapabilityInstallProgress,
  WireCapabilityStatus,
  WireCatalogProvider,
  WireAgentState,
  WireMcpAuthBeginResult,
  WireMcpAuthStatus,
  WireMcpServerLocator,
  WirePluginCapabilities,
  WirePluginInfo,
  WirePluginMarketplaceEntry,
  WirePluginMcpServerInfo,
  WirePluginSkillInfo,
  WirePluginSummary,
  WireTaskState,
  WireFsEntry,
  WireImageSource,
  WireMessageContent,
  WireModel,
  WirePromptSubmission,
  WireQueuedInput,
  WireProvider,
  WireQuestionAnswer,
  WireQuestionItem,
  WireQuestionOption,
  WireQuestionResponse,
  WireSession,
  WireSessionRatingReport,
  WireSessionRatingResult,
  WireWorkspace,
  WireWorktree,
  WireWorktreeManaged,
  WireWorktreeHeldPrompt,
  WireWorktreeListing,
  WireCreatedWorktree,
  WireWorktreeRemovalCheck,
  WireSessionWorktree,
  WireWorkspaceGitBranches,
  WireWorktreeRisk,
  WireWorktreeSessionRef,
  WireWorktreeSetupRequest,
  WireDeleteSessionResponse,
  WireGitStatusBatchResult,
  WireGitStatusResult,
  WireInspectWorktreesResponse,
  WireListWorktreesResponse,
  WireLookupWorktreeResponse,
  WirePullRequest,
  WirePullRequestBatchResult,
  WirePullRequestLookupStatus,
  WireEvent,
  WireHost,
  WireConfig,
  WireInteraction,
} from './wire';

export function isPlaceholderSessionUsage(usage: AppSessionUsage): boolean {
  return (
    usage.contextTokens === 0 &&
    usage.contextLimit === 0 &&
    usage.inputTokens === 0 &&
    usage.outputTokens === 0 &&
    usage.turnCount === 0
  );
}

function toExternalSessionOwner(
  metadata: WireSession['metadata'] | undefined,
): ExternalSessionOwner | undefined {
  const raw = metadata?.['external_lock'];
  if (raw === null || typeof raw !== 'object') return undefined;
  const record = raw as Record<string, unknown>;
  const clientIdentity = record['client_identity'];
  const pid = record['pid'];
  if (typeof clientIdentity !== 'string' || typeof pid !== 'number' || !Number.isFinite(pid)) {
    return undefined;
  }
  const clientDisplayName =
    typeof record['client_display_name'] === 'string' && record['client_display_name'].length > 0
      ? record['client_display_name']
      : undefined;
  return { clientIdentity, clientDisplayName, pid };
}

function toWorkChangedExternalOwner(value: unknown): ExternalSessionOwner | null | undefined {
  if (value === null) return null;
  if (typeof value !== 'object') return undefined;
  const record = value as Record<string, unknown>;
  const clientIdentity = record['client_identity'];
  const pid = record['pid'];
  if (typeof clientIdentity !== 'string' || typeof pid !== 'number' || !Number.isFinite(pid)) {
    return undefined;
  }
  const clientDisplayName =
    typeof record['client_display_name'] === 'string' && record['client_display_name'].length > 0
      ? record['client_display_name']
      : undefined;
  return { clientIdentity, clientDisplayName, pid };
}

export function toAppSession(wire: WireSession): AppSession {
  const externalOwner = toExternalSessionOwner(wire.metadata);
  return {
    id: wire.id,
    title: wire.title,
    createdAt: wire.created_at,
    updatedAt: wire.updated_at,
    busy: wire.activity !== 'idle',
    mainTurnActive: wire.activity === 'turn',
    pendingInteraction: wire.pending_interaction,
    lastTurnReason: wire.last_turn_outcome === 'interrupted' ? 'cancelled' : wire.last_turn_outcome,
    archived: wire.archived ?? false,
    archivedAt: wire.archived_at,
    lastPrompt: wire.last_prompt,
    cwd: wire.cwd,
    model: '',
    usage: {
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      cacheCreationTokens: 0,
      totalCostUsd: 0,
      contextTokens: 0,
      contextLimit: 0,
      turnCount: 0,
    },
    messageCount: 0,
    workspaceId: wire.workspace_id && wire.workspace_id.length > 0 ? wire.workspace_id : undefined,
    parentSessionId:
      typeof wire.metadata?.['parent_session_id'] === 'string'
        ? wire.metadata['parent_session_id']
        : undefined,
    pullRequest: wire.git === undefined ? undefined : (wire.git.pull_request ?? null),
    hostId: wire.host_id,
    clientKind: wire.client_kind,
    visibility: wire.visibility,
    ...(externalOwner === undefined ? {} : { externalOwner }),
    ...(wire.worktree === undefined ? {} : { worktree: toAppSessionWorktree(wire.worktree) }),
  };
}

export function toAppWorktreeSetupRequest(wire: WireWorktreeSetupRequest): AppWorktreeSetupRequest {
  return {
    sourceBranch: wire.source_branch,
    includeLocalChanges: wire.include_local_changes,
    useRemote: wire.use_remote,
  };
}

export function toWireWorktreeSetupRequest(app: AppWorktreeSetupRequest): WireWorktreeSetupRequest {
  const wire: WireWorktreeSetupRequest = { source_branch: app.sourceBranch };
  if (app.includeLocalChanges !== undefined) wire.include_local_changes = app.includeLocalChanges;
  if (app.useRemote !== undefined) wire.use_remote = app.useRemote;
  return wire;
}

export function toAppSessionWorktree(wire: WireSessionWorktree): AppSessionWorktree {
  const setup = wire.setup;
  return {
    path: wire.path,
    branch: wire.branch,
    base:
      wire.base === undefined
        ? undefined
        : { ref: wire.base.ref, remote: wire.base.remote, commit: wire.base.commit },
    includedLocalChanges: wire.included_local_changes,
    missing: wire.missing,
    branchMissing: wire.branch_missing,
    setup: {
      status: setup.status,
      purpose: setup.purpose,
      request: toAppWorktreeSetupRequest(setup.request),
      steps: setup.steps.map((step) => ({
        kind: step.kind,
        state: step.state,
        ref: step.ref,
        command: step.command,
        output: step.output,
        timedOut: step.timed_out,
      })),
      commandsRan: setup.commands_ran,
      startedAt: setup.started_at,
      endedAt: setup.ended_at,
      stoppedStep: setup.stopped_step,
      failure:
        setup.failure === undefined
          ? undefined
          : {
              kind: setup.failure.kind,
              remoteRef: setup.failure.remote_ref,
              conflictFiles: setup.failure.conflict_files,
              timeoutSeconds: setup.failure.timeout_seconds,
            },
    },
    ...(wire.held_prompt === undefined
      ? {}
      : { heldPrompt: toAppWorktreeHeldPrompt(wire.held_prompt) }),
  };
}

const SESSION_WORKTREE_ACTION_SEGMENTS: Record<SessionWorktreeAction, string> = {
  retry: 'retry',
  cancel: 'cancel',
  useLocal: 'use_local',
  recreate: 'recreate',
};

export function sessionWorktreeActionSegment(action: SessionWorktreeAction): string {
  return SESSION_WORKTREE_ACTION_SEGMENTS[action];
}

export function toWireSessionWorktreeRetry(
  input: SessionWorktreeRetryInput | undefined,
): Record<string, unknown> {
  const body: Record<string, unknown> = {};
  if (input?.includeLocalChanges !== undefined)
    body['include_local_changes'] = input.includeLocalChanges;
  if (input?.useRemote !== undefined) body['use_remote'] = input.useRemote;
  return body;
}

function toAppWorktreeSessionRef(wire: WireWorktreeSessionRef): AppWorktreeSessionRef {
  return { id: wire.id, title: wire.title, archived: wire.archived, busy: wire.busy };
}

export function toAppWorktree(wire: WireWorktree): AppWorktree {
  return {
    path: wire.path,
    name: wire.name,
    repoRoot: wire.repo_root,
    workspaceId: wire.workspace_id,
    workspaceName: wire.workspace_name,
    branch: wire.branch,
    origin: wire.origin,
    sizeBytes: wire.size_bytes,
    sessions: (wire.sessions ?? []).map(toAppWorktreeSessionRef),
  };
}

export function toWorktreeList(wire: WireListWorktreesResponse): WorktreeList {
  return {
    items: (wire.items ?? []).map(toAppWorktree),
    totalSizeBytes: wire.total_size_bytes,
  };
}

export function toAppWorktreeRisk(wire: WireWorktreeRisk): AppWorktreeRisk {
  return {
    path: wire.path,
    branch: wire.branch,
    uncommittedFiles: wire.uncommitted_files,
    unpushedCommits: wire.unpushed_commits,
    sessions: (wire.sessions ?? []).map(toAppWorktreeSessionRef),
  };
}

export function toWorktreeInspection(wire: WireInspectWorktreesResponse): WorktreeInspection {
  return {
    items: (wire.items ?? []).map(toAppWorktreeRisk),
    errors: wire.errors ?? {},
  };
}

export function toWorktreeLookup(wire: WireLookupWorktreeResponse): WorktreeLookup | null {
  const found = wire.worktree;
  if (found === null || found === undefined) return null;
  return {
    repoRoot: found.repo_root,
    branch: found.branch,
    workspace: found.workspace === undefined ? undefined : toAppWorkspace(found.workspace),
    sessionCount: found.session_count,
  };
}

export function toWorkspaceGitBranches(wire: WireWorkspaceGitBranches): WorkspaceGitBranches {
  return {
    isRepo: wire.is_repo,
    headBranch: wire.head_branch,
    dirty: wire.dirty,
    remotes: wire.remotes,
    branches: (wire.branches ?? []).map((branch) => ({
      name: branch.name,
      committedAt: branch.committed_at,
      remoteRef: branch.remote_ref,
      remote: branch.remote,
      remoteSource: branch.remote_source,
    })),
    ...(wire.worktree_unavailable_reason === undefined
      ? {}
      : { worktreeUnavailableReason: wire.worktree_unavailable_reason }),
  };
}

export function toDeleteSessionResult(wire: WireDeleteSessionResponse): DeleteSessionResult {
  if (wire.worktree === undefined) return { deleted: true };
  return {
    deleted: true,
    worktree: {
      outcome: wire.worktree.outcome,
      branchDeleted: wire.worktree.branch_deleted,
      otherSessions: wire.worktree.other_sessions,
      reason: wire.worktree.reason,
      output: wire.worktree.output,
    },
  };
}

export function toGitStatusEntry(wire: WireGitStatusResult): GitStatusEntry {
  const entry: GitStatusEntry = {
    branch: wire.branch,
    ahead: wire.ahead,
    behind: wire.behind,
    entries: wire.entries,
    additions: wire.additions,
    deletions: wire.deletions,
    pullRequest: wire.pullRequest ?? null,
  };
  if (wire.upstream !== undefined) entry.upstream = wire.upstream;
  if (wire.head !== undefined) entry.head = wire.head;
  if (wire.detached !== undefined) entry.detached = wire.detached;
  if (wire.stats_error !== undefined) entry.statsError = wire.stats_error;
  if (wire.pull_request_status !== undefined) entry.pullRequestStatus = wire.pull_request_status;
  if (wire.pull_request_error !== undefined) entry.pullRequestError = wire.pull_request_error;
  if (wire.files !== undefined) entry.files = wire.files.map(toGitFileChange);
  if (wire.operation !== undefined) entry.operation = wire.operation;
  if (wire.commits !== undefined) entry.commits = wire.commits.map(toGitCommitSummary);
  if (wire.refs !== undefined) entry.refs = wire.refs.map(toGitRefSummary);
  if (wire.default_branch !== undefined) entry.defaultBranch = wire.default_branch;
  if (wire.revision !== undefined) entry.revision = toGitRevisionChanges(wire.revision);
  return entry;
}

function toGitFileChange(wire: NonNullable<WireGitStatusResult['files']>[number]): GitFileChange {
  return {
    path: wire.path,
    indexStatus: wire.index_status,
    worktreeStatus: wire.worktree_status,
    ...(wire.renamed_from !== undefined ? { renamedFrom: wire.renamed_from } : {}),
    ...(wire.staged_stats !== undefined ? { stagedStats: wire.staged_stats } : {}),
    ...(wire.unstaged_stats !== undefined ? { unstagedStats: wire.unstaged_stats } : {}),
    ...(wire.uncommitted_stats !== undefined ? { uncommittedStats: wire.uncommitted_stats } : {}),
  };
}

function toGitCommitSummary(wire: NonNullable<WireGitStatusResult['commits']>[number]): GitCommitSummary {
  return {
    sha: wire.sha,
    shortSha: wire.short_sha,
    parents: wire.parents,
    author: wire.author,
    email: wire.email,
    date: wire.date,
    subject: wire.subject,
    body: wire.body,
    local: wire.local,
  };
}

function toGitRefSummary(wire: NonNullable<WireGitStatusResult['refs']>[number]): GitRefSummary {
  return {
    name: wire.name,
    fullName: wire.full_name,
    kind: wire.kind,
    sha: wire.sha,
    ...(wire.upstream !== undefined ? { upstream: wire.upstream } : {}),
    ...(wire.is_head !== undefined ? { isHead: wire.is_head } : {}),
  };
}

function toGitRevisionChanges(wire: NonNullable<WireGitStatusResult['revision']>): GitRevisionChanges {
  return {
    files: wire.files.map(toGitFileChange),
    additions: wire.additions,
    deletions: wire.deletions,
    ...(wire.commit !== undefined ? { commit: toGitCommitSummary(wire.commit) } : {}),
    ...(wire.merge_base !== undefined ? { mergeBase: wire.merge_base } : {}),
    ...(wire.base !== undefined ? { base: wire.base } : {}),
  };
}

export function toGitStatusBatchResult(wire: WireGitStatusBatchResult): GitStatusBatchResult {
  const results: GitStatusBatchResult['results'] = {};
  for (const [root, value] of Object.entries(wire.results ?? {}))
    results[root] = toGitStatusEntry(value);
  return { results, errors: wire.errors ?? {} };
}

export function toPullRequestResult(
  data: WirePullRequest | null | undefined,
  details: unknown,
): PullRequestResult {
  const result: PullRequestResult = {
    pullRequest:
      data === null || data === undefined
        ? null
        : { number: data.number, state: data.state, url: data.url },
  };
  const lookup = (
    typeof details === 'object' && details !== null ? details : {}
  ) as Partial<WirePullRequestLookupStatus>;
  if (lookup.pull_request_status !== undefined) result.status = lookup.pull_request_status;
  if (lookup.pull_request_error !== undefined) result.error = lookup.pull_request_error;
  return result;
}

export function toPullRequestBatchResult(wire: WirePullRequestBatchResult): PullRequestBatchResult {
  const statuses: PullRequestBatchResult['statuses'] = {};
  for (const [root, lookup] of Object.entries(wire.statuses ?? {})) {
    statuses[root] = { status: lookup.pull_request_status, error: lookup.pull_request_error };
  }
  return { results: wire.results ?? {}, statuses, errors: wire.errors ?? {} };
}

export function toAppWorkspace(wire: WireWorkspace): AppWorkspace {
  return {
    id: wire.id,
    root: wire.root,
    name: wire.name,
    kind: wire.kind,
    additionalDirs: wire.additional_dirs,
    lastOpenedAt: wire.last_opened_at,
    sessionCount: wire.session_count,
    clientKind: wire.client_kind,
    visibility: wire.visibility,
    ...(wire.host_id === undefined ? {} : { hostId: wire.host_id }),
  };
}

export function toAppWorktreeManaged(wire: WireWorktreeManaged): AppWorktreeManaged {
  return {
    path: wire.path,
    name: wire.name,
    head: wire.head,
    branch: wire.branch,
    missing: wire.missing,
    managed: wire.managed,
  };
}

export function toAppWorktreeListing(wire: WireWorktreeListing): AppWorktreeListing {
  return {
    repoRoot: wire.repo_root,
    currentCheckoutRoot: wire.current_checkout_root,
    bare: wire.bare,
    repoBranch: wire.repo_branch,
    repoHead: wire.repo_head,
    worktrees: wire.worktrees.map(toAppWorktreeManaged),
  };
}

export function toAppCreatedWorktree(wire: WireCreatedWorktree): AppCreatedWorktree {
  return {
    worktree: toAppWorktreeManaged(wire.worktree),
    repoRoot: wire.repo_root,
    sourceRoot: wire.source_root,
    cwd: wire.cwd,
    cwdFallback: wire.cwd_fallback,
    copiedFiles: wire.copied_files,
    sourceDirty: wire.source_dirty,
  };
}

export function toAppWorktreeRemovalCheck(wire: WireWorktreeRemovalCheck): AppWorktreeRemovalCheck {
  return {
    path: wire.path,
    missing: wire.missing,
    branch: wire.branch,
    uncommittedFiles: wire.uncommitted_files,
    uniqueCommits: wire.unique_commits,
    openSessionIds: wire.open_session_ids,
    closedSessionCount: wire.closed_session_count,
    hasSubmodules: wire.has_submodules,
    locked: wire.locked,
  };
}

function toAppImageSource(wire: WireImageSource): ImageSource {
  switch (wire.kind) {
    case 'base64':
      return { kind: 'base64', mediaType: wire.media_type, data: wire.data };
    case 'file':
      return { kind: 'file', fileId: wire.file_id };
    case 'session_media':
      return { kind: 'sessionMedia', fileId: wire.file_id };
    case 'url':
      return { kind: 'url', url: wire.url };
  }
}

export function toAppPromptContent(wire: WireMessageContent): AppMessageContent {
  switch (wire.type) {
    case 'text':
      return { type: 'text', text: wire.text };
    case 'image':
    case 'video':
      return {
        type: wire.type,
        source: toAppImageSource(wire.source),
        ...(wire.name === undefined ? {} : { name: wire.name }),
      };
    case 'file':
      return {
        type: 'file',
        fileId: wire.file_id,
        name: wire.name,
        mediaType: wire.media_type,
        size: wire.size,
      };
    case 'tool_use':
    case 'tool_result':
    case 'thinking':
      return { type: 'unknown', raw: wire };
  }
}

export function toAppWorktreeHeldPrompt(wire: WireWorktreeHeldPrompt): AppWorktreeHeldPrompt {
  return {
    promptId: wire.prompt_id,
    kind: wire.kind,
    createdAt: wire.created_at,
    content: wire.content.map(toAppPromptContent),
    ...(wire.skill === undefined ? {} : { skill: wire.skill }),
    ...(wire.skills === undefined ? {} : { skills: wire.skills }),
    ...(wire.metadata === undefined ? {} : { metadata: wire.metadata }),
    ...(wire.failure === undefined ? {} : { failure: wire.failure }),
  };
}

export function toWireMessageContent(app: AppMessageContent): WireMessageContent {
  switch (app.type) {
    case 'text':
      return { type: 'text', text: app.text };
    case 'toolUse':
      return {
        type: 'tool_use',
        tool_call_id: app.toolCallId,
        tool_name: app.toolName,
        input: app.input,
      };
    case 'toolResult':
      return {
        type: 'tool_result',
        tool_call_id: app.toolCallId,
        output: app.output,
        is_error: app.isError,
      };
    case 'image':
    case 'video': {
      const src = app.source;
      let wireSrc: WireImageSource;
      if (src.kind === 'base64') {
        wireSrc = { kind: 'base64', media_type: src.mediaType, data: src.data };
      } else if (src.kind === 'file') {
        wireSrc = { kind: 'file', file_id: src.fileId };
      } else if (src.kind === 'sessionMedia') {
        wireSrc = { kind: 'session_media', file_id: src.fileId };
      } else {
        wireSrc = { kind: 'url', url: src.url };
      }
      return {
        type: app.type,
        source: wireSrc,
        ...(app.name === undefined ? {} : { name: app.name }),
      };
    }
    case 'file':
      return {
        type: 'file',
        file_id: app.fileId,
        name: app.name,
        media_type: app.mediaType,
        size: app.size,
      };
    case 'thinking':
      return { type: 'thinking', thinking: app.thinking, signature: app.signature };
    case 'unknown':
      return app.raw as WireMessageContent;
  }
}

export function toWirePromptSubmission(input: PromptSubmission): WirePromptSubmission {
  return {
    ...(input.delivery === undefined ? {} : { delivery: input.delivery }),
    content: input.content.map(toWireMessageContent),
    metadata: input.metadata,
    agent_id: input.agentId,
    model: input.model,
    thinking: input.thinking,
    permission_mode: input.permissionMode,
    plan_mode: input.planMode,
    swarm_mode: input.swarmMode,
    goal_objective: input.goalObjective,
    goal_completion_criterion: input.goalCompletionCriterion,
    goal_control: input.goalControl === 'edit' ? undefined : input.goalControl,
    skills: input.skills,
  };
}

export function toAppQueuedInput(wire: WireQueuedInput): AppQueuedInput {
  return {
    promptId: wire.prompt_id,
    content: (wire.content ?? []).map(toAppPromptContent),
    ...(wire.skills === undefined ? {} : { skills: wire.skills }),
    ...(wire.client_metadata === undefined ? {} : { clientMetadata: wire.client_metadata }),
    createdAt: wire.created_at,
  };
}

export function toWireApprovalResponse(input: ApprovalResponse): WireApprovalResponse {
  return {
    decision: input.decision,
    scope: input.scope,
    feedback: input.feedback,
    selected_label: input.selectedLabel,
  };
}

function toAppQuestionOption(wire: WireQuestionOption): QuestionOption {
  return {
    id: wire.id,
    label: wire.label,
    description: wire.description,
  };
}

function toAppQuestionItem(wire: WireQuestionItem): QuestionItem {
  return {
    id: wire.id,
    question: wire.question,
    header: wire.header,
    body: wire.body,
    options: wire.options.map(toAppQuestionOption),
    multiSelect: wire.multi_select,
    allowOther: wire.allow_other,
    otherLabel: wire.other_label,
    otherDescription: wire.other_description,
  };
}

export function toAppInteractionEvent(interaction: WireInteraction): AppEvent {
  const sessionId = interaction.session_id;
  if (interaction.status === 'ended') {
    const response = interaction.kind === 'approval' ? interaction.response : undefined;
    return {
      type: 'interactionEnded',
      sessionId,
      interactionId: interaction.interaction_id,
      kind: interaction.kind,
      outcome: interaction.outcome ?? 'cancelled',
      feedback: response?.feedback,
      selectedLabel: response?.selected_label,
    };
  }
  if (interaction.kind === 'approval') {
    return {
      type: 'approvalRequested',
      sessionId,
      approval: {
        approvalId: interaction.interaction_id,
        sessionId,
        agentId: interaction.agent_id,
        toolCallId: interaction.tool_call_id ?? interaction.interaction_id,
        toolName: interaction.request.tool_name,
        action: interaction.request.action,
        display: interaction.request.tool_input_display,
        approvalDetail: interaction.request.approval_detail as ApprovalReviewDetail | undefined,
      },
    };
  }
  return {
    type: 'questionRequested',
    sessionId,
    question: {
      questionId: interaction.interaction_id,
      sessionId,
      agentId: interaction.agent_id,
      toolCallId: interaction.tool_call_id,
      questions: interaction.request.questions.map(toAppQuestionItem),
    },
  };
}

function toWireQuestionAnswer(app: QuestionAnswer): WireQuestionAnswer {
  switch (app.kind) {
    case 'single':
      return { kind: 'single', option_id: app.optionId };
    case 'multi':
      return { kind: 'multi', option_ids: app.optionIds };
    case 'other':
      return { kind: 'other', text: app.text };
    case 'multiWithOther':
      return { kind: 'multi_with_other', option_ids: app.optionIds, other_text: app.otherText };
    case 'skipped':
      return { kind: 'skipped' };
  }
}

export function toWireQuestionResponse(input: QuestionResponse): WireQuestionResponse {
  const wireAnswers: Record<string, WireQuestionAnswer> = {};
  for (const [questionId, answer] of Object.entries(input.answers)) {
    wireAnswers[questionId] = toWireQuestionAnswer(answer);
  }
  return {
    answers: wireAnswers,
    method: input.method,
    note: input.note,
  };
}

export function toSessionTask(wire: WireTaskState): SessionTask {
  return {
    taskId: wire.task_id,
    kind: wire.kind,
    state: wire.status === 'running' ? 'running' : (wire.outcome ?? 'lost'),
    phase: wire.phase,
    detached: wire.detached,
    description: wire.description,
    agentId: wire.child_agent_id,
    parentToolCallId: wire.parent_tool_call_id,
    swarmIndex: wire.swarm_index,
    command: wire.command,
    startedAt: wire.started_at,
    endedAt: wire.ended_at,
    resultSummary: wire.result_summary,
    stateReason: wire.state_reason,
    model: wire.model,
    thinkingEffort: wire.thinking,
  };
}

export function toAppFsEntry(wire: WireFsEntry): FsEntry {
  return {
    path: wire.path,
    name: wire.name,
    kind: wire.kind,
    size: wire.size,
    modifiedAt: wire.modified_at,
    etag: wire.etag,
    mime: wire.mime,
    languageId: wire.language_id,
    isBinary: wire.is_binary,
    isDirectory: wire.is_directory,
    isSymlinkTo: wire.is_symlink_to,
    gitStatus: wire.git_status,
    childCount: wire.child_count,
  };
}

function recordString(source: Record<string, unknown>, key: string): string | undefined {
  const value = source[key];
  return typeof value === 'string' ? value : undefined;
}

function recordNumber(source: Record<string, unknown>, key: string): number | undefined {
  const value = source[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

function recordNullableNumber(source: Record<string, unknown>, key: string): number | null {
  const value = source[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

export function toAppSessionRatingOffer(
  result: WireSessionRatingResult,
): AppSessionRatingOffer | null {
  return result.appearance === null
    ? null
    : { appearanceId: result.appearance.id, survey: result.appearance.survey };
}

export function toWireSessionRatingReport(report: AppSessionRatingReport): WireSessionRatingReport {
  return report.op === 'respond'
    ? { op: 'respond', appearance_id: report.appearanceId, response: report.response }
    : { op: report.op, appearance_id: report.appearanceId };
}

export function toAppAgentState(state: WireAgentState): AppAgentState {
  return {
    status: state.status,
    compacting: state.compacting,
    ...(state.compacting_started_at === undefined
      ? {}
      : { compactingStartedAt: Date.parse(state.compacting_started_at) }),
    ...(state.pending_compaction === undefined
      ? {}
      : {
          pendingCompaction: {
            promptId: state.pending_compaction.prompt_id,
            ...(state.pending_compaction.instruction === undefined
              ? {}
              : { instruction: state.pending_compaction.instruction }),
          },
        }),
    model: state.model,
    thinking: state.thinking,
    permissionMode: state.permission_mode,
    planMode: state.plan_mode,
    specMode: state.spec_mode,
    specGoal: state.spec_goal,
    swarmMode: state.swarm_mode,
    helloWorldMode: state.hello_world_mode,
    towerMode: state.tower_mode,
    planModeAvailable: state.plan_mode_available,
    swarmModeAvailable: state.swarm_mode_available,
    towerModeAvailable: state.tower_mode_available,
    goalModeAvailable: state.goal_mode_available,
    profileRevision: state.profile_revision,
  };
}

export function toAppGoal(snapshot: unknown): AppGoal | null {
  if (!snapshot || typeof snapshot !== 'object') return null;
  const source = snapshot as Record<string, unknown>;
  const status = recordString(source, 'status');
  if (status !== 'active' && status !== 'paused' && status !== 'blocked' && status !== 'complete') {
    return null;
  }

  const budgetRaw = source['budget'];
  const budget =
    budgetRaw && typeof budgetRaw === 'object' ? (budgetRaw as Record<string, unknown>) : {};

  return {
    goalId: recordString(source, 'goalId') ?? recordString(source, 'goal_id') ?? 'goal',
    objective: recordString(source, 'objective') ?? '',
    completionCriterion:
      recordString(source, 'completionCriterion') ?? recordString(source, 'completion_criterion'),
    status,
    turnsUsed: recordNumber(source, 'turnsUsed') ?? recordNumber(source, 'turns_used') ?? 0,
    tokensUsed: recordNumber(source, 'tokensUsed') ?? recordNumber(source, 'tokens_used') ?? 0,
    wallClockMs: recordNumber(source, 'wallClockMs') ?? recordNumber(source, 'wall_clock_ms') ?? 0,
    terminalReason:
      recordString(source, 'terminalReason') ?? recordString(source, 'terminal_reason'),
    budget: {
      tokenBudget:
        recordNullableNumber(budget, 'tokenBudget') ?? recordNullableNumber(budget, 'token_budget'),
      remainingTokens:
        recordNullableNumber(budget, 'remainingTokens') ??
        recordNullableNumber(budget, 'remaining_tokens'),
      turnBudget:
        recordNullableNumber(budget, 'turnBudget') ?? recordNullableNumber(budget, 'turn_budget'),
      remainingTurns:
        recordNullableNumber(budget, 'remainingTurns') ??
        recordNullableNumber(budget, 'remaining_turns'),
      wallClockBudgetMs:
        recordNullableNumber(budget, 'wallClockBudgetMs') ??
        recordNullableNumber(budget, 'wall_clock_budget_ms'),
      remainingWallClockMs:
        recordNullableNumber(budget, 'remainingWallClockMs') ??
        recordNullableNumber(budget, 'remaining_wall_clock_ms'),
      overBudget: budget['overBudget'] === true || budget['over_budget'] === true,
    },
  };
}

export function toAppGoalJudge(judge: unknown): AppGoalJudge | undefined {
  if (!judge || typeof judge !== 'object') return undefined;
  const source = judge as Record<string, unknown>;
  const phase = recordString(source, 'phase');
  const mode = recordString(source, 'mode');
  if (
    (phase !== 'started' && phase !== 'completed') ||
    (mode !== 'checkin' && mode !== 'completion')
  ) {
    return undefined;
  }
  const path = recordString(source, 'path');
  return {
    phase,
    mode,
    path: path === 'subagent' || path === 'transcript' ? path : undefined,
    ok: typeof source['ok'] === 'boolean' ? source['ok'] : undefined,
    impossible: typeof source['impossible'] === 'boolean' ? source['impossible'] : undefined,
    reason: recordString(source, 'reason'),
    agentId: recordString(source, 'agent_id') ?? recordString(source, 'agentId'),
  };
}

export function toAppUpcomingGoals(queue: unknown): AppUpcomingGoal[] {
  if (!queue || typeof queue !== 'object') return [];
  const goals = (queue as Record<string, unknown>)['goals'];
  if (!Array.isArray(goals)) return [];
  const mapped: AppUpcomingGoal[] = [];
  for (const entry of goals) {
    if (!entry || typeof entry !== 'object') continue;
    const source = entry as Record<string, unknown>;
    const id = recordString(source, 'id');
    const objective = recordString(source, 'objective');
    if (id === undefined || objective === undefined) continue;
    mapped.push({
      id,
      objective,
      completionCriterion:
        recordString(source, 'completionCriterion') ?? recordString(source, 'completion_criterion'),
      createdAt: recordString(source, 'createdAt') ?? recordString(source, 'created_at') ?? '',
      updatedAt: recordString(source, 'updatedAt') ?? recordString(source, 'updated_at') ?? '',
    });
  }
  return mapped;
}

export function toAppCapabilityInstallProgress(
  wire: WireCapabilityInstallProgress,
): AppCapabilityInstallProgress {
  return {
    running: wire.running,
    step: wire.step,
    percent: wire.percent,
    error: wire.error,
    note: wire.note,
    confirmationRequired: wire.confirmationRequired,
  };
}

export function toAppCapabilityStatus(wire: WireCapabilityStatus): AppCapabilityStatus {
  return {
    id: wire.id,
    pluginId: wire.pluginId,
    displayName: wire.displayName,
    description: wire.description,
    supported: wire.supported,
    state: wire.state,
    version: wire.version,
    steps: wire.steps,
    install: toAppCapabilityInstallProgress(wire.install),
  };
}

export function toAppPluginSummary(wire: WirePluginSummary): AppPluginSummary {
  return {
    id: wire.id,
    displayName: wire.displayName,
    description: wire.description,
    shortDescription: wire.shortDescription,
    longDescription: wire.longDescription,
    version: wire.version,
    enabled: wire.enabled,
    state: wire.state,
    skillCount: wire.skillCount,
    mcpServerCount: wire.mcpServerCount,
    enabledMcpServerCount: wire.enabledMcpServerCount,
    hookCount: wire.hookCount,
    commandCount: wire.commandCount,
    hasErrors: wire.hasErrors,
    managed: wire.managed,
    source: wire.source,
    originalSource: wire.originalSource,
    origin: wire.origin,
    installedAt: wire.installedAt,
    catalogId: wire.catalogId,
    github: wire.github,
  };
}

function toAppPluginSkillInfo(wire: WirePluginSkillInfo): AppPluginSkillInfo {
  return {
    name: wire.name,
    displayName: wire.displayName,
    description: wire.description,
  };
}

function toAppPluginMcpServerInfo(wire: WirePluginMcpServerInfo): AppPluginMcpServerInfo {
  return {
    name: wire.name,
    displayName: wire.displayName,
    description: wire.description,
    iconUrl: wire.iconUrl,
    runtimeName: wire.runtimeName,
    enabled: wire.enabled,
    transport: wire.transport,
    command: wire.command,
    args: wire.args,
    cwd: wire.cwd,
    url: wire.url,
    envKeys: wire.envKeys,
    headerKeys: wire.headerKeys,
  };
}

export function toAppPluginCapabilities(wire: WirePluginCapabilities): AppPluginCapabilities {
  return {
    skills: wire.skills.map(toAppPluginSkillInfo),
    mcpServers: wire.mcpServers.map(toAppPluginMcpServerInfo),
  };
}

export function toAppPluginInfo(wire: WirePluginInfo): AppPluginInfo {
  return {
    ...toAppPluginSummary(wire),
    ...toAppPluginCapabilities(wire),
    root: wire.root,
    updatedAt: wire.updatedAt,
    manifestKind: wire.manifestKind,
    manifestPath: wire.manifestPath,
    shadowedManifestPath: wire.shadowedManifestPath,
    diagnostics: wire.diagnostics,
    hooks: wire.hooks,
    agents: wire.agents,
    author: wire.author,
    license: wire.license,
    homepage: wire.homepage,
  };
}

function toAppPluginMarketplaceLocale(
  locale: Record<string, unknown> | undefined,
): Record<string, unknown> | undefined {
  if (locale === undefined) return undefined;
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(locale)) {
    if (key === 'default_locale') {
      out['defaultLocale'] = value;
      continue;
    }
    if (typeof value === 'object' && value !== null && !Array.isArray(value)) {
      const block = value as Record<string, unknown>;
      out[key] = {
        displayName: block['displayName'] ?? block['display_name'],
        shortDescription: block['shortDescription'] ?? block['short_description'],
        longDescription: block['longDescription'] ?? block['long_description'],
        cliDescription: block['cliDescription'] ?? block['cli_description'],
      };
      continue;
    }
    out[key] = value;
  }
  return out;
}

export function toAppPluginMarketplaceEntry(
  wire: WirePluginMarketplaceEntry,
): AppPluginMarketplaceEntry {
  return {
    id: wire.id,
    tier: wire.tier,
    displayName: wire.displayName,
    description: wire.description,
    shortDescription: wire.shortDescription,
    longDescription: wire.longDescription,
    cliDescription: wire.cliDescription,
    homepage: wire.homepage,
    keywords: wire.keywords,
    version: wire.version,
    sha256sum: wire.sha256sum,
    source: wire.source,
    capabilityId: wire.capabilityId,
    installed: wire.installed,
    updateAvailable: wire.updateAvailable,
    iconUrl: wire.iconUrl,
    defaultLocale: wire.defaultLocale,
    locale: toAppPluginMarketplaceLocale(wire.locale),
    platforms: wire.platforms,
    distribution:
      wire.distribution === undefined
        ? undefined
        : {
            category: wire.distribution.category,
            region: wire.distribution.region,
            defaultInstall: wire.distribution.defaultInstall,
            weight: wire.distribution.weight,
            userLevel: wire.distribution.userLevel,
          },
    billing: wire.billing,
  };
}

export function toAppMcpAuthStatus(wire: WireMcpAuthStatus): AppMcpAuthStatus {
  return {
    name: wire.name,
    authStatus: wire.authStatus,
  };
}

export function toWireMcpServerLocator(locator: AppMcpServerLocator): WireMcpServerLocator {
  if (locator.source === 'global') return { source: 'global', name: locator.name };
  return { source: 'plugin', pluginId: locator.pluginId, serverName: locator.serverName };
}

export function toAppMcpAuthBeginResult(wire: WireMcpAuthBeginResult): AppMcpAuthBeginResult {
  if (wire.status === 'already-authorized') return { status: 'already-authorized' };
  return {
    status: 'authorization-required',
    flowId: wire.flowId,
    authorizationUrl: wire.authorizationUrl,
  };
}

function asRecord(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function envelopePayload(w: { payload?: unknown }): Record<string, unknown> {
  return asRecord(w.payload) ?? {};
}

function envelopeSessionId(
  w: { session_id?: unknown },
  payload: Record<string, unknown>,
): string | undefined {
  if (typeof payload['sessionId'] === 'string' && payload['sessionId'].length > 0) {
    return payload['sessionId'];
  }
  return typeof w.session_id === 'string' && w.session_id.length > 0 ? w.session_id : undefined;
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];
}

export function toAppEvent(wire: WireEvent): AppEvent {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const w = wire as any;
  const unknown = (): AppEvent => ({ type: 'unknown', raw: wire });
  switch (w.type) {
    case 'session': {
      const session = toAppSession(w.session);
      if (w.change === 'created') return { type: 'sessionCreated', session };
      if (w.change === 'deleted') return { type: 'sessionDeleted', sessionId: session.id };
      if (w.change === 'archived') {
        return { type: 'sessionArchived', sessionId: session.id, workspaceId: session.workspaceId };
      }
      if (w.change === 'restored') return { type: 'sessionRestored', sessionId: session.id };
      return {
        type: 'sessionWorkChanged',
        sessionId: session.id,
        busy: session.busy,
        mainTurnActive: session.mainTurnActive,
        pendingInteraction: session.pendingInteraction,
        lastTurnReason: session.lastTurnReason,
        session,
      };
    }

    case 'workspace':
      if (w.change === 'created') {
        return { type: 'workspaceCreated', workspace: toAppWorkspace(w.workspace) };
      }
      if (w.change === 'updated') {
        return { type: 'workspaceUpdated', workspace: toAppWorkspace(w.workspace) };
      }
      return {
        type: 'workspaceDeleted',
        workspaceId: w.workspace.id,
        root: w.workspace.root,
      };

    case 'config':
      return {
        type: 'configChanged',
        changedFields: [],
        config: toAppConfig(w.config),
        warnings: w.warnings,
      };

    case 'invalidated':
      if (w.kind === 'plugins') return { type: 'pluginsChanged' };
      return { type: 'modelCatalogChanged', changed: [], unchanged: [], failed: [] };

    case 'event.session.created': {
      const payload = envelopePayload(w);
      const session = asRecord(payload['session']);
      if (session === undefined) return unknown();
      const activity = session['activity'];
      return {
        type: 'sessionCreated',
        session: toAppSession({
          ...session,
          activity:
            activity === 'idle' || activity === 'turn' || activity === 'background'
              ? activity
              : session['busy'] === true
                ? 'turn'
                : 'idle',
        } as WireSession),
      };
    }

    case 'event.session.archived': {
      const payload = envelopePayload(w);
      const sessionId = envelopeSessionId(w, payload);
      if (sessionId === undefined) return unknown();
      const workspaceId = recordString(payload, 'workspace_id');
      return {
        type: 'sessionArchived',
        sessionId,
        ...(workspaceId === undefined ? {} : { workspaceId }),
      };
    }

    case 'event.session.restored': {
      const sessionId = envelopeSessionId(w, envelopePayload(w));
      return sessionId === undefined ? unknown() : { type: 'sessionRestored', sessionId };
    }

    case 'event.session.deleted': {
      const sessionId = envelopeSessionId(w, envelopePayload(w));
      return sessionId === undefined ? unknown() : { type: 'sessionDeleted', sessionId };
    }

    case 'event.workspace.created':
    case 'event.workspace.updated': {
      const workspace = asRecord(envelopePayload(w)['workspace']);
      if (workspace === undefined) return unknown();
      const mapped = toAppWorkspace(workspace as unknown as WireWorkspace);
      return w.type === 'event.workspace.created'
        ? { type: 'workspaceCreated', workspace: mapped }
        : { type: 'workspaceUpdated', workspace: mapped };
    }

    case 'event.workspace.deleted': {
      const payload = envelopePayload(w);
      const workspaceId = recordString(payload, 'workspace_id');
      const root = recordString(payload, 'root');
      if (workspaceId === undefined || root === undefined) return unknown();
      return { type: 'workspaceDeleted', workspaceId, root };
    }

    case 'session.meta.updated': {
      const payload = envelopePayload(w);
      const sessionId = envelopeSessionId(w, payload);
      if (sessionId === undefined) return unknown();
      const patch = asRecord(payload['patch']);
      const title =
        recordString(payload, 'title') ??
        (patch === undefined ? undefined : recordString(patch, 'title'));
      const lastPrompt = patch === undefined ? undefined : recordString(patch, 'lastPrompt');
      if (title === undefined && lastPrompt === undefined) return unknown();
      return {
        type: 'sessionMetaUpdated',
        sessionId,
        ...(title === undefined ? {} : { title }),
        ...(lastPrompt === undefined ? {} : { lastPrompt }),
      };
    }

    case 'event.config.changed': {
      const payload = envelopePayload(w);
      const config = asRecord(payload['config']);
      if (config === undefined) return unknown();
      const changedFields = Array.isArray(payload['changedFields'])
        ? stringArray(payload['changedFields'])
        : stringArray(payload['changed_fields']);
      const warnings = Array.isArray(payload['warnings'])
        ? payload['warnings'].flatMap((entry) => {
            const record = asRecord(entry);
            if (record === undefined) return [];
            const message = recordString(record, 'message');
            if (message === undefined) return [];
            const domain = recordString(record, 'domain');
            return [{ ...(domain === undefined ? {} : { domain }), message }];
          })
        : undefined;
      return {
        type: 'configChanged',
        changedFields,
        config: toAppConfig(config as unknown as WireConfig),
        ...(warnings === undefined ? {} : { warnings }),
      };
    }

    case 'event.model_catalog.changed': {
      const payload = envelopePayload(w);
      const changed = Array.isArray(payload['changed'])
        ? payload['changed'].flatMap((entry) => {
            const record = asRecord(entry);
            if (record === undefined) return [];
            const providerId = recordString(record, 'provider_id');
            if (providerId === undefined) return [];
            return [
              {
                providerId,
                providerName: recordString(record, 'provider_name') ?? providerId,
                added: recordNumber(record, 'added') ?? 0,
                removed: recordNumber(record, 'removed') ?? 0,
              },
            ];
          })
        : [];
      const failed = Array.isArray(payload['failed'])
        ? payload['failed'].flatMap((entry) => {
            const record = asRecord(entry);
            if (record === undefined) return [];
            const provider = recordString(record, 'provider');
            if (provider === undefined) return [];
            return [{ provider, reason: recordString(record, 'reason') ?? '' }];
          })
        : [];
      return {
        type: 'modelCatalogChanged',
        changed,
        unchanged: stringArray(payload['unchanged']),
        failed,
      };
    }

    case 'event.plugin.changed':
      return { type: 'pluginsChanged' };

    case 'event.capability.changed': {
      const payload = envelopePayload(w);
      const capabilityId = recordString(payload, 'capability_id');
      const install = asRecord(payload['install']);
      if (capabilityId === undefined || install === undefined) return unknown();
      const confirmation = install['confirmationRequired'] ?? install['confirmation_required'];
      return {
        type: 'capabilityChanged',
        capabilityId,
        install: toAppCapabilityInstallProgress({
          ...install,
          ...(confirmation === undefined ? {} : { confirmationRequired: confirmation }),
        } as WireCapabilityInstallProgress),
      };
    }

    case 'event.host.changed': {
      const hosts = envelopePayload(w)['hosts'];
      if (!Array.isArray(hosts)) return unknown();
      return {
        type: 'hostsChanged',
        hosts: hosts.map((host: WireHost) => toAppHost(host)),
      };
    }

    case 'event.session.work_changed': {
      const payload = envelopePayload(w);
      return {
        type: 'sessionWorkChanged',
        sessionId: typeof w.session_id === 'string' ? w.session_id : '__global__',
        busy: payload['busy'] === true,
        mainTurnActive: payload['main_turn_active'] === true,
        pendingInteraction: payload['pending_interaction'] as
          | 'none'
          | 'approval'
          | 'question'
          | undefined,
        lastTurnReason: payload['last_turn_reason'] as
          | 'completed'
          | 'cancelled'
          | 'failed'
          | undefined,
        externalOwner: toWorkChangedExternalOwner(payload['external_owner']),
      };
    }

    case 'ui_preferences': {
      const payload = envelopePayload(w as { payload?: unknown });
      if (
        typeof payload['revision'] !== 'number' ||
        typeof payload['changed'] !== 'object' ||
        payload['changed'] === null
      ) {
        return { type: 'unknown', raw: wire };
      }
      return {
        type: 'uiPreferencesChanged',
        revision: payload['revision'],
        changed: payload['changed'] as Record<string, unknown>,
      };
    }

    default:
      return unknown();
  }
}

export function toAppHost(wire: WireHost): AppHost {
  return {
    id: wire.id,
    host: wire.host,
    identityFile: wire.identity_file,
    remoteBin: wire.remote_bin,
    name: wire.name,
    enabled: wire.enabled,
    status: wire.status,
    remoteVersion: wire.remote_version,
    connectError: wire.connect_error,
    connectFailure: wire.connect_failure as AppHost['connectFailure'],
  };
}

export function toAppModel(wire: WireModel): AppModel {
  return {
    id: wire.model,
    provider: wire.provider,
    model: wire.model,
    displayName: wire.display_name,
    maxContextSize: wire.max_context_size,
    capabilities: wire.capabilities,
    supportEfforts: wire.support_efforts,
    defaultEffort: wire.default_effort,
    upgrade:
      wire.upgrade === undefined
        ? undefined
        : {
            model: wire.upgrade.model,
            migrationMarkdown: wire.upgrade.migration_markdown,
            retirementAt: wire.upgrade.retirement_at,
          },
  };
}

export function toAppProvider(wire: WireProvider): AppProvider {
  return {
    id: wire.id,
    displayName: wire.display_name,
    type: wire.type,
    baseUrl: wire.base_url,
    defaultModel: wire.default_model,
    apiKeyEnv: wire.api_key_env,
    customHeaders: wire.custom_headers,
    env: wire.env,
    hasApiKey: wire.has_api_key,
    status: wire.status,
    models: wire.models,
    ...(wire.registry === undefined
      ? {}
      : {
          registry: {
            id: wire.registry.id,
            url: wire.registry.url,
            excluded: [...wire.registry.excluded],
          },
        }),
  };
}

export function toAppCatalogProvider(wire: WireCatalogProvider): AppCatalogProvider {
  return {
    id: wire.id,
    name: wire.name,
    wireType: wire.wire_type,
    baseUrl: wire.base_url,
    guessed: wire.guessed,
    needsBaseUrl: wire.needs_base_url,
    rejected: wire.rejected,
    rejectReason: wire.reject_reason,
    envKey: wire.env_key,
    models: wire.models.map((model) => ({
      id: model.id,
      name: model.name,
      maxContextSize: model.max_context_size,
      capabilities: model.capabilities,
      reasoning: model.reasoning,
      ...(model.max_output_size !== undefined ? { maxOutputSize: model.max_output_size } : {}),
      ...(model.support_efforts !== undefined ? { supportEfforts: model.support_efforts } : {}),
      ...(model.off_effort !== undefined ? { offEffort: model.off_effort } : {}),
    })),
  };
}

export function toAppConfig(wire: WireConfig): AppConfig {
  const providers: Record<
    string,
    { type: string; baseUrl?: string; defaultModel?: string; hasApiKey: boolean }
  > = {};
  for (const [id, provider] of Object.entries(wire.providers)) {
    providers[id] = {
      type: provider.type,
      baseUrl: provider.base_url,
      defaultModel: provider.default_model,
      hasApiKey: provider.has_api_key,
    };
  }
  return {
    providers,
    defaultProvider: wire.default_provider,
    defaultModel: wire.default_model,
    secondaryModel: wire.secondary_model as AppConfig['secondaryModel'],
    autoReview: isPlainAutoReview(wire['auto_review']),
    promptPrediction: isPlainPromptPrediction(wire['prompt_prediction']),
    tools: wire.tools,
    models: wire.models,
    thinking: wire.thinking as { enabled?: boolean; effort?: string } | undefined,
    planMode: wire.plan_mode,
    yolo: wire.yolo,
    defaultPermissionMode: wire.default_permission_mode,
    defaultPlanMode: wire.default_plan_mode,
    autoSessionTitle: wire.auto_session_title,
    permission: wire.permission,
    hooks: wire.hooks,
    services: wire.services,
    mergeAllAvailableSkills: wire.merge_all_available_skills,
    extraSkillDirs: wire.extra_skill_dirs,
    loopControl: wire.loop_control,
    background: wire.background,
    experimental: wire.experimental,
    promptOptimizer:
      wire.prompt_optimizer === undefined
        ? undefined
        : {
            timeoutMs: wire.prompt_optimizer.timeout_ms,
            effort: wire.prompt_optimizer.effort,
          },
    advisor:
      wire.advisor === undefined
        ? undefined
        : {
            enabled: wire.advisor.enabled,
            model: wire.advisor.model,
            effort: wire.advisor.effort,
            timeoutMs: wire.advisor.timeout_ms,
          },
    edge:
      wire.edge === undefined
        ? undefined
        : {
            enabled: wire.edge.enabled,
            mode: wire.edge.mode,
            quant: wire.edge.quant,
            idleUnloadMs: wire.edge.idle_unload_ms,
            guardMode: wire.edge.guard_mode,
            factCardDistill: wire.edge.fact_card_distill,
            interferenceThreshold: wire.edge.interference_threshold,
            guardian: wire.edge.guardian,
            goalJudge: wire.edge.goal_judge,
            visionDigest: wire.edge.vision_digest,
            toolSelect: wire.edge.tool_select,
            knowledgeLearner: wire.edge.knowledge_learner,
            contextProjector: wire.edge.context_projector,
            localRefiner: wire.edge.local_refiner,
          },
    draftReview:
      typeof wire.draft_review === 'object' && wire.draft_review !== null
        ? {
            timeoutMs:
              typeof (wire.draft_review as Record<string, unknown>)['timeout_ms'] === 'number'
                ? ((wire.draft_review as Record<string, unknown>)['timeout_ms'] as number)
                : typeof (wire.draft_review as Record<string, unknown>)['timeoutMs'] === 'number'
                  ? ((wire.draft_review as Record<string, unknown>)['timeoutMs'] as number)
                  : undefined,
          }
        : undefined,
    completionGuard:
      wire.completion_guard === undefined
        ? undefined
        : {
            enabled: wire.completion_guard.enabled,
            mode: wire.completion_guard.mode,
            activationTier: wire.completion_guard.activation_tier,
            maxStopsWithoutProgress: wire.completion_guard.max_stops_without_progress,
            maxAttemptsPerItem: wire.completion_guard.max_attempts_per_item,
            stripPrematureText: wire.completion_guard.strip_premature_text,
            proactiveCheckpoints: wire.completion_guard.proactive_checkpoints,
            proactiveEditThreshold: wire.completion_guard.proactive_edit_threshold,
            proactiveLineThreshold: wire.completion_guard.proactive_line_threshold,
            detectBlindWrite: wire.completion_guard.detect_blind_write,
            repeatActionThreshold: wire.completion_guard.repeat_action_threshold,
            rehydrateAfterCompaction: wire.completion_guard.rehydrate_after_compaction,
            injectHostVerifyResult: wire.completion_guard.inject_host_verify_result,
            refinerEnabled: wire.completion_guard.refiner_enabled,
            refinerModel: wire.completion_guard.refiner_model,
            auditLog: wire.completion_guard.audit_log,
            stateFile: wire.completion_guard.state_file,
            checks: wire.completion_guard.checks,
            providers: wire.completion_guard.providers,
          },
    telemetry: wire.telemetry,
    disableFeedbackSurvey: wire.disable_feedback_survey,
    updateChannel: wire.update_channel,
    raw: wire.raw,
    warnings: wire.warnings,
  };
}

function isPlainAutoReview(raw: unknown): AppConfig['autoReview'] {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return undefined;
  const record = raw as Record<string, unknown>;
  const model = typeof record['model'] === 'string' ? record['model'] : undefined;
  const effort = typeof record['effort'] === 'string' ? record['effort'] : undefined;
  const reviewer =
    record['reviewer'] === 'llm' || record['reviewer'] === 'edge_necessary'
      ? record['reviewer']
      : undefined;
  const timeoutRaw = record['timeoutMs'] ?? record['timeout_ms'];
  const timeoutMs = typeof timeoutRaw === 'number' ? timeoutRaw : undefined;
  if (
    model === undefined &&
    effort === undefined &&
    reviewer === undefined &&
    timeoutMs === undefined
  ) {
    return {};
  }
  return {
    ...(model === undefined ? {} : { model }),
    ...(effort === undefined ? {} : { effort }),
    ...(reviewer === undefined ? {} : { reviewer }),
    ...(timeoutMs === undefined ? {} : { timeoutMs }),
  };
}

function isPlainPromptPrediction(raw: unknown): AppConfig['promptPrediction'] {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return undefined;
  const enabled = (raw as Record<string, unknown>)['enabled'];
  return typeof enabled === 'boolean' ? { enabled } : {};
}

export function wireEventSessionId(wire: WireEvent): string {
  if ('session' in wire) return (wire.session as WireSession).id;
  const sessionId = (wire as { session_id?: unknown }).session_id;
  return typeof sessionId === 'string' ? sessionId : '__global__';
}
