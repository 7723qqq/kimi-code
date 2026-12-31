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
#[derive(Clone, Debug, Default, PartialEq)]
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
    Activity,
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
            PanelPage::Activity => match locale {
                Locale::Zh => "动态",
                Locale::En => "Activity",
            },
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
            PanelPage::Activity
                | PanelPage::Files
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



#[derive(Clone)]
pub struct SessionMessageOwner {
    pub session_id: String,
    pub agent_id: String,
    pub generation: Option<(Arc<AtomicU64>, u64)>,
}

impl SessionMessageOwner {
    pub fn new(session_id: &str, agent_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            agent_id: agent_id.to_string(),
            generation: None,
        }
    }

    pub fn is_live(&self) -> bool {
        self.generation.as_ref().map_or(true, |(counter, expected)| {
            counter.load(Ordering::SeqCst) == *expected
        })
    }
}

pub fn session_snapshot_owner(session_id: &str, agent_id: &str, channel: &str, advance: bool) -> SessionMessageOwner {
    type Key = (String, String, String);
    static CLOCKS: OnceLock<std::sync::Mutex<std::collections::HashMap<Key, Arc<AtomicU64>>>> = OnceLock::new();
    let mut clocks = CLOCKS.get_or_init(Default::default).lock().unwrap_or_else(|p| p.into_inner());
    let key = (session_id.to_string(), agent_id.to_string(), channel.to_string());
    if clocks.len() >= 4096 && !clocks.contains_key(&key) {
        for clock in clocks.values() {
            clock.fetch_add(1, Ordering::SeqCst);
        }
        clocks.clear();
    }
    let clock = clocks.entry(key).or_default().clone();
    let sequence = if advance {
        clock.fetch_add(1, Ordering::SeqCst) + 1
    } else {
        clock.load(Ordering::SeqCst)
    };
    let mut owner = SessionMessageOwner::new(session_id, agent_id);
    owner.generation = Some((clock, sequence));
    owner
}

#[derive(Clone)]
pub struct SessionNavigationRequest {
    pub owner: SessionMessageOwner,
    gate: Arc<std::sync::Mutex<()>>,
}

impl SessionNavigationRequest {
    pub fn commit<T>(&self, apply: impl FnOnce() -> T) -> Option<T> {
        let _guard = self.gate.lock().unwrap_or_else(|error| error.into_inner());
        self.owner.is_live().then(apply)
    }
}

#[derive(Clone)]
pub struct DesktopCommandSender {
    sender: Sender<UiCmd>,
    navigation: Arc<AtomicU64>,
    navigation_gate: Arc<std::sync::Mutex<()>>,
    owner: Option<SessionMessageOwner>,
}

impl DesktopCommandSender {
    pub fn new(sender: Sender<UiCmd>) -> Self {
        Self {
            sender,
            navigation: Arc::new(AtomicU64::new(0)),
            navigation_gate: Default::default(),
            owner: None,
        }
    }

    pub fn session(&self, session_id: &str) -> Self {
        Self { owner: Some(SessionMessageOwner::new(session_id, "")), ..self.clone() }
    }

    pub fn pipeline_owner(&self, session_id: Option<&str>) -> SessionMessageOwner {
        let mut owner = SessionMessageOwner::new(session_id.unwrap_or(""), "main");
        owner.generation = Some((self.navigation.clone(), self.navigation.load(Ordering::SeqCst)));
        owner
    }

    pub fn begin_pipeline_navigation(&self) -> SessionNavigationRequest {
        let _guard = self.navigation_gate.lock().unwrap_or_else(|error| error.into_inner());
        let mut owner = SessionMessageOwner::new("", "main");
        owner.generation = Some((self.navigation.clone(), self.navigation.fetch_add(1, Ordering::SeqCst) + 1));
        SessionNavigationRequest { owner, gate: self.navigation_gate.clone() }
    }

    pub fn open_pipeline_session(&self, mut request: SessionNavigationRequest, session_id: &str) -> Result<(), std::sync::mpsc::SendError<UiCmd>> {
        request.owner.session_id = session_id.into();
        self.sender.send(UiCmd::Navigate(request, Box::new(UiCmd::OpenSession(session_id.into()))))
    }

    pub fn send(&self, command: UiCmd) -> Result<(), std::sync::mpsc::SendError<UiCmd>> {
        if command.is_session_navigation() {
            let _guard = self.navigation_gate.lock().unwrap_or_else(|error| error.into_inner());
            let mut owner = command.message_owner(None).unwrap_or_else(|| SessionMessageOwner::new("", "main"));
            owner.generation = Some((self.navigation.clone(), self.navigation.fetch_add(1, Ordering::SeqCst) + 1));
            let request = SessionNavigationRequest { owner, gate: self.navigation_gate.clone() };
            self.sender.send(UiCmd::Navigate(request, Box::new(command)))
        } else if let Some(owner) = &self.owner {
            self.sender.send(UiCmd::SessionOwned(owner.clone(), Box::new(command)))
        } else {
            self.sender.send(command)
        }
    }
}

#[derive(Clone, Debug)]
pub struct InteractionSubmissionReply {
    pub interaction_id: String,
    pub result: Result<(), String>,
    pub feedback: Option<String>,
}

impl InteractionSubmissionReply {
    pub fn applies_to(&self, pending: Option<&ApprovalInfo>) -> bool {
        pending.is_some_and(|pending| pending.iid == self.interaction_id)
    }

    pub fn settle_pending(&self, pending: Option<&ApprovalInfo>, approving: &mut bool, approval_pending: &mut String, question_busy: &mut String) -> bool {
        if !self.applies_to(pending) { return false; }
        *approving = false;
        approval_pending.clear();
        question_busy.clear();
        true
    }
}

#[derive(Clone)]
pub struct SessionBackendSender {
    sender: Sender<BackendMsg>,
    owner: Option<SessionMessageOwner>,
}

impl SessionBackendSender {
    pub fn new(sender: Sender<BackendMsg>, owner: Option<SessionMessageOwner>) -> Self {
        Self { sender, owner }
    }

    pub fn session(sender: &Sender<BackendMsg>, session_id: &str, agent_id: &str) -> Self {
        Self::new(sender.clone(), Some(SessionMessageOwner::new(session_id, agent_id)))
    }

    pub fn raw(&self) -> Sender<BackendMsg> {
        self.sender.clone()
    }

    pub fn owner(&self) -> Option<&SessionMessageOwner> {
        self.owner.as_ref()
    }

    pub fn send(&self, message: BackendMsg) -> Result<(), std::sync::mpsc::SendError<BackendMsg>> {
        if matches!(&message, BackendMsg::InteractionEnded(_))
            || matches!(&message, BackendMsg::InteractionSettled(reply) if reply.result.is_ok()) {
            if let Some(owner) = &self.owner {
                session_snapshot_owner(&owner.session_id, "", "interactions", true);
            }
        }
        let message = match (&self.owner, message) {
            (_, message @ (BackendMsg::Session(..) | BackendMsg::Sessions(..)
                | BackendMsg::Created(..) | BackendMsg::ManagedWorkspaceSwitched(..) | BackendMsg::ManagedWorkspaceSwitchFailed(..)
                | BackendMsg::PermModeSettled(..)
                | BackendMsg::LocalQueueFlushSettled(..) | BackendMsg::TaskList(..)
                | BackendMsg::TaskUpdated(..) | BackendMsg::TaskOutput(..)
                | BackendMsg::TaskOutputFailed(..) | BackendMsg::TaskCommandResult(..))) => message,
            (Some(owner), message) => BackendMsg::Session(owner.clone(), Box::new(message)),
            (None, message) => message,
        };
        self.sender.send(message)
    }
}

impl std::ops::Deref for SessionBackendSender {
    type Target = Sender<BackendMsg>;

    fn deref(&self) -> &Self::Target {
        &self.sender
    }
}

#[derive(Clone, Default)]
pub struct SessionEventState {
    pub views: std::collections::HashMap<String, Value>,
    pub queues: std::collections::HashMap<String, Vec<QueuedRow>>,
    pub canceled_prompt_ids: std::collections::HashMap<String, Vec<String>>,
    pub interactions: Vec<ApprovalInfo>,
    pub interaction_reply: Option<InteractionSubmissionReply>,
    pub agents: Vec<String>,
}

#[derive(Default)]
pub struct SessionEventStore {
    pub sessions: std::collections::HashMap<String, SessionEventState>,
    order: std::collections::VecDeque<String>,
}

impl SessionEventStore {
    pub fn accept(&mut self, owner: &SessionMessageOwner, message: &BackendMsg, selected: Option<&str>, agent: &str) -> bool {
        if !owner.is_live() { return false; }
        self.record(owner, message);
        selected == Some(owner.session_id.as_str()) && (
            owner.agent_id.is_empty() || owner.agent_id == agent
                || matches!(message, BackendMsg::ReconcilePage(_) | BackendMsg::AgentPage(..)
                    | BackendMsg::Agents(_) | BackendMsg::WsFrame(_) | BackendMsg::Queued(_) | BackendMsg::QuestionFailed
                    | BackendMsg::Approval(_) | BackendMsg::PendingInteractions(_)
                    | BackendMsg::InteractionEnded(_) | BackendMsg::InteractionsReset(_) | BackendMsg::InteractionSettled(_)
                    | BackendMsg::SidePage(_) | BackendMsg::SideWsFrame(..) | BackendMsg::SideStatus(_)
                    | BackendMsg::SideSent | BackendMsg::SideClosed(_) | BackendMsg::SideFailed(_) | BackendMsg::SideOpened(_))
        )
    }

    pub fn record(&mut self, owner: &SessionMessageOwner, message: &BackendMsg) {
        if !owner.is_live() || owner.session_id.is_empty() {
            return;
        }
        self.order.retain(|id| id != &owner.session_id);
        self.order.push_back(owner.session_id.clone());
        while self.order.len() > 64 {
            if let Some(id) = self.order.pop_front() {
                self.sessions.remove(&id);
            }
        }
        let state = self.sessions.entry(owner.session_id.clone()).or_default();
        let agent = owner.agent_id.as_str();
        match message {
            BackendMsg::Approval(Some(info)) => Self::upsert_interaction(state, info.clone()),
            BackendMsg::Approval(None) | BackendMsg::InteractionsReset(_) => state.interactions.clear(),
            BackendMsg::PendingInteractions(infos) => state.interactions = infos.clone(),
            BackendMsg::InteractionEnded(id) => state.interactions.retain(|info| &info.iid != id),
            BackendMsg::InteractionSettled(reply) => {
                if reply.result.is_ok() {
                    state.interactions.retain(|info| info.iid != reply.interaction_id);
                    if state.interaction_reply.as_ref().is_some_and(|previous| previous.interaction_id == reply.interaction_id) {
                        state.interaction_reply = None;
                    }
                } else {
                    state.interaction_reply = Some(reply.clone());
                }
            }
            BackendMsg::Queued(rows) => {
                let rows = merge_queued_rows(state.queues.get(agent).map(Vec::as_slice).unwrap_or_default(), rows);
                state.queues.insert(agent.to_string(), rows);
            }
            BackendMsg::Agents(ids) => state.agents = ids.clone(),
            BackendMsg::OlderPage(page, _) => {
                if let Some(view) = state.views.get(agent).cloned() {
                    if let Ok(view) = crate::conversation::prepend_older_page(view, page.clone()) {
                        state.views.insert(agent.to_string(), view);
                    }
                }
            }
            BackendMsg::ReconcilePage(page) | BackendMsg::SidePage(page) => Self::merge_page(state, agent, page.clone()),
            BackendMsg::AgentPage(agent, page) => Self::merge_page(state, agent, page.clone()),
            BackendMsg::WsFrame(frame) | BackendMsg::SideWsFrame(_, _, frame) => {
                let agent = frame.get("agent_id").and_then(Value::as_str).filter(|id| !id.is_empty()).unwrap_or(agent);
                match frame.get("type").and_then(Value::as_str).unwrap_or("") {
                    "interaction" => match frame.get("status").and_then(Value::as_str) {
                        Some("pending") => {
                            if let Some(info) = parse_pending_interaction(frame) {
                                Self::upsert_interaction(state, info);
                            }
                        }
                        Some("ended") => {
                            if let Some(id) = frame.get("interaction_id").and_then(Value::as_str) {
                                state.interactions.retain(|info| info.iid != id);
                            }
                        }
                        _ => {}
                    },
                    "queue" => {
                        let rows = parse_queued_rows(frame.get("inputs").unwrap_or(&Value::Null));
                        let canceled = frame.get("canceled_prompt_ids").and_then(Value::as_array)
                            .map(|ids| ids.iter().filter_map(Value::as_str)
                                .filter(|id| !rows.iter().any(|row| row.id == *id))
                                .map(str::to_string).collect()).unwrap_or_default();
                        state.canceled_prompt_ids.insert(agent.to_string(), canceled);
                        let rows = merge_queued_rows(state.queues.get(agent).map(Vec::as_slice).unwrap_or_default(), &rows);
                        state.queues.insert(agent.to_string(), rows);
                    }
                    "turns" => Self::merge_page(state, agent, frame.clone()),
                    "turn.started" | "turn.ended" | "turn.updated" | "item.started" | "item.ended"
                    | "item.updated" | "item.delta" | "item.removed" | "turns.removed" => {
                        if let Some(view) = state.views.get(agent).cloned() {
                            if let Ok(next) = crate::conversation::apply_conversation_frame(view, frame.clone()) {
                                if !crate::conversation::is_undefined(&next) {
                                    state.views.insert(agent.to_string(), next);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if state.queues.len() > 128 {
            state.queues.retain(|id, _| id == agent || id == "main");
            state.canceled_prompt_ids.retain(|id, _| state.queues.contains_key(id));
        }
    }

    fn upsert_interaction(state: &mut SessionEventState, info: ApprovalInfo) {
        if let Some(current) = state.interactions.iter_mut().find(|current| current.iid == info.iid) {
            *current = info;
        } else {
            state.interactions.push(info);
        }
    }

    fn merge_page(state: &mut SessionEventState, agent: &str, page: Value) {
        let base = state.views.get(agent).cloned().unwrap_or_else(|| json!({ "turns": [], "hasMore": false }));
        if let Ok(view) = crate::conversation::merge_latest_page(base, page) {
            if state.views.len() >= 128 && !state.views.contains_key(agent) {
                state.views.retain(|id, _| id == "main");
            }
            state.views.insert(agent.to_string(), view);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTrustTarget {
    pub root: String,
    pub workspace_id: Option<String>,
    pub host_id: Option<String>,
}

impl WorkspaceTrustTarget {
    pub fn new(root: String, workspace_id: Option<String>, host_id: Option<String>) -> Self {
        Self {
            root,
            workspace_id: workspace_id.filter(|id| !id.is_empty()),
            host_id: host_id.filter(|id| !id.is_empty()),
        }
    }

    pub fn key(&self) -> String {
        json!([self.host_id, self.workspace_id, normalize_ws_key(&self.root)]).to_string()
    }

    pub fn root_key(&self) -> String {
        json!([self.host_id, normalize_ws_key(&self.root)]).to_string()
    }

    pub fn route(&self, path: &str) -> String {
        match &self.host_id {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", url_escape_segment(host)),
            None => path.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTrustRequest {
    pub target: WorkspaceTrustTarget,
    pub seq: u64,
}

#[derive(Debug)]
pub struct WorkspaceTrustReply {
    pub request: WorkspaceTrustRequest,
    pub workspace_id: Option<String>,
    pub result: Result<bool, String>,
}

#[derive(Default)]
pub struct WorkspaceTrustState {
    pub trusted: std::collections::HashMap<String, bool>,
    pub errors: std::collections::HashMap<String, String>,
    pub pending: std::collections::HashMap<String, u64>,
    pub rejected: std::collections::HashSet<String>,
    resolved_ids: std::collections::HashMap<String, String>,
    revisions: std::collections::HashMap<String, u64>,
    seq: u64,
}

impl WorkspaceTrustState {
    fn resolve(&self, mut target: WorkspaceTrustTarget) -> WorkspaceTrustTarget {
        if target.workspace_id.is_none() { target.workspace_id = self.resolved_ids.get(&target.root_key()).cloned(); }
        target
    }

    pub fn key(&self, target: &WorkspaceTrustTarget) -> String {
        self.resolve(target.clone()).key()
    }

    pub fn begin(&mut self, target: WorkspaceTrustTarget) -> Option<WorkspaceTrustRequest> {
        let target = self.resolve(target);
        let key = target.key();
        if target.root.is_empty() || self.pending.contains_key(&key) { return None; }
        if self.trusted.len() + self.errors.len() >= 256 {
            self.trusted.retain(|key, _| self.pending.contains_key(key));
            self.errors.retain(|key, _| self.pending.contains_key(key));
            self.rejected.retain(|key| self.pending.contains_key(key));
            self.revisions.retain(|key, _| self.pending.contains_key(key));
            self.resolved_ids.clear();
        }
        self.seq = self.seq.wrapping_add(1);
        self.pending.insert(key.clone(), self.seq);
        self.revisions.insert(key, self.seq);
        Some(WorkspaceTrustRequest { target, seq: self.seq })
    }

    pub fn settle(&mut self, reply: &WorkspaceTrustReply) -> bool {
        let request_key = reply.request.target.key();
        if self.pending.get(&request_key) != Some(&reply.request.seq) { return false; }
        self.pending.remove(&request_key);
        let mut target = reply.request.target.clone();
        if target.workspace_id.is_none() {
            if let Some(id) = &reply.workspace_id {
                self.resolved_ids.insert(target.root_key(), id.clone());
                target.workspace_id = Some(id.clone());
                self.trusted.remove(&request_key);
                self.errors.remove(&request_key);
            }
        }
        let key = target.key();
        if self.revisions.get(&key).is_some_and(|seq| *seq > reply.request.seq) || self.pending.contains_key(&key) { return false; }
        self.revisions.insert(key.clone(), reply.request.seq);
        match &reply.result {
            Ok(trusted) => {
                self.trusted.insert(key.clone(), *trusted);
                self.errors.remove(&key);
            }
            Err(error) => {
                self.trusted.remove(&key);
                self.errors.insert(key, error.clone());
            }
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NativeFeedbackTarget {
    Global { session_id: Option<String> },
    Turn { session_id: String, turn_id: String, reply_id: String },
}

impl NativeFeedbackTarget {
    pub fn session_id(&self) -> Option<&str> {
        match self {
            Self::Global { session_id } => session_id.as_deref(),
            Self::Turn { session_id, .. } => Some(session_id),
        }
    }
}

#[derive(Clone)]
pub enum NativeFeedbackAction {
    Global,
    Rating { previous_id: Option<i64>, cancel_only: bool },
    Details { feedback_id: i64, body: Value },
}

#[derive(Clone)]
pub struct NativeFeedbackRequest {
    pub target: NativeFeedbackTarget,
    pub rating: String,
    pub generation: u64,
    pub host_id: Option<String>,
    pub cancel: crate::apps::desktop::src::renderer::lib::feedbackReceipt::CancelFlag,
    pub action: NativeFeedbackAction,
    receipt_binding: Arc<std::sync::Mutex<Option<crate::apps::desktop::src::renderer::lib::feedbackReceipt::CancelRegistration>>>,
    previous_binding: Arc<std::sync::Mutex<Option<crate::apps::desktop::src::renderer::lib::feedbackReceipt::CancelRegistration>>>,
}

impl NativeFeedbackRequest {
    fn inherit_receipt(&self, previous: &Self) {
        let previous_cancel = previous.cancel.clone();
        let receipt_binding = previous.receipt_binding.clone();
        let inherited_binding = previous.previous_binding.clone();
        let registration = self.cancel.on_abort(Arc::new(move || {
            let _bindings = (&receipt_binding, &inherited_binding);
            previous_cancel.abort();
        }));
        *self.previous_binding.lock().unwrap_or_else(|error| error.into_inner()) = Some(registration);
    }

    pub fn bind_receipt(&self, http: &crate::packages::app_core::src::api::daemon::http::Http, feedback_id: i64) {
        let http = http.clone();
        let registration = self.cancel.on_abort(Arc::new(move || {
            crate::apps::desktop::src::renderer::lib::feedbackReceipt::cancel_native_feedback_receipt(&http, feedback_id);
        }));
        *self.receipt_binding.lock().unwrap_or_else(|error| error.into_inner()) = Some(registration);
        self.previous_binding.lock().unwrap_or_else(|error| error.into_inner()).take();
    }
}

#[derive(Clone)]
pub struct NativeFeedbackEntry {
    pub request: NativeFeedbackRequest,
    pub feedback_id: Option<i64>,
    pub active_rating: Option<String>,
    pub pending: bool,
    pub error: Option<String>,
    pub thanks_until: Option<std::time::Instant>,
}

#[derive(Default)]
pub struct NativeFeedbackState {
    pub turns: std::collections::HashMap<NativeFeedbackTarget, NativeFeedbackEntry>,
    pub global: Option<NativeFeedbackEntry>,
    pub popover: Option<NativeFeedbackTarget>,
    account_identity: Option<String>,
    sequence: u64,
}

impl NativeFeedbackState {
    fn next_request(&mut self, target: NativeFeedbackTarget, rating: String, host_id: Option<String>, action: NativeFeedbackAction) -> NativeFeedbackRequest {
        self.sequence += 1;
        NativeFeedbackRequest { target, rating, generation: self.sequence, host_id,
            cancel: crate::apps::desktop::src::renderer::lib::feedbackReceipt::CancelFlag::new(), action,
            receipt_binding: Default::default(), previous_binding: Default::default() }
    }

    pub fn begin_turn(&mut self, target: NativeFeedbackTarget, rating: &str, host_id: Option<String>) -> Option<NativeFeedbackRequest> {
        if !matches!(target, NativeFeedbackTarget::Turn { .. }) || !matches!(rating, "up" | "down") { return None; }
        if self.turns.get(&target).is_some_and(|entry| entry.request.host_id != host_id) {
            if let Some(previous) = self.turns.remove(&target) { previous.request.cancel.abort(); }
        }
        let previous = self.turns.get(&target).cloned();
        if previous.as_ref().is_some_and(|entry| entry.pending) { return None; }
        let previous_id = previous.as_ref().and_then(|entry| entry.feedback_id);
        let previous_rating = previous.as_ref().and_then(|entry| entry.active_rating.clone());
        let cancel_only = previous_id.is_some() && previous_rating.as_deref() == Some(rating);
        let request = self.next_request(target.clone(), rating.into(), host_id, NativeFeedbackAction::Rating { previous_id, cancel_only });
        if let Some(previous) = previous.as_ref().filter(|_| previous_id.is_some()) { request.inherit_receipt(&previous.request); }
        self.turns.insert(target, NativeFeedbackEntry { request: request.clone(), feedback_id: previous_id,
            active_rating: previous_rating.or_else(|| Some(rating.to_string())), pending: true, error: None, thanks_until: None });
        Some(request)
    }

    pub fn begin_global(&mut self, session_id: Option<String>, host_id: Option<String>) -> Option<NativeFeedbackRequest> {
        if self.global.as_ref().is_some_and(|entry| entry.pending) { return None; }
        let request = self.next_request(NativeFeedbackTarget::Global { session_id }, String::new(), host_id, NativeFeedbackAction::Global);
        self.global = Some(NativeFeedbackEntry { request: request.clone(), feedback_id: None, active_rating: None, pending: true, error: None, thanks_until: None });
        Some(request)
    }

    pub fn begin_details(&mut self, target: &NativeFeedbackTarget, body: Value) -> Option<NativeFeedbackRequest> {
        let previous = self.turns.get(target)?.clone();
        if previous.pending { return None; }
        let feedback_id = previous.feedback_id?;
        let request = self.next_request(target.clone(), previous.active_rating.clone()?, previous.request.host_id.clone(), NativeFeedbackAction::Details { feedback_id, body });
        request.inherit_receipt(&previous.request);
        self.turns.insert(target.clone(), NativeFeedbackEntry { request: request.clone(), pending: true, error: None, thanks_until: None, ..previous });
        Some(request)
    }

    pub fn observe_local_account(&mut self, user_id: Option<&str>) -> bool {
        let changed = user_id.is_none() || self.account_identity.as_deref().is_some_and(|previous| Some(previous) != user_id);
        if changed { self.clear_host(None); }
        self.account_identity = user_id.map(str::to_string);
        changed
    }

    pub fn reconcile_owners(&mut self, owners: &std::collections::HashMap<String, Option<String>>) -> bool {
        let previous = self.turns.len();
        self.turns.retain(|target, entry| {
            let live = target.session_id().and_then(|session| owners.get(session)).is_none_or(|owner| *owner == entry.request.host_id);
            if !live { entry.request.cancel.abort(); }
            live
        });
        if self.popover.as_ref().is_some_and(|target| !self.turns.contains_key(target)) { self.popover = None; }
        self.turns.len() != previous
    }

    pub fn clear_host(&mut self, host_id: Option<&str>) {
        for entry in self.turns.values().filter(|entry| entry.request.host_id.as_deref() == host_id) { entry.request.cancel.abort(); }
        self.turns.retain(|_, entry| entry.request.host_id.as_deref() != host_id);
        if self.popover.as_ref().is_some_and(|target| !self.turns.contains_key(target)) { self.popover = None; }
        if self.global.as_ref().is_some_and(|entry| host_id.is_none() || entry.request.host_id.as_deref() == host_id) {
            if let Some(entry) = self.global.take() { entry.request.cancel.abort(); }
        }
    }

    pub fn entry(&self, target: &NativeFeedbackTarget) -> Option<&NativeFeedbackEntry> {
        match target {
            NativeFeedbackTarget::Global { .. } => self.global.as_ref().filter(|entry| entry.request.target == *target),
            NativeFeedbackTarget::Turn { .. } => self.turns.get(target),
        }
    }

    fn entry_mut(&mut self, request: &NativeFeedbackRequest) -> Option<&mut NativeFeedbackEntry> {
        if request.cancel.is_aborted() { return None; }
        let entry = match &request.target {
            NativeFeedbackTarget::Global { .. } => self.global.as_mut(),
            NativeFeedbackTarget::Turn { .. } => self.turns.get_mut(&request.target),
        }?;
        (entry.pending && entry.request.generation == request.generation && entry.request.target == request.target
            && entry.request.host_id == request.host_id).then_some(entry)
    }

    pub fn created(&mut self, request: &NativeFeedbackRequest, feedback_id: i64, now: std::time::Instant) -> bool {
        if feedback_id <= 0 { return false; }
        let Some(entry) = self.entry_mut(request) else { return false; };
        entry.pending = false;
        entry.feedback_id = Some(feedback_id);
        entry.error = None;
        if matches!(request.target, NativeFeedbackTarget::Turn { .. }) {
            entry.active_rating = Some(request.rating.clone());
            if request.rating == "up" {
                entry.thanks_until = Some(now + std::time::Duration::from_millis(crate::apps::desktop::src::renderer::composables::useDesktopFeedback::FEEDBACK_THANKS_MS));
            }
        }
        true
    }

    pub fn updated(&mut self, request: &NativeFeedbackRequest, cancelled: bool, now: std::time::Instant) -> bool {
        let Some(entry) = self.entry_mut(request) else { return false; };
        entry.pending = false;
        entry.error = None;
        if cancelled {
            self.turns.remove(&request.target);
            if self.popover.as_ref() == Some(&request.target) { self.popover = None; }
        } else {
            entry.thanks_until = Some(now + std::time::Duration::from_millis(crate::apps::desktop::src::renderer::composables::useDesktopFeedback::FEEDBACK_THANKS_MS));
        }
        true
    }

    pub fn failed(&mut self, request: &NativeFeedbackRequest, previous_cancelled: bool, message: String) -> bool {
        let Some(entry) = self.entry_mut(request) else { return false; };
        entry.pending = false;
        entry.error = Some(message);
        entry.thanks_until = None;
        if previous_cancelled || entry.feedback_id.is_none() {
            entry.feedback_id = None;
            entry.active_rating = None;
        }
        true
    }

    pub fn expire_thanks(&mut self, now: std::time::Instant) -> bool {
        let mut changed = false;
        for entry in self.turns.values_mut() {
            if entry.thanks_until.is_some_and(|deadline| deadline <= now) { entry.thanks_until = None; changed = true; }
        }
        changed
    }

    pub fn clear(&mut self) {
        for entry in self.turns.values() { entry.request.cancel.abort(); }
        if let Some(entry) = &self.global { entry.request.cancel.abort(); }
        self.turns.clear();
        self.global = None;
        self.popover = None;
        self.account_identity = None;
    }
}

impl Drop for NativeFeedbackState {
    fn drop(&mut self) { self.clear(); }
}

pub enum BackendMsg {
    Session(SessionMessageOwner, Box<BackendMsg>),
    Ready(String),
    Sessions(Vec<SessionRow>),
    OpenApps(Vec<String>),
    Created(String),
    Turns(Vec<TurnLine>),
    WsFrame(Value),
    ReconcilePage(Value),
    Approval(Option<ApprovalInfo>),
    PendingInteractions(Vec<ApprovalInfo>),
    InteractionEnded(String),
    InteractionSettled(InteractionSubmissionReply),
    InteractionsReset(String),
    QuestionFailed,
    Queued(Vec<QueuedRow>),
    QueueActionSettled(QueueActionReply),
    Models(Vec<ModelInfo>),
    Status(String),
    Failed(String),
    CompactQueuedFailed(String, String, u8, std::time::Instant, String),
    LocalQueueFlushSettled(String, String, bool, String, bool),
    TerminalDirty,
    TerminalExited(String, String),
    TerminalActivity(Vec<TermActivityInfo>),
    OlderPage(Value, String),
    OlderFailed(String),
    Changes(Vec<ChangeRow>, String, Option<String>),
    ChangeDiff(String, String),
    Uploaded(AttachmentOrigin, UploadedFile),
    ShotFrameCaptured(Vec<u8>, u32, u32),
    ShotFrameFailed(String),
    UploadFailed(AttachmentOrigin, String),
    Undone(String, Vec<UploadedFile>),
    PromptSent(String, String),
    PromptPipelineReceipt(super::useKimiWebClient::NativePromptReceipt),
    ClientUiEvent(u64, String, String, Value),
    ClientQueueReceipt(u64, QueueActionReply),
    Agents(Vec<String>),
    AgentPage(String, Value),
    SettingsData(String, Value),
    SessionAdminPage(super::useSessionAdmin::SessionAdminRequest, Result<Value, String>),
    SessionAdminIds(super::useSessionAdmin::SessionAdminRequest, Result<Vec<super::useSessionAdmin::SessionAdminItem>, String>),
    SessionAdminAction(super::useSessionAdmin::SessionAdminRequest, Result<Value, String>),
    SettingsActionResult(String, Value),
    SettingsFailed(String, String),
    Warnings(Vec<String>),
    Operations(Vec<OperationRow>),
    PredictionReady(Option<String>, String, String),
    FeedbackCreated(NativeFeedbackRequest, i64),
    FeedbackUpdated(NativeFeedbackRequest, bool),
    FeedbackFailed(NativeFeedbackRequest, bool, String),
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
    OptimizedPrompt(u64, String, String),
    OptimizeFailed(u64, String, String),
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
    FolderDropped(AttachmentOrigin, String),
    FilesPickedCount(AttachmentOrigin, usize),
    OpenBrowserUrl(String),
    UserInfoReady(Option<Value>, bool, Option<i64>, String),
    ManagedWorkspacesReady(Vec<ManagedWorkspaceRow>, Option<String>, bool),
    ManagedWorkspaceSwitched(String, Option<String>, Value),
    ManagedWorkspaceSwitchFailed(Option<String>, Option<String>, Option<i64>),
    ClientConfig(String, Value),
    ResourceConfigItem(String, Option<Value>),
    ResourceConfigShown(String, String, bool),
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
    WorkspaceTrust(WorkspaceTrustReply),
    TaskList(String, String, Vec<TaskRow>),
    TaskUpdated(String, String, TaskRow),
    TaskOutput(String, String, String, i64, String),
    TaskOutputFailed(String, String, String),
    TaskCommandResult(String, String, String, String, i64, String),
    OccupiedBlocked(OccupiedPending),
    PermModeSettled(String, String, bool),
    UpdateStatusChanged(UpdateStatus),
    UpdateCheckOutcome(String, Option<String>, Option<String>),
    GoalOptimizeResult(u64, String, crate::packages::app_core::src::api::daemon::client::GoalOptimizeResult),
    GoalOptimizeFailed(u64, Option<i64>, String),
    GoalEdited(Result<Value, String>),
}
























impl UiCmd {
    pub fn is_session_navigation(&self) -> bool {
        matches!(self, Self::OpenSession(_) | Self::ClearSession | Self::NewSession(..)
            | Self::NewSessionIn(..) | Self::NewSessionWithText(..) | Self::NewSessionWithSkill(..)
            | Self::ForkSession(_) | Self::ForkSessionFrom(..) | Self::WorktreeOpenSession(_)
            | Self::SwitchManagedWorkspace(_))
    }

    pub fn into_owned_command(self) -> (Option<SessionNavigationRequest>, Option<SessionMessageOwner>, Self) {
        let mut command = self;
        let mut navigation = None;
        let mut owner = None;
        loop {
            match command {
                Self::Navigate(request, inner) => { navigation = Some(request); command = *inner; }
                Self::SessionOwned(scope, inner) => { owner = Some(scope); command = *inner; }
                command => return (navigation, owner, command),
            }
        }
    }

    pub fn FetchContextItem(session: String, agent: String, item: String) -> Self {
        let owner = session_snapshot_owner(&session, &agent, "context-detail", true);
        Self::FetchContextItemRequest(owner, session, agent, item)
    }

    pub fn RefreshContext(session: String, agent: String, roles: Vec<String>, offset: i64, count: i64, append: bool) -> Self {
        let owner = session_snapshot_owner(&session, &agent, "context", true);
        Self::RefreshContextRequest(owner, session, agent, roles, offset, count, append)
    }

    pub fn message_owner(&self, current: Option<&str>) -> Option<SessionMessageOwner> {
        let (session, agent) = match self {
            Self::Navigate(request, _) => return Some(request.owner.clone()),
            Self::SessionOwned(owner, _) => return Some(owner.clone()),
            Self::FetchContextItemRequest(owner, ..) | Self::RefreshContextRequest(owner, ..) => return Some(owner.clone()),
            Self::SideChatRefresh(session, agent) => return Some(session_snapshot_owner(session, agent, "turns", true)),
            Self::OccupiedConfirm(retry, _) => {
                let (OccupiedRetry::Prompt { id, .. } | OccupiedRetry::Compact { id, .. }
                    | OccupiedRetry::Undo { id, .. } | OccupiedRetry::ActivateSkill { id, .. }) = retry;
                return Some(SessionMessageOwner::new(id, "main"));
            }
            Self::OpenAgentView(session, agent)
            | Self::TaskStop(session, agent, _)
            | Self::TaskBackground(session, agent, _)
            | Self::TaskWatch(session, agent, _)
            | Self::TaskUnwatch(session, agent, _) => (session.as_str(), agent.as_str()),
            Self::SideChatSend(session, agent, ..)
            | Self::SideChatCancel(session, agent)
            | Self::SideChatClose(session, agent) => (session.as_str(), agent.as_str()),
            Self::OpenSession(session) | Self::SendPrompt(session, ..)
            | Self::CancelSession(session) | Self::SetPermMode(session, _)
            | Self::SetModel(session, _) | Self::SetModes(session, ..) | Self::ArchiveSession(session)
            | Self::RestoreSession(session) | Self::ForkSession(session)
            | Self::ForkSessionFrom(session, _) | Self::ProfileTitle(session, ..)
            | Self::LoadOlder(session, _) | Self::RefreshChanges(session)
            | Self::ChangeDiff(session, _) | Self::SteerQueued(session, _)
            | Self::AbortQueued(session, _) | Self::SteerNow(session, ..)
            | Self::FlushLocalQueued(_, session, ..) | Self::AbortPrompt(session, _)
            | Self::UndoTurn(session, ..) | Self::FetchWarnings(session)
            | Self::RefreshOperations(session) | Self::OperationUndo(session) | Self::OperationRedo(session) | Self::PredictNext(session, _)
            | Self::DeleteSession(session, ..) | Self::OpenInApp(session, ..)
            | Self::MoveSession(session, _) | Self::ReloadSession(session)
            | Self::CancelPrediction(session, ..) | Self::SessionMcpRefresh(session)
            | Self::SessionMcpDetail(session, _) | Self::SessionMcpReconnect(session, _)
            | Self::SetAgentConfig(session, _)
            | Self::GoalAndPrompt(session, ..) | Self::ActivatePluginCommand(session, ..)
            | Self::ActivateSkill(session, ..) | Self::OperationRestore(session, _)
            | Self::TakeoverSession(session) | Self::SetGoal(session, _)
            | Self::SetPlanMode(session, _) | Self::ExportSession(session)
            | Self::ExportZip(session) | Self::CronRefresh(session)
            | Self::CronAdd(session, ..) | Self::CronRemove(session, _)
            | Self::SetThinking(session, _) | Self::FetchSpec(session)
            | Self::SpecResume(session) | Self::FetchEnvironment(session)
            | Self::FetchChildren(session) | Self::WorktreeMoveSession(session, _)
            | Self::TurnFileChanges(session, _) | Self::TurnFileContent(session, ..)
            | Self::FsList(session, _) | Self::FsRead(session, _)
            | Self::FsSearch(session, _) | Self::FsGrep(session, _)
            | Self::RefreshGitStatus(session, _) | Self::FsDiff(session, _)
            | Self::FsOpen(session, _) | Self::FsReveal(session, _)
            | Self::FsMkdir(session, _) | Self::TurnDiffFetch(session, ..)
            | Self::RateEvaluate(session, _) | Self::RateReport(session, _)
            | Self::RateDelayRespond(session, ..) | Self::FetchHelloWorld(session)
            | Self::HelloWorldStage(session, _) | Self::HelloWorldWaive(session, _)
            | Self::FetchTower(session) | Self::ClearPlan(session) | Self::InitSession(session)
            | Self::EditSessionGoal(session, ..) | Self::FetchComposerSkills(session)
            | Self::CompactSession(session, _) | Self::CompactQueued(session, ..)
            | Self::GoalQueueRefresh(session) | Self::GoalQueueAdd(session, ..)
            | Self::GoalQueueRemove(session, _) | Self::GoalQueueMove(session, ..)
            | Self::GoalQueueEdit(session, ..) | Self::GoalQueuePromoteSet(session, _)
            | Self::GoalQueuePromoteRemove(session, _) | Self::GoalQueuePromoteRollback(session, _)
            | Self::GoalQueuePromotePrompt(session, _) | Self::SideChatOpen(session)
            | Self::GoalControl(session, ..) | Self::SessionWorktreeAction(session, ..) => (session.as_str(), "main"),
            _ => return None,
        };
        Some(SessionMessageOwner::new(session, agent))
    }
}

pub enum UiCmd {
    Navigate(SessionNavigationRequest, Box<UiCmd>),
    SessionOwned(SessionMessageOwner, Box<UiCmd>),
    ClearSession,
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
    PickFiles(AttachmentOrigin),
    PluginMcpToggle(String, String, bool),
    ClientConfigFetch(String),
    ResourceConfigFetch(String, String),
    ResourceConfigShown(String, String),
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
    QueueAction(QueueActionRequest),
    SteerNow(String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool),
    FlushLocalQueued(String, String, String, Vec<UploadedFile>, Vec<(String, String, String)>, bool, bool),
    AbortPrompt(String, String),
    UndoTurn(String, String, String, Vec<UploadedFile>),
    UploadFile(String, AttachmentOrigin),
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
    SessionAdminFetch(super::useSessionAdmin::SessionAdminRequest, super::useSessionAdmin::ListSessionsInput),
    SessionAdminSelectAll(super::useSessionAdmin::SessionAdminRequest, super::useSessionAdmin::ListSessionsInput),
    SessionAdminRun(super::useSessionAdmin::SessionAdminRequest, bool, Vec<String>),
    ReloadSession(String),
    CancelPrediction(String, String, String),
    FetchContextItemRequest(SessionMessageOwner, String, String, String),
    SessionMcpRefresh(String),
    SessionMcpDetail(String, String),
    SessionMcpReconnect(String, String),
    FeedbackUpdate(i64, Value),
    FeedbackUploadSession(i64, String),
    FeedbackUploadFile(i64, String, String),
    TurnFeedback(NativeFeedbackRequest),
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
    FetchMedia(String, AttachmentOrigin),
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
    OptimizePrompt {
        session_id: String,
        seq: u64,
        text: String,
        recent_turns: Vec<String>,
        timeout_ms: Option<u64>,
        cancellation: crate::packages::app_core::src::api::daemon::http::HttpCancellation,
    },
    CancelOptimizePrompt(String, u64),
    OptimizeGoal(
        String,
        String,
        Option<String>,
        Option<Vec<crate::packages::app_core::src::api::daemon::client::GoalOptimizeAnswer>>,
        u64,
    ),
    EditSessionGoal(String, String, Option<String>),
    ScreenshotAttach(AttachmentOrigin),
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
    FetchWorkspaceTrust(WorkspaceTrustRequest),
    SetWorkspaceTrust(WorkspaceTrustRequest, bool),
    SetModes(String, Option<bool>, Option<bool>),
    ScreenshotAttachRegion(i32, i32, i32, i32, AttachmentOrigin),
    ScreenshotCaptureFrame(i32, i32, i32, i32),
    SubmitFeedback(NativeFeedbackRequest, String, bool, String),
    LocalPrefsSet(String, String, Value),
    SettingsFetch(String),
    SettingsAction(String, String, String, Option<Value>),
    RefreshContextRequest(SessionMessageOwner, String, String, Vec<String>, i64, i64, bool),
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

#[cfg(test)]
mod session_boundary_regressions {
    use super::*;

    fn pending(id: &str) -> ApprovalInfo {
        ApprovalInfo { iid: id.into(), kind: "approval".into(), summary: String::new(), agent_id: "worker".into(), request: json!({}) }
    }

    #[core::prelude::v1::test]
    fn navigation_sender_invalidates_older_create_open_and_clear_requests() {
        let (tx, rx) = channel();
        let sender = DesktopCommandSender::new(tx);
        sender.send(UiCmd::NewSession(false, false, None)).unwrap();
        let (create, _, _) = rx.recv().unwrap().into_owned_command();
        let create = create.unwrap();
        assert!(create.owner.is_live());
        sender.send(UiCmd::OpenSession("selected-b".into())).unwrap();
        let (open, _, _) = rx.recv().unwrap().into_owned_command();
        let open = open.unwrap();
        assert!(!create.owner.is_live());
        let committed = std::cell::Cell::new(false);
        assert!(create.commit(|| committed.set(true)).is_none());
        assert!(!committed.get());
        assert!(open.owner.is_live());
        sender.send(UiCmd::ClearSession).unwrap();
        let (clear, _, _) = rx.recv().unwrap().into_owned_command();
        assert!(!open.owner.is_live());
        assert!(clear.unwrap().owner.is_live());
    }

    #[core::prelude::v1::test]
    fn every_created_command_captures_navigation_without_dropping_payloads() {
        let (tx, rx) = channel();
        let sender = DesktopCommandSender::new(tx);
        for command in [
            UiCmd::NewSession(false, true, Some(("branch".into(), true, false))),
            UiCmd::NewSessionIn("/workspace".into(), true, false, None),
            UiCmd::NewSessionWithText("keep text".into(), vec![], vec![("skill".into(), "/skills/one".into(), "args".into())], true, false, None),
            UiCmd::NewSessionWithSkill("keep-skill".into(), "/skills/one".into(), Some("keep args".into()), false, true, None),
            UiCmd::ForkSession("source".into()), UiCmd::ForkSessionFrom("source".into(), 17), UiCmd::WorktreeOpenSession("/worktree".into()),
        ] {
            sender.send(command).unwrap();
            let (navigation, _, command) = rx.recv().unwrap().into_owned_command();
            assert!(navigation.unwrap().owner.is_live());
            assert!(command.is_session_navigation());
            match command {
                UiCmd::NewSessionWithText(text, _, skills, swarm, tower, _) => {
                    assert_eq!(text, "keep text");
                    assert_eq!(skills, vec![("skill".to_string(), "/skills/one".to_string(), "args".to_string())]);
                    assert!(swarm && !tower);
                }
                UiCmd::NewSessionWithSkill(name, path, args, swarm, tower, _) => {
                    assert_eq!((name.as_str(), path.as_str(), args.as_deref()), ("keep-skill", "/skills/one", Some("keep args")));
                    assert!(!swarm && tower);
                }
                UiCmd::ForkSessionFrom(source, ordinal) => assert_eq!((source.as_str(), ordinal), ("source", 17)),
                _ => {}
            }
        }
    }

    #[core::prelude::v1::test]
    fn set_modes_failure_is_owned_by_its_session_after_selection_changes() {
        let owner = UiCmd::SetModes("session-a".into(), Some(true), Some(false)).message_owner(Some("session-b")).unwrap();
        assert_eq!(owner.session_id, "session-a");
        let (tx, rx) = channel();
        SessionBackendSender::new(tx, Some(owner)).send(BackendMsg::Failed("mode failed".into())).unwrap();
        let BackendMsg::Session(owner, message) = rx.recv().unwrap() else { panic!("missing mode owner"); };
        let mut store = SessionEventStore::default();
        assert!(!store.accept(&owner, &message, Some("session-b"), "main"));
        assert!(store.accept(&owner, &message, Some("session-a"), "main"));
    }

    #[core::prelude::v1::test]
    fn every_interaction_command_uses_captured_session_instead_of_dispatcher_current() {
        let (tx, rx) = channel();
        let sender = DesktopCommandSender::new(tx).session("approval-owner");
        for command in [
            UiCmd::Approve("i".into(), true), UiCmd::ApproveSession("i".into()),
            UiCmd::ApproveFeedback("i".into(), "keep feedback".into()),
            UiCmd::ApproveExt("i".into(), false, Some("keep feedback".into()), Some("Revise".into())),
            UiCmd::QuestionAnswer("i".into(), json!({ "q": { "kind": "other", "text": "keep answer" } }), "manual".into()),
            UiCmd::QuestionDismiss("i".into()),
        ] {
            assert!(command.message_owner(Some("wrong-session")).is_none());
            sender.send(command).unwrap();
            let (_, owner, command) = rx.recv().unwrap().into_owned_command();
            let owner = owner.unwrap();
            assert_eq!(owner.session_id, "approval-owner");
            assert!(owner.agent_id.is_empty());
            assert!(command.message_owner(Some("wrong-session")).is_none());
        }
    }

    #[core::prelude::v1::test]
    fn interaction_failure_keeps_pending_feedback_and_releases_only_matching_busy_state() {
        let owner = SessionMessageOwner::new("approval-owner", "");
        let mut store = SessionEventStore::default();
        let pending = pending("pending-a");
        store.record(&owner, &BackendMsg::Approval(Some(pending.clone())));
        let reply = InteractionSubmissionReply { interaction_id: pending.iid.clone(), result: Err("offline".into()), feedback: Some("keep this draft".into()) };
        let message = BackendMsg::InteractionSettled(reply.clone());
        assert!(!store.accept(&owner, &message, Some("session-b"), "main"));
        assert!(store.accept(&owner, &message, Some("approval-owner"), "worker"));
        assert!(store.accept(&owner, &message, Some("approval-owner"), "main"));
        assert_eq!(store.sessions["approval-owner"].interactions.len(), 1);
        let mut approving = true;
        let mut action = "feedback".to_string();
        let mut question_busy = "answer".to_string();
        assert!(reply.settle_pending(Some(&pending), &mut approving, &mut action, &mut question_busy));
        assert!(!approving && action.is_empty() && question_busy.is_empty());
        assert_eq!(reply.feedback.as_deref(), Some("keep this draft"));
        let restored = store.sessions["approval-owner"].interaction_reply.as_ref().unwrap();
        assert!(restored.applies_to(Some(&pending)));
        assert_eq!(restored.feedback.as_deref(), Some("keep this draft"));
        let other = self::pending("pending-b");
        approving = true;
        action = "approve".into();
        assert!(!reply.settle_pending(Some(&other), &mut approving, &mut action, &mut question_busy));
        assert!(approving && action == "approve");
    }

    #[core::prelude::v1::test]
    fn successful_interaction_settlement_removes_only_its_pending_interaction() {
        let owner = SessionMessageOwner::new("approval-owner", "");
        let mut store = SessionEventStore::default();
        store.record(&owner, &BackendMsg::Approval(Some(pending("a"))));
        store.record(&owner, &BackendMsg::Approval(Some(pending("b"))));
        store.record(&owner, &BackendMsg::InteractionSettled(InteractionSubmissionReply { interaction_id: "a".into(), result: Err("offline".into()), feedback: Some("keep draft".into()) }));
        let message = BackendMsg::InteractionSettled(InteractionSubmissionReply { interaction_id: "a".into(), result: Ok(()), feedback: None });
        assert!(store.accept(&owner, &message, Some("approval-owner"), "worker"));
        assert_eq!(store.sessions["approval-owner"].interactions.iter().map(|info| info.iid.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(store.sessions["approval-owner"].interaction_reply.is_none());
    }
}

#[cfg(test)]
mod native_feedback_regressions {
    use super::*;

    fn target(session: &str, turn: &str, reply: &str) -> NativeFeedbackTarget {
        NativeFeedbackTarget::Turn { session_id: session.into(), turn_id: turn.into(), reply_id: reply.into() }
    }

    #[core::prelude::v1::test]
    fn delayed_turn_and_global_feedback_results_keep_distinct_targets() {
        let mut state = NativeFeedbackState::default();
        let a = target("session-a", "turn", "reply");
        let b = target("session-b", "turn", "reply");
        let first = state.begin_turn(a.clone(), "up", None).unwrap();
        let second = state.begin_turn(b.clone(), "down", Some("remote".into())).unwrap();
        let global = state.begin_global(Some("session-b".into()), Some("remote".into())).unwrap();
        let now = std::time::Instant::now();
        assert!(state.created(&second, 202, now));
        assert!(state.created(&global, 303, now));
        assert!(state.created(&first, 101, now));
        assert_eq!(state.entry(&a).unwrap().feedback_id, Some(101));
        assert_eq!(state.entry(&b).unwrap().feedback_id, Some(202));
        assert_eq!(state.global.as_ref().unwrap().feedback_id, Some(303));
        assert_eq!(state.entry(&a).unwrap().active_rating.as_deref(), Some("up"));
        assert_eq!(state.entry(&b).unwrap().active_rating.as_deref(), Some("down"));
        assert!(!state.created(&first, 999, now));
        assert!(!state.failed(&first, false, "late failure".into()));
    }

    #[core::prelude::v1::test]
    fn feedback_pending_cancel_failure_retry_and_thanks_expiry_are_owned() {
        let mut state = NativeFeedbackState::default();
        let target = target("session", "turn", "reply");
        let first = state.begin_turn(target.clone(), "up", None).unwrap();
        assert!(state.begin_turn(target.clone(), "up", None).is_none());
        assert!(state.begin_turn(target.clone(), "down", None).is_none());
        let now = std::time::Instant::now();
        assert!(state.created(&first, 17, now));
        assert!(!state.expire_thanks(now + std::time::Duration::from_millis(1999)));
        assert!(state.expire_thanks(now + std::time::Duration::from_millis(2000)));
        assert_eq!(state.entry(&target).unwrap().active_rating.as_deref(), Some("up"));
        let cancelling = state.begin_turn(target.clone(), "up", None).unwrap();
        assert!(matches!(cancelling.action, NativeFeedbackAction::Rating { previous_id: Some(17), cancel_only: true }));
        assert!(state.failed(&cancelling, false, "retry cancellation".into()));
        assert_eq!(state.entry(&target).unwrap().feedback_id, Some(17));
        let retry = state.begin_turn(target.clone(), "up", None).unwrap();
        assert!(retry.generation > cancelling.generation);
        assert!(!state.updated(&cancelling, true, now));
        assert!(state.updated(&retry, true, now));
        assert!(state.entry(&target).is_none());
        let fresh = state.begin_turn(target.clone(), "down", None).unwrap();
        assert!(state.failed(&fresh, false, "creation failed".into()));
        let retried = state.begin_turn(target.clone(), "down", None).unwrap();
        assert!(!state.created(&fresh, 88, now));
        assert!(state.created(&retried, 89, now));
    }

    #[core::prelude::v1::test]
    fn feedback_details_and_owner_changes_preserve_the_matching_record() {
        let mut state = NativeFeedbackState::default();
        let target = target("session", "turn", "reply");
        let first = state.begin_turn(target.clone(), "down", Some("host-a".into())).unwrap();
        let now = std::time::Instant::now();
        assert!(state.created(&first, 7, now));
        let details = state.begin_details(&target, json!({ "kind": "details", "reasons": ["incorrect"] })).unwrap();
        assert!(state.begin_details(&target, json!({})).is_none());
        assert!(state.failed(&details, false, "try again".into()));
        assert_eq!(state.entry(&target).unwrap().feedback_id, Some(7));
        let retry = state.begin_details(&target, json!({ "kind": "details" })).unwrap();
        assert!(state.updated(&retry, false, now));
        assert!(state.entry(&target).unwrap().thanks_until.is_some());
        let owners = std::collections::HashMap::from([("session".into(), Some("host-b".into()))]);
        assert!(state.reconcile_owners(&owners));
        assert!(first.cancel.is_aborted());
        assert!(state.entry(&target).is_none());
        assert!(!state.created(&first, 99, now));
    }

    #[core::prelude::v1::test]
    fn cleared_feedback_scope_cancels_requests_and_late_results() {
        let mut state = NativeFeedbackState::default();
        let target = target("session", "turn", "reply");
        let first = state.begin_turn(target.clone(), "down", None).unwrap();
        let global = state.begin_global(None, None).unwrap();
        state.clear();
        assert!(first.cancel.is_aborted());
        assert!(global.cancel.is_aborted());
        let next = state.begin_turn(target.clone(), "up", None).unwrap();
        assert!(next.generation > first.generation);
        assert!(!state.created(&first, 71, std::time::Instant::now()));
        assert!(state.created(&next, 72, std::time::Instant::now()));
    }
}

#[cfg(test)]
mod workspace_trust_cache_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn workspace_trust_cache_binds_drafts_without_overwriting_newer_workspace_results() {
        let draft = WorkspaceTrustTarget::new("/project".into(), None, None);
        let registered = WorkspaceTrustTarget::new("/project".into(), Some("workspace".into()), None);
        let mut cache = WorkspaceTrustState::default();
        let read = cache.begin(draft.clone()).unwrap();
        let revoke = cache.begin(registered.clone()).unwrap();
        assert!(cache.settle(&WorkspaceTrustReply { request: revoke, workspace_id: Some("workspace".into()), result: Ok(false) }));
        assert!(!cache.settle(&WorkspaceTrustReply { request: read.clone(), workspace_id: Some("workspace".into()), result: Ok(true) }));
        assert_eq!(cache.key(&draft), registered.key());
        assert_eq!(cache.trusted.get(&cache.key(&draft)), Some(&false));
        let retry = cache.begin(draft.clone()).unwrap();
        assert_eq!(retry.target, registered);
        assert!(!cache.settle(&WorkspaceTrustReply { request: read, workspace_id: Some("workspace".into()), result: Ok(true) }));
        assert_eq!(cache.pending.get(&cache.key(&draft)), Some(&retry.seq));
        assert!(cache.settle(&WorkspaceTrustReply { request: retry, workspace_id: Some("workspace".into()), result: Err("offline".into()) }));
        assert!(cache.trusted.get(&cache.key(&draft)).is_none());
        assert_eq!(cache.errors.get(&cache.key(&draft)).map(String::as_str), Some("offline"));
        assert!(cache.pending.is_empty());
    }

    #[core::prelude::v1::test]
    fn workspace_trust_cache_keeps_explicit_ids_and_hosts_separate() {
        let targets = [
            WorkspaceTrustTarget::new("/project".into(), Some("one".into()), None),
            WorkspaceTrustTarget::new("/project".into(), Some("two".into()), None),
            WorkspaceTrustTarget::new("/project".into(), Some("one".into()), Some("ssh".into())),
        ];
        let mut cache = WorkspaceTrustState::default();
        let requests: Vec<_> = targets.iter().map(|target| cache.begin(target.clone()).unwrap()).collect();
        for (index, request) in requests.into_iter().enumerate() {
            assert!(cache.settle(&WorkspaceTrustReply { workspace_id: request.target.workspace_id.clone(), request, result: Ok(index == 0) }));
        }
        assert_eq!(cache.trusted.get(&targets[0].key()), Some(&true));
        assert_eq!(cache.trusted.get(&targets[1].key()), Some(&false));
        assert_eq!(cache.trusted.get(&targets[2].key()), Some(&false));
    }
}
