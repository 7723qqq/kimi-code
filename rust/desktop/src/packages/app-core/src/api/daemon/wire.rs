//! Port of `packages/app-core/src/api/daemon/wire.ts` (1307 lines).
//!
//! Daemon wire protocol shapes. Every interface, union and literal set of the
//! TS module is mirrored: `?` fields become `Option<T>`, discriminants and
//! enums become Rust enums, and `extends` bases are embedded as fields instead
//! of being flattened.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::api::types::{AppClientKind, AppVisibilityClientKind};

pub const TS_SOURCE: &str = "packages/app-core/src/api/daemon/wire.ts";
pub const TS_LINES: usize = 1307;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WireEnvelope", "interface"),
    ("WirePage", "interface"),
    ("WireSessionsPage", "interface"),
    ("WireSessionIdsPage", "interface"),
    ("WireSessionGroup", "interface"),
    ("WireSessionGroupsPage", "interface"),
    ("WireBatchSessionResponse", "interface"),
    ("WireSessionStatus", "type"),
    ("WireSessionPullRequest", "interface"),
    ("WireSessionGit", "interface"),
    ("WireSession", "interface"),
    ("WireWorktreeBase", "interface"),
    ("WireWorktreeSetupRequest", "interface"),
    ("WireWorktreeSetupStepKind", "type"),
    ("WireWorktreeSetupStep", "interface"),
    ("WireWorktreeSetupFailure", "interface"),
    ("WireWorktreeSetup", "interface"),
    ("WireSessionWorktree", "interface"),
    ("WireWorktreeHeldPrompt", "interface"),
    ("WireSkillRef", "interface"),
    ("WireWorktreeSessionRef", "interface"),
    ("WireWorktree", "interface"),
    ("WireWorktreeRisk", "interface"),
    ("WireGitBranch", "interface"),
    ("WireWorktreeUnavailableReason", "type"),
    ("WireWorkspaceGitBranches", "interface"),
    ("WireListWorktreesResponse", "interface"),
    ("WireInspectWorktreesResponse", "interface"),
    ("WireRemoveWorktreeResponse", "interface"),
    ("WireLookupWorktreeResponse", "interface"),
    ("WireDeleteSessionResponse", "interface"),
    ("WirePullRequest", "interface"),
    ("WirePullRequestStatus", "type"),
    ("WireGitStatusResult", "interface"),
    ("WireGitStatusBatchResult", "interface"),
    ("WirePullRequestLookupStatus", "interface"),
    ("WirePullRequestBatchResult", "interface"),
    ("WireSessionRatingResult", "interface"),
    ("WireSessionRatingReport", "type"),
    ("WireGoalSnapshot", "interface"),
    ("WireSessionWarning", "interface"),
    ("WireSessionWarningsResponse", "interface"),
    ("WireWorkspace", "interface"),
    ("WireWorktreeManaged", "interface"),
    ("WireWorktreeListing", "interface"),
    ("WireCreatedWorktree", "interface"),
    ("WireWorktreeRemovalCheck", "interface"),
    ("WireFsBrowseEntry", "interface"),
    ("WireFsBrowseResult", "interface"),
    ("WireFsHomeResult", "interface"),
    ("WireFsMkdirResult", "interface"),
    ("WireMessageContent", "type"),
    ("WireImageSource", "type"),
    ("WirePromptSubmission", "interface"),
    ("WirePromptSubmitResult", "interface"),
    ("WirePromptSteerResult", "interface"),
    ("WireApprovalResponse", "interface"),
    ("WireQuestionOption", "interface"),
    ("WireQuestionItem", "interface"),
    ("WireQuestionAnswer", "type"),
    ("WireQuestionResponse", "interface"),
    ("WireInteraction", "type"),
    ("WireTaskState", "interface"),
    ("WireTaskEvent", "interface"),
    ("WireTaskList", "interface"),
    ("WireAgentState", "interface"),
    ("WireAgentStateFrame", "interface"),
    ("WireContextFrame", "interface"),
    ("WireUsageFrame", "interface"),
    ("WireGoalState", "interface"),
    ("WireGoalJudgeState", "interface"),
    ("WireGoalFrame", "interface"),
    ("WireUpcomingGoal", "interface"),
    ("WireGoalQueue", "interface"),
    ("WireLocale", "interface"),
    ("WireTodoFrame", "interface"),
    ("WireQueuedInput", "interface"),
    ("WireQueueFrame", "interface"),
    ("WireAgentFeedFrame", "type"),
    ("WireFsKind", "type"),
    ("WireFsEntry", "interface"),
    ("WireModel", "interface"),
    ("WireProvider", "interface"),
    ("WireProviderDetail", "interface"),
    ("WireProviderRefreshResult", "interface"),
    ("WireCreateProviderModel", "interface"),
    ("WireCreateProviderRequest", "interface"),
    ("WireUpdateProviderRequest", "interface"),
    ("WireUpdateProviderResult", "interface"),
    ("WireCatalogModel", "interface"),
    ("WireCatalogProvider", "interface"),
    ("WireImportCatalogProviderRequest", "interface"),
    ("WireImportCatalogProviderResult", "interface"),
    ("WireImportCustomRegistryRequest", "interface"),
    ("WireImportCustomRegistryResult", "interface"),
    ("WireFetchProviderModelsResult", "type"),
    ("WireConfigProvider", "interface"),
    ("WireConfig", "interface"),
    ("WireHostDefinition", "interface"),
    ("WireHost", "interface"),
    ("WireHostTestResult", "interface"),
    ("WireSshConfigHosts", "interface"),
    ("WireManagedProvider", "interface"),
    ("WireAuthResult", "interface"),
    ("WireOAuthLoginStartPending", "interface"),
    ("WireOAuthLoginStartAuthenticated", "interface"),
    ("WireOAuthLoginStartResult", "type"),
    ("WireOAuthLoginPollResult", "interface"),
    ("WireOAuthCancelResult", "interface"),
    ("WireLogoutResult", "interface"),
    ("WireOAuthRegionResult", "interface"),
    ("WireManagedWorkspace", "type"),
    ("WireManagedWorkspacesResult", "type"),
    ("WireWorkspaceSwitchResult", "type"),
    ("WireQuotaResetCard", "interface"),
    ("WireQuotaResetCardsResult", "type"),
    ("WireQuotaResetCardEligibilityResult", "type"),
    ("WireQuotaResetCardUseResult", "type"),
    ("WireFileMeta", "interface"),
    ("WireServerFrame", "type"),
    ("WirePing", "interface"),
    ("WireCapabilityInstallProgress", "interface"),
    ("WireCapabilityStatus", "interface"),
    ("WirePluginGithubMetadata", "interface"),
    ("WirePluginSummary", "interface"),
    ("WirePluginSkillInfo", "interface"),
    ("WirePluginMcpServerInfo", "interface"),
    ("WirePluginCapabilities", "interface"),
    ("WirePluginInfo", "interface"),
    ("WirePluginReloadSummary", "interface"),
    ("WirePluginUpdateStatus", "interface"),
    ("WirePluginMarketplaceEntry", "interface"),
    ("WireMcpAuthStatus", "interface"),
    ("WireMcpServerLocator", "type"),
    ("WireMcpAuthBeginResult", "type"),
    ("WireSessionCancelResult", "interface"),
    ("WireEvent", "type"),
];

// ---------------------------------------------------------------------------
// Shared base types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireErrorInfo {
    pub code: f64,
    pub msg: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireEnvelope<T> {
    pub code: f64,
    pub msg: String,
    pub data: Option<T>,
    pub request_id: String,
    pub details: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePage<T> {
    pub items: Vec<T>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireAgentFrameBase {
    pub session_id: String,
    pub agent_id: String,
    pub event_created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireEventBase {
    pub event_created_at: String,
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionsPage {
    pub items: Vec<WireSession>,
    pub total: f64,
    pub has_more: bool,
    pub next_page_token: Option<String>,
    pub unavailable_hosts: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionIdItem {
    pub id: String,
    pub archived: bool,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionIdsPage {
    pub items: Vec<WireSessionIdItem>,
    pub total: f64,
    pub has_more: bool,
    pub next_page_token: Option<String>,
    pub unavailable_hosts: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionGroup {
    pub workspace_id: String,
    pub sessions: Vec<WireSession>,
    pub total: f64,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionGroupsPage {
    pub groups: Vec<WireSessionGroup>,
    pub total: f64,
    pub has_more: bool,
    pub next_page_token: Option<String>,
    pub unavailable_hosts: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireBatchSessionItem {
    pub id: String,
    pub ok: bool,
    pub error: Option<WireErrorInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireBatchSessionResponse {
    pub results: Vec<WireBatchSessionItem>,
    pub succeeded: f64,
    pub failed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireSessionStatus {
    Idle,
    Running,
    AwaitingApproval,
    AwaitingQuestion,
    Aborted,
}

impl Default for WireSessionStatus {
    fn default() -> Self {
        Self::Idle
    }
}

pub const WIRE_SESSION_STATUS_VALUES: &[&str] =
    &["idle", "running", "awaiting_approval", "awaiting_question", "aborted"];

impl WireSessionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::AwaitingApproval => "awaiting_approval",
            Self::AwaitingQuestion => "awaiting_question",
            Self::Aborted => "aborted",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionPullRequest {
    pub number: f64,
    pub state: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionGit {
    pub branch: Option<String>,
    pub pull_request: Option<WireSessionPullRequest>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSession {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub activity: String,
    pub pending_interaction: Option<String>,
    pub last_turn_outcome: Option<String>,
    pub archived: bool,
    pub archived_at: Option<String>,
    pub last_prompt: Option<String>,
    pub workspace_id: Option<String>,
    pub host_id: Option<String>,
    pub metadata: Option<Value>,
    pub git: Option<WireSessionGit>,
    pub worktree: Option<WireSessionWorktree>,
    pub client_kind: Option<AppClientKind>,
    pub visibility: Option<Vec<AppVisibilityClientKind>>,
}

// ---------------------------------------------------------------------------
// Worktrees
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeBase {
    pub r#ref: String,
    pub remote: bool,
    pub commit: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeSetupRequest {
    pub source_branch: String,
    pub include_local_changes: Option<bool>,
    pub use_remote: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireWorktreeSetupStepKind {
    Fetch,
    Prune,
    Create,
    Changes,
    Include,
}

impl Default for WireWorktreeSetupStepKind {
    fn default() -> Self {
        Self::Fetch
    }
}

pub const WIRE_WORKTREE_SETUP_STEP_KIND_VALUES: &[&str] =
    &["fetch", "prune", "create", "changes", "include"];

impl WireWorktreeSetupStepKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fetch => "fetch",
            Self::Prune => "prune",
            Self::Create => "create",
            Self::Changes => "changes",
            Self::Include => "include",
        }
    }
}

/// TS: `state: 'pending' | 'running' | 'done' | 'failed' | 'stopped' | 'skipped'`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeSetupStep {
    pub kind: WireWorktreeSetupStepKind,
    pub state: String,
    pub r#ref: Option<String>,
    pub command: Option<String>,
    pub output: Option<String>,
    pub timed_out: Option<bool>,
}

pub const WIRE_WORKTREE_SETUP_STEP_STATE_VALUES: &[&str] =
    &["pending", "running", "done", "failed", "stopped", "skipped"];

/// TS: `kind: 'fetch_failed' | 'fetch_timeout' | 'conflict' | 'disk_full' | 'create_failed'`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeSetupFailure {
    pub kind: String,
    pub remote_ref: Option<String>,
    pub conflict_files: Option<Vec<String>>,
    pub timeout_seconds: Option<f64>,
}

pub const WIRE_WORKTREE_SETUP_FAILURE_KIND_VALUES: &[&str] =
    &["fetch_failed", "fetch_timeout", "conflict", "disk_full", "create_failed"];

/// TS: `status: 'running' | 'ready' | 'failed' | 'stopped' | 'local'`,
/// `purpose: 'create' | 'recreate'`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeSetup {
    pub status: String,
    pub purpose: String,
    pub request: WireWorktreeSetupRequest,
    pub steps: Vec<WireWorktreeSetupStep>,
    pub commands_ran: f64,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub stopped_step: Option<WireWorktreeSetupStepKind>,
    pub failure: Option<WireWorktreeSetupFailure>,
}

pub const WIRE_WORKTREE_SETUP_STATUS_VALUES: &[&str] = &["running", "ready", "failed", "stopped", "local"];
pub const WIRE_WORKTREE_SETUP_PURPOSE_VALUES: &[&str] = &["create", "recreate"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionWorktree {
    pub path: Option<String>,
    pub branch: Option<String>,
    pub base: Option<WireWorktreeBase>,
    pub included_local_changes: Option<bool>,
    pub missing: Option<bool>,
    pub branch_missing: Option<bool>,
    pub setup: WireWorktreeSetup,
    pub held_prompt: Option<WireWorktreeHeldPrompt>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeHeldPrompt {
    pub prompt_id: String,
    pub kind: String,
    pub created_at: String,
    pub content: Vec<WireMessageContent>,
    pub skill: Option<WireSkillRef>,
    pub skills: Option<Vec<WireSkillRef>>,
    pub metadata: Option<Value>,
    pub failure: Option<WireErrorInfo>,
}

pub const WIRE_WORKTREE_HELD_PROMPT_KIND_VALUES: &[&str] = &["prompt", "skill"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSkillRef {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeSessionRef {
    pub id: String,
    pub title: String,
    pub archived: bool,
    pub busy: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktree {
    pub path: String,
    pub name: String,
    pub repo_root: String,
    pub workspace_id: Option<String>,
    pub workspace_name: Option<String>,
    pub branch: Option<String>,
    pub origin: String,
    pub size_bytes: Option<f64>,
    pub sessions: Vec<WireWorktreeSessionRef>,
}

pub const WIRE_WORKTREE_ORIGIN_VALUES: &[&str] = &["product", "external"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeRisk {
    pub path: String,
    pub branch: Option<String>,
    pub uncommitted_files: f64,
    pub unpushed_commits: f64,
    pub sessions: Vec<WireWorktreeSessionRef>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGitBranch {
    pub name: String,
    pub committed_at: String,
    pub remote_ref: Option<String>,
    pub remote: Option<String>,
    pub remote_source: Option<String>,
}

pub const WIRE_GIT_BRANCH_REMOTE_SOURCE_VALUES: &[&str] = &["upstream", "same_name"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireWorktreeUnavailableReason {
    NotGitRepo,
    RepoSubdirectory,
    InvalidGitMetadata,
    EmptyRepo,
    GitUnavailable,
    GitCheckFailed,
}

impl Default for WireWorktreeUnavailableReason {
    fn default() -> Self {
        Self::NotGitRepo
    }
}

pub const WIRE_WORKTREE_UNAVAILABLE_REASON_VALUES: &[&str] = &[
    "not_git_repo",
    "repo_subdirectory",
    "invalid_git_metadata",
    "empty_repo",
    "git_unavailable",
    "git_check_failed",
];

impl WireWorktreeUnavailableReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotGitRepo => "not_git_repo",
            Self::RepoSubdirectory => "repo_subdirectory",
            Self::InvalidGitMetadata => "invalid_git_metadata",
            Self::EmptyRepo => "empty_repo",
            Self::GitUnavailable => "git_unavailable",
            Self::GitCheckFailed => "git_check_failed",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorkspaceGitBranches {
    pub is_repo: bool,
    pub head_branch: Option<String>,
    pub dirty: bool,
    pub remotes: Vec<String>,
    pub branches: Vec<WireGitBranch>,
    pub worktree_unavailable_reason: Option<WireWorktreeUnavailableReason>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireListWorktreesResponse {
    pub items: Vec<WireWorktree>,
    pub total_size_bytes: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireInspectWorktreesResponse {
    pub items: Vec<WireWorktreeRisk>,
    pub errors: std::collections::HashMap<String, WireErrorInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireRemoveWorktreeResponse {
    pub removed: bool,
    pub branch_deleted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireLookupWorktreeEntry {
    pub repo_root: String,
    pub branch: Option<String>,
    pub workspace: Option<WireWorkspace>,
    pub session_count: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireLookupWorktreeResponse {
    pub worktree: Option<WireLookupWorktreeEntry>,
    pub enclosing_repo_root: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireDeleteSessionWorktreeResult {
    pub outcome: String,
    pub branch_deleted: Option<bool>,
    pub other_sessions: Option<f64>,
    pub reason: Option<String>,
    pub output: Option<String>,
}

pub const WIRE_DELETE_SESSION_WORKTREE_OUTCOME_VALUES: &[&str] = &["removed", "kept_in_use", "missing", "failed"];
pub const WIRE_DELETE_SESSION_WORKTREE_REASON_VALUES: &[&str] = &["in_use", "session_busy", "unknown"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireDeleteSessionResponse {
    pub deleted: bool,
    pub worktree: Option<WireDeleteSessionWorktreeResult>,
}

// ---------------------------------------------------------------------------
// Git status
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePullRequest {
    pub number: f64,
    pub state: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WirePullRequestStatus {
    Found,
    None,
    Unavailable,
    Failed,
}

impl Default for WirePullRequestStatus {
    fn default() -> Self {
        Self::Found
    }
}

pub const WIRE_PULL_REQUEST_STATUS_VALUES: &[&str] = &["found", "none", "unavailable", "failed"];

impl WirePullRequestStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::None => "none",
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGitStatusResult {
    pub branch: String,
    pub ahead: f64,
    pub behind: f64,
    pub entries: std::collections::HashMap<String, String>,
    pub additions: f64,
    pub deletions: f64,
    pub pullRequest: Option<Option<WirePullRequest>>,
    pub upstream: Option<String>,
    pub head: Option<String>,
    pub detached: Option<bool>,
    pub stats_error: Option<String>,
    pub pull_request_status: Option<WirePullRequestStatus>,
    pub pull_request_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGitStatusBatchResult {
    pub results: std::collections::HashMap<String, WireGitStatusResult>,
    pub errors: std::collections::HashMap<String, WireErrorInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePullRequestLookupStatus {
    pub pull_request_status: WirePullRequestStatus,
    pub pull_request_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePullRequestBatchResult {
    pub results: std::collections::HashMap<String, Option<WirePullRequest>>,
    pub errors: std::collections::HashMap<String, WireErrorInfo>,
    pub statuses: Option<std::collections::HashMap<String, WirePullRequestLookupStatus>>,
}

// ---------------------------------------------------------------------------
// Session rating
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionRatingAppearance {
    pub id: String,
    pub survey: String,
}

pub const WIRE_SESSION_RATING_SURVEY_VALUES: &[&str] = &["session", "long_context"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionRatingResult {
    pub appearance: Option<WireSessionRatingAppearance>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireSessionRatingReport {
    Shown { appearance_id: String },
    Abandon { appearance_id: String },
    Respond { appearance_id: String, response: String },
}

impl Default for WireSessionRatingReport {
    fn default() -> Self {
        Self::Shown { appearance_id: String::new() }
    }
}

pub const WIRE_SESSION_RATING_RESPONSE_VALUES: &[&str] = &["bad", "fine", "good", "dismissed"];

// ---------------------------------------------------------------------------
// Goals
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalBudget {
    pub tokenBudget: Option<f64>,
    pub turnBudget: Option<f64>,
    pub wallClockBudgetMs: Option<f64>,
    pub remainingTokens: Option<f64>,
    pub remainingTurns: Option<f64>,
    pub remainingWallClockMs: Option<f64>,
    pub tokenBudgetReached: bool,
    pub turnBudgetReached: bool,
    pub wallClockBudgetReached: bool,
    pub overBudget: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalSnapshot {
    pub goalId: String,
    pub objective: String,
    pub completionCriterion: Option<String>,
    pub status: String,
    pub turnsUsed: f64,
    pub tokensUsed: f64,
    pub wallClockMs: f64,
    pub terminalReason: Option<String>,
    pub budget: WireGoalBudget,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalState {
    pub objective: String,
    pub status: String,
    pub completion_criterion: Option<String>,
    pub turns_used: f64,
    pub tokens_used: f64,
    pub wall_clock_ms: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalJudgeState {
    pub phase: String,
    pub mode: String,
    pub path: Option<String>,
    pub ok: Option<bool>,
    pub impossible: Option<bool>,
    pub reason: Option<String>,
    pub agent_id: Option<String>,
}

pub const WIRE_GOAL_JUDGE_PHASE_VALUES: &[&str] = &["started", "completed"];
pub const WIRE_GOAL_JUDGE_MODE_VALUES: &[&str] = &["checkin", "completion"];
pub const WIRE_GOAL_JUDGE_PATH_VALUES: &[&str] = &["subagent", "transcript"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalFrame {
    pub base: WireAgentFrameBase,
    pub goal: Option<WireGoalState>,
    pub judge: Option<WireGoalJudgeState>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireUpcomingGoal {
    pub id: String,
    pub objective: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGoalQueue {
    pub goals: Vec<WireUpcomingGoal>,
}

pub const WIRE_GOAL_STATUS_VALUES: &[&str] = &["active", "paused", "blocked", "complete"];

// ---------------------------------------------------------------------------
// Warnings and workspaces
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionWarning {
    pub code: String,
    pub message: String,
    pub severity: String,
}

pub const WIRE_SESSION_WARNING_SEVERITY_VALUES: &[&str] = &["info", "warning", "error"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionWarningsResponse {
    pub warnings: Vec<WireSessionWarning>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorkspace {
    pub id: String,
    pub root: String,
    pub name: String,
    pub kind: String,
    pub additional_dirs: Vec<String>,
    pub last_opened_at: Option<String>,
    pub session_count: f64,
    pub host_id: Option<String>,
    pub client_kind: Option<AppClientKind>,
    pub visibility: Option<Vec<AppVisibilityClientKind>>,
}

pub const WIRE_WORKSPACE_KIND_VALUES: &[&str] = &["managed", "implicit"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeManaged {
    pub path: String,
    pub name: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub missing: bool,
    pub managed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeListing {
    pub repo_root: String,
    pub current_checkout_root: String,
    pub bare: bool,
    pub repo_branch: Option<String>,
    pub repo_head: Option<String>,
    pub worktrees: Vec<WireWorktreeManaged>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCreatedWorktree {
    pub worktree: WireWorktreeManaged,
    pub repo_root: String,
    pub source_root: String,
    pub cwd: String,
    pub cwd_fallback: bool,
    pub copied_files: Vec<String>,
    pub source_dirty: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorktreeRemovalCheck {
    pub path: String,
    pub missing: bool,
    pub branch: Option<String>,
    pub uncommitted_files: f64,
    pub unique_commits: f64,
    pub open_session_ids: Vec<String>,
    pub closed_session_count: f64,
    pub has_submodules: Option<bool>,
    pub locked: Option<bool>,
}

// ---------------------------------------------------------------------------
// Filesystem browsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFsBrowseEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFsBrowseResult {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<WireFsBrowseEntry>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFsHomeResult {
    pub home: String,
    pub recent_roots: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFsMkdirResult {
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireFsKind {
    File,
    Directory,
    Symlink,
}

impl Default for WireFsKind {
    fn default() -> Self {
        Self::File
    }
}

pub const WIRE_FS_KIND_VALUES: &[&str] = &["file", "directory", "symlink"];

impl WireFsKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Directory => "directory",
            Self::Symlink => "symlink",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFsEntry {
    pub path: String,
    pub name: String,
    pub kind: WireFsKind,
    pub size: Option<f64>,
    pub modified_at: String,
    pub etag: Option<String>,
    pub mime: Option<String>,
    pub language_id: Option<String>,
    pub is_binary: Option<bool>,
    pub is_directory: Option<bool>,
    pub is_symlink_to: Option<String>,
    pub git_status: Option<String>,
    pub child_count: Option<f64>,
}

// ---------------------------------------------------------------------------
// Message content
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum WireImageSource {
    Url { url: String },
    Base64 { media_type: String, data: String },
    File { file_id: String },
    SessionMedia { file_id: String },
}

impl Default for WireImageSource {
    fn default() -> Self {
        Self::Url { url: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireMessageContent {
    Text { text: String },
    ToolUse { tool_call_id: String, tool_name: String, input: Value },
    ToolResult { tool_call_id: String, output: Value, is_error: Option<bool> },
    Image { source: WireImageSource, name: Option<String> },
    Video { source: WireImageSource, name: Option<String> },
    File { file_id: String, name: String, media_type: String, size: f64 },
    Thinking { thinking: String, signature: Option<String> },
}

impl Default for WireMessageContent {
    fn default() -> Self {
        Self::Text { text: String::new() }
    }
}

// ---------------------------------------------------------------------------
// Prompt submission
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePromptSkill {
    pub name: String,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePromptSubmission {
    pub prompt_id: Option<String>,
    pub content: Vec<WireMessageContent>,
    pub metadata: Option<Value>,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub permission_mode: Option<String>,
    pub plan_mode: Option<bool>,
    pub swarm_mode: Option<bool>,
    pub tower_mode: Option<bool>,
    pub goal_objective: Option<String>,
    pub goal_completion_criterion: Option<String>,
    pub goal_control: Option<String>,
    pub skills: Option<Vec<WirePromptSkill>>,
}

pub const WIRE_PROMPT_GOAL_CONTROL_VALUES: &[&str] = &["pause", "resume", "cancel", "edit"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePromptSubmitResult {
    pub prompt_id: String,
    pub user_message_id: String,
    pub origin: Option<Value>,
    pub status: Option<String>,
}

pub const WIRE_PROMPT_SUBMIT_STATUS_VALUES: &[&str] = &["running", "queued", "failed"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePromptSteerResult {
    pub steered: bool,
    pub prompt_ids: Vec<String>,
}

// ---------------------------------------------------------------------------
// Approvals and questions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireApprovalResponse {
    pub decision: String,
    pub scope: Option<String>,
    pub feedback: Option<String>,
    pub selected_label: Option<String>,
}

pub const WIRE_APPROVAL_DECISION_VALUES: &[&str] = &["approved", "rejected", "cancelled"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuestionOption {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuestionItem {
    pub id: String,
    pub question: String,
    pub header: Option<String>,
    pub body: Option<String>,
    pub options: Vec<WireQuestionOption>,
    pub multi_select: Option<bool>,
    pub allow_other: Option<bool>,
    pub other_label: Option<String>,
    pub other_description: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireQuestionAnswer {
    Single { option_id: String },
    Multi { option_ids: Vec<String> },
    Other { text: String },
    MultiWithOther { option_ids: Vec<String>, other_text: String },
    Skipped,
}

impl Default for WireQuestionAnswer {
    fn default() -> Self {
        Self::Skipped
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuestionResponse {
    pub answers: std::collections::HashMap<String, WireQuestionAnswer>,
    pub method: Option<String>,
    pub note: Option<String>,
}

pub const WIRE_QUESTION_METHOD_VALUES: &[&str] = &["enter", "space", "number_key", "click"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireApprovalRequest {
    pub tool_name: String,
    pub action: String,
    pub tool_input_display: Option<Value>,
    pub expires_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuestionRequest {
    pub questions: Vec<WireQuestionItem>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuestionInteractionResponse {
    pub answers: std::collections::HashMap<String, WireQuestionAnsweredValue>,
    pub method: Option<String>,
}

/// `Record<string, string | true>`: a string answer, or `true` for a selection.
#[derive(Clone, Debug, PartialEq)]
pub enum WireQuestionAnsweredValue {
    Text(String),
    True,
}

impl Default for WireQuestionAnsweredValue {
    fn default() -> Self {
        Self::True
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireInteractionBase<Req, Res> {
    pub session_id: String,
    pub agent_id: String,
    pub event_created_at: String,
    pub interaction_id: String,
    pub status: String,
    pub outcome: Option<String>,
    pub ended_at: Option<String>,
    pub tool_call_id: Option<String>,
    pub request: Req,
    pub response: Option<Res>,
}

pub const WIRE_INTERACTION_STATUS_VALUES: &[&str] = &["pending", "ended"];
pub const WIRE_INTERACTION_OUTCOME_VALUES: &[&str] = &["approved", "rejected", "cancelled", "answered", "dismissed"];

pub type WireApprovalInteraction = WireInteractionBase<WireApprovalRequest, WireApprovalResponse>;
pub type WireQuestionInteraction = WireInteractionBase<WireQuestionRequest, WireQuestionInteractionResponse>;

#[derive(Clone, Debug, PartialEq)]
pub enum WireInteraction {
    Approval(WireApprovalInteraction),
    Question(WireQuestionInteraction),
}

impl Default for WireInteraction {
    fn default() -> Self {
        Self::Approval(WireApprovalInteraction::default())
    }
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTaskState {
    pub task_id: String,
    pub kind: String,
    pub status: String,
    pub outcome: Option<String>,
    pub phase: Option<String>,
    pub detached: bool,
    pub description: Option<String>,
    pub child_agent_id: Option<String>,
    pub parent_tool_call_id: Option<String>,
    pub swarm_index: Option<f64>,
    pub command: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub result_summary: Option<String>,
    pub error: Option<String>,
    pub state_reason: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
}

pub const WIRE_TASK_KIND_VALUES: &[&str] = &["shell", "subagent", "other"];
pub const WIRE_TASK_STATUS_VALUES: &[&str] = &["running", "ended"];
pub const WIRE_TASK_OUTCOME_VALUES: &[&str] = &["completed", "failed", "timed_out", "killed", "lost"];
pub const WIRE_TASK_PHASE_VALUES: &[&str] = &["working", "suspended"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTaskEvent {
    pub state: WireTaskState,
    pub r#type: String,
    pub session_id: String,
    pub agent_id: String,
    pub event_created_at: String,
}

impl WireTaskEvent {
    pub const TYPE: &'static str = "task";
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTaskList {
    pub r#type: String,
    pub session_id: String,
    pub agent_id: String,
    pub tasks: Vec<WireTaskState>,
}

impl WireTaskList {
    pub const TYPE: &'static str = "task.list";
}

// ---------------------------------------------------------------------------
// Agent frames
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSpecGoalState {
    pub phase: String,
    pub round: f64,
}

pub const WIRE_SPEC_GOAL_PHASE_VALUES: &[&str] = &["implementing", "verifying", "blocked", "complete"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePendingCompaction {
    pub prompt_id: String,
    pub instruction: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireAgentState {
    pub status: String,
    pub compacting: bool,
    pub compacting_started_at: Option<String>,
    pub pending_compaction: Option<WirePendingCompaction>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub permission_mode: Option<String>,
    pub plan_mode: bool,
    pub plan_mode_available: bool,
    pub spec_mode: Option<bool>,
    pub spec_goal: Option<WireSpecGoalState>,
    pub swarm_mode: bool,
    pub swarm_mode_available: bool,
    pub hello_world_mode: Option<bool>,
    pub tower_mode: bool,
    pub tower_mode_available: bool,
    pub goal_mode_available: bool,
    pub profile_revision: Option<f64>,
}

pub const WIRE_AGENT_STATUS_VALUES: &[&str] = &["idle", "running", "ended"];
pub const WIRE_PERMISSION_MODE_VALUES: &[&str] = &["manual", "yolo", "auto", "unrestricted"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireAgentStateFrame {
    pub base: WireAgentFrameBase,
    pub state: WireAgentState,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireContextFrame {
    pub base: WireAgentFrameBase,
    pub context_tokens: f64,
    pub max_context_tokens: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireUsageFrame {
    pub base: WireAgentFrameBase,
    pub context_tokens: f64,
    pub max_context_tokens: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTodoItem {
    pub title: String,
    pub status: String,
}

pub const WIRE_TODO_STATUS_VALUES: &[&str] = &["pending", "in_progress", "done"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTodoFrame {
    pub base: WireAgentFrameBase,
    pub items: Vec<WireTodoItem>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQueuedInputSkill {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQueuedInput {
    pub prompt_id: String,
    pub user_message_id: Option<String>,
    pub content: Option<Vec<WireMessageContent>>,
    pub skills: Option<Vec<WireQueuedInputSkill>>,
    pub client_metadata: Option<Value>,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQueueFrame {
    pub base: WireAgentFrameBase,
    pub inputs: Vec<WireQueuedInput>,
    pub canceled_prompt_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireAgentFeedFrame {
    Agent(WireAgentStateFrame),
    Context(WireContextFrame),
    Usage(WireUsageFrame),
    Goal(WireGoalFrame),
    Todo(WireTodoFrame),
    Queue(WireQueueFrame),
}

impl Default for WireAgentFeedFrame {
    fn default() -> Self {
        Self::Agent(WireAgentStateFrame::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireLocale {
    pub locale: String,
}

pub const WIRE_LOCALE_VALUES: &[&str] = &["en", "zh"];

// ---------------------------------------------------------------------------
// Models and providers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireModelUpgrade {
    pub model: String,
    pub migration_markdown: String,
    pub retirement_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireModel {
    pub provider: String,
    pub model: String,
    pub display_name: Option<String>,
    pub max_context_size: f64,
    pub capabilities: Option<Vec<String>>,
    pub support_efforts: Option<Vec<String>>,
    pub default_effort: Option<String>,
    pub upgrade: Option<WireModelUpgrade>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderRegistry {
    pub id: String,
    pub url: String,
    pub excluded: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProvider {
    pub id: String,
    pub display_name: Option<String>,
    pub r#type: String,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub api_key_env: Option<String>,
    pub custom_headers: Option<std::collections::HashMap<String, String>>,
    pub env: Option<std::collections::HashMap<String, String>>,
    pub has_api_key: bool,
    pub status: String,
    pub models: Option<Vec<String>>,
    pub registry: Option<WireProviderRegistry>,
}

pub const WIRE_PROVIDER_STATUS_VALUES: &[&str] = &["connected", "error", "unconfigured"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderDetail {
    pub provider: WireProvider,
    pub api_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderRefreshChange {
    pub provider_id: String,
    pub provider_name: String,
    pub added: f64,
    pub removed: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderRefreshFailure {
    pub provider: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderRefreshRetiredDefault {
    pub from: String,
    pub to: String,
    pub from_display_name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireProviderRefreshResult {
    pub changed: Vec<WireProviderRefreshChange>,
    pub unchanged: Vec<String>,
    pub failed: Vec<WireProviderRefreshFailure>,
    pub retired_default: Option<WireProviderRefreshRetiredDefault>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCreateProviderModel {
    pub model: String,
    pub max_context_size: f64,
    pub display_name: Option<String>,
    pub capabilities: Option<Vec<String>>,
    pub protocol: Option<String>,
    pub base_url: Option<String>,
    pub max_input_size: Option<f64>,
    pub max_output_size: Option<f64>,
    pub support_efforts: Option<Vec<String>>,
    pub default_effort: Option<String>,
    pub off_effort: Option<String>,
    pub adaptive_thinking: Option<bool>,
}

pub const WIRE_CREATE_PROVIDER_PROTOCOL_VALUES: &[&str] = &["anthropic", "openai", "openai_responses"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCreateProviderRequest {
    pub id: String,
    pub display_name: Option<String>,
    pub r#type: String,
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub custom_headers: Option<std::collections::HashMap<String, String>>,
    pub env: Option<std::collections::HashMap<String, String>>,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub models: Vec<WireCreateProviderModel>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireUpdateProviderRequest {
    pub display_name: Option<String>,
    pub r#type: String,
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub custom_headers: Option<std::collections::HashMap<String, String>>,
    pub env: Option<std::collections::HashMap<String, String>>,
    pub base_url: Option<String>,
    pub default_model: Option<Option<String>>,
    pub models: Vec<WireCreateProviderModel>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireUpdateProviderResult {
    pub provider: WireProvider,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCatalogModel {
    pub id: String,
    pub name: Option<String>,
    pub max_context_size: f64,
    pub capabilities: Option<Vec<String>>,
    pub reasoning: bool,
    pub max_output_size: Option<f64>,
    pub support_efforts: Option<Vec<String>>,
    pub off_effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCatalogProvider {
    pub id: String,
    pub name: String,
    pub wire_type: Option<String>,
    pub base_url: Option<String>,
    pub guessed: bool,
    pub needs_base_url: bool,
    pub rejected: bool,
    pub reject_reason: Option<String>,
    pub env_key: Option<String>,
    pub models: Vec<WireCatalogModel>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireImportCatalogProviderRequest {
    pub catalog_id: String,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub id: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireImportCatalogProviderResult {
    pub provider: WireProvider,
    pub models_imported: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireImportCustomRegistryRequest {
    pub url: String,
    pub api_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireImportCustomRegistryResult {
    pub providers: Vec<WireProvider>,
    pub models_imported: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFetchedProviderModel {
    pub id: String,
    pub owned_by: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFetchedProviderModels {
    pub models: Vec<WireFetchedProviderModel>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireFetchProviderModelsErrorKind {
    Auth,
    NotFound,
    Network,
    Timeout,
    Parse,
    Http,
    TooLarge,
}

impl Default for WireFetchProviderModelsErrorKind {
    fn default() -> Self {
        Self::Auth
    }
}

pub const WIRE_FETCH_PROVIDER_MODELS_ERROR_KIND_VALUES: &[&str] =
    &["auth", "not_found", "network", "timeout", "parse", "http", "too_large"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFetchProviderModelsError {
    pub kind: WireFetchProviderModelsErrorKind,
    pub status: Option<f64>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireFetchProviderModelsResult {
    Ok(WireFetchedProviderModels),
    Err(WireFetchProviderModelsError),
}

impl Default for WireFetchProviderModelsResult {
    fn default() -> Self {
        Self::Ok(WireFetchedProviderModels::default())
    }
}

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigProvider {
    pub r#type: String,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub has_api_key: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigExperimental {
    pub cli: Option<std::collections::HashMap<String, bool>>,
    pub desktop: Option<std::collections::HashMap<String, bool>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigPromptOptimizer {
    pub timeout_ms: Option<f64>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigAdvisor {
    pub enabled: Option<bool>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub timeout_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigWarning {
    pub domain: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfig {
    pub providers: std::collections::HashMap<String, WireConfigProvider>,
    pub default_provider: Option<String>,
    pub default_model: Option<String>,
    pub secondary_model: Option<Value>,
    pub auto_review: Option<Value>,
    pub tools: Option<Value>,
    pub models: Option<Value>,
    pub thinking: Option<Value>,
    pub plan_mode: Option<bool>,
    pub yolo: Option<bool>,
    pub default_permission_mode: Option<String>,
    pub default_plan_mode: Option<bool>,
    pub auto_session_title: Option<bool>,
    pub permission: Option<Value>,
    pub hooks: Option<Vec<Value>>,
    pub services: Option<Value>,
    pub merge_all_available_skills: Option<bool>,
    pub extra_skill_dirs: Option<Vec<String>>,
    pub loop_control: Option<Value>,
    pub background: Option<Value>,
    pub experimental: Option<WireConfigExperimental>,
    pub prompt_optimizer: Option<WireConfigPromptOptimizer>,
    pub advisor: Option<WireConfigAdvisor>,
    pub edge: Option<Value>,
    pub draft_review: Option<Value>,
    pub completion_guard: Option<Value>,
    pub telemetry: Option<bool>,
    pub disable_feedback_survey: Option<bool>,
    pub update_channel: Option<String>,
    pub raw: Option<Value>,
    pub warnings: Option<Vec<WireConfigWarning>>,
}

pub const WIRE_UPDATE_CHANNEL_VALUES: &[&str] = &["latest", "canary", "stable"];

// ---------------------------------------------------------------------------
// Hosts
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireHostDefinition {
    pub host: String,
    pub identity_file: Option<String>,
    pub remote_bin: Option<String>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireHost {
    pub definition: WireHostDefinition,
    pub id: String,
    pub status: String,
    pub remote_version: Option<String>,
    pub connect_error: Option<String>,
    pub connect_failure: Option<String>,
}

pub const WIRE_HOST_STATUS_VALUES: &[&str] = &["pending", "connecting", "ready", "disconnected"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireHostTestResult {
    pub connected: bool,
    pub remote_version: Option<String>,
    pub connect_error: Option<String>,
    pub connect_failure: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSshConfigHost {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSshConfigHosts {
    pub config_path: String,
    pub exists: bool,
    pub hosts: Vec<WireSshConfigHost>,
}

// ---------------------------------------------------------------------------
// Auth and OAuth
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireManagedProvider {
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireAuthResult {
    pub models_ready: bool,
    pub providers_count: f64,
    pub managed_provider: Option<WireManagedProvider>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireOAuthLoginStartPending {
    pub flow_id: String,
    pub provider: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub user_code: String,
    pub expires_in: f64,
    pub interval: f64,
    pub expires_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireOAuthLoginStartAuthenticated {
    pub flow_id: String,
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireOAuthLoginStartResult {
    Pending(WireOAuthLoginStartPending),
    Authenticated(WireOAuthLoginStartAuthenticated),
}

impl Default for WireOAuthLoginStartResult {
    fn default() -> Self {
        Self::Pending(WireOAuthLoginStartPending::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireOAuthLoginPollResult {
    pub flow_id: String,
    pub status: String,
    pub resolved_at: Option<String>,
    pub error_message: Option<String>,
}

pub const WIRE_OAUTH_LOGIN_POLL_STATUS_VALUES: &[&str] =
    &["pending", "authenticated", "denied", "expired", "cancelled"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireOAuthCancelResult {
    pub cancelled: bool,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireLogoutResult {
    pub logged_out: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireOAuthRegionResult {
    pub region: String,
}

pub const WIRE_OAUTH_REGION_VALUES: &[&str] = &["mainland-cn", "global"];

// ---------------------------------------------------------------------------
// Managed workspaces
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePersonalWorkspace {
    pub key: String,
    pub name: String,
    pub current: bool,
    pub disabled: bool,
    pub switchable: bool,
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireBusinessWorkspace {
    pub key: String,
    pub business_id: String,
    pub name: String,
    pub status: String,
    pub current: bool,
    pub disabled: bool,
    pub switchable: bool,
    pub nickname: Option<String>,
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireManagedWorkspace {
    Personal(WirePersonalWorkspace),
    Business(WireBusinessWorkspace),
}

impl Default for WireManagedWorkspace {
    fn default() -> Self {
        Self::Personal(WirePersonalWorkspace::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireManagedWorkspacesError {
    pub message: String,
    pub status: Option<f64>,
    pub error_code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireManagedWorkspacesOk {
    pub workspaces: Vec<WireManagedWorkspace>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireManagedWorkspacesResult {
    Ok(WireManagedWorkspacesOk),
    Error(WireManagedWorkspacesError),
}

impl Default for WireManagedWorkspacesResult {
    fn default() -> Self {
        Self::Ok(WireManagedWorkspacesOk::default())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireWorkspaceSwitchTarget {
    Personal,
    Business { business_id: String },
}

impl Default for WireWorkspaceSwitchTarget {
    fn default() -> Self {
        Self::Personal
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorkspaceSwitchOk {
    pub provider: String,
    pub target: WireWorkspaceSwitchTarget,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireWorkspaceSwitchResult {
    Ok(WireWorkspaceSwitchOk),
    Error(WireManagedWorkspacesError),
}

impl Default for WireWorkspaceSwitchResult {
    fn default() -> Self {
        Self::Ok(WireWorkspaceSwitchOk::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuotaResetCard {
    pub id: String,
    pub card_name: String,
    pub status: String,
    pub expired_at: String,
    pub used_at: Option<String>,
}

pub const WIRE_QUOTA_RESET_CARD_STATUS_VALUES: &[&str] = &["available", "used", "expired"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuotaResetCardsOk {
    pub available_cards: Vec<WireQuotaResetCard>,
    pub history_cards: Vec<WireQuotaResetCard>,
    pub next_page_token: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireQuotaResetCardsResult {
    Ok(WireQuotaResetCardsOk),
    Error(WireManagedWorkspacesError),
}

impl Default for WireQuotaResetCardsResult {
    fn default() -> Self {
        Self::Ok(WireQuotaResetCardsOk::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuotaResetCardEligibilityOk {
    pub usable: bool,
    pub reason: String,
    pub is_legacy_plan: bool,
    pub reset_code_5h: bool,
    pub reset_code_7d: bool,
}

pub const WIRE_QUOTA_RESET_CARD_REASON_VALUES: &[&str] = &[
    "none",
    "not_paid_member",
    "no_quota_used",
    "card_expired",
    "card_used",
    "processing",
    "unspecified",
];

#[derive(Clone, Debug, PartialEq)]
pub enum WireQuotaResetCardEligibilityResult {
    Ok(WireQuotaResetCardEligibilityOk),
    Error(WireManagedWorkspacesError),
}

impl Default for WireQuotaResetCardEligibilityResult {
    fn default() -> Self {
        Self::Ok(WireQuotaResetCardEligibilityOk::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireQuotaResetCardUseOk {
    pub card: WireQuotaResetCard,
    pub quota_refreshed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireQuotaResetCardUseResult {
    Ok(WireQuotaResetCardUseOk),
    Error(WireManagedWorkspacesError),
}

impl Default for WireQuotaResetCardUseResult {
    fn default() -> Self {
        Self::Ok(WireQuotaResetCardUseOk::default())
    }
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireFileMeta {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub size: f64,
    pub created_at: String,
    pub expires_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Server frames and events
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePing {
    pub r#type: String,
}

impl WirePing {
    pub const TYPE: &'static str = "ping";
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionEvent {
    pub base: WireEventBase,
    pub change: String,
    pub session: WireSession,
}

pub const WIRE_SESSION_EVENT_CHANGE_VALUES: &[&str] = &["created", "updated", "archived", "restored", "deleted"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireWorkspaceEvent {
    pub base: WireEventBase,
    pub change: String,
    pub workspace: WireWorkspace,
}

pub const WIRE_WORKSPACE_EVENT_CHANGE_VALUES: &[&str] = &["created", "updated", "deleted"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireConfigEvent {
    pub base: WireEventBase,
    pub config: WireConfig,
    pub warnings: Option<Vec<WireConfigWarning>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireInvalidatedEvent {
    pub base: WireEventBase,
    pub kind: String,
}

pub const WIRE_INVALIDATED_EVENT_KIND_VALUES: &[&str] = &["models", "plugins"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCapabilityChangedEvent {
    pub base: WireEventBase,
    pub capability_id: String,
    pub install: WireCapabilityInstallProgress,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireHostChangedEvent {
    pub base: WireEventBase,
    pub hosts: Vec<WireHost>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireEventUnknown {
    pub r#type: String,
    pub event_created_at: Option<String>,
    pub session_id: Option<String>,
    pub payload: Option<std::collections::HashMap<String, Value>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireEvent {
    Session(WireSessionEvent),
    Workspace(WireWorkspaceEvent),
    Config(WireConfigEvent),
    Invalidated(WireInvalidatedEvent),
    CapabilityChanged(WireCapabilityChangedEvent),
    HostChanged(WireHostChangedEvent),
    Unknown(WireEventUnknown),
}

impl Default for WireEvent {
    fn default() -> Self {
        Self::Unknown(WireEventUnknown::default())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireServerFrame {
    Ping(WirePing),
    Event(WireEvent),
}

impl Default for WireServerFrame {
    fn default() -> Self {
        Self::Ping(WirePing::default())
    }
}

// ---------------------------------------------------------------------------
// Capabilities and plugins
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCapabilityInstallProgress {
    pub running: bool,
    pub step: Option<String>,
    pub percent: Option<f64>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub confirmationRequired: Option<String>,
}

pub const WIRE_CAPABILITY_CONFIRMATION_VALUES: &[&str] = &["stop-processes"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCapabilityStep {
    pub id: String,
    pub state: String,
    pub detail: Option<String>,
    pub optional: Option<bool>,
}

pub const WIRE_CAPABILITY_STEP_STATE_VALUES: &[&str] = &["ok", "missing", "failed"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireCapabilityStatus {
    pub id: String,
    pub pluginId: Option<String>,
    pub displayName: String,
    pub description: String,
    pub supported: bool,
    pub state: String,
    pub version: Option<String>,
    pub steps: Vec<WireCapabilityStep>,
    pub install: WireCapabilityInstallProgress,
}

pub const WIRE_CAPABILITY_STATE_VALUES: &[&str] = &["not_installed", "partial", "ready", "unsupported"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginGithubMetadata {
    pub owner: String,
    pub repo: String,
    pub r#ref: WirePluginGithubRef,
    pub installedSha: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginGithubRef {
    pub kind: String,
    pub value: String,
}

pub const WIRE_PLUGIN_GITHUB_REF_KIND_VALUES: &[&str] = &["branch", "tag", "sha"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginSummary {
    pub id: String,
    pub displayName: String,
    pub description: Option<String>,
    pub shortDescription: Option<String>,
    pub longDescription: Option<String>,
    pub version: Option<String>,
    pub enabled: bool,
    pub state: String,
    pub skillCount: f64,
    pub mcpServerCount: f64,
    pub enabledMcpServerCount: f64,
    pub hookCount: f64,
    pub commandCount: f64,
    pub hasErrors: bool,
    pub managed: Option<bool>,
    pub source: String,
    pub originalSource: Option<String>,
    pub origin: String,
    pub installedAt: String,
    pub catalogId: Option<String>,
    pub github: Option<WirePluginGithubMetadata>,
}

pub const WIRE_PLUGIN_STATE_VALUES: &[&str] = &["ok", "error"];
pub const WIRE_PLUGIN_SOURCE_VALUES: &[&str] = &["local-path", "zip-url", "github"];
pub const WIRE_PLUGIN_ORIGIN_VALUES: &[&str] = &["marketplace", "custom", "unknown"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginSkillInfo {
    pub name: String,
    pub displayName: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginMcpServerInfo {
    pub name: String,
    pub displayName: Option<String>,
    pub description: Option<String>,
    pub iconUrl: Option<String>,
    pub runtimeName: String,
    pub enabled: bool,
    pub transport: String,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub url: Option<String>,
    pub envKeys: Option<Vec<String>>,
    pub headerKeys: Option<Vec<String>>,
}

pub const WIRE_PLUGIN_MCP_TRANSPORT_VALUES: &[&str] = &["stdio", "http", "sse"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginCapabilities {
    pub skills: Vec<WirePluginSkillInfo>,
    pub mcpServers: Vec<WirePluginMcpServerInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginDiagnostic {
    pub severity: String,
    pub message: String,
}

pub const WIRE_PLUGIN_DIAGNOSTIC_SEVERITY_VALUES: &[&str] = &["error", "warn", "info"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginHook {
    pub event: String,
    pub matcher: Option<String>,
    pub command: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginAuthor {
    pub name: Option<String>,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginInfo {
    pub summary: WirePluginSummary,
    pub capabilities: WirePluginCapabilities,
    pub root: String,
    pub updatedAt: Option<String>,
    pub manifestKind: Option<String>,
    pub manifestPath: Option<String>,
    pub shadowedManifestPath: Option<String>,
    pub diagnostics: Vec<WirePluginDiagnostic>,
    pub hooks: Option<Vec<WirePluginHook>>,
    pub agents: Option<Vec<String>>,
    pub author: Option<WirePluginAuthor>,
    pub license: Option<String>,
    pub homepage: Option<String>,
}

pub const WIRE_PLUGIN_MANIFEST_KIND_VALUES: &[&str] = &["kimi-plugin-root", "kimi-plugin-dir"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginReloadError {
    pub id: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginReloadSummary {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub errors: Vec<WirePluginReloadError>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginUpdateStatus {
    pub id: String,
    pub source: String,
    pub current: Option<WirePluginGithubRef>,
    pub latest: WirePluginGithubRef,
    pub displayVersion: String,
    pub updateAvailable: bool,
    pub checkFailed: Option<bool>,
    pub errorMessage: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginMarketplaceInstalled {
    pub version: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginMarketplaceDistribution {
    pub category: Option<String>,
    pub region: Option<String>,
    pub defaultInstall: Option<bool>,
    pub weight: Option<f64>,
    pub userLevel: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginMarketplaceEntry {
    pub id: String,
    pub classification: Option<String>,
    pub tier: String,
    pub displayName: String,
    pub description: Option<String>,
    pub shortDescription: Option<String>,
    pub longDescription: Option<String>,
    pub cliDescription: Option<String>,
    pub homepage: Option<String>,
    pub keywords: Option<Vec<String>>,
    pub version: Option<String>,
    pub sha256sum: Option<String>,
    pub filename: Option<String>,
    pub source: String,
    pub capabilityId: Option<String>,
    pub installed: Option<WirePluginMarketplaceInstalled>,
    pub updateAvailable: Option<bool>,
    pub iconUrl: Option<String>,
    pub defaultLocale: Option<String>,
    pub locale: Option<std::collections::HashMap<String, Value>>,
    pub platforms: Option<Vec<String>>,
    pub distribution: Option<WirePluginMarketplaceDistribution>,
    pub billing: Option<String>,
}

pub const WIRE_PLUGIN_MARKETPLACE_CLASSIFICATION_VALUES: &[&str] = &["official", "third_party"];
pub const WIRE_PLUGIN_MARKETPLACE_TIER_VALUES: &[&str] = &["official", "curated", "third-party"];

// ---------------------------------------------------------------------------
// MCP auth
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireMcpAuthStatus {
    pub name: String,
    pub authStatus: String,
}

pub const WIRE_MCP_AUTH_STATUS_VALUES: &[&str] = &[
    "not-applicable",
    "bearer-token",
    "oauth-required",
    "oauth-authorized",
    "oauth-expired",
    "unavailable",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireGlobalMcpServerLocator {
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WirePluginMcpServerLocator {
    pub pluginId: String,
    pub serverName: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireMcpServerLocator {
    Global(WireGlobalMcpServerLocator),
    Plugin(WirePluginMcpServerLocator),
}

impl Default for WireMcpServerLocator {
    fn default() -> Self {
        Self::Global(WireGlobalMcpServerLocator::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireMcpAuthBeginAuthorizationRequired {
    pub flowId: String,
    pub authorizationUrl: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireMcpAuthBeginAlreadyAuthorized {
    pub status: String,
}

impl WireMcpAuthBeginAlreadyAuthorized {
    pub const STATUS: &'static str = "already-authorized";
}

#[derive(Clone, Debug, PartialEq)]
pub enum WireMcpAuthBeginResult {
    AuthorizationRequired(WireMcpAuthBeginAuthorizationRequired),
    AlreadyAuthorized(WireMcpAuthBeginAlreadyAuthorized),
}

impl Default for WireMcpAuthBeginResult {
    fn default() -> Self {
        Self::AuthorizationRequired(WireMcpAuthBeginAuthorizationRequired::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireSessionCancelResult {
    pub cancelled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn manifest_points_at_the_ts_source() {
        assert_eq!(TS_SOURCE, "packages/app-core/src/api/daemon/wire.ts");
        assert_eq!(TS_LINES, 1307);
        assert!(TS_FUNCTIONS.is_empty());
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "WireEnvelope" && *kind == "interface"));
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "WireMessageContent" && *kind == "type"));
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "WireEvent" && *kind == "type"));
    }

    #[core::prelude::v1::test]
    fn maps_optional_fields_to_none_by_default() {
        let session = WireSession::default();
        assert_eq!(session.pending_interaction, None);
        assert_eq!(session.git, None);
        assert_eq!(session.visibility, None);
        let config = WireConfig::default();
        assert_eq!(config.update_channel, None);
        assert_eq!(config.warnings, None);
        let provider = WireProvider::default();
        assert_eq!(provider.models, None);
        assert_eq!(provider.registry, None);
    }

    #[core::prelude::v1::test]
    fn distinguishes_absent_pull_request_from_null() {
        let mut status = WireGitStatusResult::default();
        assert_eq!(status.pullRequest, None);
        status.pullRequest = Some(None);
        assert_eq!(status.pullRequest, Some(None));
        status.pullRequest = Some(Some(WirePullRequest { number: 7.0, state: "open".into(), url: "u".into() }));
        assert_eq!(status.pullRequest.as_ref().unwrap().as_ref().unwrap().number, 7.0);
    }

    #[core::prelude::v1::test]
    fn payment_fields_keep_null_distinct_from_absent() {
        let mut update = WireUpdateProviderRequest::default();
        assert_eq!(update.default_model, None);
        update.default_model = Some(None);
        assert_eq!(update.default_model, Some(None));
        update.default_model = Some(Some("kimi-k2".into()));
        assert_eq!(update.default_model, Some(Some("kimi-k2".into())));
    }

    #[core::prelude::v1::test]
    fn embeds_extended_interfaces_instead_of_flattening() {
        let frame = WireAgentStateFrame::default();
        assert_eq!(frame.base, WireAgentFrameBase::default());
        assert_eq!(frame.state, WireAgentState::default());
        let info = WirePluginInfo::default();
        assert_eq!(info.summary, WirePluginSummary::default());
        assert_eq!(info.capabilities, WirePluginCapabilities::default());
        let host = WireHost::default();
        assert_eq!(host.definition, WireHostDefinition::default());
        assert_eq!(host.status, "");
        let detail = WireProviderDetail::default();
        assert_eq!(detail.provider, WireProvider::default());
        assert_eq!(detail.api_key, None);
    }

    #[core::prelude::v1::test]
    fn models_discriminated_unions_as_enums() {
        let content = WireMessageContent::Thinking { thinking: "t".into(), signature: None };
        assert!(matches!(content, WireMessageContent::Thinking { signature: None, .. }));
        assert_eq!(WireMessageContent::default(), WireMessageContent::Text { text: String::new() });

        let source = WireImageSource::SessionMedia { file_id: "f".into() };
        assert_eq!(source, WireImageSource::SessionMedia { file_id: "f".into() });

        let answer = WireQuestionAnswer::MultiWithOther { option_ids: vec!["a".into()], other_text: "x".into() };
        assert!(matches!(answer, WireQuestionAnswer::MultiWithOther { ref option_ids, .. } if option_ids.len() == 1));
        assert_eq!(WireQuestionAnswer::default(), WireQuestionAnswer::Skipped);

        let event = WireEvent::HostChanged(WireHostChangedEvent::default());
        assert!(matches!(event, WireEvent::HostChanged(_)));
        assert_eq!(WireEvent::default(), WireEvent::Unknown(WireEventUnknown::default()));
        assert_eq!(WireServerFrame::default(), WireServerFrame::Ping(WirePing::default()));
    }

    #[core::prelude::v1::test]
    fn literal_sets_match_the_ts_unions() {
        assert_eq!(WIRE_SESSION_STATUS_VALUES.len(), 5);
        assert_eq!(WIRE_WORKTREE_SETUP_STEP_KIND_VALUES.len(), 5);
        assert_eq!(WIRE_WORKTREE_UNAVAILABLE_REASON_VALUES.len(), 6);
        assert_eq!(WIRE_FS_KIND_VALUES, &["file", "directory", "symlink"]);
        assert_eq!(WIRE_PULL_REQUEST_STATUS_VALUES.len(), 4);
        assert_eq!(WIRE_FETCH_PROVIDER_MODELS_ERROR_KIND_VALUES.len(), 7);
        assert_eq!(WIRE_MCP_AUTH_STATUS_VALUES.len(), 6);
        assert_eq!(WIRE_CAPABILITY_STATE_VALUES.len(), 4);
        assert_eq!(WIRE_INTERACTION_OUTCOME_VALUES.len(), 5);
        assert_eq!(WIRE_SESSION_EVENT_CHANGE_VALUES.len(), 5);
        assert_eq!(WIRE_WORKSPACE_EVENT_CHANGE_VALUES.len(), 3);
        assert_eq!(WIRE_INVALIDATED_EVENT_KIND_VALUES, &["models", "plugins"]);
    }

    #[core::prelude::v1::test]
    fn enum_values_round_trip_their_literal_sets() {
        let statuses = [
            WireSessionStatus::Idle,
            WireSessionStatus::Running,
            WireSessionStatus::AwaitingApproval,
            WireSessionStatus::AwaitingQuestion,
            WireSessionStatus::Aborted,
        ];
        let rendered: Vec<&str> = statuses.iter().map(|status| status.as_str()).collect();
        assert_eq!(rendered, WIRE_SESSION_STATUS_VALUES);
        let kinds = [
            WireWorktreeSetupStepKind::Fetch,
            WireWorktreeSetupStepKind::Prune,
            WireWorktreeSetupStepKind::Create,
            WireWorktreeSetupStepKind::Changes,
            WireWorktreeSetupStepKind::Include,
        ];
        let rendered: Vec<&str> = kinds.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(rendered, WIRE_WORKTREE_SETUP_STEP_KIND_VALUES);
        let reasons = [
            WireWorktreeUnavailableReason::NotGitRepo,
            WireWorktreeUnavailableReason::RepoSubdirectory,
            WireWorktreeUnavailableReason::InvalidGitMetadata,
            WireWorktreeUnavailableReason::EmptyRepo,
            WireWorktreeUnavailableReason::GitUnavailable,
            WireWorktreeUnavailableReason::GitCheckFailed,
        ];
        let rendered: Vec<&str> = reasons.iter().map(|reason| reason.as_str()).collect();
        assert_eq!(rendered, WIRE_WORKTREE_UNAVAILABLE_REASON_VALUES);
        let pull_requests = [
            WirePullRequestStatus::Found,
            WirePullRequestStatus::None,
            WirePullRequestStatus::Unavailable,
            WirePullRequestStatus::Failed,
        ];
        let rendered: Vec<&str> = pull_requests.iter().map(|status| status.as_str()).collect();
        assert_eq!(rendered, WIRE_PULL_REQUEST_STATUS_VALUES);
        let fs_kinds = [WireFsKind::File, WireFsKind::Directory, WireFsKind::Symlink];
        let rendered: Vec<&str> = fs_kinds.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(rendered, WIRE_FS_KIND_VALUES);
    }
}
