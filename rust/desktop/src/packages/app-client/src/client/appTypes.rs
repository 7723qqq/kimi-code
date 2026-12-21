//! Wire/UI data types shared across the client
//! (packages/app-core/src/api/types.ts, daemon/types.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub busy: bool,
    pub activity: String,
    pub last_prompt: String,
    pub cwd: String,
    pub workspace_root: String,
    pub workspace_id: String,
    pub host_id: String,
    pub updated_at: String,
    pub model: String,
    pub perm_mode: String,
    pub plan_mode: bool,
    pub thinking_enabled: bool,
    pub thinking_effort: String,
    pub swarm_mode: bool,
    pub tower_mode: bool,
    pub spec_mode: bool,
    pub hello_world_mode: bool,
    pub archived: bool,
    pub pr_number: i64,
    pub pr_title: String,
    pub pr_state: String,
    pub pr_url: String,
    pub git_branch: String,
    pub git_ahead: i64,
    pub git_behind: i64,
    pub git_additions: i64,
    pub git_deletions: i64,
    pub worktree: Option<Value>,
}

impl SessionRow {
    fn wt_setup_status(&self) -> &str {
        self.worktree
            .as_ref()
            .and_then(|w| w.get("setup"))
            .and_then(|s| s.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    pub fn wt_is_worktree(&self) -> bool {
        match &self.worktree {
            Some(w) => {
                w.get("path").and_then(Value::as_str).is_some()
                    && self.wt_setup_status() != "local"
            }
            None => false,
        }
    }

    pub fn wt_setting_up(&self) -> bool {
        self.wt_setup_status() == "running"
    }

    pub fn wt_invalid(&self) -> bool {
        self.worktree.is_some()
            && self.wt_setup_status() != "local"
            && self
                .worktree
                .as_ref()
                .and_then(|w| w.get("missing"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
    }

    fn wt_holds_prompts(&self) -> bool {
        let status = self.wt_setup_status();
        !status.is_empty() && status != "ready" && status != "local"
    }

    pub fn wt_blocks_send(&self) -> bool {
        self.wt_invalid() && !self.wt_holds_prompts()
    }

    pub fn wt_path(&self) -> String {
        self.worktree
            .as_ref()
            .and_then(|w| w.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn wt_tag_key(&self) -> Option<&'static str> {
        if self.wt_invalid() {
            Some("wt.row_invalid")
        } else if self.wt_setting_up() {
            Some("wt.row_setting_up")
        } else if self.wt_is_worktree() {
            Some("wt.row_worktree")
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Running,
    Done,
    Projects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPage {
    Launcher,
    Files,
    Terminal,
    Browser,
    Changes,
    SideChat,
    Context,
    Settings,
    File,
    TurnDiff,
    Compaction,
    AgentPanel,
}

impl PanelPage {
    pub fn title(self, locale: Locale) -> &'static str {
        match self {
            PanelPage::Launcher => t(locale, "panel.launcher"),
            PanelPage::Files => t(locale, "panel.files"),
            PanelPage::Terminal => t(locale, "panel.terminal"),
            PanelPage::Browser => t(locale, "panel.browser"),
            PanelPage::Changes => t(locale, "panel.changes"),
            PanelPage::SideChat => t(locale, "panel.sidechat"),
            PanelPage::Context => t(locale, "panel.context"),
            PanelPage::Settings => t(locale, "panel.settings"),
            PanelPage::File => t(locale, "panel.file"),
            PanelPage::TurnDiff => t(locale, "panel.turndiff"),
            PanelPage::Compaction => t(locale, "panel.compaction"),
            PanelPage::AgentPanel => t(locale, "panel.agent"),
        }
    }
    pub fn is_singleton(self) -> bool {
        matches!(
            self,
            PanelPage::Files
                | PanelPage::Changes
                | PanelPage::TurnDiff
                | PanelPage::Context
                | PanelPage::Settings
        )
    }
    fn is_limited_one(self) -> bool {
        matches!(self, PanelPage::Browser | PanelPage::Terminal)
    }
    pub fn policy_reuses_existing(self) -> bool {
        self.is_singleton() || self.is_limited_one()
    }
}








#[derive(Clone, Debug)]
pub enum PreviewKind {
    Markdown(String),
    Text(String),
    Binary,
    Image(u64),
    ImageFile(std::path::PathBuf),
    Json(String),
    Csv(String),
    Html(String),
    Pdf,
    Error(String),
}















#[derive(Clone, Debug)]
pub struct PendingQuestionOption {
    pub id: String,
    pub label: String,
    pub description: String,
}


#[derive(Clone, Debug)]
pub enum QuestionAnswerState {
    Single(String),
    Multi(Vec<String>),
    Other(String),
    MultiWithOther(Vec<String>, String),
}




pub const TASK_OUTPUT_STREAM_MAX_CHARS: usize = 256 * 1024;

pub fn trim_task_output(text: String) -> String {
    if text.chars().count() <= TASK_OUTPUT_STREAM_MAX_CHARS {
        return text;
    }
    let cut = text.chars().count() - TASK_OUTPUT_STREAM_MAX_CHARS;
    let cut_byte = text
        .char_indices()
        .nth(cut)
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    match text[cut_byte..].find('\n') {
        Some(i) => text[cut_byte + i + 1..].to_string(),
        None => text[cut_byte..].to_string(),
    }
}


















#[derive(Clone)]
pub enum OccupiedRetry {
    Prompt {
        id: String,
        prompt_id: String,
        text: String,
        attachments: Vec<UploadedFile>,
        skills: Vec<(String, String, String)>,
        swarm: bool,
        tower: bool,
    },
    Compact {
        id: String,
        instruction: String,
    },
    Undo {
        id: String,
        turn_id: String,
        opener_text: String,
        attachments: Vec<UploadedFile>,
    },
    ActivateSkill {
        id: String,
        name: String,
        path: String,
        args: Option<String>,
    },
}



pub enum BackendMsg {
    Ready(String),
    Sessions(Vec<SessionRow>),
    OpenApps(Vec<String>),
    Created(String),
    Turns(Vec<TurnLine>),
    WsFrame(Value),
    ReconcilePage(Value),
    Approval(Option<ApprovalInfo>),
    InteractionsReset(String),
    QuestionFailed,
    Queued(Vec<QueuedRow>),
    Models(Vec<ModelInfo>),
    Status(String),
    Failed(String),
    CompactQueuedFailed(String, String, u8, std::time::Instant, String),
    LocalQueueFlushSettled(String, String, bool, String),
    TerminalDirty,
    TerminalExited(String, String),
    TerminalActivity(Vec<TermActivityInfo>),
    OlderPage(Value, String),
    OlderFailed(String),
    Changes(Vec<ChangeRow>, String, Option<String>),
    ChangeDiff(String, String),
    Uploaded(UploadedFile),
    ShotFrameCaptured(Vec<u8>, u32, u32),
    ShotFrameFailed(String),
    UploadFailed(String),
    Undone(String, Vec<UploadedFile>),
    PromptSent(String, String),
    Agents(Vec<String>),
    AgentPage(String, Value),
    SettingsData(String, Value),
    SettingsActionResult(String, Value),
    SettingsFailed(String, String),
    Warnings(Vec<String>),
    Operations(Vec<OperationRow>),
    PredictionReady(Option<String>, String, String),
    FeedbackCreated(i64),
    ContextItemDetail(Value),
    SessionMcpList(Vec<SessionMcpRow>),
    SessionMcpDetail(Value),
    MetaInfo(Value),
    PluginCommands(Vec<(String, String, String)>),
    CronTasks(Vec<CronRow>),
    SpecData(Value),
    EnvData(Value),
    Children(Vec<ChildRow>),
    ImportCandidates(Vec<ImportCand>),
    Worktrees(String, Vec<WorktreeRow>, (String, String, String)),
    WorktreeRemovalCheck(Value),
    WorktreeMoved(String),
    TurnChanges(Vec<TurnChangeRow>, bool),
    TurnFiles(i64, Vec<TurnChangeRow>),
    RatingOffer(String, Option<Value>),
    RatingThanks(u64),
    RatingRespondDue(u64),
    RatingClosed(u64),
    HelloWorldData(Value),
    TowerData(Value),
    OptimizedPrompt(String),
    OptimizeFailed(String),
    ComposerSkills(Vec<(String, String)>),
    SuperEvals(Value),
    WorkspaceSkills(String, Vec<WsSkillRow>),
    SuperUnavailable,
    RemoteConflict(Value),
    SideSent,
    FetchedProviderModels(Vec<String>, u64),
    SuperSnapshot(Value),
    SuperAttention(Value),
    FsListData(String, Vec<FileEntry>, bool),
    FsPreviewData(String, String, String, String, bool, u64, bool),
    FsSearchHits(Vec<(String, String, String)>),
    FsGrepHits(Vec<(String, i64, String)>),
    GitStatusData(String, i64, i64, i64, i64, Vec<ChangeRow>),
    PullRequestData(String, String),
    TurnDiffData(String, String, String),
    FsBrowseData(Value),
    GitBranches(String, Value),
    WorktreeInspect(Value),
    PluginUpdates(Value),
    PluginInfo(Value),
    PluginMarketplace(Value),
    WorktreeBatchResult(Vec<(String, String)>, Value),
    FolderDropped(String),
    FilesPickedCount(usize),
    OpenBrowserUrl(String),
    UserInfoReady(Option<Value>, bool, Option<i64>, String),
    ManagedWorkspacesReady(Vec<ManagedWorkspaceRow>, Option<String>, bool),
    ManagedWorkspaceSwitched(String, Option<String>, Value),
    ManagedWorkspaceSwitchFailed(Option<String>, Option<String>, Option<i64>),
    ClientConfig(String, Value),
    UiPrefLoaded(UiPrefLoadOutcome),
    UiPrefPatchDone(Vec<Value>, Result<Value, (i64, String, Value)>),
    ConfigModels(Value),
    WorktreeLookup(String, Value),
    WorktreeActionDone,
    FsHomeData(Value),
    HostFileContent(String, String, String),
    HostFileSaved(String, String),
    FsFailed(String),
    MediaReady(String, String),
    MediaFailed(String),
    ContextData(Value, Vec<ContextItemRow>, Vec<ContextItemRow>, i64, bool, bool),
    ContextFailed(String),
    GoalQueue(Vec<GoalRow>),
    GoalPromoteSetOk(GoalRow),
    GoalPromoteRemoved(GoalRow, Vec<GoalRow>),
    GoalPromoteDone,
    SideOpened(String),
    SideFailed(String),
    SidePage(Value),
    SideWsFrame(String, String, Value),
    SideStatus(String),
    SideClosed(String),
    MentionResults(u64, Vec<String>),
    WorkspaceTrust(String, Option<bool>, Option<String>),
    TaskList(String, String, Vec<TaskRow>),
    TaskUpdated(String, String, TaskRow),
    TaskOutput(String, String, String, i64, String),
    TaskOutputFailed(String, String, String),
    TaskCommandResult(String, String, String, String, i64, String),
    OccupiedBlocked(OccupiedPending),
    PermModeSettled(String, String, bool),
    UpdateStatusChanged(UpdateStatus),
    UpdateCheckOutcome(String, Option<String>, Option<String>),
}
























pub enum UiCmd {
    OpenSession(String),
    NewSession(bool, bool, Option<(String, bool, bool)>),
    NewSessionIn(String, bool, bool, Option<(String, bool, bool)>),
    NewSessionWithText(
        String,
        Vec<UploadedFile>,
        Vec<(String, String, String)>,
        bool,
        bool,
        Option<(String, bool, bool)>,
    ),
    NewSessionWithSkill(
        String,
        String,
        Option<String>,
        bool,
        bool,
        Option<(String, bool, bool)>,
    ),
    FetchGitBranches(String),
    PluginUpdatesCheck,
    PluginInfoFetch(String),
    PluginMarketFetch(Option<String>),
    WorktreeBatchRemove(Vec<String>, bool),
    OpenBrowserUrl(String),
    GoalControl(String, String, Option<String>),
    FetchUserInfo,
    FetchManagedWorkspaces,
    SwitchManagedWorkspace(Value),
    PickFiles,
    PluginMcpToggle(String, String, bool),
    ClientConfigFetch(String),
    UiPrefRefresh {
        legacy: Value,
        imported: bool,
        client_id: String,
    },
    UiPrefFlush {
        ops: Vec<Value>,
        client_id: String,
    },
    ConfigModelsFetch,
    WorktreeLookup(String),
    SessionWorktreeAction(String, String, Value),
    SendPrompt(String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool),
    Approve(String, bool),
    ApproveSession(String),
    ApproveFeedback(String, String),
    ApproveExt(String, bool, Option<String>, Option<String>),
    QuestionAnswer(String, Value, String),
    QuestionDismiss(String),
    CancelSession(String),
    SetPermMode(String, String),
    SetModel(String, String),
    ArchiveSession(String),
    RestoreSession(String),
    ForkSession(String),
    ForkSessionFrom(String, i64),
    ProfileTitle(String, String, bool),
    LoadOlder(String, i64),
    RefreshChanges(String),
    ChangeDiff(String, String),
    SteerQueued(String, Vec<String>),
    AbortQueued(String, String),
    SteerNow(String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool),
    FlushLocalQueued(String, String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool),
    AbortPrompt(String, String),
    UndoTurn(String, String, String, Vec<UploadedFile>),
    UploadFile(String),
    OpenAgentView(String, String),
    FetchWarnings(String),
    RefreshOperations(String),
    OperationUndo(String),
    OperationRedo(String),
    PredictNext(String, i64),
    DeleteSession(String, bool, bool),
    InspectWorktrees(Vec<String>),
    OpenInApp(String, String, String),
    MoveSession(String, String),
    ArchiveSessions(Vec<String>),
    RestoreSessions(Vec<String>),
    ReloadSession(String),
    CancelPrediction(String, String, String),
    FetchContextItem(String, String, String),
    SessionMcpRefresh(String),
    SessionMcpDetail(String, String),
    SessionMcpReconnect(String, String),
    FeedbackUpdate(i64, Value),
    FeedbackUploadSession(i64, String),
    FeedbackUploadFile(i64, String, String),
    TurnFeedback(String, String, String, String),
    SetAgentConfig(String, Value),
    GoalAndPrompt(String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool, Option<String>),
    FetchMeta,
    FetchPluginCommands,
    ActivatePluginCommand(String, String, String, Option<String>),
    ActivateSkill(String, String, String, Option<String>),
    OperationRestore(String, String),
    AddWorkspaceDir(String, String),
    TakeoverSession(String),
    OccupiedConfirm(OccupiedRetry, bool),
    SetGoal(String, String),
    SetPlanMode(String, bool),
    ExportSession(String),
    ExportZip(String),
    CronRefresh(String),
    CronAdd(String, String, String),
    CronRemove(String, String),
    SetThinking(String, String),
    FetchSpec(String),
    SpecResume(String),
    FetchEnvironment(String),
    FetchChildren(String),
    ImportCandidatesFetch,
    ImportSessions(Vec<String>),
    WorktreesFetch(String),
    WorktreeCreate(String, String, String, String),
    WorktreeRemove(String, String, bool, bool),
    WorktreeInspectRemoval(String, String),
    WorktreeOpenSession(String),
    WorktreeMoveSession(String, String),
    TurnFileChanges(String, i64),
    TurnFileContent(String, i64, String),
    FetchMedia(String),
    FsList(String, String),
    FsRead(String, String),
    FsSearch(String, String),
    FsGrep(String, String),
    RefreshGitStatus(String, String),
    FsDiff(String, String),
    FsOpen(String, String),
    FsReveal(String, String),
    FsMkdir(String, String),
    TurnDiffFetch(String, i64, String),
    FsBrowse(Option<String>),
    FsHome,
    FsReadHost(String),
    FsWriteHost(String, String, String),
    RateEvaluate(String, String),
    RateReport(String, Value),
    RateDelayRespond(String, String, String, u64),
    RateDelayClose(u64),
    FetchHelloWorld(String),
    HelloWorldStage(String, String),
    HelloWorldWaive(String, String),
    FetchTower(String),
    ClearPlan(String),
    InitSession(String),
    OptimizePrompt(String, String, Vec<String>),
    ScreenshotAttach,
    FetchComposerSkills(String),
    SuperEventsStart,
    CopyProviders(String),
    RemoteSetEnabled(bool),
    RemoteTakeover(String),
    FetchProviderModels(String, String, String, u64),
    BrowserClearRecords(String),
    BrowserRemoveDownload(String),
    SuperEvalsFetch(String),
    WorkspaceSkillsFetch(String),
    FetchWorkspaceTrust(String),
    SetWorkspaceTrust(String, Option<String>, bool),
    SetModes(String, Option<bool>, Option<bool>),
    ScreenshotAttachRegion(i32, i32, i32, i32),
    ScreenshotCaptureFrame(i32, i32, i32, i32),
    SubmitFeedback(String, bool, String),
    LocalPrefsSet(String, String, Value),
    SettingsFetch(String),
    SettingsAction(String, String, String, Option<Value>),
    RefreshContext(String, String, Vec<String>, i64, i64, bool),
    CompactSession(String, String),
    CompactQueued(String, String, u8, std::time::Instant),
    GoalQueueRefresh(String),
    GoalQueueAdd(String, String, Option<String>),
    GoalQueueRemove(String, String),
    GoalQueueMove(String, String, String),
    GoalQueueEdit(String, String, String, String),
    GoalQueuePromoteSet(String, GoalRow),
    GoalQueuePromoteRemove(String, GoalRow),
    GoalQueuePromoteRollback(String, GoalRow),
    GoalQueuePromotePrompt(String, String),
    SideChatOpen(String),
    SideChatSend(
        String,
        String,
        String,
        Vec<UploadedFile>,
        Vec<(String, String, String)>,
        String,
        String,
        String,
        bool,
        bool,
    ),
    SideChatCancel(String, String),
    SideChatRefresh(String, String),
    SideChatClose(String, String),
    MentionSuggest(String, String, u64),
    TaskStop(String, String, String),
    TaskBackground(String, String, String),
    TaskWatch(String, String, String),
    TaskUnwatch(String, String, String),
    UpdateCheckManual,
    UpdateDownload,
    UpdateSetAutoDownload(bool),
}
