//! Port of `packages/app-core/src/client/types.ts` (435 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use serde_json::Map;

use crate::packages::app_core::src::api::types::{ExternalSessionOwner, SessionPlan};
use crate::packages::app_core::src::conversation::types::{
    ConversationContinuation, ConversationRequestDebug,
};
use crate::packages::app_core::src::lib::session_worktree::SessionEnvironmentKind;

pub const TS_SOURCE: &str = "packages/app-core/src/client/types.ts";
pub const TS_LINES: usize = 435;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FileData", "interface"),
    ("FILE_PREVIEW_MAX_BYTES", "const"),
    ("FileItem", "interface"),
    ("Session", "interface"),
    ("Workspace", "interface"),
    ("WorkspaceView", "interface"),
    ("WorkspaceGroup", "interface"),
    ("PinnedEntry", "type"),
    ("WorkspaceScope", "type"),
    ("ToolStatus", "type"),
    ("McpAuthRequest", "interface"),
    ("McpAuthCard", "type"),
    ("ToolCall", "interface"),
    ("ToolMedia", "interface"),
    ("OpenMediaRequest", "interface"),
    ("AgentPhase", "type"),
    ("AgentMember", "interface"),
    ("DiffViewLine", "interface"),
    ("CommandIntentAction", "type"),
    ("CommandRiskLevel", "type"),
    ("CommandApprovalSummary", "interface"),
    ("ApprovalPolicyReasonKind", "type"),
    ("ApprovalPolicyReason", "interface"),
    ("ApprovalBlock", "type"),
    ("TurnCompactionError", "interface"),
    ("TurnRole", "type"),
    ("FilePreviewRequest", "interface"),
    ("CronTurnData", "interface"),
    ("TaskNotification", "interface"),
    ("TurnBlock", "type"),
    ("TurnAttachment", "interface"),
    ("ChatTurn", "interface"),
    ("TodoView", "interface"),
    ("TaskState", "type"),
    ("TaskItem", "interface"),
    ("ConversationStatus", "interface"),
    ("ActivationBadges", "interface"),
    ("QueuedPromptView", "interface"),
    ("UIQuestion", "interface"),
    ("ActivityState", "type"),
    ("ConnectionState", "type"),
    ("PermissionMode", "type"),
    ("TurnFileChange", "interface"),
];

/// `FILE_PREVIEW_MAX_BYTES = 10_485_760` (10 MiB).
pub const FILE_PREVIEW_MAX_BYTES: f64 = 10_485_760.0;

pub const FILE_ENCODING_VALUES: &[&str] = &["utf-8", "base64"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEncoding {
    Utf8,
    Base64,
}

impl FileEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            FileEncoding::Utf8 => "utf-8",
            FileEncoding::Base64 => "base64",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "utf-8" => Some(FileEncoding::Utf8),
            "base64" => Some(FileEncoding::Base64),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileData {
    pub path: String,
    pub content: String,
    pub encoding: String,
    pub mime: String,
    pub languageId: String,
    pub isBinary: bool,
    pub size: f64,
    pub lineCount: f64,
    pub truncated: bool,
}

impl FileData {
    pub fn encoding_kind(&self) -> Option<FileEncoding> {
        FileEncoding::from_str(&self.encoding)
    }

    pub fn line_count(&self) -> Option<f64> {
        (self.lineCount != 0.0).then_some(self.lineCount)
    }

    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    pub fn language_id(&self) -> Option<&str> {
        (!self.languageId.is_empty()).then_some(self.languageId.as_str())
    }
}

pub const FILE_ITEM_KIND_VALUES: &[&str] = &["file", "directory", "symlink"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileItemKind {
    File,
    Directory,
    Symlink,
}

impl FileItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FileItemKind::File => "file",
            FileItemKind::Directory => "directory",
            FileItemKind::Symlink => "symlink",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "file" => Some(FileItemKind::File),
            "directory" => Some(FileItemKind::Directory),
            "symlink" => Some(FileItemKind::Symlink),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileItem {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub matchPositions: Vec<f64>,
}

impl FileItem {
    pub fn kind_enum(&self) -> Option<FileItemKind> {
        FileItemKind::from_str(&self.kind)
    }

    pub fn kind_or(&self, fallback: FileItemKind) -> FileItemKind {
        self.kind_enum().unwrap_or(fallback)
    }

    pub fn match_positions(&self) -> Option<&[f64]> {
        (!self.matchPositions.is_empty()).then_some(self.matchPositions.as_slice())
    }
}

pub const PENDING_INTERACTION_VALUES: &[&str] = &["none", "approval", "question"];
pub const LAST_TURN_REASON_VALUES: &[&str] = &["completed", "cancelled", "failed"];
pub const PULL_REQUEST_STATE_VALUES: &[&str] = &["open", "closed", "merged"];

/// `pullRequest: { number, state, url } | null`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionPullRequest {
    pub number: f64,
    pub state: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub time: String,
    pub busy: bool,
    pub pendingInteraction: String,
    pub lastTurnReason: String,
    pub updatedAt: String,
    pub lastPrompt: String,
    pub workspaceId: String,
    pub workspaceName: String,
    pub hostId: String,
    pub pinned: bool,
    pub archived: bool,
    pub cwd: String,
    pub cwdLabel: String,
    /// `{ number, state, url } | null`: kept as JSON (consumers test `is_null`).
    pub pullRequest: Value,
    pub externalOwner: Option<ExternalSessionOwner>,
    /// `Exclude<SessionEnvironmentKind, 'local'> | undefined`.
    pub environment: Option<SessionEnvironmentKind>,
}

impl Session {
    pub fn pull_request_summary(&self) -> Option<SessionPullRequest> {
        let record = self.pullRequest.as_object()?;
        Some(SessionPullRequest {
            number: record.get("number").and_then(Value::as_f64).unwrap_or(0.0),
            state: record
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            url: record.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
        })
    }

    pub fn pending_interaction(&self) -> Option<&str> {
        (!self.pendingInteraction.is_empty()).then_some(self.pendingInteraction.as_str())
    }

    pub fn last_turn_reason(&self) -> Option<&str> {
        (!self.lastTurnReason.is_empty()).then_some(self.lastTurnReason.as_str())
    }

    pub fn updated_at(&self) -> Option<&str> {
        (!self.updatedAt.is_empty()).then_some(self.updatedAt.as_str())
    }

    pub fn last_prompt(&self) -> Option<&str> {
        (!self.lastPrompt.is_empty()).then_some(self.lastPrompt.as_str())
    }

    pub fn workspace_id(&self) -> Option<&str> {
        (!self.workspaceId.is_empty()).then_some(self.workspaceId.as_str())
    }

    pub fn workspace_name(&self) -> Option<&str> {
        (!self.workspaceName.is_empty()).then_some(self.workspaceName.as_str())
    }

    pub fn host_id(&self) -> Option<&str> {
        (!self.hostId.is_empty()).then_some(self.hostId.as_str())
    }

    pub fn cwd(&self) -> Option<&str> {
        (!self.cwd.is_empty()).then_some(self.cwd.as_str())
    }

    pub fn cwd_label(&self) -> Option<&str> {
        (!self.cwdLabel.is_empty()).then_some(self.cwdLabel.as_str())
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned
    }

    pub fn is_archived(&self) -> bool {
        self.archived
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub name: String,
    pub branch: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceView {
    pub id: String,
    pub name: String,
    pub root: String,
    pub hostId: String,
    pub shortPath: String,
    pub additionalDirs: Vec<String>,
    pub sessionCount: f64,
}

impl WorkspaceView {
    pub fn host_id(&self) -> Option<&str> {
        (!self.hostId.is_empty()).then_some(self.hostId.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceGroup {
    pub workspace: WorkspaceView,
    pub sessions: Vec<Session>,
    pub hasMore: bool,
    pub loadingMore: bool,
    pub initialCount: f64,
    pub pinnedCount: f64,
}

/// `PinnedEntry = { key, kind: 'workspace', group } | { key, kind: 'session', session }`.
#[derive(Clone, Debug, PartialEq)]
pub enum PinnedEntry {
    Workspace { key: String, group: WorkspaceGroup },
    Session { key: String, session: Session },
}

impl Default for PinnedEntry {
    fn default() -> Self {
        PinnedEntry::Workspace { key: String::new(), group: WorkspaceGroup::default() }
    }
}

impl PinnedEntry {
    pub fn key(&self) -> &str {
        match self {
            PinnedEntry::Workspace { key, .. } | PinnedEntry::Session { key, .. } => key,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            PinnedEntry::Workspace { .. } => "workspace",
            PinnedEntry::Session { .. } => "session",
        }
    }
}

pub type WorkspaceScope = String;
pub const WORKSPACE_SCOPE_VALUES: &[&str] = &["current", "all"];

pub type ToolStatus = String;
pub const TOOL_STATUS_VALUES: &[&str] = &["ok", "running", "error", "cancelled"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpAuthRequest {
    pub serverName: String,
    pub waitId: String,
    pub authorizationUrl: String,
    pub expiresAt: f64,
}

pub const MCP_AUTH_PHASE_VALUES: &[&str] = &[
    "approval",
    "preparing",
    "unavailable",
    "reconnecting",
    "connected",
    "failed",
    "cancelled",
    "expired",
    "reconnectFailed",
];

/// The `phase` field of the non-waiting `McpAuthCard` members. Named apart from
/// `mcp_auth_card::McpAuthPhase`, which is the runtime card state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypesMcpAuthPhase {
    Approval,
    Preparing,
    Unavailable,
    Reconnecting,
    Connected,
    Failed,
    Cancelled,
    Expired,
    ReconnectFailed,
}

impl TypesMcpAuthPhase {
    pub const ALL: [TypesMcpAuthPhase; 9] = [
        TypesMcpAuthPhase::Approval,
        TypesMcpAuthPhase::Preparing,
        TypesMcpAuthPhase::Unavailable,
        TypesMcpAuthPhase::Reconnecting,
        TypesMcpAuthPhase::Connected,
        TypesMcpAuthPhase::Failed,
        TypesMcpAuthPhase::Cancelled,
        TypesMcpAuthPhase::Expired,
        TypesMcpAuthPhase::ReconnectFailed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TypesMcpAuthPhase::Approval => "approval",
            TypesMcpAuthPhase::Preparing => "preparing",
            TypesMcpAuthPhase::Unavailable => "unavailable",
            TypesMcpAuthPhase::Reconnecting => "reconnecting",
            TypesMcpAuthPhase::Connected => "connected",
            TypesMcpAuthPhase::Failed => "failed",
            TypesMcpAuthPhase::Cancelled => "cancelled",
            TypesMcpAuthPhase::Expired => "expired",
            TypesMcpAuthPhase::ReconnectFailed => "reconnectFailed",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|phase| phase.as_str() == value)
    }
}

/// `McpAuthCard`: the waiting card carries the request, every other phase only
/// the server name.
#[derive(Clone, Debug, PartialEq)]
pub enum McpAuthCard {
    Waiting { serverName: String, request: McpAuthRequest },
    Phase { phase: TypesMcpAuthPhase, serverName: String },
}

impl McpAuthCard {
    pub fn server_name(&self) -> &str {
        match self {
            McpAuthCard::Waiting { serverName, .. } | McpAuthCard::Phase { serverName, .. } => {
                serverName
            }
        }
    }

    pub fn request(&self) -> Option<&McpAuthRequest> {
        match self {
            McpAuthCard::Waiting { request, .. } => Some(request),
            McpAuthCard::Phase { .. } => None,
        }
    }

    pub fn phase(&self) -> Option<TypesMcpAuthPhase> {
        match self {
            McpAuthCard::Waiting { .. } => None,
            McpAuthCard::Phase { phase, .. } => Some(*phase),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCall {
    pub mcpAuth: Option<McpAuthCard>,
    pub id: String,
    pub name: String,
    pub arg: String,
    pub status: ToolStatus,
    pub agentId: String,
    pub startedAt: String,
    pub timing: String,
    pub output: Vec<String>,
    pub resultText: String,
    pub note: String,
    pub media: ToolMedia,
    pub defaultExpanded: bool,
    pub planPath: String,
    pub plan: Option<SessionPlan>,
}

impl ToolCall {
    pub fn agent_id(&self) -> Option<&str> {
        (!self.agentId.is_empty()).then_some(self.agentId.as_str())
    }

    pub fn started_at(&self) -> Option<&str> {
        (!self.startedAt.is_empty()).then_some(self.startedAt.as_str())
    }

    pub fn timing(&self) -> Option<&str> {
        (!self.timing.is_empty()).then_some(self.timing.as_str())
    }

    pub fn output_lines(&self) -> Option<&[String]> {
        (!self.output.is_empty()).then_some(self.output.as_slice())
    }

    pub fn result_text(&self) -> Option<&str> {
        (!self.resultText.is_empty()).then_some(self.resultText.as_str())
    }

    pub fn plan_path(&self) -> Option<&str> {
        (!self.planPath.is_empty()).then_some(self.planPath.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolMedia {
    pub kind: String,
    pub url: String,
    pub path: String,
    pub name: String,
    pub mimeType: String,
    pub bytes: f64,
    pub dimensions: String,
    pub fileId: String,
    pub sessionId: String,
}

pub const TOOL_MEDIA_KIND_VALUES: &[&str] = &["image", "video", "audio"];

impl ToolMedia {
    pub fn path(&self) -> Option<&str> {
        (!self.path.is_empty()).then_some(self.path.as_str())
    }

    pub fn name(&self) -> Option<&str> {
        (!self.name.is_empty()).then_some(self.name.as_str())
    }

    pub fn mime_type(&self) -> Option<&str> {
        (!self.mimeType.is_empty()).then_some(self.mimeType.as_str())
    }

    pub fn bytes(&self) -> Option<f64> {
        (self.bytes != 0.0).then_some(self.bytes)
    }

    pub fn dimensions(&self) -> Option<&str> {
        (!self.dimensions.is_empty()).then_some(self.dimensions.as_str())
    }

    pub fn file_id(&self) -> Option<&str> {
        (!self.fileId.is_empty()).then_some(self.fileId.as_str())
    }

    pub fn session_id(&self) -> Option<&str> {
        (!self.sessionId.is_empty()).then_some(self.sessionId.as_str())
    }

    pub fn is_kind(&self, kind: &str) -> bool {
        self.kind == kind
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenMediaRequest {
    pub media: ToolMedia,
    /// `HTMLImageElement | null` in the TS; the host element handle is opaque here.
    pub originImg: Value,
    pub images: Vec<ToolMedia>,
    pub imageIndex: f64,
}

pub type AgentPhase = String;
pub const AGENT_PHASE_VALUES: &[&str] = &[
    "queued",
    "working",
    "suspended",
    "completed",
    "failed",
    "cancelled",
];

pub const AGENT_MEMBER_STATUS_VALUES: &[&str] = &["running", "completed", "failed", "cancelled"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentMember {
    pub id: String,
    pub toolCallId: String,
    pub name: String,
    /// `AppTask['kind']`: the task kind is carried as JSON string.
    pub kind: Value,
    pub subagentType: String,
    pub model: String,
    pub thinkingEffort: String,
    pub phase: AgentPhase,
    pub status: String,
    pub prompt: String,
    pub outputLines: Vec<String>,
    pub outputLoading: bool,
    pub outputUnavailable: bool,
    pub text: String,
    pub suspendedReason: String,
    pub swarmIndex: f64,
}

impl AgentMember {
    pub fn kind_str(&self) -> &str {
        self.kind.as_str().unwrap_or("")
    }
}

pub const DIFF_VIEW_LINE_TYPE_VALUES: &[&str] = &["add", "del", "context", "hunk"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffViewLine {
    pub r#type: String,
    pub text: String,
    pub oldNo: f64,
    pub newNo: f64,
}

impl DiffViewLine {
    /// `oldNo` / `newNo` are optional in the TS: absent dims (`0`) otherwise.
    pub fn old_no(&self) -> Option<f64> {
        (self.oldNo != 0.0).then_some(self.oldNo)
    }

    pub fn new_no(&self) -> Option<f64> {
        (self.newNo != 0.0).then_some(self.newNo)
    }
}

pub type CommandIntentAction = String;
pub const COMMAND_INTENT_ACTION_VALUES: &[&str] = &[
    "fork_bomb",
    "disk_write",
    "system_power",
    "download_and_execute",
    "delete_recursive",
    "git_destructive",
    "git_push_force",
    "privilege_escalate",
    "dynamic",
    "unanalyzable",
    "change_permissions",
    "change_owner",
    "write_file",
    "delete",
    "move",
    "git_push",
    "git_commit",
    "install_packages",
    "download",
    "run_script",
    "copy",
    "build",
    "run_tests",
    "run_command",
];

pub type CommandRiskLevel = String;
pub const COMMAND_RISK_LEVEL_VALUES: &[&str] = &["high", "medium", "low"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandApprovalSummary {
    pub action: CommandIntentAction,
    pub target: String,
    pub commandCount: f64,
    pub risk: CommandRiskLevel,
    pub commandName: String,
    pub privileged: bool,
}

impl CommandApprovalSummary {
    pub fn target(&self) -> Option<&str> {
        (!self.target.is_empty()).then_some(self.target.as_str())
    }

    pub fn command_name(&self) -> Option<&str> {
        (!self.commandName.is_empty()).then_some(self.commandName.as_str())
    }

    /// `privileged?: boolean` is absent unless true.
    pub fn privileged(&self) -> Option<bool> {
        self.privileged.then_some(true)
    }

    pub fn risk_of(&self) -> CommandRiskLevel {
        command_intent_risk(&self.action)
    }
}

pub type ApprovalPolicyReasonKind = String;
pub const APPROVAL_POLICY_REASON_KIND_VALUES: &[&str] = &[
    "dangerous_command",
    "unanalyzable_command",
    "read_only_rejected",
    "sensitive_file",
    "git_control_path",
    "guardian",
    "user_rule",
    "fallback",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalPolicyReason {
    pub kind: ApprovalPolicyReasonKind,
    pub detail: String,
}

impl ApprovalPolicyReason {
    pub fn detail(&self) -> Option<&str> {
        (!self.detail.is_empty()).then_some(self.detail.as_str())
    }
}

pub const APPROVAL_BLOCK_KIND_VALUES: &[&str] = &[
    "diff",
    "shell",
    "file",
    "fileop",
    "url",
    "search",
    "invocation",
    "todo",
    "plan_review",
    "browser",
    "generic",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalTodoItem {
    pub title: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalPlanOption {
    pub label: String,
    pub description: String,
}

impl ApprovalPlanOption {
    pub fn description(&self) -> Option<&str> {
        (!self.description.is_empty()).then_some(self.description.as_str())
    }
}

/// Discriminated union keyed by `kind`; each variant keeps exactly the fields
/// its TS member declares.
#[derive(Clone, Debug, PartialEq)]
pub enum ApprovalBlock {
    Diff { path: String, diff: Vec<DiffViewLine> },
    Shell {
        command: String,
        cwd: String,
        danger: String,
        language: String,
        description: String,
        summary: Option<CommandApprovalSummary>,
        approvalReason: Option<ApprovalPolicyReason>,
    },
    File { path: String, content: String, language: String },
    FileOp { op: String, path: String, detail: String, tool: String },
    Url { method: String, url: String },
    Search { query: String, scope: String },
    Invocation { kind2: String, name: String, description: String },
    Todo { items: Vec<ApprovalTodoItem> },
    PlanReview { plan: String, path: String, options: Vec<ApprovalPlanOption> },
    Browser { input: Value },
    Generic { summary: String },
}

impl Default for ApprovalBlock {
    fn default() -> Self {
        ApprovalBlock::Generic { summary: String::new() }
    }
}

impl ApprovalBlock {
    pub fn kind(&self) -> &'static str {
        match self {
            ApprovalBlock::Diff { .. } => "diff",
            ApprovalBlock::Shell { .. } => "shell",
            ApprovalBlock::File { .. } => "file",
            ApprovalBlock::FileOp { .. } => "fileop",
            ApprovalBlock::Url { .. } => "url",
            ApprovalBlock::Search { .. } => "search",
            ApprovalBlock::Invocation { .. } => "invocation",
            ApprovalBlock::Todo { .. } => "todo",
            ApprovalBlock::PlanReview { .. } => "plan_review",
            ApprovalBlock::Browser { .. } => "browser",
            ApprovalBlock::Generic { .. } => "generic",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnCompactionError {
    pub code: String,
    pub message: String,
    pub statusCode: f64,
    pub requestId: String,
}

impl TurnCompactionError {
    pub fn status_code(&self) -> Option<f64> {
        (self.statusCode != 0.0).then_some(self.statusCode)
    }

    pub fn request_id(&self) -> Option<&str> {
        (!self.requestId.is_empty()).then_some(self.requestId.as_str())
    }
}

pub type TurnRole = String;
pub const TURN_ROLE_VALUES: &[&str] = &["user", "assistant", "compaction", "cron", "goal"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilePreviewRequest {
    pub path: String,
    pub line: f64,
    pub content: String,
    pub urlSuffix: String,
    pub assumed: bool,
}

impl FilePreviewRequest {
    pub fn line_number(&self) -> Option<f64> {
        (self.line != 0.0).then_some(self.line)
    }

    pub fn content_text(&self) -> Option<&str> {
        (!self.content.is_empty()).then_some(self.content.as_str())
    }

    pub fn url_suffix(&self) -> Option<&str> {
        (!self.urlSuffix.is_empty()).then_some(self.urlSuffix.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CronTurnData {
    pub jobId: String,
    pub cron: String,
    pub recurring: bool,
    pub coalescedCount: f64,
    pub stale: bool,
    pub missedCount: f64,
}

impl CronTurnData {
    pub fn job_id(&self) -> Option<&str> {
        (!self.jobId.is_empty()).then_some(self.jobId.as_str())
    }

    pub fn cron(&self) -> Option<&str> {
        (!self.cron.is_empty()).then_some(self.cron.as_str())
    }

    pub fn recurring(&self) -> Option<bool> {
        self.recurring.then_some(true)
    }

    pub fn coalesced_count(&self) -> Option<f64> {
        (self.coalescedCount != 0.0).then_some(self.coalescedCount)
    }

    pub fn stale(&self) -> Option<bool> {
        self.stale.then_some(true)
    }

    pub fn missed_count(&self) -> Option<f64> {
        (self.missedCount != 0.0).then_some(self.missedCount)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNotificationOutputFile {
    pub path: String,
    pub bytes: f64,
}

impl TaskNotificationOutputFile {
    pub fn bytes(&self) -> Option<f64> {
        (self.bytes != 0.0).then_some(self.bytes)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNotificationOutputPreview {
    pub text: String,
    pub bytes: f64,
    pub truncated: bool,
}

impl TaskNotificationOutputPreview {
    pub fn bytes(&self) -> Option<f64> {
        (self.bytes != 0.0).then_some(self.bytes)
    }
}

/// `answers: Record<string, string | true>`.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskNotificationAnswerValue {
    Text(String),
    True,
}

impl Default for TaskNotificationAnswerValue {
    fn default() -> Self {
        TaskNotificationAnswerValue::True
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNotificationQuestionAnswer {
    pub answers: std::collections::HashMap<String, TaskNotificationAnswerValue>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNotification {
    pub id: String,
    pub r#type: String,
    pub sourceKind: String,
    pub sourceId: String,
    pub agentId: String,
    pub title: String,
    pub severity: String,
    pub body: String,
    pub outputFile: Option<TaskNotificationOutputFile>,
    pub outputPreview: Option<TaskNotificationOutputPreview>,
    pub questionAnswer: Option<TaskNotificationQuestionAnswer>,
    pub raw: String,
    pub createdAt: String,
}

impl TaskNotification {
    pub fn agent_id(&self) -> Option<&str> {
        (!self.agentId.is_empty()).then_some(self.agentId.as_str())
    }

    pub fn created_at(&self) -> Option<&str> {
        (!self.createdAt.is_empty()).then_some(self.createdAt.as_str())
    }
}

pub const CONTEXT_CUE_KIND_VALUES: &[&str] =
    &["reminder", "skill", "hook", "trigger", "tool_schema", "command", "note"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextCue {
    pub id: String,
    pub kind: String,
    pub name: Option<String>,
    pub path: Option<String>,
    pub text: String,
    pub tools: Option<Vec<crate::packages::app_core::src::conversation::types::ModelContextTool>>,
}

impl ContextCue {
    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        object.insert("id".to_string(), Value::String(self.id.clone()));
        object.insert("kind".to_string(), Value::String(self.kind.clone()));
        if let Some(name) = &self.name {
            object.insert("name".to_string(), Value::String(name.clone()));
        }
        if let Some(path) = &self.path {
            object.insert("path".to_string(), Value::String(path.clone()));
        }
        object.insert("text".to_string(), Value::String(self.text.clone()));
        if let Some(tools) = &self.tools {
            let items: Vec<Value> = tools
                .iter()
                .map(|tool| {
                    let mut map = Map::new();
                    map.insert("name".to_string(), Value::String(tool.name.clone()));
                    map.insert(
                        "description".to_string(),
                        Value::String(tool.description.clone()),
                    );
                    let params: Map<String, Value> = tool
                        .parameters
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    map.insert("parameters".to_string(), Value::Object(params));
                    Value::Object(map)
                })
                .collect();
            object.insert("tools".to_string(), Value::Array(items));
        }
        Value::Object(object)
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        let tools = record.get("tools").and_then(Value::as_array).map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    let obj = entry.as_object()?;
                    let parameters = obj
                        .get("parameters")
                        .and_then(Value::as_object)
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                        .unwrap_or_default();
                    Some(crate::packages::app_core::src::conversation::types::ModelContextTool {
                        name: obj.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                        description: obj
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        parameters,
                    })
                })
                .collect()
        });
        Some(ContextCue {
            id: record.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            kind: record.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
            name: record.get("name").and_then(Value::as_str).map(str::to_string),
            path: record.get("path").and_then(Value::as_str).map(str::to_string),
            text: record.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            tools,
        })
    }
}

pub const TURN_BLOCK_KIND_VALUES: &[&str] =
    &["text", "thinking", "tool", "notification", "context"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnBlock {
    pub kind: String,
    pub text: String,
    pub r#final: bool,
    pub thinking: String,
    pub startedAt: String,
    pub durationMs: f64,
    pub tool: ToolCall,
    pub notification: TaskNotification,
    pub cue: ContextCue,
    pub streaming: bool,
    pub debug: Vec<Value>,
}

impl TurnBlock {
    pub fn is_text(&self) -> bool {
        self.kind == "text"
    }

    pub fn is_thinking(&self) -> bool {
        self.kind == "thinking"
    }

    pub fn is_tool(&self) -> bool {
        self.kind == "tool"
    }

    pub fn is_notification(&self) -> bool {
        self.kind == "notification"
    }

    pub fn is_context(&self) -> bool {
        self.kind == "context"
    }

    pub fn duration_ms(&self) -> Option<f64> {
        (self.durationMs != 0.0).then_some(self.durationMs)
    }

    pub fn is_final(&self) -> bool {
        self.r#final
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming
    }

    /// JSON projection of the block, matching the TS object shape.
    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        object.insert("kind".to_string(), Value::String(self.kind.clone()));
        match self.kind.as_str() {
            "text" => {
                object.insert("text".to_string(), Value::String(self.text.clone()));
                if self.r#final {
                    object.insert("final".to_string(), Value::Bool(true));
                }
            }
            "thinking" => {
                object.insert("thinking".to_string(), Value::String(self.thinking.clone()));
                if !self.startedAt.is_empty() {
                    object.insert("startedAt".to_string(), Value::String(self.startedAt.clone()));
                }
                if let Some(durationMs) = self.duration_ms() {
                    object.insert("durationMs".to_string(), json!(durationMs));
                }
            }
            "tool" => {
                let mut tool = Map::new();
                tool.insert("id".to_string(), Value::String(self.tool.id.clone()));
                tool.insert("name".to_string(), Value::String(self.tool.name.clone()));
                tool.insert("arg".to_string(), Value::String(self.tool.arg.clone()));
                tool.insert("status".to_string(), Value::String(self.tool.status.clone()));
                if !self.tool.agentId.is_empty() {
                    tool.insert("agentId".to_string(), Value::String(self.tool.agentId.clone()));
                }
                if !self.tool.startedAt.is_empty() {
                    tool.insert("startedAt".to_string(), Value::String(self.tool.startedAt.clone()));
                }
                if !self.tool.timing.is_empty() {
                    tool.insert("timing".to_string(), Value::String(self.tool.timing.clone()));
                }
                if !self.tool.output.is_empty() {
                    tool.insert("output".to_string(), json!(self.tool.output.clone()));
                }
                if !self.tool.resultText.is_empty() {
                    tool.insert("resultText".to_string(), Value::String(self.tool.resultText.clone()));
                }
                if self.tool.defaultExpanded {
                    tool.insert("defaultExpanded".to_string(), Value::Bool(true));
                }
                if !self.tool.planPath.is_empty() {
                    tool.insert("planPath".to_string(), Value::String(self.tool.planPath.clone()));
                }
                object.insert("tool".to_string(), Value::Object(tool));
            }
            "notification" => {
                let mut notification = Map::new();
                notification.insert("id".to_string(), Value::String(self.notification.id.clone()));
                notification.insert("type".to_string(), Value::String(self.notification.r#type.clone()));
                notification.insert(
                    "sourceKind".to_string(),
                    Value::String(self.notification.sourceKind.clone()),
                );
                notification.insert(
                    "sourceId".to_string(),
                    Value::String(self.notification.sourceId.clone()),
                );
                if !self.notification.agentId.is_empty() {
                    notification
                        .insert("agentId".to_string(), Value::String(self.notification.agentId.clone()));
                }
                notification.insert("title".to_string(), Value::String(self.notification.title.clone()));
                notification
                    .insert("severity".to_string(), Value::String(self.notification.severity.clone()));
                notification.insert("body".to_string(), Value::String(self.notification.body.clone()));
                notification.insert("raw".to_string(), Value::String(self.notification.raw.clone()));
                if !self.notification.createdAt.is_empty() {
                    notification.insert(
                        "createdAt".to_string(),
                        Value::String(self.notification.createdAt.clone()),
                    );
                }
                object.insert("notification".to_string(), Value::Object(notification));
            }
            "context" => {
                object.insert("cue".to_string(), self.cue.to_value());
            }
            _ => {}
        }
        if self.streaming {
            object.insert("streaming".to_string(), Value::Bool(true));
        }
        if !self.debug.is_empty() {
            object.insert("debug".to_string(), Value::Array(self.debug.clone()));
        }
        Value::Object(object)
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        let field = |key: &str| record.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let tool = record
            .get("tool")
            .and_then(Value::as_object)
            .map(|tool| ToolCall {
                id: tool.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                name: tool.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                arg: tool.get("arg").and_then(Value::as_str).unwrap_or("").to_string(),
                status: tool.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                agentId: tool.get("agentId").and_then(Value::as_str).unwrap_or("").to_string(),
                startedAt: tool.get("startedAt").and_then(Value::as_str).unwrap_or("").to_string(),
                timing: tool.get("timing").and_then(Value::as_str).unwrap_or("").to_string(),
                output: tool
                    .get("output")
                    .and_then(Value::as_array)
                    .map(|lines| {
                        lines.iter().filter_map(Value::as_str).map(str::to_string).collect()
                    })
                    .unwrap_or_default(),
                resultText: tool.get("resultText").and_then(Value::as_str).unwrap_or("").to_string(),
                defaultExpanded: tool.get("defaultExpanded").and_then(Value::as_bool).unwrap_or(false),
                planPath: tool.get("planPath").and_then(Value::as_str).unwrap_or("").to_string(),
                ..Default::default()
            })
            .unwrap_or_default();
        let notification = record
            .get("notification")
            .and_then(Value::as_object)
            .map(|notification| TaskNotification {
                id: notification.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                r#type: notification.get("type").and_then(Value::as_str).unwrap_or("").to_string(),
                sourceKind: notification
                    .get("sourceKind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                sourceId: notification
                    .get("sourceId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                agentId: notification
                    .get("agentId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                title: notification.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                severity: notification
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                body: notification.get("body").and_then(Value::as_str).unwrap_or("").to_string(),
                raw: notification.get("raw").and_then(Value::as_str).unwrap_or("").to_string(),
                createdAt: notification
                    .get("createdAt")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                ..Default::default()
            })
            .unwrap_or_default();
        let cue = record
            .get("cue")
            .and_then(ContextCue::from_value)
            .unwrap_or_default();
        Some(TurnBlock {
            kind: field("kind"),
            text: field("text"),
            r#final: record.get("final").and_then(Value::as_bool).unwrap_or(false),
            thinking: field("thinking"),
            startedAt: field("startedAt"),
            durationMs: record.get("durationMs").and_then(Value::as_f64).unwrap_or(0.0),
            tool,
            notification,
            cue,
            streaming: record.get("streaming").and_then(Value::as_bool).unwrap_or(false),
            debug: record
                .get("debug")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnAttachment {
    pub kind: String,
    pub url: String,
    pub fileId: String,
    pub sessionId: String,
    pub name: String,
    pub mediaType: String,
    pub size: Option<f64>,
    pub mediaOrdinal: Option<f64>,
}

pub const TURN_ATTACHMENT_KIND_VALUES: &[&str] = &["image", "video", "file"];

impl TurnAttachment {
    pub fn name_or_file_id(&self) -> &str {
        if self.name.is_empty() {
            &self.fileId
        } else {
            &self.name
        }
    }

    pub fn is_image(&self) -> bool {
        self.kind == "image"
    }

    pub fn is_video(&self) -> bool {
        self.kind == "video"
    }

    pub fn is_media(&self) -> bool {
        self.is_image() || self.is_video()
    }
}

pub const STEER_PHASE_VALUES: &[&str] = &["sending", "accepted", "injected"];
pub const DAEMON_TURN_STATE_VALUES: &[&str] =
    &["queued", "running", "completed", "failed", "cancelled"];
pub const COMPACTION_TRIGGER_VALUES: &[&str] = &["manual", "auto"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnCompaction {
    pub trigger: String,
    pub tokensBefore: f64,
    pub tokensAfter: f64,
    pub error: Option<TurnCompactionError>,
}

impl TurnCompaction {
    pub fn trigger(&self) -> Option<&str> {
        (!self.trigger.is_empty()).then_some(self.trigger.as_str())
    }

    pub fn tokens_before(&self) -> Option<f64> {
        (self.tokensBefore != 0.0).then_some(self.tokensBefore)
    }

    pub fn tokens_after(&self) -> Option<f64> {
        (self.tokensAfter != 0.0).then_some(self.tokensAfter)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatTurn {
    pub id: String,
    /// `readonly Readonly<Record<string, unknown>>[]`; consumers index it as JSON.
    pub clientMetadata: Vec<Value>,
    pub sessionId: String,
    pub role: TurnRole,
    pub no: f64,
    pub text: String,
    pub undoTurnId: String,
    pub sourceTurnId: String,
    pub sourceReplyId: String,
    pub steered: bool,
    pub steerPhase: String,
    pub promptIds: Vec<String>,
    pub thinking: String,
    pub tools: Vec<ToolCall>,
    /// The TS `TurnBlock[]`; kept as JSON because consumers assign and read
    /// blocks with `Value::get`.
    pub blocks: Vec<Value>,
    pub approval: Option<ApprovalBlock>,
    pub approvalId: String,
    pub daemonTurnId: f64,
    pub forkTurnIndex: f64,
    pub daemonTurnState: String,
    pub daemonTurnContinuation: Option<ConversationContinuation>,
    pub attachments: Vec<TurnAttachment>,
    pub inlineAttachments: Vec<TurnAttachment>,
    pub compaction: Option<TurnCompaction>,
    pub createdAt: String,
    pub endedAt: String,
    pub durationMs: f64,
    /// `{ name, path?, args? }` in the TS; kept as JSON because undo choices
    /// read it through `skill_activation_ref`.
    pub skillActivation: Value,
    pub skillActivations: Value,
    pub pluginCommand: Value,
    pub cron: Option<CronTurnData>,
    pub goalContinuation: bool,
    pub contextBefore: Vec<ContextCue>,
    pub contextAfter: Vec<ContextCue>,
}

impl ChatTurn {
    pub fn steer_phase(&self) -> Option<&str> {
        (!self.steerPhase.is_empty()).then_some(self.steerPhase.as_str())
    }

    pub fn daemon_turn_state(&self) -> Option<&str> {
        (!self.daemonTurnState.is_empty()).then_some(self.daemonTurnState.as_str())
    }

    pub fn duration_ms(&self) -> Option<f64> {
        (self.durationMs != 0.0).then_some(self.durationMs)
    }

    pub fn fork_turn_index(&self) -> Option<f64> {
        (self.forkTurnIndex != 0.0).then_some(self.forkTurnIndex)
    }

    pub fn created_at(&self) -> Option<&str> {
        (!self.createdAt.is_empty()).then_some(self.createdAt.as_str())
    }

    pub fn ended_at(&self) -> Option<&str> {
        (!self.endedAt.is_empty()).then_some(self.endedAt.as_str())
    }

    pub fn approval_id(&self) -> Option<&str> {
        (!self.approvalId.is_empty()).then_some(self.approvalId.as_str())
    }

    pub fn has_body(&self) -> bool {
        !self.text.trim().is_empty() || !self.thinking.trim().is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TodoView {
    pub title: String,
    pub status: String,
}

pub const TODO_STATUS_VALUES: &[&str] = &["pending", "in_progress", "done"];

pub type TaskState = String;
pub const TASK_STATE_VALUES: &[&str] = &["run", "done", "fail", "cancelled"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskItem {
    pub id: String,
    pub agentId: String,
    pub name: String,
    pub kind: String,
    pub state: TaskState,
    pub timing: String,
    pub durationMs: f64,
    pub meta: String,
    pub output: Vec<String>,
    pub runInBackground: bool,
    pub parentToolCallId: String,
    pub swarmIndex: f64,
    pub completedAt: String,
    pub createdAt: String,
    pub model: String,
    pub thinkingEffort: String,
}

impl TaskItem {
    pub fn agent_id(&self) -> Option<&str> {
        (!self.agentId.is_empty()).then_some(self.agentId.as_str())
    }

    pub fn duration_ms(&self) -> Option<f64> {
        (self.durationMs != 0.0).then_some(self.durationMs)
    }

    pub fn meta(&self) -> Option<&str> {
        (!self.meta.is_empty()).then_some(self.meta.as_str())
    }

    pub fn parent_tool_call_id(&self) -> Option<&str> {
        (!self.parentToolCallId.is_empty()).then_some(self.parentToolCallId.as_str())
    }

    pub fn is_background(&self) -> bool {
        self.runInBackground
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationStatus {
    pub model: String,
    pub modelId: String,
    pub ctxUsed: f64,
    pub ctxMax: f64,
    pub permission: String,
    pub branch: String,
    pub cwd: String,
    pub isGitRepo: bool,
}

impl ConversationStatus {
    pub fn permission(&self) -> Option<&str> {
        (!self.permission.is_empty()).then_some(self.permission.as_str())
    }

    pub fn context_ratio(&self) -> f64 {
        if self.ctxMax <= 0.0 {
            0.0
        } else {
            self.ctxUsed / self.ctxMax
        }
    }

    pub fn effective_permission(&self) -> &str {
        if self.permission.is_empty() {
            "manual"
        } else {
            self.permission.as_str()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalBadge {
    pub status: String,
    pub turnsUsed: f64,
    pub elapsedMs: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwarmBadge {
    pub done: f64,
    pub total: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivationBadges {
    pub plan: bool,
    pub goal: Option<GoalBadge>,
    pub swarm: Option<SwarmBadge>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueuedPromptView {
    pub id: String,
    /// `unknown`.
    pub snapshot: Value,
    pub text: String,
    pub attachmentCount: f64,
    pub attachments: Vec<TurnAttachment>,
    pub editText: String,
    pub kind: String,
    pub instruction: String,
}

pub const QUEUED_PROMPT_KIND_VALUES: &[&str] = &["prompt", "compact"];

impl QueuedPromptView {
    pub fn edit_text(&self) -> Option<&str> {
        (!self.editText.is_empty()).then_some(self.editText.as_str())
    }

    pub fn instruction(&self) -> Option<&str> {
        (!self.instruction.is_empty()).then_some(self.instruction.as_str())
    }

    pub fn is_compaction(&self) -> bool {
        self.kind == "compact"
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIQuestionOption {
    pub id: String,
    pub label: String,
    pub description: String,
}

impl UIQuestionOption {
    pub fn description(&self) -> Option<&str> {
        (!self.description.is_empty()).then_some(self.description.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIQuestionItem {
    pub id: String,
    pub question: String,
    pub header: String,
    pub body: String,
    pub options: Vec<UIQuestionOption>,
    pub multiSelect: bool,
    pub allowOther: bool,
    pub otherLabel: String,
    pub otherDescription: String,
}

impl UIQuestionItem {
    pub fn header(&self) -> Option<&str> {
        (!self.header.is_empty()).then_some(self.header.as_str())
    }

    pub fn body(&self) -> Option<&str> {
        (!self.body.is_empty()).then_some(self.body.as_str())
    }

    pub fn other_label(&self) -> Option<&str> {
        (!self.otherLabel.is_empty()).then_some(self.otherLabel.as_str())
    }

    pub fn other_description(&self) -> Option<&str> {
        (!self.otherDescription.is_empty()).then_some(self.otherDescription.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIQuestion {
    pub questionId: String,
    pub sessionId: String,
    pub toolCallId: String,
    pub questions: Vec<UIQuestionItem>,
}

pub type ActivityState = String;
pub const ACTIVITY_STATE_VALUES: &[&str] =
    &["idle", "running", "awaiting-approval", "awaiting-question"];

pub type ConnectionState = String;
pub const CONNECTION_STATE_VALUES: &[&str] = &["connecting", "connected", "disconnected"];

pub type PermissionMode = String;
pub const PERMISSION_MODE_VALUES: &[&str] = &["manual", "auto", "yolo", "unrestricted"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnFileChange {
    pub path: String,
    pub added: f64,
    pub removed: f64,
    pub binary: bool,
    pub oversize: bool,
    pub status: String,
    pub daemonTurnId: f64,
}

impl TurnFileChange {
    pub fn daemon_turn_id(&self) -> Option<f64> {
        (self.daemonTurnId != 0.0).then_some(self.daemonTurnId)
    }

    pub fn is_binary(&self) -> bool {
        self.binary
    }

    pub fn is_oversize(&self) -> bool {
        self.oversize
    }

    pub fn status(&self) -> Option<&str> {
        (!self.status.is_empty()).then_some(self.status.as_str())
    }
}

/// `commandIntentRisk`: the first matching tier wins. Risky actions are
/// `high`, side-effectful ones `medium`, everything else `low`.
pub fn command_intent_risk(action: &str) -> CommandRiskLevel {
    const HIGH: &[&str] = &[
        "fork_bomb",
        "disk_write",
        "system_power",
        "download_and_execute",
        "delete_recursive",
        "git_destructive",
        "git_push_force",
        "privilege_escalate",
    ];
    const MEDIUM: &[&str] = &[
        "change_permissions",
        "change_owner",
        "write_file",
        "delete",
        "move",
        "git_push",
        "git_commit",
        "install_packages",
        "download",
        "run_script",
    ];
    if HIGH.contains(&action) {
        "high".to_string()
    } else if MEDIUM.contains(&action) {
        "medium".to_string()
    } else {
        "low".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn manifest_matches_the_ts_source() {
        assert_eq!(TS_SOURCE, "packages/app-core/src/client/types.ts");
        assert_eq!(TS_LINES, 435);
        assert_eq!(TS_EXPORTS.len(), 43);
        for expected in [
            "FileData",
            "FILE_PREVIEW_MAX_BYTES",
            "FileItem",
            "Session",
            "Workspace",
            "WorkspaceView",
            "WorkspaceGroup",
            "PinnedEntry",
            "WorkspaceScope",
            "ToolStatus",
            "McpAuthRequest",
            "McpAuthCard",
            "ToolCall",
            "ToolMedia",
            "OpenMediaRequest",
            "AgentPhase",
            "AgentMember",
            "DiffViewLine",
            "CommandIntentAction",
            "CommandRiskLevel",
            "CommandApprovalSummary",
            "ApprovalPolicyReasonKind",
            "ApprovalPolicyReason",
            "ApprovalBlock",
            "TurnCompactionError",
            "TurnRole",
            "FilePreviewRequest",
            "CronTurnData",
            "TaskNotification",
            "TurnBlock",
            "TurnAttachment",
            "ChatTurn",
            "TodoView",
            "TaskState",
            "TaskItem",
            "ConversationStatus",
            "ActivationBadges",
            "QueuedPromptView",
            "UIQuestion",
            "ActivityState",
            "ConnectionState",
            "PermissionMode",
            "TurnFileChange",
        ] {
            assert!(
                TS_EXPORTS.iter().any(|(name, _)| *name == expected),
                "missing export {expected}"
            );
        }
    }

    #[core::prelude::v1::test]
    fn file_preview_cap_is_ten_mebibytes() {
        assert_eq!(FILE_PREVIEW_MAX_BYTES, 10.0 * 1024.0 * 1024.0);
        assert_eq!(FILE_PREVIEW_MAX_BYTES as u64, 10_485_760);
    }

    #[core::prelude::v1::test]
    fn value_sets_cover_every_union_member() {
        assert_eq!(WORKSPACE_SCOPE_VALUES, &["current", "all"]);
        assert_eq!(TOOL_STATUS_VALUES, &["ok", "running", "error", "cancelled"]);
        assert_eq!(AGENT_PHASE_VALUES.len(), 6);
        assert_eq!(TURN_ROLE_VALUES, &["user", "assistant", "compaction", "cron", "goal"]);
        assert_eq!(TASK_STATE_VALUES, &["run", "done", "fail", "cancelled"]);
        assert_eq!(CONNECTION_STATE_VALUES, &["connecting", "connected", "disconnected"]);
        assert_eq!(PERMISSION_MODE_VALUES, &["manual", "auto", "yolo", "unrestricted"]);
        assert_eq!(
            ACTIVITY_STATE_VALUES,
            &["idle", "running", "awaiting-approval", "awaiting-question"]
        );
        assert_eq!(COMMAND_INTENT_ACTION_VALUES.len(), 24);
        assert_eq!(COMMAND_RISK_LEVEL_VALUES, &["high", "medium", "low"]);
        assert_eq!(APPROVAL_POLICY_REASON_KIND_VALUES.len(), 8);
        assert_eq!(APPROVAL_BLOCK_KIND_VALUES.len(), 11);
        assert_eq!(TURN_BLOCK_KIND_VALUES, &["text", "thinking", "tool", "notification", "context"]);
        assert_eq!(TURN_ATTACHMENT_KIND_VALUES, &["image", "video", "file"]);
        assert_eq!(TOOL_MEDIA_KIND_VALUES, &["image", "video", "audio"]);
        assert_eq!(MCP_AUTH_PHASE_VALUES.len(), 9);
        assert_eq!(TypesMcpAuthPhase::ALL.len(), MCP_AUTH_PHASE_VALUES.len());
        for phase in TypesMcpAuthPhase::ALL {
            assert!(MCP_AUTH_PHASE_VALUES.contains(&phase.as_str()));
            assert_eq!(TypesMcpAuthPhase::from_str(phase.as_str()), Some(phase));
        }
        assert_eq!(STEER_PHASE_VALUES, &["sending", "accepted", "injected"]);
        assert_eq!(DAEMON_TURN_STATE_VALUES.len(), 5);
        assert_eq!(TODO_STATUS_VALUES, &["pending", "in_progress", "done"]);
        assert_eq!(QUEUED_PROMPT_KIND_VALUES, &["prompt", "compact"]);
        assert_eq!(FILE_ENCODING_VALUES, &["utf-8", "base64"]);
        assert_eq!(FILE_ITEM_KIND_VALUES, &["file", "directory", "symlink"]);
        assert_eq!(PENDING_INTERACTION_VALUES, &["none", "approval", "question"]);
        assert_eq!(LAST_TURN_REASON_VALUES, &["completed", "cancelled", "failed"]);
        assert_eq!(PULL_REQUEST_STATE_VALUES, &["open", "closed", "merged"]);
        assert_eq!(AGENT_MEMBER_STATUS_VALUES.len(), 4);
        assert_eq!(DIFF_VIEW_LINE_TYPE_VALUES, &["add", "del", "context", "hunk"]);
        assert_eq!(COMPACTION_TRIGGER_VALUES, &["manual", "auto"]);
    }

    #[core::prelude::v1::test]
    fn risk_tiers_follow_the_action_whitelist() {
        assert_eq!(command_intent_risk("fork_bomb"), "high");
        assert_eq!(command_intent_risk("git_push_force"), "high");
        assert_eq!(command_intent_risk("privilege_escalate"), "high");
        assert_eq!(command_intent_risk("write_file"), "medium");
        assert_eq!(command_intent_risk("git_commit"), "medium");
        assert_eq!(command_intent_risk("run_script"), "medium");
        assert_eq!(command_intent_risk("run_tests"), "low");
        assert_eq!(command_intent_risk("run_command"), "low");
        assert_eq!(command_intent_risk("copy"), "low");
        assert_eq!(command_intent_risk("unknown_action"), "low");
        for action in COMMAND_INTENT_ACTION_VALUES {
            let risk = command_intent_risk(action);
            assert!(COMMAND_RISK_LEVEL_VALUES.contains(&risk.as_str()));
        }
        let summary = CommandApprovalSummary {
            action: "delete_recursive".to_string(),
            risk: "high".to_string(),
            ..Default::default()
        };
        assert_eq!(summary.risk_of(), "high");
    }

    #[core::prelude::v1::test]
    fn mcp_auth_card_distinguishes_waiting_from_phases() {
        let waiting = McpAuthCard::Waiting {
            serverName: "srv".to_string(),
            request: McpAuthRequest {
                serverName: "srv".to_string(),
                waitId: "w1".to_string(),
                authorizationUrl: "https://auth.example.com/x".to_string(),
                expiresAt: 1_700_000_000_000.0,
            },
        };
        assert_eq!(waiting.server_name(), "srv");
        assert_eq!(waiting.request().unwrap().waitId, "w1");
        assert_eq!(waiting.phase(), None);

        let connected = McpAuthCard::Phase {
            phase: TypesMcpAuthPhase::Connected,
            serverName: "srv".to_string(),
        };
        assert_eq!(connected.phase(), Some(TypesMcpAuthPhase::Connected));
        assert_eq!(connected.request(), None);
        assert_eq!(connected.phase().unwrap().as_str(), "connected");
        assert_eq!(TypesMcpAuthPhase::from_str("bogus"), None);
    }

    #[core::prelude::v1::test]
    fn pinned_entry_discriminators() {
        let workspace = PinnedEntry::Workspace { key: "ws:1".to_string(), group: WorkspaceGroup::default() };
        assert_eq!(workspace.kind(), "workspace");
        assert_eq!(workspace.key(), "ws:1");
        let session = PinnedEntry::Session { key: "session:2".to_string(), session: Session::default() };
        assert_eq!(session.kind(), "session");
        assert_eq!(session.key(), "session:2");
        assert_eq!(PinnedEntry::default().kind(), "workspace");
    }

    #[core::prelude::v1::test]
    fn optional_numbers_are_absent_at_their_rust_default() {
        let mut line = DiffViewLine { r#type: "add".to_string(), text: "x".to_string(), ..Default::default() };
        assert_eq!(line.old_no(), None);
        assert_eq!(line.new_no(), None);
        line.oldNo = 4.0;
        line.newNo = 5.0;
        assert_eq!(line.old_no(), Some(4.0));
        assert_eq!(line.new_no(), Some(5.0));

        let mut attachment = TurnAttachment::default();
        assert_eq!(attachment.size, None);
        assert_eq!(attachment.mediaOrdinal, None);
        attachment.size = Some(42.0);
        attachment.mediaOrdinal = Some(2.0);
        assert_eq!(attachment.size, Some(42.0));
        assert_eq!(attachment.mediaOrdinal, Some(2.0));

        let mut change = TurnFileChange::default();
        assert_eq!(change.daemon_turn_id(), None);
        change.daemonTurnId = 7.0;
        assert_eq!(change.daemon_turn_id(), Some(7.0));

        let mut turn = ChatTurn::default();
        assert_eq!(turn.steer_phase(), None);
        assert_eq!(turn.daemon_turn_state(), None);
        assert_eq!(turn.duration_ms(), None);
        assert_eq!(turn.fork_turn_index(), None);
        turn.steerPhase = "injected".to_string();
        turn.daemonTurnState = "completed".to_string();
        turn.durationMs = 12.5;
        turn.forkTurnIndex = 3.0;
        assert_eq!(turn.steer_phase(), Some("injected"));
        assert_eq!(turn.daemon_turn_state(), Some("completed"));
        assert_eq!(turn.duration_ms(), Some(12.5));
        assert_eq!(turn.fork_turn_index(), Some(3.0));

        let mut request = FilePreviewRequest::default();
        assert_eq!(request.line_number(), None);
        assert_eq!(request.content_text(), None);
        assert_eq!(request.url_suffix(), None);
        request.line = 3.0;
        request.content = "hello".to_string();
        request.urlSuffix = "?x=1".to_string();
        assert_eq!(request.line_number(), Some(3.0));
        assert_eq!(request.content_text(), Some("hello"));
        assert_eq!(request.url_suffix(), Some("?x=1"));

        let mut error = TurnCompactionError::default();
        assert_eq!(error.status_code(), None);
        assert_eq!(error.request_id(), None);
        error.statusCode = 500.0;
        error.requestId = "req".to_string();
        assert_eq!(error.status_code(), Some(500.0));
        assert_eq!(error.request_id(), Some("req"));
    }

    #[core::prelude::v1::test]
    fn session_pull_request_projects_only_real_json() {
        let mut session = Session::default();
        assert_eq!(session.pullRequest, Value::Null);
        assert_eq!(session.pull_request_summary(), None);
        session.pullRequest = json!({ "number": 3, "state": "open", "url": "https://example.com/pr/3" });
        let summary = session.pull_request_summary().unwrap();
        assert_eq!(summary.number, 3.0);
        assert_eq!(summary.state, "open");
        assert_eq!(summary.url, "https://example.com/pr/3");
        session.pullRequest = json!([1]);
        assert_eq!(session.pull_request_summary(), None);
    }

    #[core::prelude::v1::test]
    fn approval_block_tags_every_variant() {
        let blocks = vec![
            ApprovalBlock::Diff { path: "a.rs".to_string(), diff: vec![] },
            ApprovalBlock::Shell {
                command: "rm -rf x".to_string(),
                cwd: String::new(),
                danger: "rm -rf".to_string(),
                language: String::new(),
                description: String::new(),
                summary: None,
                approvalReason: None,
            },
            ApprovalBlock::File { path: "a.rs".to_string(), content: "x".to_string(), language: "rust".to_string() },
            ApprovalBlock::FileOp { op: "write".to_string(), path: "a.rs".to_string(), detail: String::new(), tool: String::new() },
            ApprovalBlock::Url { method: "GET".to_string(), url: "https://example.com".to_string() },
            ApprovalBlock::Search { query: "q".to_string(), scope: String::new() },
            ApprovalBlock::Invocation { kind2: "tool".to_string(), name: "bash".to_string(), description: String::new() },
            ApprovalBlock::Todo { items: vec![ApprovalTodoItem { title: "t".to_string(), status: "pending".to_string() }] },
            ApprovalBlock::PlanReview { plan: "# plan".to_string(), path: String::new(), options: vec![] },
            ApprovalBlock::Browser { input: json!({ "url": "https://example.com" }) },
            ApprovalBlock::Generic { summary: "s".to_string() },
        ];
        let kinds: Vec<&str> = blocks.iter().map(ApprovalBlock::kind).collect();
        assert_eq!(kinds, APPROVAL_BLOCK_KIND_VALUES.to_vec());
        assert_eq!(ApprovalBlock::default().kind(), "generic");
    }

    #[core::prelude::v1::test]
    fn turn_block_keeps_its_json_shape_and_round_trips() {
        let text = TurnBlock {
            kind: "text".to_string(),
            text: "hello".to_string(),
            r#final: true,
            streaming: true,
            ..Default::default()
        };
        assert!(text.is_text());
        assert!(text.is_final());
        assert!(text.is_streaming());
        let value = text.to_value();
        assert_eq!(value["kind"], json!("text"));
        assert_eq!(value["text"], json!("hello"));
        assert_eq!(value["final"], json!(true));
        assert_eq!(value["streaming"], json!(true));
        let back = TurnBlock::from_value(&value).unwrap();
        assert_eq!(back, text);

        let thinking = TurnBlock {
            kind: "thinking".to_string(),
            thinking: "hmm".to_string(),
            startedAt: "2026-01-01T00:00:00Z".to_string(),
            durationMs: 120.0,
            ..Default::default()
        };
        assert!(thinking.is_thinking());
        assert_eq!(thinking.duration_ms(), Some(120.0));
        let value = thinking.to_value();
        assert_eq!(value["thinking"], json!("hmm"));
        assert_eq!(value["startedAt"], json!("2026-01-01T00:00:00Z"));
        assert_eq!(value["durationMs"], json!(120.0));
        assert_eq!(TurnBlock::from_value(&value).unwrap(), thinking);

        let tool = TurnBlock {
            kind: "tool".to_string(),
            tool: ToolCall { id: "1".to_string(), name: "bash".to_string(), ..Default::default() },
            ..Default::default()
        };
        assert!(tool.is_tool());
        assert_eq!(tool.to_value()["tool"]["id"], json!("1"));

        let notification = TurnBlock {
            kind: "notification".to_string(),
            notification: TaskNotification {
                id: "n1".to_string(),
                title: "done".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(notification.is_notification());
        let value = notification.to_value();
        assert_eq!(value["notification"]["id"], json!("n1"));
        assert_eq!(value["notification"]["title"], json!("done"));

        let cue_block = TurnBlock {
            kind: "context".to_string(),
            cue: ContextCue {
                id: "c1".to_string(),
                kind: "skill".to_string(),
                name: Some("review".to_string()),
                path: Some("skills/review.md".to_string()),
                text: "Review guidelines".to_string(),
                tools: None,
            },
            ..Default::default()
        };
        assert!(cue_block.is_context());
        let cue_value = cue_block.to_value();
        assert_eq!(cue_value["kind"], json!("context"));
        assert_eq!(cue_value["cue"]["id"], json!("c1"));
        assert_eq!(cue_value["cue"]["kind"], json!("skill"));
        assert_eq!(cue_value["cue"]["name"], json!("review"));
        assert_eq!(TurnBlock::from_value(&cue_value).unwrap(), cue_block);

        assert_eq!(TurnBlock::from_value(&json!("nope")), None);
        let mut block = TurnBlock::default();
        assert!(!block.is_text());
        block.kind = "unknown".to_string();
        assert_eq!(block.to_value(), json!({ "kind": "unknown" }));
    }

    #[core::prelude::v1::test]
    fn attachments_keep_the_consumer_contract() {
        let attachment = TurnAttachment {
            kind: "image".to_string(),
            url: "u".to_string(),
            fileId: "f".to_string(),
            name: String::new(),
            size: Some(42.0),
            ..Default::default()
        };
        assert!(attachment.is_image());
        assert!(attachment.is_media());
        assert_eq!(attachment.name_or_file_id(), "f");
        assert_eq!(attachment.size, Some(42.0));
        let video = TurnAttachment { kind: "video".to_string(), ..attachment.clone() };
        assert!(video.is_video());
        let file = TurnAttachment { kind: "file".to_string(), ..attachment };
        assert!(!file.is_media());
    }

    #[core::prelude::v1::test]
    fn default_turns_keep_json_choice_fields_null() {
        let turn = ChatTurn::default();
        assert!(turn.skillActivation.is_null());
        assert!(turn.skillActivations.is_null());
        assert!(turn.pluginCommand.is_null());
        assert_eq!(turn.approval, None);
        assert_eq!(turn.cron, None);
        assert_eq!(turn.compaction, None);
        assert_eq!(turn.daemonTurnContinuation, None);
        let mut tool = ToolCall::default();
        assert_eq!(tool.mcpAuth, None);
        assert_eq!(tool.plan, None);
        tool.mcpAuth = Some(McpAuthCard::Phase {
            phase: TypesMcpAuthPhase::Expired,
            serverName: "s".to_string(),
        });
        assert_eq!(tool.mcpAuth.as_ref().unwrap().phase(), Some(TypesMcpAuthPhase::Expired));
    }

    #[core::prelude::v1::test]
    fn status_derives_and_optional_getters() {
        let mut status = ConversationStatus::default();
        assert_eq!(status.context_ratio(), 0.0);
        assert_eq!(status.effective_permission(), "manual");
        status.ctxUsed = 25.0;
        status.ctxMax = 100.0;
        status.permission = "yolo".to_string();
        assert_eq!(status.context_ratio(), 0.25);
        assert_eq!(status.effective_permission(), "yolo");
        assert_eq!(status.permission(), Some("yolo"));

        let badges = ActivationBadges {
            plan: true,
            goal: Some(GoalBadge { status: "active".to_string(), turnsUsed: 2.0, elapsedMs: 1500.0 }),
            swarm: Some(SwarmBadge { done: 1.0, total: 3.0 }),
        };
        assert!(badges.plan);
        assert_eq!(badges.goal.unwrap().turnsUsed, 2.0);
        assert_eq!(badges.swarm.unwrap().total, 3.0);

        let mut media = ToolMedia::default();
        assert_eq!(media.bytes(), None);
        assert_eq!(media.path(), None);
        media.bytes = 10.0;
        media.path = "/tmp/a.png".to_string();
        media.mimeType = "image/png".to_string();
        assert_eq!(media.bytes(), Some(10.0));
        assert_eq!(media.path(), Some("/tmp/a.png"));
        assert_eq!(media.mime_type(), Some("image/png"));
        assert!(media.is_kind(""));
    }

    #[core::prelude::v1::test]
    fn file_data_encoding_and_optional_fields() {
        let mut file = FileData {
            path: "a.ts".to_string(),
            encoding: "utf-8".to_string(),
            ..Default::default()
        };
        assert_eq!(file.encoding_kind(), Some(FileEncoding::Utf8));
        assert_eq!(file.line_count(), None);
        assert_eq!(file.language_id(), None);
        file.encoding = "base64".to_string();
        file.lineCount = 12.0;
        file.languageId = "typescript".to_string();
        assert_eq!(file.encoding_kind(), Some(FileEncoding::Base64));
        assert_eq!(file.line_count(), Some(12.0));
        assert_eq!(file.language_id(), Some("typescript"));
        file.encoding = "latin1".to_string();
        assert_eq!(file.encoding_kind(), None);
        assert_eq!(FileEncoding::Base64.as_str(), "base64");
    }
}
