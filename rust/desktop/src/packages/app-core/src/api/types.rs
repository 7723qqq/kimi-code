//! Port of `packages/app-core/src/api/types.ts` (3080 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/api/types.ts";
pub const TS_LINES: usize = 3080;

pub const TS_FUNCTIONS: &[&str] = &["isBusinessMembershipRevokedCode"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AppUiPreferences", "interface"),
    ("AgentRef", "interface"),
    ("Page", "interface"),
    ("PageRequest", "interface"),
    ("AppNoticeDetail", "interface"),
    ("AppNoticeCopyLink", "interface"),
    ("AppNotice", "interface"),
    ("AppTurnError", "interface"),
    ("AppTurnRetry", "interface"),
    ("AppSessionUsage", "interface"),
    ("ExternalSessionOwner", "interface"),
    ("AppSession", "interface"),
    ("AppWorktreeBase", "interface"),
    ("AppWorktreeSetupRequest", "interface"),
    ("AppWorktreeSetupStep", "interface"),
    ("AppWorktreeSetupFailure", "interface"),
    ("AppWorktreeSetup", "interface"),
    ("AppSessionWorktree", "interface"),
    ("AppWorktreeHeldPrompt", "interface"),
    ("AppSkillRef", "interface"),
    ("AppWorktreeSessionRef", "interface"),
    ("AppWorktree", "interface"),
    ("AppWorktreeRisk", "interface"),
    ("AppGitBranch", "interface"),
    ("WorkspaceGitBranches", "interface"),
    ("WorktreeList", "interface"),
    ("WorktreeInspection", "interface"),
    ("RemoveWorktreeInput", "interface"),
    ("RemoveWorktreeResult", "interface"),
    ("WorktreeRemoveFailure", "interface"),
    ("WorktreeLookup", "interface"),
    ("SessionWorktreeRetryInput", "interface"),
    ("DeleteSessionInput", "interface"),
    ("DeleteSessionWorktreeOutcome", "interface"),
    ("DeleteSessionResult", "interface"),
    ("GitStatusEntry", "interface"),
    ("PullRequestResult", "interface"),
    ("GitStatusQuery", "interface"),
    ("GitBatchError", "interface"),
    ("GitStatusBatchResult", "interface"),
    ("PullRequestBatchResult", "interface"),
    ("ListSessionsInput", "interface"),
    ("SessionsPage", "interface"),
    ("SessionGroup", "interface"),
    ("SessionGroupsPage", "interface"),
    ("ListSessionGroupsInput", "interface"),
    ("SessionIdProjection", "interface"),
    ("ListSessionIdsInput", "interface"),
    ("SessionIdsPage", "interface"),
    ("BatchSessionResult", "interface"),
    ("BatchSessionResponse", "interface"),
    ("SessionImportHint", "interface"),
    ("AppImportableSession", "interface"),
    ("AppImportableSessionGroup", "interface"),
    ("AppImportableSessionsPage", "interface"),
    ("ListImportableSessionsOptions", "interface"),
    ("AppWorkspace", "interface"),
    ("AppWorktreeManaged", "interface"),
    ("AppWorktreeListing", "interface"),
    ("AppCreatedWorktree", "interface"),
    ("AppWorktreeRemovalCheck", "interface"),
    ("FsBrowseEntry", "interface"),
    ("FsBrowseResult", "interface"),
    ("AppSkillActivationOptions", "interface"),
    ("AppMessage", "interface"),
    ("PromptSubmission", "interface"),
    ("PromptSubmitResult", "interface"),
    ("AppQueuedInput", "interface"),
    ("PendingCompaction", "interface"),
    ("InteractionRespondResult", "interface"),
    ("ApprovalResponse", "interface"),
    ("AppApprovalRequest", "interface"),
    ("QuestionOption", "interface"),
    ("QuestionItem", "interface"),
    ("AppQuestionRequest", "interface"),
    ("QuestionResponse", "interface"),
    ("AppTask", "interface"),
    ("SessionTask", "interface"),
    ("AppSessionRatingOffer", "interface"),
    ("AppAgentState", "interface"),
    ("AppSessionProfileUpdate", "interface"),
    ("UpdateSessionInput", "interface"),
    ("AppAgentUsage", "interface"),
    ("AppTodoItem", "interface"),
    ("AppUpcomingGoal", "interface"),
    ("AppGoalJudge", "interface"),
    ("AppGoal", "interface"),
    ("SessionPlanReview", "interface"),
    ("SessionPlan", "interface"),
    ("TurnFileHistoryChange", "interface"),
    ("TurnFileHistoryContent", "interface"),
    ("FsEntry", "interface"),
    ("AgentTurnsQuery", "interface"),
    ("KimiEventHandlers", "interface"),
    ("KimiEventMeta", "interface"),
    ("TaskCommandResult", "interface"),
    ("KimiEventConnection", "interface"),
    ("AppModel", "interface"),
    ("AppProvider", "interface"),
    ("AppProviderRegistryRef", "interface"),
    ("AppProviderDetail", "interface"),
    ("ProviderRefreshResult", "interface"),
    ("AddProviderModelInput", "interface"),
    ("AddProviderInput", "interface"),
    ("DeleteProviderResult", "interface"),
    ("UpdateProviderInput", "interface"),
    ("UpdateProviderResult", "interface"),
    ("AppCatalogModel", "interface"),
    ("AppCatalogProvider", "interface"),
    ("ImportCatalogProviderInput", "interface"),
    ("ImportCatalogProviderResult", "interface"),
    ("ImportCustomRegistryInput", "interface"),
    ("ImportCustomRegistryResult", "interface"),
    ("AppConfigProvider", "interface"),
    ("AppHostDefinition", "interface"),
    ("AppHost", "interface"),
    ("AppHostTestResult", "interface"),
    ("AppSshConfigHost", "interface"),
    ("AppSshConfigHosts", "interface"),
    ("AppProviderCopyResult", "interface"),
    ("SecondaryModelEntryObject", "interface"),
    ("SecondaryModelConfigPatch", "interface"),
    ("AppExperimentalConfig", "interface"),
    ("AppConfig", "interface"),
    ("EditableTextFile", "interface"),
    ("AppSkill", "interface"),
    ("AppCapabilityStep", "interface"),
    ("AppCapabilityInstallProgress", "interface"),
    ("AppCapabilityInstallOptions", "interface"),
    ("AppCapabilityStatus", "interface"),
    ("AppPluginGithubMetadata", "interface"),
    ("AppPluginDiagnostic", "interface"),
    ("AppPluginSummary", "interface"),
    ("AppPluginSkillInfo", "interface"),
    ("AppPluginMcpServerInfo", "interface"),
    ("AppPluginCapabilities", "interface"),
    ("AppPluginHookSummary", "interface"),
    ("AppPluginAuthor", "interface"),
    ("AppPluginInfo", "interface"),
    ("AppPluginReloadSummary", "interface"),
    ("AppPluginUpdateStatus", "interface"),
    ("AppMcpAuthStatus", "interface"),
    ("AppPluginMarketplaceEntry", "interface"),
    ("AppSessionWarning", "interface"),
    ("MediaBlobOptions", "interface"),
    ("ReadRequestOptions", "interface"),
    ("SuggestFilesResult", "interface"),
    ("SuggestFilesOptions", "interface"),
    ("FeedbackAttachmentInput", "interface"),
    ("RemoteControlStatus", "interface"),
    ("ServerExperimentalBeta", "interface"),
    ("ServerExperimentalFeature", "interface"),
    ("ServerMeta", "interface"),
    ("KimiWebApi", "interface"),
    ("AppSpecData", "interface"),
    ("AppSpecRun", "interface"),
    ("AppSpecStatus", "interface"),
    ("AppTowerStatus", "interface"),
    ("AppHelloWorldRunState", "interface"),
    ("AppHelloWorldStatus", "interface"),
    ("AppOperationRecord", "interface"),
    ("AppPluginCommand", "interface"),
    ("AppImportCandidate", "interface"),
    ("AppImportCandidatesResult", "interface"),
    ("AppImportSessionsReport", "interface"),
    ("AppAddDirResult", "interface"),
    ("AppMcpManagedServer", "interface"),
    ("AppMcpServerTestResult", "interface"),
    ("AppMcpServerInspection", "interface"),
    ("AppCronTask", "interface"),
    ("AppSuperAgentStatus", "interface"),
    ("AppSuperAgentHealth", "interface"),
    ("AppSuperAgentTicket", "interface"),
    ("AppSuperAgentPolicy", "interface"),
    ("AppSuperAgentSource", "interface"),
    ("AppSuperAgentSpace", "interface"),
    ("AppSuperAgentSpaceView", "interface"),
    ("AppSuperAgentEvaluation", "interface"),
    ("AppSuperAgentAttentionEvent", "interface"),
    ("AppSuperAgentSnapshot", "interface"),
    ("SuperAgentSocketHandlers", "interface"),
    ("SuperAgentSocketConnection", "interface"),
    ("UrlMetadataResult", "interface"),
    ("AppOpenPlatformModel", "interface"),
    ("AppGoogleAIPlanLoginState", "interface"),
    ("QuotaEntry", "interface"),
    ("ManagedQuota", "interface"),
    ("BoosterWallet", "interface"),
    ("ManagedUserInfo", "interface"),
    ("SessionContextGroup", "interface"),
    ("SessionContextSummary", "interface"),
    ("SessionContextItemSummary", "interface"),
    ("SessionContextItemsResponse", "interface"),
    ("SessionContextItemPart", "interface"),
    ("SessionContextItemDetail", "interface"),
    ("AuthResult", "interface"),
    ("AppNoticeSeverity", "type"),
    ("AppNoticePosition", "type"),
    ("AppWarning", "type"),
    ("AppClientKind", "type"),
    ("AppVisibilityClientKind", "type"),
    ("AppWorktreeSetupStepKind", "type"),
    ("AppWorktreeSetupStepState", "type"),
    ("AppWorktreeSetupFailureKind", "type"),
    ("AppWorktreeSetupStatus", "type"),
    ("AppGitBranchRemoteSource", "type"),
    ("WorktreeUnavailableReason", "type"),
    ("WorktreeRemoveFailureReason", "type"),
    ("SessionWorktreeAction", "type"),
    ("DeleteSessionWorktreeOutcomeKind", "type"),
    ("SessionActivity", "type"),
    ("SessionsSort", "type"),
    ("PullRequestStatus", "type"),
    ("AppMessageRole", "type"),
    ("AppMessageContent", "type"),
    ("ImageSource", "type"),
    ("AppSkillAttachment", "type"),
    ("ThinkingLevel", "type"),
    ("ApprovalDecision", "type"),
    ("InteractionOutcome", "type"),
    ("QuestionAnswer", "type"),
    ("AppTaskStatus", "type"),
    ("AppSubagentPhase", "type"),
    ("AppSessionRatingSurvey", "type"),
    ("AppSessionRatingResponse", "type"),
    ("AppSessionRatingView", "type"),
    ("AppSessionRatingReport", "type"),
    ("AppGoalStatus", "type"),
    ("AppLocale", "type"),
    ("AppGoalQueueMoveDirection", "type"),
    ("SessionPlanReviewState", "type"),
    ("FsKind", "type"),
    ("AppEvent", "type"),
    ("ProviderModelProtocol", "type"),
    ("AppHostConnectFailure", "type"),
    ("SecondaryModelEntry", "type"),
    ("ExperimentalProfile", "type"),
    ("AppConfigPatch", "type"),
    ("AppCapabilityId", "type"),
    ("AppCapabilityReadiness", "type"),
    ("AppPluginSource", "type"),
    ("AppPluginOrigin", "type"),
    ("AppMcpAuthState", "type"),
    ("AppMcpServerLocator", "type"),
    ("AppMcpAuthBeginResult", "type"),
    ("AppPluginTier", "type"),
    ("CreateFeedbackInput", "type"),
    ("UpdateFeedbackInput", "type"),
    ("PromptPredictionCancelReason", "type"),
    ("AppSpecStage", "type"),
    ("AppHelloWorldStage", "type"),
    ("AppHelloWorldRunItemId", "type"),
    ("AppMcpServerUpdateInput", "type"),
    ("AppMcpServerCreateInput", "type"),
    ("OAuthRegion", "type"),
    ("OAuthLoginStartResult", "type"),
    ("ManagedQuotaResult", "type"),
    ("AppResourceConfigItem", "interface"),
    ("AppToolsConfig", "interface"),
    ("QuotaResetCard", "interface"),
    ("QuotaResetCardsQuery", "interface"),
    ("QuotaResetCardActionOptions", "interface"),
    ("QuotaResetCardsResult", "type"),
    ("QuotaResetCardEligibilityResult", "type"),
    ("QuotaResetCardUseResult", "type"),
    ("AppToolCatalogEntry", "interface"),
    ("ManagedUserInfoResult", "type"),
    ("ManagedWorkspaceTarget", "type"),
    ("ManagedWorkspace", "type"),
    ("ManagedWorkspacesResult", "type"),
    ("ManagedWorkspaceSwitchResult", "type"),
    ("SessionContextItemSegment", "type"),
    ("GOAL_OBJECTIVE_MAX_LENGTH", "const"),
    ("BUSINESS_WORKSPACE_DISABLED_ERROR_CODE", "const"),
    ("MANAGED_KIMI_CODE_PROVIDER_ID", "const"),
    ("isBusinessMembershipRevokedCode", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppUiPreferences {
    pub revision: f64,
    pub values: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentRef {
    pub agentId: String,
    pub role: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageRequest {
    pub beforeId: String,
    pub afterId: String,
    pub pageSize: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppNoticeDetail {
    pub label: String,
    pub value: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppNoticeCopyLink {
    pub label: String,
    pub copiedLabel: String,
    pub url: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppNotice {
    pub severity: AppNoticeSeverity,
    pub title: String,
    pub message: String,
    pub details: Vec<AppNoticeDetail>,
    pub copyLink: AppNoticeCopyLink,
    pub position: AppNoticePosition,
    pub persistent: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppTurnError {
    pub code: String,
    pub message: String,
    pub name: String,
    pub retryable: bool,
    pub statusCode: f64,
    pub requestId: String,
    pub providerErrorCode: String,
    pub endReason: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppTurnRetry {
    pub failedAttempt: f64,
    pub nextAttempt: f64,
    pub maxAttempts: f64,
    pub delayMs: f64,
    pub errorName: String,
    pub errorMessage: String,
    pub statusCode: f64,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSessionUsage {
    pub inputTokens: f64,
    pub outputTokens: f64,
    pub cacheReadTokens: f64,
    pub cacheCreationTokens: f64,
    pub totalCostUsd: f64,
    pub contextTokens: f64,
    pub contextLimit: f64,
    pub turnCount: f64,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ExternalSessionOwner {
    pub clientIdentity: String,
    pub clientDisplayName: String,
    pub pid: f64,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSession {
    pub id: String,
    pub title: String,
    pub createdAt: String,
    pub updatedAt: String,
    pub busy: bool,
    pub mainTurnActive: bool,
    pub pendingInteraction: String,
    pub lastTurnReason: String,
    pub archived: bool,
    pub archivedAt: String,
    pub lastPrompt: String,
    pub cwd: String,
    pub model: String,
    pub usage: AppSessionUsage,
    pub messageCount: f64,
    pub workspaceId: String,
    pub parentSessionId: String,
    pub pullRequest: Value,
    pub hostId: String,
    pub externalOwner: ExternalSessionOwner,
    pub worktree: AppSessionWorktree,
    pub clientKind: AppClientKind,
    pub visibility: Vec<AppVisibilityClientKind>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeBase {
    pub r#ref: String,
    pub remote: bool,
    pub commit: String,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeSetupRequest {
    pub sourceBranch: String,
    pub includeLocalChanges: bool,
    pub useRemote: bool,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeSetupStep {
    pub kind: AppWorktreeSetupStepKind,
    pub state: AppWorktreeSetupStepState,
    pub r#ref: String,
    pub command: String,
    pub output: String,
    pub timedOut: bool,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeSetupFailure {
    pub kind: AppWorktreeSetupFailureKind,
    pub remoteRef: String,
    pub conflictFiles: Vec<String>,
    pub timeoutSeconds: f64,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeSetup {
    pub status: AppWorktreeSetupStatus,
    pub purpose: String,
    pub request: AppWorktreeSetupRequest,
    pub steps: Vec<AppWorktreeSetupStep>,
    pub commandsRan: f64,
    pub startedAt: String,
    pub endedAt: String,
    pub stoppedStep: AppWorktreeSetupStepKind,
    pub failure: AppWorktreeSetupFailure,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSessionWorktree {
    pub path: String,
    pub branch: String,
    pub base: AppWorktreeBase,
    pub includedLocalChanges: bool,
    pub missing: bool,
    pub branchMissing: bool,
    pub setup: AppWorktreeSetup,
    pub heldPrompt: AppWorktreeHeldPrompt,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorktreeHeldPrompt {
    pub promptId: String,
    pub kind: String,
    pub createdAt: String,
    pub content: Vec<AppMessageContent>,
    pub skill: AppSkillRef,
    pub skills: Vec<AppSkillRef>,
    pub metadata: Value,
    pub failure: Value,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSkillRef {
    pub name: String,
    pub path: String,
    pub args: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktreeSessionRef {
    pub id: String,
    pub title: String,
    pub archived: bool,
    pub busy: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktree {
    pub path: String,
    pub name: String,
    pub repoRoot: String,
    pub workspaceId: String,
    pub workspaceName: String,
    pub branch: String,
    pub origin: String,
    pub sizeBytes: f64,
    pub sessions: Vec<AppWorktreeSessionRef>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktreeRisk {
    pub path: String,
    pub branch: String,
    pub uncommittedFiles: f64,
    pub unpushedCommits: f64,
    pub sessions: Vec<AppWorktreeSessionRef>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppGitBranch {
    pub name: String,
    pub committedAt: String,
    pub remoteRef: String,
    pub remote: String,
    pub remoteSource: AppGitBranchRemoteSource,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceGitBranches {
    pub isRepo: bool,
    pub headBranch: String,
    pub dirty: bool,
    pub remotes: Vec<String>,
    pub branches: Vec<AppGitBranch>,
    pub worktreeUnavailableReason: WorktreeUnavailableReason,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeList {
    pub items: Vec<AppWorktree>,
    pub totalSizeBytes: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeInspection {
    pub items: Vec<AppWorktreeRisk>,
    pub errors: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoveWorktreeInput {
    pub path: String,
    pub deleteBranch: bool,
    pub batchCount: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoveWorktreeResult {
    pub removed: Value,
    pub branchDeleted: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemoveFailure {
    pub reason: WorktreeRemoveFailureReason,
    pub output: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeLookup {
    pub repoRoot: String,
    pub branch: String,
    pub workspace: AppWorkspace,
    pub sessionCount: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionWorktreeRetryInput {
    pub includeLocalChanges: bool,
    pub useRemote: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeleteSessionInput {
    pub removeWorktree: bool,
    pub deleteBranch: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeleteSessionWorktreeOutcome {
    pub outcome: DeleteSessionWorktreeOutcomeKind,
    pub branchDeleted: bool,
    pub otherSessions: f64,
    pub reason: WorktreeRemoveFailureReason,
    pub output: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeleteSessionResult {
    pub deleted: Value,
    pub worktree: DeleteSessionWorktreeOutcome,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitStatusEntry {
    pub branch: String,
    pub ahead: f64,
    pub behind: f64,
    pub entries: Value,
    pub additions: f64,
    pub deletions: f64,
    pub pullRequest: Value,
    pub upstream: String,
    pub head: String,
    pub detached: bool,
    pub statsError: String,
    pub pullRequestStatus: PullRequestStatus,
    pub pullRequestError: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRequestResult {
    pub pullRequest: Value,
    pub status: PullRequestStatus,
    pub error: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitStatusQuery {
    pub root: String,
    pub paths: Vec<String>,
    pub includePullRequest: bool,
    pub includeUntracked: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitBatchError {
    pub code: f64,
    pub msg: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitStatusBatchResult {
    pub results: Value,
    pub errors: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullRequestBatchResult {
    pub results: Value,
    pub statuses: Value,
    pub errors: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSessionsInput {
    pub workspaceId: String,
    pub workspaceIds: Vec<String>,
    pub busy: bool,
    pub activities: Vec<SessionActivity>,
    pub updatedAfter: String,
    pub updatedBefore: String,
    pub archived: Value,
    pub hasPrompt: bool,
    pub query: String,
    pub localOnly: bool,
    pub sort: SessionsSort,
    pub include: Value,
    pub pageToken: String,
    pub page: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionsPage {
    pub nextPageToken: Value,
    pub total: f64,
    pub unavailableHosts: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroup {
    pub workspaceId: String,
    pub sessions: Vec<AppSession>,
    pub total: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroupsPage {
    pub groups: Vec<SessionGroup>,
    pub hasMore: bool,
    pub nextPageToken: Value,
    pub total: f64,
    pub unavailableHosts: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSessionGroupsInput {
    pub groupPageSize: f64,
    pub hasPrompt: bool,
    pub workspaceIds: Vec<String>,
    pub busy: bool,
    pub activities: Vec<SessionActivity>,
    pub archived: Value,
    pub sort: SessionsSort,
    pub include: Value,
    pub pageSize: f64,
    pub pageToken: String,
    pub page: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionIdProjection {
    pub id: String,
    pub archived: bool,
    pub host_id: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSessionIdsInput {
    pub workspaceIds: Vec<String>,
    pub busy: bool,
    pub activities: Vec<SessionActivity>,
    pub updatedAfter: String,
    pub updatedBefore: String,
    pub archived: Value,
    pub hasPrompt: bool,
    pub sort: SessionsSort,
    pub pageSize: f64,
    pub pageToken: String,
    pub page: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionIdsPage {
    pub items: Vec<SessionIdProjection>,
    pub hasMore: bool,
    pub nextPageToken: Value,
    pub total: f64,
    pub unavailableHosts: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchSessionResult {
    pub id: String,
    pub ok: bool,
    pub error: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchSessionResponse {
    pub results: Vec<BatchSessionResult>,
    pub succeeded: f64,
    pub failed: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionImportHint {
    pub clientKinds: Vec<AppClientKind>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportableSession {
    pub id: String,
    pub title: Option<String>,
    pub clientKind: Option<AppClientKind>,
    pub workspaceId: String,
    pub cwd: Option<String>,
    pub updatedAt: String,
    pub archived: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportableSessionGroup {
    pub key: String,
    pub cwd: Option<String>,
    pub workspaceId: String,
    pub total: f64,
    pub items: Vec<AppImportableSession>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportableSessionsPage {
    pub total: f64,
    pub groups: Vec<AppImportableSessionGroup>,
    pub nextCursor: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListImportableSessionsOptions {
    pub target: AppVisibilityClientKind,
    pub clientKinds: Option<Vec<AppClientKind>>,
    pub q: Option<String>,
    pub sessionId: Option<String>,
    pub limit: Option<f64>,
    pub cursor: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppWorkspace {
    pub id: String,
    pub root: String,
    pub hostId: String,
    pub name: String,
    pub kind: String,
    pub additionalDirs: Vec<String>,
    pub lastOpenedAt: String,
    pub sessionCount: f64,
    pub clientKind: AppClientKind,
    pub visibility: Vec<AppVisibilityClientKind>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktreeManaged {
    pub path: String,
    pub name: String,
    pub head: String,
    pub branch: String,
    pub missing: bool,
    pub managed: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktreeListing {
    pub repoRoot: String,
    pub currentCheckoutRoot: String,
    pub bare: bool,
    pub repoBranch: String,
    pub repoHead: String,
    pub worktrees: Vec<AppWorktreeManaged>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCreatedWorktree {
    pub worktree: AppWorktreeManaged,
    pub repoRoot: String,
    pub sourceRoot: String,
    pub cwd: String,
    pub cwdFallback: bool,
    pub copiedFiles: Vec<String>,
    pub sourceDirty: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWorktreeRemovalCheck {
    pub path: String,
    pub missing: bool,
    pub branch: String,
    pub uncommittedFiles: f64,
    pub uniqueCommits: f64,
    pub openSessionIds: Vec<String>,
    pub closedSessionCount: f64,
    pub hasSubmodules: bool,
    pub locked: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FsBrowseEntry {
    pub name: String,
    pub path: String,
    pub isDir: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FsBrowseResult {
    pub path: String,
    pub parent: Value,
    pub entries: Vec<FsBrowseEntry>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSkillActivationOptions {
    pub metadata: Value,
    pub skillPath: String,
    pub promptId: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMessage {
    pub id: String,
    pub sessionId: String,
    pub role: AppMessageRole,
    pub content: Vec<AppMessageContent>,
    pub createdAt: String,
    pub promptId: String,
    pub daemonTurnId: f64,
    pub daemonTurnState: String,
    pub userMessageId: String,
    pub parentMessageId: String,
    pub durationMs: f64,
    pub endedAt: String,
    pub metadata: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptSubmission {
    pub promptId: String,
    pub content: Vec<AppMessageContent>,
    pub metadata: Value,
    pub agentId: String,
    pub model: String,
    pub thinking: ThinkingLevel,
    pub permissionMode: String,
    pub planMode: bool,
    pub swarmMode: bool,
    pub goalObjective: String,
    pub goalCompletionCriterion: String,
    pub goalControl: String,
    pub skills: Vec<AppSkillRef>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptSubmitResult {
    pub promptId: String,
    pub userMessageId: String,
    pub origin: Value,
    pub status: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppQueuedInput {
    pub promptId: String,
    pub content: Vec<AppMessageContent>,
    pub skills: Option<Vec<AppSkillRef>>,
    pub clientMetadata: Option<Value>,
    pub createdAt: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingCompaction {
    pub promptId: String,
    pub instruction: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionRespondResult {
    pub outcome: InteractionOutcome,
    pub endedAt: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalResponse {
    pub decision: ApprovalDecision,
    pub scope: Value,
    pub feedback: String,
    pub selectedLabel: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppApprovalRequest {
    pub approvalId: String,
    pub sessionId: String,
    pub agentId: String,
    pub turnId: f64,
    pub toolCallId: String,
    pub toolName: String,
    pub action: String,
    pub display: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
    pub description: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionItem {
    pub id: String,
    pub question: String,
    pub header: String,
    pub body: String,
    pub options: Vec<QuestionOption>,
    pub multiSelect: bool,
    pub allowOther: bool,
    pub otherLabel: String,
    pub otherDescription: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppQuestionRequest {
    pub questionId: String,
    pub sessionId: String,
    pub agentId: String,
    pub turnId: f64,
    pub toolCallId: String,
    pub questions: Vec<QuestionItem>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionResponse {
    pub answers: Value,
    pub method: String,
    pub note: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppTask {
    pub id: String,
    pub agentId: String,
    pub sessionId: String,
    pub kind: String,
    pub description: String,
    pub status: AppTaskStatus,
    pub command: String,
    pub createdAt: String,
    pub startedAt: String,
    pub completedAt: String,
    pub outputLines: Vec<String>,
    pub text: String,
    pub subagentPhase: AppSubagentPhase,
    pub subagentType: String,
    pub model: String,
    pub thinkingEffort: String,
    pub parentToolCallId: String,
    pub suspendedReason: String,
    pub swarmIndex: f64,
    pub runInBackground: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionTask {
    pub taskId: String,
    pub kind: String,
    pub state: String,
    pub phase: String,
    pub detached: bool,
    pub description: String,
    pub agentId: String,
    pub parentToolCallId: String,
    pub swarmIndex: f64,
    pub command: String,
    pub startedAt: String,
    pub endedAt: String,
    pub resultSummary: String,
    pub stateReason: String,
    pub model: String,
    pub thinkingEffort: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSessionRatingOffer {
    pub appearanceId: String,
    pub survey: AppSessionRatingSurvey,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppAgentState {
    pub status: String,
    pub compacting: bool,
    pub compactingStartedAt: f64,
    pub pendingCompaction: Option<PendingCompaction>,
    pub model: String,
    pub thinking: String,
    pub permissionMode: String,
    pub planMode: bool,
    pub planModeAvailable: bool,
    pub specMode: bool,
    pub specGoal: Value,
    pub phase: String,
    pub round: f64,
    pub swarmMode: bool,
    pub swarmModeAvailable: bool,
    pub helloWorldMode: bool,
    pub towerMode: bool,
    pub towerModeAvailable: bool,
    pub goalModeAvailable: bool,
    pub profileRevision: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSessionProfileUpdate {
    pub session: AppSession,
    pub agent: AppAgentState,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateSessionInput {
    pub title: String,
    pub cwd: String,
    pub model: String,
    pub permissionMode: String,
    pub planMode: bool,
    pub specMode: bool,
    pub swarmMode: bool,
    pub helloWorldMode: Value,
    pub towerMode: bool,
    pub towerBase: String,
    pub goalObjective: String,
    pub goalCompletionCriterion: String,
    pub goalControl: String,
    pub thinking: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppAgentUsage {
    pub contextTokens: f64,
    pub contextLimit: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppTodoItem {
    pub title: String,
    pub status: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppUpcomingGoal {
    pub id: String,
    pub objective: String,
    pub completionCriterion: String,
    pub createdAt: String,
    pub updatedAt: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppGoalJudge {
    pub phase: String,
    pub mode: String,
    pub path: String,
    pub ok: bool,
    pub impossible: bool,
    pub reason: String,
    pub agentId: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppGoal {
    pub goalId: String,
    pub objective: String,
    pub completionCriterion: String,
    pub status: AppGoalStatus,
    pub turnsUsed: f64,
    pub tokensUsed: f64,
    pub wallClockMs: f64,
    pub terminalReason: String,
    pub budget: Value,
    pub tokenBudget: Value,
    pub remainingTokens: Value,
    pub turnBudget: Value,
    pub remainingTurns: Value,
    pub wallClockBudgetMs: Value,
    pub remainingWallClockMs: Value,
    pub overBudget: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionPlanReview {
    pub state: SessionPlanReviewState,
    pub selectedOption: String,
    pub feedback: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionPlan {
    pub toolCallId: String,
    pub plan: String,
    pub path: String,
    pub review: SessionPlanReview,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnFileHistoryChange {
    pub path: String,
    pub status: String,
    pub additions: f64,
    pub deletions: f64,
    pub binary: bool,
    pub oversize: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnFileHistoryContent {
    pub version: f64,
    pub content: String,
    pub binary: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FsEntry {
    pub path: String,
    pub name: String,
    pub kind: FsKind,
    pub size: f64,
    pub modifiedAt: String,
    pub etag: String,
    pub mime: String,
    pub languageId: String,
    pub isBinary: bool,
    pub isDirectory: bool,
    pub isSymlinkTo: String,
    pub gitStatus: String,
    pub childCount: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentTurnsQuery {
    pub beforeOrdinal: f64,
    pub pageSize: f64,
}
pub type KimiEventHandlers = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KimiEventMeta {
    pub sessionId: String,
    pub hostId: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskCommandResult {
    pub code: f64,
    pub msg: String,
}
pub type KimiEventConnection = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppModel {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub displayName: String,
    pub maxContextSize: f64,
    pub capabilities: Vec<String>,
    pub supportEfforts: Vec<String>,
    pub defaultEffort: String,
    pub upgrade: Value,
    pub migrationMarkdown: String,
    pub retirementAt: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppProvider {
    pub id: String,
    pub displayName: String,
    pub r#type: String,
    pub baseUrl: String,
    pub defaultModel: String,
    pub apiKeyEnv: String,
    pub customHeaders: Value,
    pub env: Value,
    pub hasApiKey: bool,
    pub status: String,
    pub models: Vec<String>,
    pub registry: AppProviderRegistryRef,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppProviderRegistryRef {
    pub id: String,
    pub url: String,
    pub excluded: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppProviderDetail {
    pub apiKey: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderRefreshResult {
    pub changed: Value,
    pub providerId: String,
    pub providerName: String,
    pub added: f64,
    pub removed: f64,
    pub unchanged: Vec<String>,
    pub failed: Vec<Value>,
    pub retiredDefault: Value,
    pub from: String,
    pub to: String,
    pub fromDisplayName: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddProviderModelInput {
    pub model: String,
    pub maxContextSize: f64,
    pub displayName: String,
    pub capabilities: Vec<String>,
    pub protocol: ProviderModelProtocol,
    pub baseUrl: String,
    pub maxInputSize: f64,
    pub maxOutputSize: f64,
    pub supportEfforts: Vec<String>,
    pub defaultEffort: String,
    pub offEffort: String,
    pub adaptiveThinking: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddProviderInput {
    pub id: String,
    pub displayName: String,
    pub r#type: String,
    pub apiKey: String,
    pub apiKeyEnv: String,
    pub customHeaders: Value,
    pub env: Value,
    pub baseUrl: String,
    pub defaultModel: String,
    pub models: Vec<AddProviderModelInput>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeleteProviderResult {
    pub deleted: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateProviderInput {
    pub displayName: String,
    pub r#type: String,
    pub apiKey: String,
    pub apiKeyEnv: String,
    pub customHeaders: Value,
    pub env: Value,
    pub baseUrl: String,
    pub defaultModel: Value,
    pub models: Vec<AddProviderModelInput>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateProviderResult {
    pub provider: AppProvider,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCatalogModel {
    pub id: String,
    pub name: String,
    pub maxContextSize: f64,
    pub capabilities: Vec<String>,
    pub reasoning: bool,
    pub maxOutputSize: f64,
    pub supportEfforts: Vec<String>,
    pub offEffort: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCatalogProvider {
    pub id: String,
    pub name: String,
    pub wireType: Value,
    pub baseUrl: Value,
    pub guessed: bool,
    pub needsBaseUrl: bool,
    pub rejected: bool,
    pub rejectReason: Value,
    pub envKey: Value,
    pub models: Vec<AppCatalogModel>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportCatalogProviderInput {
    pub catalogId: String,
    pub apiKey: String,
    pub baseUrl: String,
    pub id: String,
    pub displayName: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportCatalogProviderResult {
    pub provider: AppProvider,
    pub modelsImported: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportCustomRegistryInput {
    pub url: String,
    pub apiKey: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportCustomRegistryResult {
    pub providers: Vec<AppProvider>,
    pub modelsImported: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppConfigProvider {
    pub r#type: String,
    pub baseUrl: String,
    pub defaultModel: String,
    pub hasApiKey: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHostDefinition {
    pub host: String,
    pub identityFile: String,
    pub remoteBin: String,
    pub name: String,
    pub enabled: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHost {
    pub host: String,
    pub identityFile: String,
    pub remoteBin: String,
    pub name: String,
    pub enabled: Option<bool>,
    pub id: String,
    pub status: String,
    pub remoteVersion: String,
    pub connectError: String,
    pub connectFailure: AppHostConnectFailure,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHostTestResult {
    pub connected: bool,
    pub remoteVersion: String,
    pub connectError: String,
    pub connectFailure: AppHostConnectFailure,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSshConfigHost {
    pub alias: String,
    pub hostName: String,
    pub user: String,
    pub port: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSshConfigHosts {
    pub configPath: String,
    pub exists: bool,
    pub hosts: Vec<AppSshConfigHost>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppProviderCopyResult {
    pub providers: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SecondaryModelEntryObject {
    pub description: String,
    pub effort: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SecondaryModelConfigPatch {
    pub models: Value,
    pub followMain: Value,
    pub providers: Value,
    pub rule: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppExperimentalConfig {
    pub cli: Value,
    pub desktop: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppConfig {
    pub providers: Value,
    pub defaultProvider: String,
    pub defaultModel: String,
    pub secondaryModel: Value,
    pub autoReview: Value,
    pub tools: Value,
    pub models: Value,
    pub force: bool,
    pub followMain: bool,
    pub rule: String,
    pub thinking: Value,
    pub planMode: bool,
    pub yolo: bool,
    pub defaultPermissionMode: String,
    pub defaultPlanMode: bool,
    pub autoSessionTitle: bool,
    pub permission: Value,
    pub hooks: Vec<Value>,
    pub services: Value,
    pub mergeAllAvailableSkills: bool,
    pub extraSkillDirs: Vec<String>,
    pub loopControl: Value,
    pub background: Value,
    pub experimental: AppExperimentalConfig,
    pub promptOptimizer: Value,
    pub advisor: Value,
    pub edge: Value,
    pub draftReview: Value,
    pub completionGuard: Value,
    pub enabled: bool,
    pub mode: String,
    pub maxStopsWithoutProgress: f64,
    pub maxAttemptsPerItem: f64,
    pub stripPrematureText: bool,
    pub proactiveCheckpoints: bool,
    pub proactiveEditThreshold: f64,
    pub proactiveLineThreshold: f64,
    pub detectBlindWrite: bool,
    pub repeatActionThreshold: f64,
    pub rehydrateAfterCompaction: bool,
    pub injectHostVerifyResult: bool,
    pub auditLog: String,
    pub stateFile: String,
    pub checks: Value,
    pub github: Value,
    pub telemetry: bool,
    pub disableFeedbackSurvey: bool,
    pub updateChannel: String,
    pub raw: Value,
    pub warnings: Vec<Value>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditableTextFile {
    pub path: String,
    pub content: String,
    pub revision: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSkill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub source: String,
    pub workspaceDir: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCapabilityStep {
    pub id: String,
    pub state: String,
    pub detail: String,
    pub optional: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCapabilityInstallProgress {
    pub running: bool,
    pub step: String,
    pub percent: f64,
    pub error: String,
    pub note: String,
    pub confirmationRequired: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCapabilityInstallOptions {
    pub stopRunningProcesses: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCapabilityStatus {
    pub id: String,
    pub pluginId: String,
    pub displayName: String,
    pub description: String,
    pub supported: bool,
    pub state: AppCapabilityReadiness,
    pub version: String,
    pub steps: Vec<AppCapabilityStep>,
    pub install: AppCapabilityInstallProgress,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginGithubMetadata {
    pub owner: String,
    pub repo: String,
    pub r#ref: Value,
    pub installedSha: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginDiagnostic {
    pub severity: String,
    pub message: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginSummary {
    pub id: String,
    pub displayName: String,
    pub description: String,
    pub shortDescription: String,
    pub longDescription: String,
    pub version: String,
    pub enabled: bool,
    pub state: String,
    pub skillCount: f64,
    pub mcpServerCount: f64,
    pub enabledMcpServerCount: f64,
    pub hookCount: f64,
    pub commandCount: f64,
    pub hasErrors: bool,
    pub managed: bool,
    pub source: AppPluginSource,
    pub originalSource: String,
    pub origin: AppPluginOrigin,
    pub installedAt: String,
    pub catalogId: String,
    pub github: AppPluginGithubMetadata,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginSkillInfo {
    pub name: String,
    pub displayName: String,
    pub description: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginMcpServerInfo {
    pub name: String,
    pub displayName: String,
    pub description: String,
    pub iconUrl: String,
    pub runtimeName: String,
    pub enabled: bool,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub url: String,
    pub envKeys: Vec<String>,
    pub headerKeys: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginCapabilities {
    pub skills: Vec<AppPluginSkillInfo>,
    pub mcpServers: Vec<AppPluginMcpServerInfo>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginHookSummary {
    pub event: String,
    pub matcher: String,
    pub command: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginAuthor {
    pub name: String,
    pub email: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginInfo {
    pub id: String,
    pub displayName: String,
    pub description: String,
    pub shortDescription: String,
    pub longDescription: String,
    pub version: String,
    pub enabled: bool,
    pub state: String,
    pub skillCount: f64,
    pub mcpServerCount: f64,
    pub enabledMcpServerCount: f64,
    pub hookCount: f64,
    pub commandCount: f64,
    pub hasErrors: bool,
    pub managed: bool,
    pub source: AppPluginSource,
    pub originalSource: String,
    pub origin: AppPluginOrigin,
    pub installedAt: String,
    pub catalogId: String,
    pub github: AppPluginGithubMetadata,
    pub skills: Vec<AppPluginSkillInfo>,
    pub mcpServers: Vec<AppPluginMcpServerInfo>,
    pub root: String,
    pub updatedAt: String,
    pub manifestKind: String,
    pub manifestPath: String,
    pub shadowedManifestPath: String,
    pub diagnostics: Vec<AppPluginDiagnostic>,
    pub hooks: Vec<AppPluginHookSummary>,
    pub agents: Vec<String>,
    pub author: AppPluginAuthor,
    pub license: String,
    pub homepage: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginReloadSummary {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub errors: Vec<Value>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginUpdateStatus {
    pub id: String,
    pub source: AppPluginSource,
    pub current: Value,
    pub latest: Value,
    pub displayVersion: String,
    pub updateAvailable: bool,
    pub checkFailed: bool,
    pub errorMessage: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMcpAuthStatus {
    pub name: String,
    pub authStatus: AppMcpAuthState,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginMarketplaceEntry {
    pub id: String,
    pub tier: AppPluginTier,
    pub displayName: String,
    pub description: String,
    pub shortDescription: String,
    pub longDescription: String,
    pub cliDescription: String,
    pub homepage: String,
    pub keywords: Vec<String>,
    pub version: String,
    pub sha256sum: String,
    pub source: String,
    pub capabilityId: String,
    pub installed: Value,
    pub updateAvailable: bool,
    pub iconUrl: String,
    pub defaultLocale: String,
    pub locale: Value,
    pub platforms: Vec<String>,
    pub distribution: Value,
    pub category: String,
    pub region: String,
    pub defaultInstall: bool,
    pub weight: f64,
    pub userLevel: Value,
    pub billing: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSessionWarning {
    pub code: String,
    pub message: String,
    pub severity: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaBlobOptions {
    pub prefixBytes: f64,
    pub signal: Value,
    pub cache: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadRequestOptions {
    pub background: bool,
    pub signal: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuggestFilesResult {
    pub items: Value,
    pub path: String,
    pub name: String,
    pub kind: FsKind,
    pub score: f64,
    pub matchPositions: Vec<f64>,
    pub truncated: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuggestFilesOptions {
    pub signal: Value,
    pub onPreview: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackAttachmentInput {
    pub kind: String,
    pub file: Value,
    pub fileName: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteControlStatus {
    pub enabled: bool,
    pub state: String,
    pub url: String,
    pub device_id: String,
    pub device_name: String,
    pub error: String,
    pub conflict: Value,
    pub pid: f64,
    pub local_origin: String,
    pub started_at: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerExperimentalBeta {
    pub profile: ExperimentalProfile,
    pub enabled: bool,
    pub source: String,
    pub env: String,
    pub configValue: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerExperimentalFeature {
    pub id: String,
    pub title: String,
    pub description: String,
    pub stage: String,
    pub effectTiming: String,
    pub env: String,
    pub enabled: bool,
    pub active: bool,
    pub source: String,
    pub configValue: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerMeta {
    pub protocolVersion: String,
    pub serverVersion: String,
    pub serverId: String,
    pub startedAt: String,
    pub homeDir: String,
    pub capabilities: Value,
    pub openInApps: Vec<String>,
    pub dangerousBypassAuth: bool,
    pub experimentalFlags: Value,
    pub experimentalBeta: ServerExperimentalBeta,
    pub experimentalFeatures: Vec<ServerExperimentalFeature>,
    pub backend: String,
    pub webTitle: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KimiWebApi {
    pub sessionId: String,
    pub turnNumber: f64,
    pub options: ReadRequestOptions,
    pub path: String,
    pub phase: String,
    pub agentId: String,
    pub input: AgentTurnsQuery,
    pub query: Value,
    pub itemId: String,
    pub webLog: String,
    pub workspaceId: String,
    pub deleteBranch: bool,
    pub excludeSessionId: String,
    pub discard: Value,
    pub force: bool,
    pub content: String,
    pub revision: Value,
    pub flowId: String,
    pub status: String,
    pub resolvedAt: String,
    pub errorMessage: String,
    pub platformId: String,
    pub apiKey: String,
    pub modelId: String,
    pub thinking: bool,
    pub effort: String,
    pub ops: Vec<Value>,
    pub clientId: String,
    pub values: Value,
    pub objective: String,
    pub completionCriterion: String,
    pub goalId: String,
    pub direction: AppGoalQueueMoveDirection,
    pub goal: AppUpcomingGoal,
    pub stage: Value,
    pub item: AppHelloWorldRunItemId,
    pub opts: Value,
    pub name: String,
    pub cwd: String,
    pub server: AppMcpServerCreateInput,
    pub targets: Vec<AppMcpServerLocator>,
    pub state: String,
    pub action: String,
    pub attentionOnly: bool,
    pub limit: f64,
    pub id: String,
    pub body: Value,
    pub decision: String,
    pub projects: Vec<String>,
    pub context: String,
    pub enabled: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSpecData {
    pub id: String,
    pub dir: String,
    pub files: Value,
    pub progress: String,
    pub missing: Value,
    pub complete: bool,
    pub stage: AppSpecStage,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSpecRun {
    pub phase: String,
    pub round: f64,
    pub blockedReason: String,
    pub lastVerdict: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSpecStatus {
    pub active: bool,
    pub spec: Value,
    pub run: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppTowerStatus {
    pub status: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHelloWorldRunState {
    pub stage: AppHelloWorldStage,
    pub task: String,
    pub items: Vec<Value>,
    pub waivers: Vec<AppHelloWorldRunItemId>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppHelloWorldStatus {
    pub active: bool,
    pub run: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppOperationRecord {
    pub version: f64,
    pub id: String,
    pub parents: Vec<String>,
    pub beforeViewId: String,
    pub viewId: String,
    pub kind: String,
    pub targetId: String,
    pub at: String,
    pub description: String,
    pub nonce: String,
    pub origin: Value,
    pub sessionId: String,
    pub agentId: String,
    pub turnId: f64,
    pub toolCallId: String,
    pub toolName: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppPluginCommand {
    pub pluginId: String,
    pub name: String,
    pub description: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportCandidate {
    pub sessionId: String,
    pub source: String,
    pub sourceId: String,
    pub path: String,
    pub cwd: String,
    pub modifiedAt: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportCandidatesResult {
    pub candidates: Vec<AppImportCandidate>,
    pub alreadyImported: f64,
    pub missingFolder: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppImportSessionsReport {
    pub imported: Vec<String>,
    pub alreadyImported: f64,
    pub missingFolder: f64,
    pub inUse: f64,
    pub empty: f64,
    pub unsupported: f64,
    pub failed: Vec<Value>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppAddDirResult {
    pub projectRoot: String,
    pub configPath: String,
    pub additionalDirs: Vec<String>,
    pub persisted: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMcpManagedServer {
    pub name: String,
    pub config: Value,
    pub source: String,
    pub origin: String,
    pub mutable: bool,
    pub plugin: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMcpServerTestResult {
    pub success: bool,
    pub output: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMcpServerInspection {
    pub serverId: String,
    pub locator: AppMcpServerLocator,
    pub runtimeName: String,
    pub canonicalUrl: String,
    pub origin: String,
    pub config: Value,
    pub enabled: bool,
    pub editable: bool,
    pub authStatus: AppMcpAuthState,
    pub checkedAt: f64,
    pub error: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppCronTask {
    pub id: String,
    pub cron: String,
    pub humanSchedule: String,
    pub prompt: String,
    pub createdAt: f64,
    pub recurring: bool,
    pub lastFiredAt: f64,
    pub nextFireAt: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentStatus {
    pub workspace_id: String,
    pub started: bool,
    pub paused: bool,
    pub policy_version: String,
    pub accept_mode: String,
    pub setup: Value,
    pub ready: bool,
    pub problems: Vec<Value>,
    pub tickets: Value,
    pub open: f64,
    pub ended: f64,
    pub attention: f64,
    pub review: f64,
    pub working: f64,
    pub idle: f64,
    pub evaluations: f64,
    pub effects: f64,
    pub sources: f64,
    pub health: Value,
    pub last_event_seq: f64,
    pub updated_at: f64,
    pub last_error: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentHealth {
    pub ok: bool,
    pub entries: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentTicket {
    pub id: String,
    pub title: String,
    pub scope: String,
    pub stage: String,
    pub action: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub mandate: Value,
    pub assignment: Value,
    pub latest_report: Value,
    pub attention: Value,
    pub delivery_error: String,
    pub ended: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentPolicy {
    pub version: String,
    pub accept_mode: String,
    pub rules: Vec<Value>,
    pub sources: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentSource {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub failures: f64,
    pub last_polled_at: f64,
    pub last_error: String,
    pub cursor: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentSpace {
    pub id: String,
    pub name: String,
    pub goal: String,
    pub projects: Vec<String>,
    pub context: String,
    pub contextRevision: String,
    pub createdAt: f64,
    pub updatedAt: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentSpaceView {
    pub space: AppSuperAgentSpace,
    pub counts: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentEvaluation {
    pub id: String,
    pub thread_key: String,
    pub trigger_ids: Vec<String>,
    pub state: String,
    pub decision: Value,
    pub kind: String,
    pub reason: String,
    pub would_accept: bool,
    pub title: String,
    pub scope: String,
    pub rules: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentAttentionEvent {
    pub attention_id: String,
    pub ticket_id: String,
    pub title: String,
    pub question: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSuperAgentSnapshot {
    pub generated_at: f64,
    pub status: AppSuperAgentStatus,
    pub policy: Value,
    pub tickets: Value,
    pub id: String,
    pub title: String,
    pub stage: Value,
    pub action: String,
    pub worker_session_id: String,
    pub attention_id: String,
    pub attention_question: String,
    pub sources: Value,
    pub health: AppSuperAgentHealth,
}
pub type SuperAgentSocketHandlers = Value;
pub type SuperAgentSocketConnection = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UrlMetadataResult {
    pub url: String,
    pub title: Value,
    pub siteName: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppOpenPlatformModel {
    pub id: String,
    pub displayName: String,
    pub contextLength: f64,
    pub supportsReasoning: bool,
    pub supportsImageIn: bool,
    pub supportsVideoIn: bool,
    pub supportsToolUse: bool,
    pub supportsThinkingType: String,
    pub supportEfforts: Vec<String>,
    pub defaultEffort: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppGoogleAIPlanLoginState {
    pub status: String,
    pub authUrl: String,
    pub email: String,
    pub error: String,
    pub defaultModel: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotaEntry {
    pub usedRatio: f64,
    pub resetAt: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManagedQuota {
    pub usages: Value,
    pub limit5h: QuotaEntry,
    pub limit7d: QuotaEntry,
    pub monthTotal: QuotaEntry,
    pub monthCode: QuotaEntry,
    pub extraUsage: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoosterWallet {
    pub balanceCents: f64,
    pub totalCents: f64,
    pub monthlyChargeLimitEnabled: bool,
    pub monthlyChargeLimitCents: f64,
    pub monthlyUsedCents: f64,
    pub currency: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManagedUserInfo {
    pub userId: String,
    pub nickname: String,
    pub status: String,
    pub region: String,
    pub userLevel: f64,
    pub userLevelName: String,
    pub domain: f64,
    pub domainName: String,
    pub goodsVersion: f64,
    pub globalId: String,
    pub bio: String,
    pub avatar: String,
    pub username: String,
    pub email: String,
    pub phone: Value,
    pub createdTime: String,
    pub lastLoginTime: String,
    pub workspaceName: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextGroup {
    pub role: String,
    pub count: f64,
    pub tokens: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextSummary {
    pub session_id: String,
    pub agent_id: String,
    pub captured_at: f64,
    pub model: String,
    pub tokens: Value,
    pub used: f64,
    pub max: f64,
    pub groups: Vec<SessionContextGroup>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextItemSummary {
    pub id: String,
    pub role: String,
    pub segment: SessionContextItemSegment,
    pub name: String,
    pub sequence: f64,
    pub preview: String,
    pub tokens: f64,
    pub has_media: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextItemsResponse {
    pub summary: SessionContextSummary,
    pub tools: Vec<SessionContextItemSummary>,
    pub items: Vec<SessionContextItemSummary>,
    pub total: f64,
    pub has_more: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextItemPart {
    pub kind: String,
    pub text: String,
    pub name: String,
    pub tokens: f64,
    pub data: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionContextItemDetail {
    pub id: String,
    pub role: String,
    pub segment: SessionContextItemSegment,
    pub name: String,
    pub sequence: f64,
    pub tokens: f64,
    pub has_media: bool,
    pub parts: Vec<SessionContextItemPart>,
    pub raw: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthResult {
    pub modelsReady: bool,
    pub providersCount: f64,
    pub managedProvider: Value,
}
pub type AppNoticeSeverity = String;
pub const APP_NOTICE_SEVERITY_VALUES: &[&str] = &["info", "success", "warning", "error"];
pub type AppNoticePosition = String;
pub const APP_NOTICE_POSITION_VALUES: &[&str] = &["top-center", "top-right", "bottom-center", "bottom-right"];
pub type AppWarning = Value;
pub type AppClientKind = String;
pub const APP_CLIENT_KIND_VALUES: &[&str] = &["desktop", "desktop/rc", "cli", "cli/web", "cli/rc", "vscode", "acp"];
pub type AppVisibilityClientKind = String;
pub const APP_VISIBILITY_CLIENT_KIND_VALUES: &[&str] = &["desktop", "cli", "vscode", "acp"];
pub type AppWorktreeSetupStepKind = String;
pub const APP_WORKTREE_SETUP_STEP_KIND_VALUES: &[&str] = &["fetch", "prune", "create", "changes", "include"];
pub type AppWorktreeSetupStepState = String;
pub const APP_WORKTREE_SETUP_STEP_STATE_VALUES: &[&str] = &["pending", "running", "done", "failed", "stopped", "skipped"];
pub type AppWorktreeSetupFailureKind = Value;
pub type AppWorktreeSetupStatus = Value;
pub type AppGitBranchRemoteSource = String;
pub const APP_GIT_BRANCH_REMOTE_SOURCE_VALUES: &[&str] = &["upstream", "same_name"];
pub type WorktreeUnavailableReason = Value;
pub type WorktreeRemoveFailureReason = String;
pub const WORKTREE_REMOVE_FAILURE_REASON_VALUES: &[&str] = &["in_use", "session_busy", "unknown"];
pub type SessionWorktreeAction = Value;
pub type DeleteSessionWorktreeOutcomeKind = String;
pub const DELETE_SESSION_WORKTREE_OUTCOME_KIND_VALUES: &[&str] = &["removed", "kept_in_use", "missing", "failed"];
pub type SessionActivity = String;
pub const SESSION_ACTIVITY_VALUES: &[&str] = &["idle", "turn", "background"];
pub type SessionsSort = String;
pub const SESSIONS_SORT_VALUES: &[&str] = &["updated_at_desc", "updated_at_asc", "created_at_desc"];
pub type PullRequestStatus = String;
pub const PULL_REQUEST_STATUS_VALUES: &[&str] = &["found", "none", "unavailable", "failed"];
pub type AppMessageRole = String;
pub const APP_MESSAGE_ROLE_VALUES: &[&str] = &["user", "assistant", "tool", "system"];
pub type AppMessageContent = Value;
pub type ImageSource = Value;
pub type AppSkillAttachment = Value;
pub type ThinkingLevel = Value;
pub type ApprovalDecision = String;
pub const APPROVAL_DECISION_VALUES: &[&str] = &["approved", "rejected", "cancelled"];
pub type InteractionOutcome = Value;
pub type QuestionAnswer = Value;
pub type AppTaskStatus = String;
pub const APP_TASK_STATUS_VALUES: &[&str] = &["running", "completed", "failed", "cancelled"];
pub type AppSubagentPhase = String;
pub const APP_SUBAGENT_PHASE_VALUES: &[&str] = &["queued", "working", "suspended", "completed", "failed", "cancelled"];
pub type AppSessionRatingSurvey = String;
pub const APP_SESSION_RATING_SURVEY_VALUES: &[&str] = &["session", "long_context"];
pub type AppSessionRatingResponse = String;
pub const APP_SESSION_RATING_RESPONSE_VALUES: &[&str] = &["bad", "fine", "good"];
pub type AppSessionRatingView = Value;
pub type AppSessionRatingReport = Value;
pub type AppGoalStatus = String;
pub const APP_GOAL_STATUS_VALUES: &[&str] = &["active", "paused", "blocked", "complete"];
pub type AppLocale = String;
pub const APP_LOCALE_VALUES: &[&str] = &["en", "zh"];
pub type AppGoalQueueMoveDirection = String;
pub const APP_GOAL_QUEUE_MOVE_DIRECTION_VALUES: &[&str] = &["up", "down"];
pub type SessionPlanReviewState = String;
pub const SESSION_PLAN_REVIEW_STATE_VALUES: &[&str] = &["pending", "approved", "rejected", "cancelled"];
pub type FsKind = String;
pub const FS_KIND_VALUES: &[&str] = &["file", "directory", "symlink"];
pub type AppEvent = Value;
pub type ProviderModelProtocol = String;
pub const PROVIDER_MODEL_PROTOCOL_VALUES: &[&str] = &["anthropic", "openai", "openai_responses"];
pub type AppHostConnectFailure = Value;
pub type SecondaryModelEntry = Value;
pub type ExperimentalProfile = String;
pub const EXPERIMENTAL_PROFILE_VALUES: &[&str] = &["cli", "desktop"];
pub type AppConfigPatch = Value;
pub type AppCapabilityId = String;
pub const APP_CAPABILITY_ID_VALUES: &[&str] = &["kimi-cu", "kimi-webbridge"];
pub type AppCapabilityReadiness = String;
pub const APP_CAPABILITY_READINESS_VALUES: &[&str] = &["not_installed", "partial", "ready", "unsupported"];
pub type AppPluginSource = String;
pub const APP_PLUGIN_SOURCE_VALUES: &[&str] = &["local-path", "zip-url", "github"];
pub type AppPluginOrigin = String;
pub const APP_PLUGIN_ORIGIN_VALUES: &[&str] = &["marketplace", "custom", "unknown"];
pub type AppMcpAuthState = Value;
pub type AppMcpServerLocator = Value;
pub type AppMcpAuthBeginResult = Value;
pub type AppPluginTier = String;
pub const APP_PLUGIN_TIER_VALUES: &[&str] = &["official", "curated", "third-party"];
pub type CreateFeedbackInput = Value;
pub type UpdateFeedbackInput = Value;
pub type PromptPredictionCancelReason = Value;
pub type AppSpecStage = String;
pub const APP_SPEC_STAGE_VALUES: &[&str] = &["specify", "plan", "tasks", "implement"];
pub type AppHelloWorldStage = Value;
pub type AppHelloWorldRunItemId = Value;
pub type AppMcpServerUpdateInput = Value;
pub type AppMcpServerCreateInput = Value;
pub type OAuthRegion = String;
pub const O_AUTH_REGION_VALUES: &[&str] = &["mainland-cn", "global"];
pub type OAuthLoginStartResult = Value;
pub type ManagedQuotaResult = Value;
pub type ManagedUserInfoResult = Value;
pub type ManagedWorkspaceTarget = Value;
pub type ManagedWorkspace = Value;
pub type ManagedWorkspacesResult = Value;
pub type ManagedWorkspaceSwitchResult = Value;
pub type SessionContextItemSegment = String;
pub const SESSION_CONTEXT_ITEM_SEGMENT_VALUES: &[&str] = &["thinking", "reply", "tool_call"];
pub const GOAL_OBJECTIVE_MAX_LENGTH: i64 = 4000;
pub const BUSINESS_WORKSPACE_DISABLED_ERROR_CODE: &str = "business_workspace_disabled";
pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";

pub fn isBusinessMembershipRevokedCode(code: Option<&str>) -> bool {
    matches!(
        code,
        Some("REASON_BUSINESS_MEMBER_REMOVED") | Some("REASON_BUSINESS_MEMBER_DISABLED")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn is_business_membership_revoked_code_only_matches_revocation_reasons() {
        assert!(isBusinessMembershipRevokedCode(Some("REASON_BUSINESS_MEMBER_REMOVED")));
        assert!(isBusinessMembershipRevokedCode(Some("REASON_BUSINESS_MEMBER_DISABLED")));
        assert!(!isBusinessMembershipRevokedCode(Some("REASON_BUSINESS_MEMBER_ADDED")));
        assert!(!isBusinessMembershipRevokedCode(Some("")));
        assert!(!isBusinessMembershipRevokedCode(None));
    }

    #[core::prelude::v1::test]
    fn exported_constants_match_ts_source() {
        assert_eq!(GOAL_OBJECTIVE_MAX_LENGTH, 4000);
        assert_eq!(BUSINESS_WORKSPACE_DISABLED_ERROR_CODE, "business_workspace_disabled");
        assert_eq!(MANAGED_KIMI_CODE_PROVIDER_ID, "managed:kimi-code");
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppResourceConfigItem {
    pub id: String,
    pub content: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppToolsConfig {
    pub enabled: Option<Vec<String>>,
    pub disabled: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppToolCatalogEntry {
    pub name: String,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaResetCard {
    pub id: String,
    pub cardName: String,
    pub status: String,
    pub expiredAt: String,
    pub usedAt: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaResetCardsQuery {
    pub pageSize: Option<i64>,
    pub pageToken: Option<String>,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaResetCardActionOptions {
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaResetApiError {
    Error { message: String, status: Option<f64>, errorCode: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaResetCardsResult {
    Ok {
        availableCards: Vec<QuotaResetCard>,
        historyCards: Vec<QuotaResetCard>,
        nextPageToken: Option<String>,
    },
    Error { message: String, status: Option<f64>, errorCode: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaResetCardEligibilityResult {
    Ok {
        usable: bool,
        reason: String,
        isLegacyPlan: bool,
        resetCode5h: bool,
        resetCode7d: bool,
    },
    Error { message: String, status: Option<f64>, errorCode: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaResetCardUseResult {
    Ok { card: QuotaResetCard, quotaRefreshed: bool },
    Error { message: String, status: Option<f64>, errorCode: Option<String> },
}
