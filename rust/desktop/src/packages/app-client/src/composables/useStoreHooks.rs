//! Port of `packages/app-client/src/composables/useStoreHooks.ts`.
//!
//! `installStoreHooks` wires store seams together; Rust models the installer
//! with a host trait so registrations and host/session callback effects can be
//! verified and replayed without global stores.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useStoreHooks.ts";
pub const TS_LINES: usize = 90;

pub const TS_FUNCTIONS: &[&str] = &["useStoreHooks"];

pub trait StoreHooksHost {
    fn configure_workspace_hooks(&mut self);
    fn reset_workspace_hooks(&mut self);
    fn set_config_hooks(&mut self, enabled: bool);
    fn set_ui_preferences_hooks(&mut self, enabled: bool);
    fn set_auth_hooks(&mut self, enabled: bool);
    fn set_hosts_hooks(&mut self, enabled: bool);
    fn set_session_list_hooks(&mut self, enabled: bool);
    fn log(&mut self, message: &str);
}

use crate::packages::app_client::src::{client::app_types::{DesktopCommandSender, UiCmd}, stores};
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}};
use serde_json::{json, Value};

pub type ClientReadScheduler = Arc<dyn Fn(&str, Value) + Send + Sync>;
static HOOK_OWNER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Default)]
pub struct DesktopStoreHooksHost {
    pub owner: u64,
    pub alive: Option<Arc<AtomicBool>>,
    pub commands: Option<DesktopCommandSender>,
    pub schedule: Option<ClientReadScheduler>,
}

fn dispatch(commands: &Option<DesktopCommandSender>, command: UiCmd) {
    if let Some(commands) = commands {
        if let Err(error) = commands.send(command) { stores::warnings::push_shared_operation_failure("clientHook", &error.to_string(), None); }
    }
}

pub fn forget_client_session(sid: &str) {
    stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).clear_session(sid);
    stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).forget_session(sid);
    stores::session_runtime::session_runtime_store().lock().unwrap_or_else(|error| error.into_inner()).dispose(sid);
    stores::agent_states::agent_states_store().lock().unwrap_or_else(|error| error.into_inner()).forget_session(sid);
    stores::tasks::reset_session(sid);
    stores::files::files_store().clear_session_file_tree(sid);
    stores::files::files_store().clear_session_git_status(sid);
    stores::models::models_store().invalidate_skills_for_session(sid);
    stores::mode::modeStore().forget_session(sid);
    stores::warnings::warnings_store().lock().unwrap_or_else(|error| error.into_inner()).forget_session_warnings(sid);
    let prompt = stores::prompt::shared_prompt_store();
    let mut prompt = prompt.lock().unwrap_or_else(|error| error.into_inner());
    prompt.forget_prompt_state(sid); prompt.clear_queued(sid); prompt.clear_in_flight(sid);
    prompt.optimistic_messages_by_session.remove(sid);
    stores::sessions::remove_session(sid);
}

impl DesktopStoreHooksHost {
    fn owns(&self) -> bool { self.owner != 0 && HOOK_OWNER.load(Ordering::Acquire) == self.owner }
    fn live_guard(&self) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let owner = self.owner; let alive = self.alive.clone();
        Arc::new(move || HOOK_OWNER.load(Ordering::Acquire) == owner && alive.as_ref().is_some_and(|alive| alive.load(Ordering::Acquire)))
    }
}

impl StoreHooksHost for DesktopStoreHooksHost {
    fn configure_workspace_hooks(&mut self) {
        HOOK_OWNER.store(self.owner, Ordering::Release);
        let guard = self.live_guard(); let commands = self.commands.clone();
        let select_guard = guard.clone(); let select_commands = commands.clone();
        let draft_guard = guard.clone(); let draft_commands = commands.clone();
        stores::workspaces::setWorkspacesHooks(Some(stores::workspaces::WorkspacesHooks {
            selectSession: Some(Arc::new(move |sid, _replace| { if select_guard() { dispatch(&select_commands, UiCmd::OpenSession(sid.into())); } })),
            openDraft: Some(Arc::new(move |wid| { if draft_guard() {
                stores::workspaces::workspacesStore().setStoredActiveWorkspaceId(wid.map(str::to_string));
                stores::sessions::set_active_session_id(None); dispatch(&draft_commands, UiCmd::ClearSession);
            } })),
            leaveToDraft: Some(Arc::new(move || { if guard() { stores::sessions::set_active_session_id(None); dispatch(&commands, UiCmd::ClearSession); } })),
        }));
    }
    fn reset_workspace_hooks(&mut self) { if self.owns() { stores::workspaces::setWorkspacesHooks(None); } }
    fn set_config_hooks(&mut self, enabled: bool) {
        if !self.owns() { return; }
        let guard = self.live_guard(); let reload_guard = guard.clone(); let commands = self.commands.clone();
        stores::config::set_config_hooks(enabled.then(|| stores::config::ConfigHooks {
            push_operation_failure: Some(std::rc::Rc::new(move |operation, error| { if guard() { stores::warnings::push_shared_operation_failure(operation, error, None); } })),
            on_config_changed: Some(std::rc::Rc::new(move || { if reload_guard() { dispatch(&commands, UiCmd::FetchMeta); dispatch(&commands, UiCmd::ConfigModelsFetch); } })),
        }));
    }
    fn set_ui_preferences_hooks(&mut self, enabled: bool) {
        if !self.owns() { return; }
        let guard = self.live_guard();
        stores::uiPreferences::install_operation_failure_hook(enabled.then(|| Arc::new(move |operation: &str, error: &str| {
            if guard() { stores::warnings::push_shared_operation_failure(operation, error, None); }
        }) as stores::uiPreferences::OperationFailureHook));
    }
    fn set_auth_hooks(&mut self, enabled: bool) {
        if !self.owns() { return; }
        let guard = self.live_guard(); let schedule = self.schedule.clone(); let commands = self.commands.clone();
        stores::auth::set_auth_hooks(enabled.then(|| stores::auth::AuthHooks { on_auth_changed: Some(Box::new(move |_| { if guard() {
            if let Some(schedule) = &schedule { schedule("listWorkspaces", json!([])); schedule("listSessions", json!([{}])); schedule("listModels", json!([])); schedule("listProviders", json!([])); }
            dispatch(&commands, UiCmd::FetchUserInfo);
        } })) }));
    }
    fn set_hosts_hooks(&mut self, enabled: bool) {
        if !self.owns() { return; }
        let guard = self.live_guard(); let commands = self.commands.clone();
        stores::hosts::set_hosts_hooks(enabled.then(|| stores::hosts::HostsHooks { onHostsChanged: Some(Arc::new(move |diff| { if guard() {
            let removed = stores::workspaces::workspacesStore().removeHostWorkspaces(&diff.removed);
            for wid in &removed { stores::models::models_store().invalidate_skills_for_workspace(wid); }
            let snapshot = stores::sessions::sessions_store_snapshot();
            let affected = snapshot.sessions.iter().filter(|session| diff.removed.contains(&session.hostId) || removed.contains(&session.workspaceId)).map(|session| session.id.clone()).collect::<Vec<_>>();
            for sid in &affected { forget_client_session(sid); }
            if snapshot.active_session_id.as_ref().is_some_and(|sid| affected.contains(sid) || snapshot.sessions.iter().any(|session| session.id == *sid && diff.becameDisabled.contains(&session.hostId))) {
                stores::sessions::set_active_session_id(None); dispatch(&commands, UiCmd::ClearSession);
            }
        } })) }));
    }
    fn set_session_list_hooks(&mut self, enabled: bool) {
        if !self.owns() { return; }
        let archive_guard = self.live_guard(); let deleted_guard = archive_guard.clone(); let failure_guard = archive_guard.clone(); let notice_guard = archive_guard.clone();
        let archive_commands = self.commands.clone(); let deleted_commands = self.commands.clone();
        stores::sessionList::set_session_list_hooks(enabled.then(|| stores::sessionList::SessionListHooks {
            pushOperationFailure: Some(Arc::new(move |operation, error| { if failure_guard() { stores::warnings::push_shared_operation_failure(operation, error, None); } })),
            onSessionsArchivedLocally: Some(Arc::new(move |ids| { if archive_guard() {
                let active = stores::sessions::active_session_id(); for sid in ids { forget_client_session(sid); }
                if active.as_ref().is_some_and(|sid| ids.contains(sid)) { stores::sessions::set_active_session_id(None); dispatch(&archive_commands, UiCmd::ClearSession); }
            } })),
            onSessionDeletedLocally: Some(Arc::new(move |sid| { if deleted_guard() {
                let active = stores::sessions::active_session_id(); forget_client_session(sid);
                if active.as_deref() == Some(sid) { stores::sessions::set_active_session_id(None); dispatch(&deleted_commands, UiCmd::ClearSession); }
            } })),
            notify: Some(Arc::new(move |notice| { if notice_guard() { stores::warnings::push_shared_operation_failure("sessionList", &notice.to_string(), None); } })),
        }));
    }
    fn log(&mut self, message: &str) {
        if message == "uninstall" { let _ = HOOK_OWNER.compare_exchange(self.owner, 0, Ordering::AcqRel, Ordering::Acquire); }
        crate::apps::desktop::src::main::diagnostics::log::log_info(message);
    }
}

pub fn install_store_hooks(host: &mut dyn StoreHooksHost) -> Box<dyn FnOnce(&mut dyn StoreHooksHost)> {
    host.configure_workspace_hooks();
    host.set_config_hooks(true);
    host.set_ui_preferences_hooks(true);
    host.set_auth_hooks(true);
    host.set_hosts_hooks(true);
    host.set_session_list_hooks(true);
    host.log("install");
    Box::new(|host: &mut dyn StoreHooksHost| {
        host.reset_workspace_hooks();
        host.set_config_hooks(false);
        host.set_ui_preferences_hooks(false);
        host.set_auth_hooks(false);
        host.set_hosts_hooks(false);
        host.set_session_list_hooks(false);
        host.log("uninstall");
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostsChangedEffects {
    pub removed_workspaces: Vec<String>,
    pub forgotten_skill_roots: Vec<String>,
    pub invalidated_workspace_skills: Vec<String>,
    pub removed_sessions: Vec<String>,
    pub invalidated_session_skills: Vec<String>,
    pub forgotten_sessions: Vec<String>,
    pub became_disabled: Vec<String>,
}

pub fn on_hosts_changed(
    removed_hosts: &[String],
    became_disabled: &[String],
    host: &mut dyn FnMut(&[String]) -> Vec<String>,
    remove_workspaces: &mut dyn FnMut(&[String]) -> Vec<String>,
    remove_host_sessions: &mut dyn FnMut(&[String], &[String]) -> Vec<String>,
) -> HostsChangedEffects {
    let mut effects = HostsChangedEffects::default();
    if !removed_hosts.is_empty() {
        effects.removed_workspaces = remove_workspaces(removed_hosts);
        effects.forgotten_skill_roots = effects.removed_workspaces.clone();
        effects.invalidated_workspace_skills = effects.removed_workspaces.clone();
        effects.removed_sessions = remove_host_sessions(removed_hosts, &effects.removed_workspaces);
        effects.invalidated_session_skills = effects.removed_sessions.clone();
        effects.forgotten_sessions = effects.removed_sessions.clone();
    }
    if !became_disabled.is_empty() {
        effects.became_disabled = host(became_disabled);
    }
    effects
}

pub fn on_sessions_archived_locally(ids: &[String], active_session_id: Option<&str>) -> Vec<String> {
    if let Some(active) = active_session_id {
        if ids.iter().any(|id| id == active) {
            return vec!["leaveSession".to_string()];
        }
    }
    Vec::new()
}

pub fn on_session_deleted_locally(
    id: &str,
    active_session_id: Option<&str>,
) -> Vec<String> {
    let mut steps = vec![
        format!("persistComposerDraftSnapshot:{id}"),
        format!("forgetSession:{id}"),
        format!("dropSession:{id}"),
        format!("notifySessionDestroyed:{id}"),
        format!("notifySessionDeleted:{id}"),
    ];
    if active_session_id == Some(id) {
        steps.push("leaveSession".to_string());
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
    }
    impl StoreHooksHost for Host {
        fn configure_workspace_hooks(&mut self) {
            self.calls.push("workspace:configure".into());
        }
        fn reset_workspace_hooks(&mut self) {
            self.calls.push("workspace:reset".into());
        }
        fn set_config_hooks(&mut self, enabled: bool) {
            self.calls.push(format!("config:{enabled}"));
        }
        fn set_ui_preferences_hooks(&mut self, enabled: bool) {
            self.calls.push(format!("uiPrefs:{enabled}"));
        }
        fn set_auth_hooks(&mut self, enabled: bool) {
            self.calls.push(format!("auth:{enabled}"));
        }
        fn set_hosts_hooks(&mut self, enabled: bool) {
            self.calls.push(format!("hosts:{enabled}"));
        }
        fn set_session_list_hooks(&mut self, enabled: bool) {
            self.calls.push(format!("sessionList:{enabled}"));
        }
        fn log(&mut self, message: &str) {
            self.calls.push(format!("log:{message}"));
        }
    }

    #[core::prelude::v1::test]
    fn installs_and_uninstalls_all_store_hooks() {
        let mut host = Host::default();
        let uninstall = install_store_hooks(&mut host);
        assert_eq!(
            host.calls,
            vec![
                "workspace:configure",
                "config:true",
                "uiPrefs:true",
                "auth:true",
                "hosts:true",
                "sessionList:true",
                "log:install"
            ]
        );
        uninstall(&mut host);
        assert_eq!(
            host.calls[7..],
            [
                "workspace:reset",
                "config:false",
                "uiPrefs:false",
                "auth:false",
                "hosts:false",
                "sessionList:false",
                "log:uninstall"
            ]
        );
    }

    #[core::prelude::v1::test]
    fn forwards_host_and_session_list_callbacks() {
        let mut host_changes = |disabled: &[String]| disabled.to_vec();
        let mut remove_workspaces = |hosts: &[String]| hosts.iter().map(|h| format!("ws-of-{h}")).collect::<Vec<_>>();
        let mut remove_sessions = |hosts: &[String], _ws: &[String]| hosts.iter().map(|h| format!("s-of-{h}")).collect::<Vec<_>>();
        let effects = on_hosts_changed(
            &["h1".to_string()],
            &["h2".to_string()],
            &mut host_changes,
            &mut remove_workspaces,
            &mut remove_sessions,
        );
        assert_eq!(effects.removed_workspaces, vec!["ws-of-h1"]);
        assert_eq!(effects.forgotten_skill_roots, vec!["ws-of-h1"]);
        assert_eq!(effects.invalidated_workspace_skills, vec!["ws-of-h1"]);
        assert_eq!(effects.removed_sessions, vec!["s-of-h1"]);
        assert_eq!(effects.invalidated_session_skills, vec!["s-of-h1"]);
        assert_eq!(effects.forgotten_sessions, vec!["s-of-h1"]);
        assert_eq!(effects.became_disabled, vec!["h2"]);

        assert!(on_sessions_archived_locally(&["s1".into()], Some("s2")).is_empty());
        assert_eq!(on_sessions_archived_locally(&["s1".into()], Some("s1")), vec!["leaveSession"]);
        assert!(!on_session_deleted_locally("s1", Some("s2")).contains(&"leaveSession".to_string()));
        assert!(on_session_deleted_locally("s1", Some("s1")).contains(&"leaveSession".to_string()));
        assert_eq!(on_session_deleted_locally("s1", None).len(), 5);
    }
}
