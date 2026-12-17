

struct BridgeReq {
    input: Value,
    session_id: Option<String>,
    reply: Sender<Value>,
}

struct BridgePendingOp {
    seq: u64,
    reply: Sender<Value>,
    input: Value,
    tab_id: String,
    kind: String,
    deadline: std::time::Instant,
    started: std::time::Instant,
    eval_outstanding: Option<u64>,
    last_poll: std::time::Instant,
    script: String,
    not_before: std::time::Instant,
    session_id: Option<String>,
    extra: Value,
    stable_since_ms: Option<i64>,
    last_evidence: Value,
}

#[derive(Clone, Debug)]
struct TermRun {
    text: String,
    fg: Option<u32>,
    bg: Option<u32>,
    bold: bool,
    cursor: bool,
    inverse: bool,
    dim: bool,
}

struct TermTabSnapshot {
    grid: Option<Arc<std::sync::Mutex<Term<TermEventProxy>>>>,
    writer: Option<Arc<std::sync::Mutex<Box<dyn std::io::Write + Send>>>>,
    child: Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    live: Arc<AtomicBool>,
    master: Option<Box<dyn portable_pty::MasterPty + Send>>,
    dims_shared: Arc<std::sync::Mutex<(u16, u16)>>,
    dims: (u16, u16),
    lines: Vec<TerminalRow>,
    exited: Option<String>,
    owner: String,
    pid: Option<u32>,
}

#[derive(Clone, Debug)]
struct TermSshTarget {
    host: String,
    identity_file: Option<String>,
    cwd: Option<String>,
}

#[derive(Clone, Debug)]
struct TermProcessEntry {
    pid: u32,
    ppid: u32,
    pgid: Option<i64>,
    foreground_group: Option<i64>,
    binary: String,
}

#[derive(Clone, Debug)]
struct TermInspectRequest {
    tab_id: u64,
    shell: String,
    cwd: String,
    pid: Option<u32>,
    known: bool,
}

#[derive(Clone, Debug)]
struct TermActivityInfo {
    tab_id: u64,
    state: &'static str,
    binary: String,
    cwd: String,
    processes: Vec<(u32, String)>,
}

struct TerminalRow {
    runs: Vec<TermRun>,
    cursor_col: Option<usize>,
}

struct TermDims {
    cols: usize,
    rows: usize,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct TurnLine {
    kind: u8, // 0 user, 1 assistant, 2 reasoning, 3 tool, 5 system, 6 failure
    text: String,
    err: bool,
    id: String,
    created_at: String,
    item_status: String,
    tool_name: String,
    tool_summary: String,
    tool_chip: String,
    tool_status: String,
    tool_input_text: String,
    tool_input_json: String,
    tool_output: String,
    reasoning_ms: Option<u64>,
    system_kind: String,
    system_text: String,
    origin_kind: String,
    media_ids: Vec<String>,
    file_attachments: Vec<(String, String)>,
    turn_number: i64,
    is_compaction_error: bool,
    trigger: String,
    turn_id: String,
    origin_text: String,
    steer_phase: Option<String>,
}

#[derive(Clone, Debug)]
struct ApprovalInfo {
    iid: String,
    kind: String,
    summary: String,
    agent_id: String,
    request: Value,
}

#[derive(Clone, Debug)]
struct PendingQuestionOption {
    id: String,
    label: String,
    description: String,
}

#[derive(Clone, Debug)]
struct PendingQuestionItem {
    id: String,
    question: String,
    body: String,
    options: Vec<PendingQuestionOption>,
    multi_select: bool,
    allow_other: bool,
    other_label: String,
    other_description: String,
}

#[derive(Clone, Debug)]
enum QuestionAnswerState {
    Single(String),
    Multi(Vec<String>),
    Other(String),
    MultiWithOther(Vec<String>, String),
}

#[derive(Clone, Debug, PartialEq)]
struct TaskRow {
    task_id: String,
    kind: String,
    state: String,
    phase: String,
    detached: bool,
    description: String,
    child_agent_id: String,
    parent_tool_call_id: String,
    swarm_index: Option<i64>,
    command: String,
    started_at: String,
    ended_at: String,
    result_summary: String,
    error: String,
    state_reason: String,
    model: String,
    thinking: String,
    subagent_type: String,
    prompt: String,
    text: String,
    output_lines: Vec<String>,
    output_loading: bool,
    output_unavailable: bool,
    suspended_reason: String,
}

#[derive(Clone, Debug)]
enum TaskOutputEntry {
    Loading,
    Failed,
    Ready { text: String, end_offset: i64 },
}

const TASK_OUTPUT_STREAM_MAX_CHARS: usize = 256 * 1024;

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct QueuedRow {
    id: String,
    text: String,
    created_at: String,
}

#[derive(Clone)]
struct PendingCompact {
    instruction: String,
    enqueued_at: std::time::Instant,
    retries: u8,
    retry_at: Option<std::time::Instant>,
}

/// Client-side queue entry (TS prompt.ts enqueueForSession / types.ts
/// QueuedPrompt). Phase 1 holds normal prompts only; compact entries keep
/// the existing PendingCompact/CompactQueued pathway and are not stored here.
#[derive(Clone)]
struct LocalQueuedPrompt {
    id: String,
    text: String,
    attachments: Vec<UploadedFile>,
    skills: Vec<(String, String, String)>,
    pills: Vec<InlinePillEntry>,
    swarm: bool,
    tower: bool,
    enqueued_at: std::time::Instant,
    optimistic_line: Option<(usize, String)>,
    flush_failures: u8,
}

const MAX_LOCAL_QUEUE_FLUSH_FAILURES: u8 = 3;

const MAX_WARNINGS: usize = 50;

const SESSION_TEARDOWN_GEN_CAP: usize = 200;

#[derive(Clone)]
struct WarningNotice {
    severity: String,
    title: String,
    message: String,
    details: Vec<(String, String)>,
    copy_link: Option<(String, String, String)>,
    position: String,
    persistent: bool,
    key: String,
}

#[derive(Clone)]
enum OccupiedRetry {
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

#[derive(Clone)]
struct OccupiedPending {
    session_id: String,
    holder_display: String,
    stage: u8,
    retry: OccupiedRetry,
}

#[derive(Clone)]
struct OccupiedDraftBackup {
    text: String,
    attachments: Vec<UploadedFile>,
    skills: Vec<(String, String, String)>,
    pills: Vec<InlinePillEntry>,
    opt_line: Option<(usize, String)>,
}

#[derive(Clone, Debug)]
struct ChangeRow {
    status: String,
    path: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ContextItemRow {
    id: String,
    role: String,
    segment: String,
    sequence: Option<i64>,
    name: String,
    preview: String,
    tokens: i64,
    has_media: bool,
}

#[derive(Clone, Debug)]
struct GoalRow {
    id: String,
    objective: String,
    completion_criterion: String,
    created_at: String,
    updated_at: String,
}

#[derive(Clone, Debug)]
struct WsSkillRow {
    name: String,
    description: String,
    source: String,
    workspace_dir: String,
}

#[derive(Clone, Debug)]
struct SessionMcpRow {
    name: String,
    transport: String,
    status: String,
    tool_count: i64,
    error: String,
}

#[derive(Clone, Debug)]
struct OperationRow {
    id: String,
    kind: String,
    description: String,
}

#[derive(Clone, Debug)]
struct CronRow {
    id: String,
    cron: String,
    human_schedule: String,
    prompt: String,
    next_fire_at: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ModelInfo {
    id: String,
    label: String,
    provider: String,
    efforts: Vec<String>,
    default_effort: String,
}

#[derive(Clone)]
struct WlPending {
    path: String,
    project: String,
    existing_id: String,
    branch: Option<String>,
    session_count: i64,
}

struct MsPending {
    session_id: String,
    to_id: String,
    to_display: String,
    session_type: String,
    hint: Option<String>,
    warning: Option<String>,
    from_model: String,
}

struct ChState {
    session_id: String,
    idle_secs: i64,
    tokens: i64,
    has_payload: bool,
}

struct PendingAfterCompact {
    kind: String,
    session_id: String,
    from_model: String,
    to_model: String,
    deadline: std::time::Instant,
    pre_compact_ids: Vec<String>,
}

#[derive(Clone, Debug)]
struct ChildRow {
    id: String,
    title: String,
}

#[derive(Clone, Debug)]
struct ImportCand {
    session_id: String,
    source: String,
    path: String,
    cwd: String,
}

#[derive(Clone, Debug)]
struct WorktreeRow {
    path: String,
    name: String,
    head: String,
    branch: String,
    current: bool,
    missing: bool,
    managed: bool,
}

#[derive(Clone, Debug)]
struct ManagedWorkspaceRow {
    kind: String,
    key: String,
    business_id: String,
    name: String,
    status: String,
    current: bool,
    disabled: bool,
    switchable: bool,
    nickname: String,
}

#[derive(Clone, Debug)]
struct TurnChangeRow {
    path: String,
    status: String,
    additions: i64,
    deletions: i64,
    binary: bool,
    oversize: bool,
}

enum UiCmd {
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
struct BridgeReq {
    input: Value,
    session_id: Option<String>,
    reply: Sender<Value>,
}

struct BridgePendingOp {
    seq: u64,
    reply: Sender<Value>,
    input: Value,
    tab_id: String,
    kind: String,
    deadline: std::time::Instant,
    started: std::time::Instant,
    eval_outstanding: Option<u64>,
    last_poll: std::time::Instant,
    script: String,
    not_before: std::time::Instant,
    session_id: Option<String>,
    extra: Value,
    stable_since_ms: Option<i64>,
    last_evidence: Value,
}

#[derive(Clone, Debug)]
struct TermRun {
    text: String,
    fg: Option<u32>,
    bg: Option<u32>,
    bold: bool,
    cursor: bool,
    inverse: bool,
    dim: bool,
}

struct TermTabSnapshot {
    grid: Option<Arc<std::sync::Mutex<Term<TermEventProxy>>>>,
    writer: Option<Arc<std::sync::Mutex<Box<dyn std::io::Write + Send>>>>,
    child: Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    live: Arc<AtomicBool>,
    master: Option<Box<dyn portable_pty::MasterPty + Send>>,
    dims_shared: Arc<std::sync::Mutex<(u16, u16)>>,
    dims: (u16, u16),
    lines: Vec<TerminalRow>,
    exited: Option<String>,
    owner: String,
    pid: Option<u32>,
}

#[derive(Clone, Debug)]
struct TermSshTarget {
    host: String,
    identity_file: Option<String>,
    cwd: Option<String>,
}

#[derive(Clone, Debug)]
struct TermProcessEntry {
    pid: u32,
    ppid: u32,
    pgid: Option<i64>,
    foreground_group: Option<i64>,
    binary: String,
}

#[derive(Clone, Debug)]
struct TermInspectRequest {
    tab_id: u64,
    shell: String,
    cwd: String,
    pid: Option<u32>,
    known: bool,
}

#[derive(Clone, Debug)]
struct TermActivityInfo {
    tab_id: u64,
    state: &'static str,
    binary: String,
    cwd: String,
    processes: Vec<(u32, String)>,
}

struct TerminalRow {
    runs: Vec<TermRun>,
    cursor_col: Option<usize>,
}

struct TermDims {
    cols: usize,
    rows: usize,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct TurnLine {
    kind: u8, // 0 user, 1 assistant, 2 reasoning, 3 tool, 5 system, 6 failure
    text: String,
    err: bool,
    id: String,
    created_at: String,
    item_status: String,
    tool_name: String,
    tool_summary: String,
    tool_chip: String,
    tool_status: String,
    tool_input_text: String,
    tool_input_json: String,
    tool_output: String,
    reasoning_ms: Option<u64>,
    system_kind: String,
    system_text: String,
    origin_kind: String,
    media_ids: Vec<String>,
    file_attachments: Vec<(String, String)>,
    turn_number: i64,
    is_compaction_error: bool,
    trigger: String,
    turn_id: String,
    origin_text: String,
    steer_phase: Option<String>,
}

#[derive(Clone, Debug)]
struct ApprovalInfo {
    iid: String,
    kind: String,
    summary: String,
    agent_id: String,
    request: Value,
}

#[derive(Clone, Debug)]
struct PendingQuestionOption {
    id: String,
    label: String,
    description: String,
}

#[derive(Clone, Debug)]
struct PendingQuestionItem {
    id: String,
    question: String,
    body: String,
    options: Vec<PendingQuestionOption>,
    multi_select: bool,
    allow_other: bool,
    other_label: String,
    other_description: String,
}

#[derive(Clone, Debug)]
enum QuestionAnswerState {
    Single(String),
    Multi(Vec<String>),
    Other(String),
    MultiWithOther(Vec<String>, String),
}

#[derive(Clone, Debug, PartialEq)]
struct TaskRow {
    task_id: String,
    kind: String,
    state: String,
    phase: String,
    detached: bool,
    description: String,
    child_agent_id: String,
    parent_tool_call_id: String,
    swarm_index: Option<i64>,
    command: String,
    started_at: String,
    ended_at: String,
    result_summary: String,
    error: String,
    state_reason: String,
    model: String,
    thinking: String,
    subagent_type: String,
    prompt: String,
    text: String,
    output_lines: Vec<String>,
    output_loading: bool,
    output_unavailable: bool,
    suspended_reason: String,
}

#[derive(Clone, Debug)]
enum TaskOutputEntry {
    Loading,
    Failed,
    Ready { text: String, end_offset: i64 },
}

const TASK_OUTPUT_STREAM_MAX_CHARS: usize = 256 * 1024;

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct QueuedRow {
    id: String,
    text: String,
    created_at: String,
}

#[derive(Clone)]
struct PendingCompact {
    instruction: String,
    enqueued_at: std::time::Instant,
    retries: u8,
    retry_at: Option<std::time::Instant>,
}

/// Client-side queue entry (TS prompt.ts enqueueForSession / types.ts
/// QueuedPrompt). Phase 1 holds normal prompts only; compact entries keep
/// the existing PendingCompact/CompactQueued pathway and are not stored here.
#[derive(Clone)]
struct LocalQueuedPrompt {
    id: String,
    text: String,
    attachments: Vec<UploadedFile>,
    skills: Vec<(String, String, String)>,
    pills: Vec<InlinePillEntry>,
    swarm: bool,
    tower: bool,
    enqueued_at: std::time::Instant,
    optimistic_line: Option<(usize, String)>,
    flush_failures: u8,
}

const MAX_LOCAL_QUEUE_FLUSH_FAILURES: u8 = 3;

const MAX_WARNINGS: usize = 50;

const SESSION_TEARDOWN_GEN_CAP: usize = 200;

#[derive(Clone)]
struct WarningNotice {
    severity: String,
    title: String,
    message: String,
    details: Vec<(String, String)>,
    copy_link: Option<(String, String, String)>,
    position: String,
    persistent: bool,
    key: String,
}

#[derive(Clone)]
enum OccupiedRetry {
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

#[derive(Clone)]
struct OccupiedPending {
    session_id: String,
    holder_display: String,
    stage: u8,
    retry: OccupiedRetry,
}

#[derive(Clone)]
struct OccupiedDraftBackup {
    text: String,
    attachments: Vec<UploadedFile>,
    skills: Vec<(String, String, String)>,
    pills: Vec<InlinePillEntry>,
    opt_line: Option<(usize, String)>,
}

#[derive(Clone, Debug)]
struct ChangeRow {
    status: String,
    path: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ContextItemRow {
    id: String,
    role: String,
    segment: String,
    sequence: Option<i64>,
    name: String,
    preview: String,
    tokens: i64,
    has_media: bool,
}

#[derive(Clone, Debug)]
struct GoalRow {
    id: String,
    objective: String,
    completion_criterion: String,
    created_at: String,
    updated_at: String,
}

#[derive(Clone, Debug)]
struct WsSkillRow {
    name: String,
    description: String,
    source: String,
    workspace_dir: String,
}

#[derive(Clone, Debug)]
struct SessionMcpRow {
    name: String,
    transport: String,
    status: String,
    tool_count: i64,
    error: String,
}

#[derive(Clone, Debug)]
struct OperationRow {
    id: String,
    kind: String,
    description: String,
}

#[derive(Clone, Debug)]
struct CronRow {
    id: String,
    cron: String,
    human_schedule: String,
    prompt: String,
    next_fire_at: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ModelInfo {
    id: String,
    label: String,
    provider: String,
    efforts: Vec<String>,
    default_effort: String,
}

#[derive(Clone)]
struct WlPending {
    path: String,
    project: String,
    existing_id: String,
    branch: Option<String>,
    session_count: i64,
}

struct MsPending {
    session_id: String,
    to_id: String,
    to_display: String,
    session_type: String,
    hint: Option<String>,
    warning: Option<String>,
    from_model: String,
}

struct ChState {
    session_id: String,
    idle_secs: i64,
    tokens: i64,
    has_payload: bool,
}

struct PendingAfterCompact {
    kind: String,
    session_id: String,
    from_model: String,
    to_model: String,
    deadline: std::time::Instant,
    pre_compact_ids: Vec<String>,
}

#[derive(Clone, Debug)]
struct ChildRow {
    id: String,
    title: String,
}

#[derive(Clone, Debug)]
struct ImportCand {
    session_id: String,
    source: String,
    path: String,
    cwd: String,
}

#[derive(Clone, Debug)]
struct WorktreeRow {
    path: String,
    name: String,
    head: String,
    branch: String,
    current: bool,
    missing: bool,
    managed: bool,
}

#[derive(Clone, Debug)]
struct ManagedWorkspaceRow {
    kind: String,
    key: String,
    business_id: String,
    name: String,
    status: String,
    current: bool,
    disabled: bool,
    switchable: bool,
    nickname: String,
}

#[derive(Clone, Debug)]
struct TurnChangeRow {
    path: String,
    status: String,
    additions: i64,
    deletions: i64,
    binary: bool,
    oversize: bool,
}

enum UiCmd {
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
