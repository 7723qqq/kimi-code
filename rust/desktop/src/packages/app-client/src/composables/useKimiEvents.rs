//! Port of `packages/app-client/src/composables/useKimiEvents.ts` (384 lines).
//!
//! Full event routing engine: host-account events, workspace lifecycle &
//! skill-root diffing, baseline run tracking, interaction notifications,
//! connection-change side effects, and conversation frame dispatch.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useKimiEvents.ts";
pub const TS_LINES: usize = 384;

pub const TS_FUNCTIONS: &[&str] = &["useKimiEvents"];

pub const MAIN_AGENT_ID: &str = "main";
pub const MAX_RECONNECT_DURATION_MS: u64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAccountEventAction {
    LoadModelsAndAccount,
    UpdateDefaultModelAndAccount,
    Handled,
    Ignored,
}

pub fn apply_host_account_event_action(event_type: &str) -> HostAccountEventAction {
    match event_type {
        "modelCatalogChanged" => HostAccountEventAction::LoadModelsAndAccount,
        "configChanged" => HostAccountEventAction::UpdateDefaultModelAndAccount,
        "pluginsChanged" | "capabilityChanged" => HostAccountEventAction::Handled,
        _ => HostAccountEventAction::Ignored,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionChangeAction {
    ForgetProfileRevisions,
    MarkConnected,
    ForgetConfigWarnings,
    TrackRestored,
    AwaitQueueSnapshots,
    DismissWsError,
    RefreshServerMetaAndPreferences,
    FlushPendingSideChatCloses,
    ReloadWorkspacesAndReconcile,
    MarkDisconnected,
}

pub fn connection_change_actions(
    connected: bool,
    disconnected_at_present: bool,
    connection_generation: u64,
) -> Vec<ConnectionChangeAction> {
    if connected {
        let mut actions = vec![ConnectionChangeAction::ForgetProfileRevisions];
        actions.push(ConnectionChangeAction::MarkConnected);
        if disconnected_at_present {
            actions.push(ConnectionChangeAction::ForgetConfigWarnings);
            actions.push(ConnectionChangeAction::TrackRestored);
        }
        actions.push(ConnectionChangeAction::AwaitQueueSnapshots);
        actions.push(ConnectionChangeAction::DismissWsError);
        actions.push(ConnectionChangeAction::RefreshServerMetaAndPreferences);
        actions.push(ConnectionChangeAction::FlushPendingSideChatCloses);
        if connection_generation > 1 {
            actions.push(ConnectionChangeAction::ReloadWorkspacesAndReconcile);
        }
        actions
    } else {
        vec![ConnectionChangeAction::MarkDisconnected]
    }
}

pub fn should_refresh_session_row_after_work(
    was_main_turn_active: bool,
    had_external_owner: bool,
    main_turn_active: bool,
    busy: bool,
) -> bool {
    (!main_turn_active || !busy) && (was_main_turn_active || had_external_owner)
}

pub fn is_closed_side_chat_request(requested_agent_id: Option<&str>, closed: bool) -> bool {
    requested_agent_id.is_some() && closed
}

pub fn is_baseline_tracked_work_event(event_type: &str) -> bool {
    event_type == "sessionWorkChanged"
}

pub fn is_interaction_event(event_type: &str) -> bool {
    matches!(
        event_type,
        "approvalRequested" | "questionRequested" | "interactionEnded" | "interactionsReset"
    )
}

pub fn clamp_reconnect_duration_ms(now_ms: u64, disconnected_at_ms: u64) -> u64 {
    now_ms.saturating_sub(disconnected_at_ms).min(MAX_RECONNECT_DURATION_MS)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KimiEventMeta {
    pub session_id: String,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub main_turn_active: bool,
    pub external_owner: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSummary {
    pub id: String,
    pub root: String,
    pub additional_dirs: Vec<String>,
}

pub fn workspace_roots_changed(
    previous: Option<&WorkspaceSummary>,
    next: &WorkspaceSummary,
) -> bool {
    let Some(prev) = previous else {
        return true;
    };
    prev.root != next.root
        || prev.additional_dirs.len() != next.additional_dirs.len()
        || prev
            .additional_dirs
            .iter()
            .zip(next.additional_dirs.iter())
            .any(|(a, b)| a != b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingEventSource {
    Work,
    Interaction,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionWorkBaselineRun {
    pub work_event_sessions: HashSet<String>,
    pub title_event_sessions: HashSet<String>,
    pub pending_event_source_by_session: HashMap<String, PendingEventSource>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KimiEventPayload {
    pub event_type: String,
    pub session_id: Option<String>,
    pub workspace_id: Option<String>,
    pub root: Option<String>,
    pub agent_id: Option<String>,
    pub interaction_id: Option<String>,
    pub busy: bool,
    pub main_turn_active: Option<bool>,
    pub external_owner: Option<String>,
    pub pending_interaction: Option<Value>,
    pub title: Option<String>,
    pub default_model: Option<String>,
    pub changed_fields: Vec<String>,
    pub warnings: Option<Vec<Value>>,
    pub revision: Option<i64>,
    pub changed: Vec<String>,
    pub hosts: Vec<Value>,
    pub workspace: Option<WorkspaceSummary>,
    pub raw: Value,
}

impl KimiEventPayload {
    pub fn of_type(event_type: &str) -> Self {
        Self {
            event_type: event_type.to_string(),
            session_id: None,
            workspace_id: None,
            root: None,
            agent_id: None,
            interaction_id: None,
            busy: false,
            main_turn_active: None,
            external_owner: None,
            pending_interaction: None,
            title: None,
            default_model: None,
            changed_fields: Vec::new(),
            warnings: None,
            revision: None,
            changed: Vec::new(),
            hosts: Vec::new(),
            workspace: None,
            raw: Value::Null,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConversationFrame {
    pub frame_type: String,
    pub turn_id: Option<String>,
    pub has_set_fields: bool,
    pub raw: Value,
}

pub trait KimiEventsHost {
    fn sessions(&self) -> &[SessionSummary];
    fn workspace(&self, workspace_id: &str) -> Option<&WorkspaceSummary>;
    fn session_belongs_to_workspace(&self, session: &SessionSummary, workspace_id: &str) -> bool;
    fn chat_host_id(&self, session_id: &str) -> Option<String>;
    fn is_user_watching(&self, session_id: &str) -> bool;
    fn is_closed_side_chat_agent(&self, session_id: &str, agent_id: &str) -> bool;
    fn has_failed_skills_refresh(&self, workspace: &WorkspaceSummary) -> bool;
    fn has_loaded_main_conversation(&self, session_id: &str) -> bool;
    fn main_conversation_has_turn(&self, session_id: &str, turn_id: &str) -> bool;
    fn mark_interaction_notified(&mut self, session_id: &str, interaction_id: &str) -> bool;
    fn clear_interaction_notified(&mut self, session_id: &str, interaction_id: &str);
    fn now_ms(&self) -> u64;
    fn connection_generation(&self) -> u64;

    fn apply_ui_preferences_event(&mut self, revision: Option<i64>, changed: &[String]);
    fn load_active_host_models(&mut self, host_id: &str);
    fn load_host_account(&mut self, host_id: &str);
    fn set_host_default_model(&mut self, host_id: &str, model: Option<&str>);
    fn apply_hosts_snapshot(&mut self, hosts: &[Value]) -> Vec<String>;
    fn load_workspaces(&mut self);
    fn load_host_sessions(&mut self, host_id: &str);
    fn refresh_active_host_workspace(&mut self, host_id: &str);
    fn apply_session_deleted_locally(&mut self, session_id: &str);
    fn apply_remote_session_archived(&mut self, session_id: &str, workspace_id: Option<&str>) -> bool;
    fn apply_remote_session_restored(&mut self, session_id: &str);
    fn notify_session_destroyed(&mut self, session_id: &str);
    fn forget_workspace_skill_roots(&mut self, workspace_id: &str);
    fn notify_workspace_destroyed(&mut self, workspace_id: &str, root: Option<&str>, session_ids: &[String]);
    fn unpin_workspace(&mut self, workspace_id: &str);
    fn apply_workspace_event(&mut self, event: &KimiEventPayload);
    fn refresh_skills_for_roots(&mut self, next: &WorkspaceSummary, previous: Option<&WorkspaceSummary>);
    fn notify_plugins_shelf_event(&mut self, event: &KimiEventPayload) -> bool;
    fn note_session_event(&mut self, session_id: &str);
    fn bump_external_owner_epoch(&mut self, session_id: &str);
    fn reduce_and_commit_event(&mut self, event: &KimiEventPayload, session_id: &str);
    fn note_config_write(&mut self, default_model: Option<&str>, warnings: Option<&[Value]>, refresh_meta: bool);
    fn check_auth(&mut self);
    fn load_models_and_providers(&mut self);
    fn note_last_turn_reason_change(&mut self, session_id: &str);
    fn prune_settled_optimistic_prompts(&mut self, session_id: &str);
    fn note_pool_insert(&mut self, session_id: &str);
    fn schedule_session_row_refresh(&mut self, session_id: &str);
    fn on_approval_requested(&mut self, session_id: &str, event: &KimiEventPayload);
    fn on_question_requested(&mut self, session_id: &str, event: &KimiEventPayload);
    fn trace_key_event(&mut self, event: &str, info: Value);
    fn push_ws_error(&mut self, message: &str);
    fn forget_profile_revisions_for_host(&mut self, host_id: Option<&str>);
    fn mark_connected(&mut self) -> Option<u64>;
    fn mark_disconnected(&mut self) -> bool;
    fn forget_config_warnings(&mut self);
    fn track(&mut self, event: &str, properties: Value);
    fn await_queue_snapshots(&mut self);
    fn dismiss_ws_error(&mut self);
    fn refresh_server_meta_and_preferences(&mut self);
    fn flush_pending_side_chat_closes(&mut self);
    fn reconcile_session_work_after_reconnect(&mut self);
    fn handle_auxiliary_conversation_frame(&mut self, session_id: &str, agent_id: &str, frame: &ConversationFrame);
    fn handle_main_conversation_frame(&mut self, session_id: &str, agent_id: &str, frame: &ConversationFrame);
    fn auto_open_mcp(&mut self, session_id: &str, frame: &ConversationFrame, allow_open: bool);
    fn baseline_run_mut(&mut self) -> Option<&mut SessionWorkBaselineRun>;
}

use crate::packages::app_client::src::{client::{app_types::{BackendMsg, DesktopCommandSender, UiCmd}, usePromptPipeline::DesktopPipelineState, session_lifecycle::SessionLifecycle}, stores};
use std::sync::{Arc, Mutex, mpsc::Sender};

#[derive(Default)]
pub struct DesktopKimiEventsHost {
    pub epoch: u64,
    pub commands: Option<DesktopCommandSender>,
    pub schedule: Option<super::useStoreHooks::ClientReadScheduler>,
    pub messages: Option<Sender<BackendMsg>>,
    pub state: Arc<Mutex<DesktopPipelineState>>,
    pub sessions_list: Vec<SessionSummary>,
    pub workspaces: HashMap<String, WorkspaceSummary>,
    pub notified: std::collections::BTreeSet<(String, String)>,
    pub baseline: Option<SessionWorkBaselineRun>,
    pub ws_errors: Vec<String>,
    pub lifecycle: SessionLifecycle,
    pub user_watching: bool,
    config_warning_keys: HashSet<String>,
}

impl DesktopKimiEventsHost {
    pub fn refresh_snapshot(&mut self) {
        self.sessions_list = stores::sessions::sessions_store_snapshot().sessions.into_iter().map(|session| SessionSummary {
            id: session.id, workspace_id: (!session.workspaceId.is_empty()).then_some(session.workspaceId), title: Some(session.title),
            main_turn_active: session.mainTurnActive, external_owner: (!session.externalOwner.clientIdentity.is_empty()).then_some(session.externalOwner.clientIdentity),
        }).collect();
        self.workspaces = stores::workspaces::workspacesStore().workspaces().into_iter().map(|workspace| (workspace.id.clone(), WorkspaceSummary { id: workspace.id, root: workspace.root, additional_dirs: workspace.additionalDirs })).collect();
    }
    fn read(&self, method: &str, params: Value) { if let Some(schedule) = &self.schedule { schedule(method, params); } }
    fn dispatch(&self, command: UiCmd) {
        if let Some(commands) = &self.commands { if let Err(error) = commands.send(command) { stores::warnings::push_shared_operation_failure("event", &error.to_string(), None); } }
    }
    fn emit(&self, kind: &str, sid: &str, payload: Value) {
        if let Some(messages) = &self.messages { if let Err(error) = messages.send(BackendMsg::ClientUiEvent(self.epoch, kind.into(), sid.into(), payload)) {
            crate::apps::desktop::src::main::diagnostics::log::log_info(&format!("desktop event delivery: {error}"));
        } }
    }
    fn commit_frame(&mut self, sid: &str, aid: &str, frame: &ConversationFrame) {
        use crate::packages::app_core::src::conversation::reducer::{ConversationView, apply_conversation_frame, merge_latest_page};
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let key = if aid == MAIN_AGENT_ID { sid.to_string() } else { format!("{sid}\n{aid}") };
        let page = state.conversations.get(&key).cloned().unwrap_or_else(|| json!({}));
        let old = ConversationView { turns: page.get("turns").and_then(Value::as_array).cloned().unwrap_or_default(),
            hasMore: page.get("hasMore").or_else(|| page.get("has_more")).and_then(Value::as_bool).unwrap_or(false), modelContext: page.get("modelContext").cloned() };
        let view = if frame.frame_type == "turns" { merge_latest_page(&old, &frame.raw) } else { apply_conversation_frame(&old, &frame.raw) };
        if aid == MAIN_AGENT_ID { state.running.insert(sid.into(), view.turns.last().and_then(|turn| turn.get("status")).and_then(Value::as_str) == Some("running")); }
        state.conversations.insert(key, json!({ "turns": view.turns, "hasMore": view.hasMore, "modelContext": view.modelContext }));
    }
    pub fn observe(&mut self, sid: &str, aid: &str, host_id: Option<&str>, frame: &Value) {
        self.refresh_snapshot();
        let kind = frame.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "queue" && aid == MAIN_AGENT_ID {
            let Some(entries) = frame.get("inputs").and_then(Value::as_array) else { return; };
            let entries = entries.iter().map(|entry| {
                let mut mapped = entry.clone();
                mapped["promptId"] = entry.get("prompt_id").cloned().unwrap_or(Value::Null);
                if let Some(content) = entry.get("content").and_then(Value::as_array) {
                    mapped["content"] = json!(content.iter().map(crate::packages::app_core::src::api::daemon::mappers::to_app_prompt_content_value).collect::<Vec<_>>());
                }
                if let Some(metadata) = entry.get("client_metadata") { mapped["metadata"] = metadata.clone(); }
                mapped
            }).collect();
            let canceled = frame.get("canceled_prompt_ids").and_then(Value::as_array).into_iter().flatten().filter_map(|id| id.as_str().map(str::to_string)).collect::<Vec<_>>();
            stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).set_queue(sid, entries, &canceled);
            return;
        }
        if kind == "turns" || kind.starts_with("turn.") || kind.starts_with("item.") || kind == "turns.removed" {
            let conversation = ConversationFrame { frame_type: kind.into(), turn_id: frame.get("turn_id").and_then(Value::as_str).map(str::to_string), has_set_fields: frame.get("set").is_some(), raw: frame.clone() };
            on_conversation(self, sid, aid, &conversation); return;
        }
        let mapped = if kind == "interaction" {
            let pending = frame.get("status").and_then(Value::as_str) == Some("pending");
            json!({ "type": if !pending { "interactionEnded" } else if frame.get("kind").and_then(Value::as_str) == Some("question") { "questionRequested" } else { "approvalRequested" },
                "sessionId": sid, "agentId": aid, "interactionId": frame.get("interaction_id"), "request": frame.get("request") })
        } else { crate::packages::app_core::src::api::daemon::mappers::to_app_event_from_value(frame) };
        if mapped.get("type").and_then(Value::as_str) == Some("unknown") { return; }
        let string = |key: &str| mapped.get(key).and_then(Value::as_str).map(str::to_string);
        let strings = |key: &str| mapped.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(|value| value.as_str().map(str::to_string)).collect();
        let mut event = KimiEventPayload::of_type(mapped.get("type").and_then(Value::as_str).unwrap_or(""));
        event.session_id = string("sessionId").or_else(|| mapped.get("session").and_then(|session| session.get("id")).and_then(Value::as_str).map(str::to_string));
        event.workspace_id = string("workspaceId"); event.root = string("root"); event.agent_id = string("agentId"); event.interaction_id = string("interactionId");
        event.busy = mapped.get("busy").and_then(Value::as_bool).unwrap_or(false); event.main_turn_active = mapped.get("mainTurnActive").and_then(Value::as_bool);
        event.external_owner = mapped.get("externalOwner").filter(|owner| !owner.is_null()).map(Value::to_string);
        event.pending_interaction = mapped.get("pendingInteraction").cloned(); event.title = string("title");
        event.default_model = mapped.get("config").and_then(|config| config.get("defaultModel")).and_then(Value::as_str).map(str::to_string);
        event.changed_fields = strings("changedFields"); event.changed = strings("changed"); event.revision = mapped.get("revision").and_then(Value::as_i64);
        event.warnings = mapped.get("warnings").and_then(Value::as_array).cloned(); event.hosts = mapped.get("hosts").and_then(Value::as_array).cloned().unwrap_or_default();
        event.workspace = mapped.get("workspace").and_then(|workspace| super::super::client::useKimiWebClient::app_workspace_from_value(workspace).ok()).map(|workspace| WorkspaceSummary { id: workspace.id, root: workspace.root, additional_dirs: workspace.additionalDirs });
        event.raw = mapped;
        let target = event.session_id.clone().unwrap_or_else(|| sid.into());
        on_event(self, &event, &KimiEventMeta { session_id: target, host_id: host_id.map(str::to_string) });
    }
}

impl KimiEventsHost for DesktopKimiEventsHost {
    fn sessions(&self) -> &[SessionSummary] { &self.sessions_list }
    fn workspace(&self, wid: &str) -> Option<&WorkspaceSummary> { self.workspaces.get(wid) }
    fn session_belongs_to_workspace(&self, session: &SessionSummary, wid: &str) -> bool { session.workspace_id.as_deref() == Some(wid) }
    fn chat_host_id(&self, sid: &str) -> Option<String> { stores::sessions::sessions_store_snapshot().sessions.into_iter().find(|session| session.id == sid).and_then(|session| (!session.hostId.is_empty()).then_some(session.hostId)) }
    fn is_user_watching(&self, sid: &str) -> bool { self.user_watching && stores::sessions::active_session_id().as_deref() == Some(sid) }
    fn is_closed_side_chat_agent(&self, sid: &str, aid: &str) -> bool { self.state.lock().unwrap_or_else(|error| error.into_inner()).closed_side_chats.contains(&(sid.into(), aid.into())) }
    fn has_failed_skills_refresh(&self, workspace: &WorkspaceSummary) -> bool { !stores::models::models_store().skills_fetched_by_workspace().contains(&workspace.id) }
    fn has_loaded_main_conversation(&self, sid: &str) -> bool { self.state.lock().unwrap_or_else(|error| error.into_inner()).conversations.contains_key(sid) }
    fn main_conversation_has_turn(&self, sid: &str, tid: &str) -> bool { self.state.lock().unwrap_or_else(|error| error.into_inner()).conversations.get(sid).and_then(|page| page.get("turns")).and_then(Value::as_array).is_some_and(|turns| turns.iter().any(|turn| turn.get("turn_id").and_then(Value::as_str) == Some(tid))) }
    fn mark_interaction_notified(&mut self, sid: &str, iid: &str) -> bool {
        if self.notified.len() >= 4096 { self.notified.pop_first(); }
        self.notified.insert((sid.into(), iid.into()))
    }
    fn clear_interaction_notified(&mut self, sid: &str, iid: &str) { self.notified.remove(&(sid.into(), iid.into())); }
    fn now_ms(&self) -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_millis() as u64).unwrap_or(0) }
    fn connection_generation(&self) -> u64 { stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).connection_generation }
    fn apply_ui_preferences_event(&mut self, revision: Option<i64>, changed: &[String]) { self.emit("uiPreferences", "", json!({ "revision": revision, "changed": changed })); }
    fn load_active_host_models(&mut self, host: &str) { self.read("@hostCatalog", json!([host])); }
    fn load_host_account(&mut self, host: &str) { self.read("@hostAccount", json!([host])); }
    fn set_host_default_model(&mut self, host: &str, model: Option<&str>) { stores::models::models_store().set_host_default_model(host, model.map(str::to_string)); }
    fn apply_hosts_snapshot(&mut self, hosts: &[Value]) -> Vec<String> { stores::hosts::hosts_store().apply_snapshot(hosts).becameReady }
    fn load_workspaces(&mut self) { self.read("listWorkspaces", json!([])); }
    fn load_host_sessions(&mut self, host: &str) { self.read("listSessions", json!([{ "hostId": host }])); }
    fn refresh_active_host_workspace(&mut self, host: &str) { if stores::models::models_store().active_host_id().as_deref() == Some(host) { self.load_workspaces(); } }
    fn apply_session_deleted_locally(&mut self, sid: &str) {
        stores::sessionList::shared_session_list_store().lock().unwrap_or_else(|error| error.into_inner()).note_session_deleted(sid);
        super::useStoreHooks::forget_client_session(sid); self.notify_session_destroyed(sid); self.lifecycle.notify_session_deleted(sid); self.emit("sessionDeleted", sid, Value::Null);
    }
    fn apply_remote_session_archived(&mut self, sid: &str, _workspace: Option<&str>) -> bool {
        stores::sessionList::shared_session_list_store().lock().unwrap_or_else(|error| error.into_inner()).tombstones.add_archive_tombstone(sid);
        super::useStoreHooks::forget_client_session(sid); self.emit("sessionArchived", sid, Value::Null); true
    }
    fn apply_remote_session_restored(&mut self, sid: &str) {
        { let list = stores::sessionList::shared_session_list_store(); let mut list = list.lock().unwrap_or_else(|error| error.into_inner()); list.tombstones.clear_archive_tombstone(sid); list.tombstones.add_restored_recently(sid); }
        self.read("getSession", json!([sid]));
    }
    fn notify_session_destroyed(&mut self, sid: &str) {
        self.lifecycle.notify_session_destroyed(sid); self.notified.retain(|(session, _)| session != sid);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.running.remove(sid); state.compacting.remove(sid); state.wait_for.remove(sid); state.conversations.retain(|key, _| key != sid && !key.starts_with(&format!("{sid}\n"))); state.closed_side_chats.retain(|(session, _)| session != sid);
    }
    fn forget_workspace_skill_roots(&mut self, wid: &str) { stores::models::models_store().invalidate_skills_for_workspace(wid); }
    fn notify_workspace_destroyed(&mut self, wid: &str, root: Option<&str>, ids: &[String]) {
        self.lifecycle.notify_workspace_destroyed(wid, root.unwrap_or(""), ids);
        for sid in ids { super::useStoreHooks::forget_client_session(sid); self.notify_session_destroyed(sid); }
        self.emit("workspaceDeleted", "", json!({ "workspaceId": wid, "sessionIds": ids }));
    }
    fn unpin_workspace(&mut self, wid: &str) { let store = stores::workspaces::workspacesStore(); store.removeWorkspaceEntries(wid, None); }
    fn apply_workspace_event(&mut self, event: &KimiEventPayload) {
        let store = stores::workspaces::workspacesStore();
        if event.event_type == "workspaceDeleted" { if let Some(wid) = &event.workspace_id { store.removeWorkspaceEntries(wid, event.root.as_deref()); } }
        else if let Some(workspace) = event.raw.get("workspace") {
            match super::super::client::useKimiWebClient::app_workspace_from_value(workspace) {
                Ok(workspace) => { let mut list = store.workspaces(); list.retain(|current| current.id != workspace.id); list.push(workspace); store.set_workspaces(list); }
                Err(error) => stores::warnings::push_shared_operation_failure("workspaceEvent", &error, None),
            }
        }
        self.refresh_snapshot();
    }
    fn refresh_skills_for_roots(&mut self, next: &WorkspaceSummary, previous: Option<&WorkspaceSummary>) {
        if previous.is_some() { stores::models::models_store().invalidate_skills_for_workspace(&next.id); }
        self.read("listSkillsForWorkspace", json!([next.id]));
        for session in &self.sessions_list { if session.workspace_id.as_deref() == Some(next.id.as_str()) { stores::models::models_store().invalidate_skills_for_session(&session.id); } }
    }
    fn notify_plugins_shelf_event(&mut self, _event: &KimiEventPayload) -> bool { self.dispatch(UiCmd::FetchPluginCommands); self.dispatch(UiCmd::SettingsFetch("plugins".into())); true }
    fn note_session_event(&mut self, sid: &str) { stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).note_session_event(sid); }
    fn bump_external_owner_epoch(&mut self, sid: &str) { self.lifecycle.session_read_scope.forget(sid); }
    fn reduce_and_commit_event(&mut self, event: &KimiEventPayload, sid: &str) {
        if let Some(session) = event.raw.get("session") {
            match super::super::client::usePromptPipeline::app_session_from_value(session.clone()) {
                Ok(session) => stores::sessions::upsert_session_sorted(session),
                Err(error) => stores::warnings::push_shared_operation_failure("sessionEvent", &error, Some(sid)),
            }
        } else {
            stores::sessions::update_session(sid, |current| {
                let mut current = current.clone();
                if let Some(title) = &event.title { current.title = title.clone(); }
                if let Some(prompt) = event.raw.get("lastPrompt").and_then(Value::as_str) { current.lastPrompt = prompt.into(); }
                if event.event_type == "sessionWorkChanged" {
                    current.busy = event.busy; current.mainTurnActive = event.main_turn_active.unwrap_or(false);
                    current.pendingInteraction = event.pending_interaction.as_ref().and_then(Value::as_str).unwrap_or("").into();
                    if let Some(owner) = event.raw.get("externalOwner") {
                        current.externalOwner = if owner.is_null() { Default::default() } else { crate::packages::app_core::src::api::types::ExternalSessionOwner {
                            clientIdentity: owner.get("clientIdentity").and_then(Value::as_str).unwrap_or("").into(),
                            clientDisplayName: owner.get("clientDisplayName").and_then(Value::as_str).unwrap_or("").into(), pid: owner.get("pid").and_then(Value::as_f64).unwrap_or(0.0),
                        } };
                    }
                }
                current
            });
        }
        if event.event_type == "sessionWorkChanged" { self.state.lock().unwrap_or_else(|error| error.into_inner()).running.insert(sid.into(), event.main_turn_active.unwrap_or(event.busy)); }
        self.refresh_snapshot();
    }
    fn note_config_write(&mut self, model: Option<&str>, warnings: Option<&[Value]>, refresh: bool) {
        stores::models::models_store().set_default_model(model.map(str::to_string));
        if let Some(warnings) = warnings { self.emit("configWarnings", "", json!(warnings)); }
        if refresh { self.dispatch(UiCmd::FetchMeta); }
    }
    fn check_auth(&mut self) { self.dispatch(UiCmd::FetchUserInfo); }
    fn load_models_and_providers(&mut self) { self.read("listModels", json!([])); self.read("listProviders", json!([])); }
    fn note_last_turn_reason_change(&mut self, sid: &str) { stores::session_runtime::session_runtime_store().lock().unwrap_or_else(|error| error.into_inner()).note_last_turn_reason_change(sid); }
    fn prune_settled_optimistic_prompts(&mut self, sid: &str) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let turns = state.conversations.get(sid).and_then(|page| page.get("turns")).and_then(Value::as_array).cloned().unwrap_or_default();
        let prompt = stores::prompt::shared_prompt_store(); let mut prompt = prompt.lock().unwrap_or_else(|error| error.into_inner());
        let ids = prompt.queue_by_session.get(sid).into_iter().flatten().filter_map(|entry| entry.get("promptId").and_then(Value::as_str).map(str::to_string)).collect::<Vec<_>>();
        let messages = prompt.optimistic_messages_by_session.get(sid).cloned().unwrap_or_default();
        let next = super::useOptimisticPrompts::prune_settled_optimistic_prompts(&messages, &turns, &ids, prompt.in_flight_by_session.get(sid).copied().unwrap_or(false), state.running.get(sid).copied().unwrap_or(false), state.compacting.contains(sid), prompt.pending_compaction_by_session.contains_key(sid));
        prompt.optimistic_messages_by_session.insert(sid.into(), next);
    }
    fn note_pool_insert(&mut self, sid: &str) { stores::sessionList::shared_session_list_store().lock().unwrap_or_else(|error| error.into_inner()).tombstones.note_pool_insert(sid); }
    fn schedule_session_row_refresh(&mut self, sid: &str) { self.read("getSession", json!([sid])); }
    fn on_approval_requested(&mut self, sid: &str, event: &KimiEventPayload) { self.emit("interaction", sid, event.raw.clone()); }
    fn on_question_requested(&mut self, sid: &str, event: &KimiEventPayload) { self.emit("interaction", sid, event.raw.clone()); }
    fn trace_key_event(&mut self, event: &str, info: Value) { crate::apps::desktop::src::main::diagnostics::log::log_info(&format!("{event} {info}")); }
    fn push_ws_error(&mut self, message: &str) { if self.ws_errors.len() >= 32 { self.ws_errors.remove(0); } self.ws_errors.push(message.into()); stores::warnings::push_shared_operation_failure("connection", message, None); }
    fn forget_profile_revisions_for_host(&mut self, host: Option<&str>) {
        let snapshot = stores::sessions::sessions_store_snapshot();
        stores::agent_states::agent_states_store().lock().unwrap_or_else(|error| error.into_inner()).forget_profile_revisions(|sid| snapshot.sessions.iter().any(|session| session.id == sid && session.hostId == host.unwrap_or("")));
    }
    fn mark_connected(&mut self) -> Option<u64> { stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).mark_connected().map(|time| time as u64) }
    fn mark_disconnected(&mut self) -> bool { let now = self.now_ms(); stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).mark_disconnected(now as f64) }
    fn forget_config_warnings(&mut self) { let warnings = stores::warnings::warnings_store(); let mut warnings = warnings.lock().unwrap_or_else(|error| error.into_inner()); stores::warnings::forget_config_warnings(&mut warnings.warnings, &mut self.config_warning_keys); }
    fn track(&mut self, event: &str, properties: Value) { crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, properties); }
    fn await_queue_snapshots(&mut self) { stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).await_queue_snapshots(); }
    fn dismiss_ws_error(&mut self) { self.ws_errors.clear(); }
    fn refresh_server_meta_and_preferences(&mut self) { self.dispatch(UiCmd::FetchMeta); self.emit("refreshPreferences", "", Value::Null); }
    fn flush_pending_side_chat_closes(&mut self) {
        let pending = self.state.lock().unwrap_or_else(|error| error.into_inner()).closed_side_chats.iter().cloned().collect::<Vec<_>>();
        for (sid, aid) in pending { self.dispatch(UiCmd::SideChatClose(sid, aid)); }
    }
    fn reconcile_session_work_after_reconnect(&mut self) { self.baseline = Some(SessionWorkBaselineRun::default()); self.read("listSessions", json!([{}])); for session in &self.sessions_list { self.read("getSession", json!([session.id])); } }
    fn handle_auxiliary_conversation_frame(&mut self, sid: &str, aid: &str, frame: &ConversationFrame) { if !self.is_closed_side_chat_agent(sid, aid) { self.commit_frame(sid, aid, frame); } }
    fn handle_main_conversation_frame(&mut self, sid: &str, aid: &str, frame: &ConversationFrame) { self.commit_frame(sid, aid, frame); }
    fn auto_open_mcp(&mut self, sid: &str, frame: &ConversationFrame, allow: bool) { if allow || frame.frame_type == "turns" { self.emit("mcp", sid, json!({ "frame": frame.raw, "allowOpen": allow })); } }
    fn baseline_run_mut(&mut self) -> Option<&mut SessionWorkBaselineRun> { self.baseline.as_mut() }
}

pub fn apply_event(host: &mut dyn KimiEventsHost, event: &KimiEventPayload, session_id: &str) {
    if event.event_type == "sessionDeleted" {
        let target = event.session_id.as_deref().unwrap_or(session_id);
        host.apply_session_deleted_locally(target);
        return;
    }

    host.reduce_and_commit_event(event, session_id);

    match event.event_type.as_str() {
        "configChanged" => {
            let refresh_meta = event.changed_fields.is_empty()
                || event.changed_fields.iter().any(|f| f == "experimental");
            host.note_config_write(
                event.default_model.as_deref(),
                event.warnings.as_deref(),
                refresh_meta,
            );
            host.check_auth();
        }
        "modelCatalogChanged" => {
            host.load_models_and_providers();
            host.check_auth();
        }
        "sessionWorkChanged" => {
            let target = event.session_id.as_deref().unwrap_or(session_id);
            host.note_last_turn_reason_change(target);
            if !event.busy {
                host.prune_settled_optimistic_prompts(target);
            }
        }
        "sessionCreated" => {
            let target = event.session_id.as_deref().unwrap_or(session_id);
            host.note_pool_insert(target);
        }
        _ => {}
    }
}

pub fn process_event(
    host: &mut dyn KimiEventsHost,
    event: &KimiEventPayload,
    meta: &KimiEventMeta,
) {
    host.note_session_event(&meta.session_id);
    let requested_agent_id = match event.event_type.as_str() {
        "approvalRequested" | "questionRequested" => event.agent_id.as_deref(),
        _ => None,
    };
    if let Some(agent_id) = requested_agent_id {
        if host.is_closed_side_chat_agent(&meta.session_id, agent_id) {
            return;
        }
    }

    let (was_main_turn_active, had_external_owner) = host
        .sessions()
        .iter()
        .find(|s| s.id == meta.session_id)
        .map(|s| (s.main_turn_active, s.external_owner.is_some()))
        .unwrap_or((false, false));

    if event.event_type == "sessionWorkChanged" && event.external_owner.is_some() {
        host.bump_external_owner_epoch(&meta.session_id);
    }

    apply_event(host, event, &meta.session_id);

    match event.event_type.as_str() {
        "approvalRequested" => {
            if let Some(id) = event.interaction_id.as_deref() {
                if host.mark_interaction_notified(&meta.session_id, id) {
                    host.schedule_session_row_refresh(&meta.session_id);
                    host.on_approval_requested(&meta.session_id, event);
                }
            }
        }
        "questionRequested" => {
            if let Some(id) = event.interaction_id.as_deref() {
                if host.mark_interaction_notified(&meta.session_id, id) {
                    host.schedule_session_row_refresh(&meta.session_id);
                    host.on_question_requested(&meta.session_id, event);
                }
            }
        }
        "interactionEnded" => {
            if let Some(id) = event.interaction_id.as_deref() {
                host.clear_interaction_notified(&meta.session_id, id);
            }
        }
        _ => {}
    }

    if event.event_type == "sessionWorkChanged"
        && should_refresh_session_row_after_work(
            was_main_turn_active,
            had_external_owner,
            event.main_turn_active.unwrap_or(true),
            event.busy,
        )
    {
        host.schedule_session_row_refresh(&meta.session_id);
    }
}

pub fn apply_host_account_event(
    host: &mut dyn KimiEventsHost,
    host_id: &str,
    event: &KimiEventPayload,
) -> bool {
    match apply_host_account_event_action(&event.event_type) {
        HostAccountEventAction::LoadModelsAndAccount => {
            host.load_active_host_models(host_id);
            host.load_host_account(host_id);
            true
        }
        HostAccountEventAction::UpdateDefaultModelAndAccount => {
            host.set_host_default_model(host_id, event.default_model.as_deref());
            host.load_host_account(host_id);
            true
        }
        HostAccountEventAction::Handled => true,
        HostAccountEventAction::Ignored => false,
    }
}

pub fn on_event(
    host: &mut dyn KimiEventsHost,
    event: &KimiEventPayload,
    meta: &KimiEventMeta,
) {
    if event.event_type == "uiPreferencesChanged" {
        if meta.host_id.is_none() {
            host.apply_ui_preferences_event(event.revision, &event.changed);
        }
        return;
    }

    if let Some(host_id) = meta.host_id.as_deref() {
        if apply_host_account_event(host, host_id, event) {
            return;
        }
    }

    match event.event_type.as_str() {
        "hostsChanged" => {
            let ready = host.apply_hosts_snapshot(&event.hosts);
            if !ready.is_empty() {
                host.load_workspaces();
                for host_id in &ready {
                    host.load_host_sessions(host_id);
                }
            }
            for host_id in &ready {
                host.refresh_active_host_workspace(host_id);
                host.load_active_host_models(host_id);
            }
            return;
        }
        "sessionArchived" => {
            let target = event.session_id.as_deref().unwrap_or(&meta.session_id);
            if host.apply_remote_session_archived(target, event.workspace_id.as_deref()) {
                host.notify_session_destroyed(target);
            }
            return;
        }
        "sessionRestored" => {
            let target = event.session_id.as_deref().unwrap_or(&meta.session_id);
            host.apply_remote_session_restored(target);
            return;
        }
        "workspaceCreated" | "workspaceUpdated" | "workspaceDeleted" => {
            if event.event_type == "workspaceDeleted" {
                if let Some(wid) = event.workspace_id.as_deref() {
                    host.forget_workspace_skill_roots(wid);
                    let session_ids: Vec<String> = host
                        .sessions()
                        .iter()
                        .filter(|s| host.session_belongs_to_workspace(s, wid))
                        .map(|s| s.id.clone())
                        .collect();
                    host.notify_workspace_destroyed(wid, event.root.as_deref(), &session_ids);
                    host.unpin_workspace(wid);
                }
            }
            let previous = if event.event_type == "workspaceUpdated" {
                event
                    .workspace
                    .as_ref()
                    .and_then(|ws| host.workspace(&ws.id))
                    .cloned()
            } else {
                None
            };
            let roots_changed = event.event_type == "workspaceUpdated"
                && event
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| workspace_roots_changed(previous.as_ref(), ws));
            host.apply_workspace_event(event);
            if event.event_type == "workspaceUpdated" {
                if let Some(next_ws) = event.workspace.as_ref() {
                    if roots_changed || host.has_failed_skills_refresh(next_ws) {
                        host.refresh_skills_for_roots(next_ws, previous.as_ref());
                    }
                }
            }
            return;
        }
        "pluginsChanged" | "capabilityChanged" => {
            if host.notify_plugins_shelf_event(event) {
                return;
            }
        }
        _ => {}
    }

    if let Some(baseline) = host.baseline_run_mut() {
        if is_baseline_tracked_work_event(&event.event_type) {
            baseline.work_event_sessions.insert(meta.session_id.clone());
            if event.title.is_some() {
                baseline.title_event_sessions.insert(meta.session_id.clone());
            }
            if event.pending_interaction.is_some() || !event.busy {
                baseline
                    .pending_event_source_by_session
                    .insert(meta.session_id.clone(), PendingEventSource::Work);
            }
        } else if is_interaction_event(&event.event_type) {
            baseline
                .pending_event_source_by_session
                .insert(meta.session_id.clone(), PendingEventSource::Interaction);
        } else if event.event_type == "sessionMetaUpdated" && event.title.is_some() {
            baseline.title_event_sessions.insert(meta.session_id.clone());
        }
    }

    process_event(host, event, meta);
}

pub fn on_error(host: &mut dyn KimiEventsHost, code: &str, msg: &str, fatal: bool) {
    host.trace_key_event(
        "ws:error",
        json!({
            "status": "failed",
            "errorCode": code,
            "fatal": fatal,
        }),
    );
    host.push_ws_error(msg);
}

pub fn on_connection_change(
    host: &mut dyn KimiEventsHost,
    connected: bool,
    host_id: Option<&str>,
) {
    host.trace_key_event(
        "ws:connection",
        json!({
            "status": if connected { "connected" } else { "disconnected" },
        }),
    );
    if connected {
        host.forget_profile_revisions_for_host(host_id);
        let disconnected_at = host.mark_connected();
        if let Some(disconnected_at_ms) = disconnected_at {
            host.forget_config_warnings();
            let duration_ms = clamp_reconnect_duration_ms(host.now_ms(), disconnected_at_ms);
            host.track(
                "connection_restored",
                json!({ "duration_ms": duration_ms }),
            );
        }
        host.await_queue_snapshots();
        host.dismiss_ws_error();
        host.refresh_server_meta_and_preferences();
        host.flush_pending_side_chat_closes();
        if host.connection_generation() > 1 {
            host.load_workspaces();
            host.reconcile_session_work_after_reconnect();
        }
    } else if host.mark_disconnected() {
        host.track("connection_lost", json!({}));
    }
}

pub fn on_conversation(
    host: &mut dyn KimiEventsHost,
    session_id: &str,
    agent_id: &str,
    frame: &ConversationFrame,
) {
    if agent_id != MAIN_AGENT_ID {
        host.handle_auxiliary_conversation_frame(session_id, agent_id, frame);
        return;
    }
    host.handle_main_conversation_frame(session_id, agent_id, frame);
    if frame.frame_type == "turns" {
        host.auto_open_mcp(session_id, frame, false);
        return;
    }
    if frame.frame_type != "item.updated" || !frame.has_set_fields {
        return;
    }
    if !host.has_loaded_main_conversation(session_id) {
        return;
    }
    let Some(turn_id) = frame.turn_id.as_deref() else {
        return;
    };
    if !host.main_conversation_has_turn(session_id, turn_id) {
        return;
    }
    let listed = host.sessions().iter().any(|row| row.id == session_id);
    let allow_open = host.is_user_watching(session_id)
        && listed
        && host.chat_host_id(session_id).is_none();
    host.auto_open_mcp(session_id, frame, allow_open);
}

pub fn connect_kimi_events_if_needed(
    host: &mut dyn crate::packages::app_client::src::composables::useKimiConnection::KimiConnectionHost,
    show_debug_context: bool,
) -> bool {
    crate::packages::app_client::src::composables::useKimiConnection::connect_events_if_needed(
        host,
        show_debug_context,
    )
}

/// Event handler bundle mirroring `createKimiEvents()` / `useKimiEvents()`.
pub struct KimiEventsHandlers {
    pub on_event: Box<dyn FnMut(&Value)>,
    pub on_error: Box<dyn FnMut(&str)>,
    pub on_connection_change: Box<dyn FnMut(&str)>,
    pub on_conversation: Box<dyn FnMut(&str, &str, &Value)>,
}

pub fn create_on_event_handler(f: impl FnMut(&Value) + 'static) -> Box<dyn FnMut(&Value)> {
    Box::new(f)
}

pub fn create_on_error_handler(f: impl FnMut(&str) + 'static) -> Box<dyn FnMut(&str)> {
    Box::new(f)
}

pub fn create_on_connection_change_handler(f: impl FnMut(&str) + 'static) -> Box<dyn FnMut(&str)> {
    Box::new(f)
}

pub fn create_on_conversation_handler(
    f: impl FnMut(&str, &str, &Value) + 'static,
) -> Box<dyn FnMut(&str, &str, &Value)> {
    Box::new(f)
}

pub fn create_kimi_events(
    on_event: impl FnMut(&Value) + 'static,
    on_error: impl FnMut(&str) + 'static,
    on_connection_change: impl FnMut(&str) + 'static,
    on_conversation: impl FnMut(&str, &str, &Value) + 'static,
) -> KimiEventsHandlers {
    KimiEventsHandlers {
        on_event: create_on_event_handler(on_event),
        on_error: create_on_error_handler(on_error),
        on_connection_change: create_on_connection_change_handler(on_connection_change),
        on_conversation: create_on_conversation_handler(on_conversation),
    }
}

pub fn use_kimi_events(
    on_event: impl FnMut(&Value) + 'static,
    on_error: impl FnMut(&str) + 'static,
    on_connection_change: impl FnMut(&str) + 'static,
    on_conversation: impl FnMut(&str, &str, &Value) + 'static,
) -> KimiEventsHandlers {
    create_kimi_events(on_event, on_error, on_connection_change, on_conversation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockHost {
        sessions: Vec<SessionSummary>,
        workspaces: HashMap<String, WorkspaceSummary>,
        baseline: Option<SessionWorkBaselineRun>,
        disconnected_at: Option<u64>,
        gen: u64,
        closed_side_chat: bool,
        notified: HashSet<String>,
        calls: Vec<String>,
    }

    impl KimiEventsHost for MockHost {
        fn sessions(&self) -> &[SessionSummary] { &self.sessions }
        fn workspace(&self, wid: &str) -> Option<&WorkspaceSummary> { self.workspaces.get(wid) }
        fn session_belongs_to_workspace(&self, s: &SessionSummary, wid: &str) -> bool {
            s.workspace_id.as_deref() == Some(wid)
        }
        fn chat_host_id(&self, _sid: &str) -> Option<String> { None }
        fn is_user_watching(&self, _sid: &str) -> bool { true }
        fn is_closed_side_chat_agent(&self, _sid: &str, _aid: &str) -> bool { self.closed_side_chat }
        fn has_failed_skills_refresh(&self, _ws: &WorkspaceSummary) -> bool { false }
        fn has_loaded_main_conversation(&self, _sid: &str) -> bool { true }
        fn main_conversation_has_turn(&self, _sid: &str, tid: &str) -> bool { tid == "t1" }
        fn mark_interaction_notified(&mut self, _sid: &str, iid: &str) -> bool {
            self.notified.insert(iid.to_string())
        }
        fn clear_interaction_notified(&mut self, _sid: &str, iid: &str) {
            self.notified.remove(iid);
        }
        fn now_ms(&self) -> u64 { 100_000 }
        fn connection_generation(&self) -> u64 { self.gen }
        fn apply_ui_preferences_event(&mut self, _r: Option<i64>, _c: &[String]) {
            self.calls.push("uiPrefs".into());
        }
        fn load_active_host_models(&mut self, h: &str) { self.calls.push(format!("models:{h}")); }
        fn load_host_account(&mut self, h: &str) { self.calls.push(format!("account:{h}")); }
        fn set_host_default_model(&mut self, h: &str, m: Option<&str>) {
            self.calls.push(format!("defaultModel:{h}:{}", m.unwrap_or("")));
        }
        fn apply_hosts_snapshot(&mut self, _hosts: &[Value]) -> Vec<String> { vec!["h1".into()] }
        fn load_workspaces(&mut self) { self.calls.push("loadWorkspaces".into()); }
        fn load_host_sessions(&mut self, h: &str) { self.calls.push(format!("hostSessions:{h}")); }
        fn refresh_active_host_workspace(&mut self, h: &str) { self.calls.push(format!("refreshWs:{h}")); }
        fn apply_session_deleted_locally(&mut self, s: &str) { self.calls.push(format!("deleteLocal:{s}")); }
        fn apply_remote_session_archived(&mut self, _s: &str, _w: Option<&str>) -> bool { true }
        fn apply_remote_session_restored(&mut self, s: &str) { self.calls.push(format!("restore:{s}")); }
        fn notify_session_destroyed(&mut self, s: &str) { self.calls.push(format!("destroyed:{s}")); }
        fn forget_workspace_skill_roots(&mut self, w: &str) { self.calls.push(format!("forgetSkills:{w}")); }
        fn notify_workspace_destroyed(&mut self, w: &str, _r: Option<&str>, ids: &[String]) {
            self.calls.push(format!("wsDestroyed:{w}:{}", ids.join(",")));
        }
        fn unpin_workspace(&mut self, w: &str) { self.calls.push(format!("unpin:{w}")); }
        fn apply_workspace_event(&mut self, e: &KimiEventPayload) {
            self.calls.push(format!("applyWs:{}", e.event_type));
        }
        fn refresh_skills_for_roots(&mut self, ws: &WorkspaceSummary, _p: Option<&WorkspaceSummary>) {
            self.calls.push(format!("refreshSkills:{}", ws.id));
        }
        fn notify_plugins_shelf_event(&mut self, _e: &KimiEventPayload) -> bool { true }
        fn note_session_event(&mut self, s: &str) { self.calls.push(format!("note:{s}")); }
        fn bump_external_owner_epoch(&mut self, s: &str) { self.calls.push(format!("bump:{s}")); }
        fn reduce_and_commit_event(&mut self, e: &KimiEventPayload, s: &str) {
            self.calls.push(format!("reduce:{}:{s}", e.event_type));
        }
        fn note_config_write(&mut self, _m: Option<&str>, _w: Option<&[Value]>, refresh: bool) {
            self.calls.push(format!("configWrite:{refresh}"));
        }
        fn check_auth(&mut self) { self.calls.push("checkAuth".into()); }
        fn load_models_and_providers(&mut self) { self.calls.push("loadModels".into()); }
        fn note_last_turn_reason_change(&mut self, s: &str) { self.calls.push(format!("reason:{s}")); }
        fn prune_settled_optimistic_prompts(&mut self, s: &str) { self.calls.push(format!("prune:{s}")); }
        fn note_pool_insert(&mut self, s: &str) { self.calls.push(format!("pool:{s}")); }
        fn schedule_session_row_refresh(&mut self, s: &str) { self.calls.push(format!("rowRefresh:{s}")); }
        fn on_approval_requested(&mut self, s: &str, _e: &KimiEventPayload) { self.calls.push(format!("approval:{s}")); }
        fn on_question_requested(&mut self, s: &str, _e: &KimiEventPayload) { self.calls.push(format!("question:{s}")); }
        fn trace_key_event(&mut self, e: &str, _i: Value) { self.calls.push(format!("trace:{e}")); }
        fn push_ws_error(&mut self, m: &str) { self.calls.push(format!("wsErr:{m}")); }
        fn forget_profile_revisions_for_host(&mut self, _h: Option<&str>) { self.calls.push("forgetProfile".into()); }
        fn mark_connected(&mut self) -> Option<u64> { self.disconnected_at.take() }
        fn mark_disconnected(&mut self) -> bool { true }
        fn forget_config_warnings(&mut self) { self.calls.push("forgetWarnings".into()); }
        fn track(&mut self, e: &str, _p: Value) { self.calls.push(format!("track:{e}")); }
        fn await_queue_snapshots(&mut self) { self.calls.push("awaitQueue".into()); }
        fn dismiss_ws_error(&mut self) { self.calls.push("dismissWsErr".into()); }
        fn refresh_server_meta_and_preferences(&mut self) { self.calls.push("refreshMeta".into()); }
        fn flush_pending_side_chat_closes(&mut self) { self.calls.push("flushSideChats".into()); }
        fn reconcile_session_work_after_reconnect(&mut self) { self.calls.push("reconcile".into()); }
        fn handle_auxiliary_conversation_frame(&mut self, s: &str, a: &str, _f: &ConversationFrame) {
            self.calls.push(format!("aux:{s}:{a}"));
        }
        fn handle_main_conversation_frame(&mut self, s: &str, _a: &str, _f: &ConversationFrame) {
            self.calls.push(format!("main:{s}"));
        }
        fn auto_open_mcp(&mut self, s: &str, _f: &ConversationFrame, allow: bool) {
            self.calls.push(format!("autoOpen:{s}:{allow}"));
        }
        fn baseline_run_mut(&mut self) -> Option<&mut SessionWorkBaselineRun> { self.baseline.as_mut() }
    }

    #[core::prelude::v1::test]
    fn classifies_host_account_and_tracked_events() {
        assert_eq!(apply_host_account_event_action("modelCatalogChanged"), HostAccountEventAction::LoadModelsAndAccount);
        assert_eq!(apply_host_account_event_action("configChanged"), HostAccountEventAction::UpdateDefaultModelAndAccount);
        assert_eq!(apply_host_account_event_action("pluginsChanged"), HostAccountEventAction::Handled);
        assert_eq!(apply_host_account_event_action("capabilityChanged"), HostAccountEventAction::Handled);
        assert_eq!(apply_host_account_event_action("sessionCreated"), HostAccountEventAction::Ignored);
        assert!(is_baseline_tracked_work_event("sessionWorkChanged"));
        assert!(!is_baseline_tracked_work_event("sessionMetaUpdated"));
        assert!(is_interaction_event("approvalRequested"));
        assert!(is_interaction_event("interactionsReset"));
        assert!(!is_interaction_event("sessionWorkChanged"));
        assert!(is_closed_side_chat_request(Some("a"), true));
        assert!(!is_closed_side_chat_request(None, true));
    }

    #[core::prelude::v1::test]
    fn plans_connection_and_work_event_side_effects() {
        assert_eq!(
            connection_change_actions(true, false, 1),
            vec![
                ConnectionChangeAction::ForgetProfileRevisions,
                ConnectionChangeAction::MarkConnected,
                ConnectionChangeAction::AwaitQueueSnapshots,
                ConnectionChangeAction::DismissWsError,
                ConnectionChangeAction::RefreshServerMetaAndPreferences,
                ConnectionChangeAction::FlushPendingSideChatCloses,
            ]
        );
        let restored = connection_change_actions(true, true, 2);
        assert!(restored.contains(&ConnectionChangeAction::ForgetConfigWarnings));
        assert!(restored.contains(&ConnectionChangeAction::TrackRestored));
        assert_eq!(restored.last(), Some(&ConnectionChangeAction::ReloadWorkspacesAndReconcile));
        assert_eq!(connection_change_actions(false, false, 3), vec![ConnectionChangeAction::MarkDisconnected]);
        assert!(should_refresh_session_row_after_work(true, false, false, true));
        assert!(should_refresh_session_row_after_work(false, true, true, false));
        assert!(!should_refresh_session_row_after_work(false, false, true, false));
        assert!(!should_refresh_session_row_after_work(true, true, true, true));
    }

    #[core::prelude::v1::test]
    fn routes_workspace_host_baseline_and_conversation_events() {
        let mut host = MockHost::default();
        host.sessions.push(SessionSummary {
            id: "s1".into(),
            workspace_id: Some("w1".into()),
            main_turn_active: true,
            ..Default::default()
        });
        host.workspaces.insert(
            "w1".into(),
            WorkspaceSummary { id: "w1".into(), root: "/a".into(), additional_dirs: vec![] },
        );
        host.baseline = Some(SessionWorkBaselineRun::default());

        let mut ws_upd = KimiEventPayload::of_type("workspaceUpdated");
        ws_upd.workspace = Some(WorkspaceSummary {
            id: "w1".into(),
            root: "/b".into(),
            additional_dirs: vec![],
        });
        on_event(&mut host, &ws_upd, &KimiEventMeta { session_id: "s1".into(), host_id: None });
        assert!(host.calls.contains(&"refreshSkills:w1".into()));

        let mut work = KimiEventPayload::of_type("sessionWorkChanged");
        work.title = Some("T".into());
        work.busy = false;
        on_event(&mut host, &work, &KimiEventMeta { session_id: "s1".into(), host_id: None });
        let b = host.baseline.as_ref().unwrap();
        assert!(b.work_event_sessions.contains("s1"));
        assert!(b.title_event_sessions.contains("s1"));
        assert_eq!(b.pending_event_source_by_session.get("s1"), Some(&PendingEventSource::Work));
        assert!(host.calls.contains(&"rowRefresh:s1".into()));

        let frame = ConversationFrame {
            frame_type: "item.updated".into(),
            turn_id: Some("t1".into()),
            has_set_fields: true,
            raw: Value::Null,
        };
        on_conversation(&mut host, "s1", MAIN_AGENT_ID, &frame);
        assert!(host.calls.contains(&"autoOpen:s1:true".into()));
        on_conversation(&mut host, "s1", "side-1", &frame);
        assert!(host.calls.contains(&"aux:s1:side-1".into()));
    }
}
