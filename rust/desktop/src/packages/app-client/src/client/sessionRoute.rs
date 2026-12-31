//! Port of `packages/app-client/src/client/sessionRoute.ts`.
//!
//! The TS module drives a vue-router instance and browser history. Rust keeps
//! the pure decisions: draft history state normalization, URL-write rules,
//! route resolution for unknown sessions, and the draft restore gate.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/client/sessionRoute.ts";
pub const TS_LINES: usize = 270;

pub const TS_FUNCTIONS: &[&str] = &["routeLocation", "createSessionRoute"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionRouteDeps", "interface"),
    ("createSessionRoute", "function"),
    ("routeLocation", "function"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftEntry {
    NewChat,
    Workspace,
}

impl DraftEntry {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NewChat => "newChat",
            Self::Workspace => "workspace",
        }
    }

    pub fn parse(value: Option<&str>) -> Option<Self> {
        match value {
            Some("newChat") => Some(Self::NewChat),
            Some("workspace") => Some(Self::Workspace),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftHistoryState {
    pub draftWorkspaceId: Option<String>,
    pub draftEntry: Option<DraftEntry>,
    pub draftKey: Option<String>,
}

/// `landedDraftState`: history state with each field accepted only when its
/// type matches (draftEntry only for the two known values).
pub fn landed_draft_state(state: Option<&Value>) -> DraftHistoryState {
    let record = state.and_then(Value::as_object);
    let get_str = |map: Option<&serde_json::Map<String, Value>>, key: &str| {
        map.and_then(|map| map.get(key)).and_then(Value::as_str).map(str::to_string)
    };
    let draft_entry = get_str(record, "draftEntry");
    DraftHistoryState {
        draftWorkspaceId: get_str(record, "draftWorkspaceId"),
        draftEntry: DraftEntry::parse(draft_entry.as_deref()),
        draftKey: get_str(record, "draftKey"),
    }
}

/// `currentDraftState`: only when a workspace is active; a fresh key is made.
pub fn current_draft_state(active_workspace_id: Option<&str>, draft_entry: Option<DraftEntry>, new_key: &str) -> Option<DraftHistoryState> {
    active_workspace_id.map(|workspace| DraftHistoryState {
        draftWorkspaceId: Some(workspace.to_string()),
        draftEntry: draft_entry.clone(),
        draftKey: Some(new_key.to_string()),
    })
}

/// `onDraftPath`: not the admin page and no session id in the path.
pub fn on_draft_path(pathname: &str, is_session_admin: bool, session_id: Option<&str>) -> bool {
    let _ = pathname;
    !is_session_admin && session_id.is_none()
}

/// `writeUrl` decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlWrite {
    None,
    Push,
    Replace,
}

pub fn url_write_decision(mode: &str, same_entry: bool, has_state: bool) -> UrlWrite {
    if mode == "none" {
        return UrlWrite::None;
    }
    if same_entry && !has_state {
        return UrlWrite::None;
    }
    if mode == "push" && !same_entry {
        UrlWrite::Push
    } else {
        UrlWrite::Replace
    }
}

/// What `beforeResolve` does for an unknown session id.
#[derive(Clone, Debug, PartialEq)]
pub enum RouteResolution {
    Allow,
    /// Replace with the given session (or the draft).
    ReplaceWith(Option<String>),
    /// Replace with nothing but keep the admin path.
    ReplaceWithAdmin,
    /// A pop navigation is loading the session in the background.
    Defer,
}

/// The `beforeResolve` branch for a routed id.
pub fn resolve_unknown_session(
    id_in_path: bool,
    known_in_state: bool,
    gone: bool,
    step_delta: i64,
    fetch_outcome: &str,
    current_navigation: bool,
    main_view_is_admin: bool,
    first_session: Option<&str>,
    active_session: Option<&str>,
) -> RouteResolution {
    if !id_in_path || known_in_state {
        return RouteResolution::Allow;
    }
    if gone {
        return RouteResolution::ReplaceWith(first_session.map(str::to_string));
    }
    if step_delta != 0 {
        return RouteResolution::Defer;
    }
    if !current_navigation || fetch_outcome == "ok" {
        return RouteResolution::Allow;
    }
    match fetch_outcome {
        "not-found" => RouteResolution::ReplaceWith(first_session.map(str::to_string)),
        _ if main_view_is_admin => RouteResolution::ReplaceWithAdmin,
        _ => RouteResolution::ReplaceWith(active_session.map(str::to_string)),
    }
}

/// `loadThenRetry`: after both the fetch and the pop reverted, retry the
/// history move only when the navigation is still current and the fetch did
/// not error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryDecision {
    Stop,
    AddGone,
    GoBack(i64),
}

pub fn load_then_retry_decision(outcome: &str, current_navigation: bool) -> RetryDecision {
    if !current_navigation || outcome == "error" {
        return RetryDecision::Stop;
    }
    if outcome == "not-found" {
        RetryDecision::AddGone
    } else {
        RetryDecision::GoBack(0)
    }
}

/// `restoreDraft`: a different draft workspace is restored only when it exists
/// and its host is not blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftRestore {
    Nothing,
    SameWorkspace,
    // Switching is allowed
    SwitchWorkspace,
    Blocked,
}

pub fn draft_restore_decision(
    draft_workspace_id: Option<&str>,
    active_workspace_id: Option<&str>,
    draft_workspace_exists: bool,
    host_blocked: bool,
) -> DraftRestore {
    let Some(draft_workspace_id) = draft_workspace_id else {
        return DraftRestore::Nothing;
    };
    if Some(draft_workspace_id) == active_workspace_id {
        return DraftRestore::SameWorkspace;
    }
    if !draft_workspace_exists || host_blocked {
        return DraftRestore::Blocked;
    }
    DraftRestore::SwitchWorkspace
}

/// `watchDraftEntry`: the watcher stays valid while still on the draft path
/// with the same draft key.
pub fn draft_watch_entry(on_draft: bool, landed_key: Option<&str>, key: &str) -> bool {
    on_draft && landed_key == Some(key)
}

pub fn route_location(pathname: &str) -> String {
    if let Some(rest) = pathname.strip_prefix("/rc/") {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/{tail}");
        }
    }
    pathname.to_string()
}

pub fn can_open_session_admin(is_mobile: bool) -> bool {
    !is_mobile
}

pub trait SessionRouteHost {
    fn active_session_id(&self) -> Option<String>;
    fn sessions(&self) -> Vec<String>;
    fn active_workspace_id(&self) -> Option<String>;
    fn workspace_exists(&self, workspace_id: &str) -> bool;
    fn workspace_host_blocked(&self, workspace_id: &str) -> bool;
    fn select_workspace(&mut self, workspace_id: &str);
    fn draft_entry(&self) -> DraftEntry;
    fn set_draft_entry(&mut self, entry: DraftEntry);
    fn main_view(&self) -> String;
    fn set_main_view(&mut self, view: &str);
    fn set_active_session_id(&mut self, id: Option<&str>);
    fn set_session_loading(&mut self, loading: bool);
    fn clear_file_diff(&mut self);
    fn select_session(&mut self, session_id: &str, url_mode: &str, skip_track: bool);
    fn fetch_session_into_list(&mut self, session_id: &str) -> &'static str;
    fn begin_navigation(&mut self) -> u64;
    fn is_current_navigation(&self, navigation: u64) -> bool;
    fn push_warning(&mut self, title_key: &str);
    fn pathname(&self) -> String;
    fn history_push(&mut self, path: &str, state: Option<DraftHistoryState>);
    fn history_replace(&mut self, path: &str, state: Option<DraftHistoryState>);
    fn history_go(&mut self, delta: i64);
    fn landed_state(&self) -> DraftHistoryState;
    fn new_uuid(&self) -> String;
    fn is_mobile(&self) -> bool;
}

#[derive(Clone, Debug)]
pub struct DesktopSessionRouteHost {
    pub active_session: Option<String>,
    pub active_workspace: Option<String>,
    pub main_view: String,
    pub path: String,
    pub draft_entry: DraftEntry,
    pub nav_seq: u64,
    pub mobile: bool,
}

impl Default for DesktopSessionRouteHost {
    fn default() -> Self {
        Self {
            active_session: None,
            active_workspace: None,
            main_view: String::new(),
            path: String::new(),
            draft_entry: DraftEntry::NewChat,
            nav_seq: 0,
            mobile: false,
        }
    }
}

impl SessionRouteHost for DesktopSessionRouteHost {
    fn active_session_id(&self) -> Option<String> { self.active_session.clone() }
    fn sessions(&self) -> Vec<String> { Vec::new() }
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone() }
    fn workspace_exists(&self, _workspace_id: &str) -> bool { false }
    fn workspace_host_blocked(&self, _workspace_id: &str) -> bool { false }
    fn select_workspace(&mut self, workspace_id: &str) { self.active_workspace = Some(workspace_id.to_string()); }
    fn draft_entry(&self) -> DraftEntry { self.draft_entry }
    fn set_draft_entry(&mut self, entry: DraftEntry) { self.draft_entry = entry; }
    fn main_view(&self) -> String { self.main_view.clone() }
    fn set_main_view(&mut self, view: &str) { self.main_view = view.to_string(); }
    fn set_active_session_id(&mut self, id: Option<&str>) { self.active_session = id.map(str::to_string); }
    fn set_session_loading(&mut self, _loading: bool) {}
    fn clear_file_diff(&mut self) {}
    fn select_session(&mut self, session_id: &str, _url_mode: &str, _skip_track: bool) {
        self.active_session = Some(session_id.to_string());
    }
    fn fetch_session_into_list(&mut self, _session_id: &str) -> &'static str { "missing" }
    fn begin_navigation(&mut self) -> u64 { self.nav_seq += 1; self.nav_seq }
    fn is_current_navigation(&self, navigation: u64) -> bool { navigation == self.nav_seq }
    fn push_warning(&mut self, _title_key: &str) {}
    fn pathname(&self) -> String { self.path.clone() }
    fn history_push(&mut self, path: &str, _state: Option<DraftHistoryState>) { self.path = path.to_string(); }
    fn history_replace(&mut self, path: &str, _state: Option<DraftHistoryState>) { self.path = path.to_string(); }
    fn history_go(&mut self, _delta: i64) {}
    fn landed_state(&self) -> DraftHistoryState {
        DraftHistoryState { draftWorkspaceId: None, draftEntry: None, draftKey: None }
    }
    fn new_uuid(&self) -> String {
        crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4()
    }
    fn is_mobile(&self) -> bool { self.mobile }
}

#[derive(Clone, Debug, Default)]
pub struct SessionRouteController {
    pub listening: bool,
    pub bound: bool,
    pub step_navigation: u64,
    pub step_delta: i64,
    pub gone_sessions: std::collections::BTreeSet<String>,
    pub router_ready: bool,
}

impl SessionRouteController {
    pub fn session_router(&mut self) -> bool {
        self.router_ready = true;
        true
    }

    pub fn replace_with(&self, host: &mut dyn SessionRouteHost, session_id: Option<&str>) -> String {
        let path = session_id
            .map(|id| format!("/session/{id}"))
            .unwrap_or_else(|| "/".to_string());
        let state = if session_id.is_none() {
            current_draft_state(
                host.active_workspace_id().as_deref(),
                Some(host.draft_entry()),
                &host.new_uuid(),
            )
        } else {
            None
        };
        host.history_replace(&path, state);
        path
    }

    pub fn warn_load_failure(&self, host: &mut dyn SessionRouteHost, outcome: &str) {
        let key = if outcome == "not-found" {
            "sessions.notFound"
        } else {
            "sessions.openFailed"
        };
        host.push_warning(key);
    }

    pub fn load_then_retry(&mut self, host: &mut dyn SessionRouteHost, id: &str, step: u64, delta: i64) {
        let outcome = host.fetch_session_into_list(id);
        let current = host.is_current_navigation(step);
        match load_then_retry_decision(outcome, current) {
            RetryDecision::Stop => {
                if current && outcome != "ok" {
                    self.warn_load_failure(host, outcome);
                }
            }
            RetryDecision::AddGone => {
                self.warn_load_failure(host, outcome);
                self.gone_sessions.insert(id.to_string());
                host.history_go(delta);
            }
            RetryDecision::GoBack(_) => {
                host.history_go(delta);
            }
        }
    }

    pub fn restore_draft(&self, host: &mut dyn SessionRouteHost) {
        let landed = host.landed_state();
        let active_ws = host.active_workspace_id();
        let decision = match landed.draftWorkspaceId.as_deref() {
            None => DraftRestore::Nothing,
            Some(ws_id) => draft_restore_decision(
                Some(ws_id),
                active_ws.as_deref(),
                host.workspace_exists(ws_id),
                host.workspace_host_blocked(ws_id),
            ),
        };
        match decision {
            DraftRestore::Nothing | DraftRestore::Blocked => return,
            DraftRestore::SwitchWorkspace => {
                if let Some(ws_id) = landed.draftWorkspaceId.as_deref() {
                    host.select_workspace(ws_id);
                }
            }
            DraftRestore::SameWorkspace => {}
        }
        if let Some(entry) = landed.draftEntry {
            if entry != host.draft_entry() {
                host.set_draft_entry(entry);
            }
        }
    }

    pub fn show_draft(&self, host: &mut dyn SessionRouteHost) {
        host.set_active_session_id(None);
        host.set_session_loading(false);
        host.clear_file_diff();
    }

    pub fn apply_location(&mut self, host: &mut dyn SessionRouteHost, path: &str) {
        let clean = route_location(path);
        let view = if clean.starts_with("/admin/sessions") {
            "sessionAdmin"
        } else {
            "chat"
        };
        host.set_main_view(view);
        if view != "chat" {
            return;
        }
        let sid = clean.strip_prefix("/session/").filter(|s| !s.is_empty());
        match sid {
            None => {
                self.restore_draft(host);
                self.show_draft(host);
            }
            Some(id) if host.active_session_id().as_deref() != Some(id) => {
                host.select_session(id, "none", true);
            }
            Some(_) => {}
        }
    }

    pub fn key_draft_entry(&mut self, host: &mut dyn SessionRouteHost) -> String {
        let key = host.new_uuid();
        let path = host.pathname();
        host.history_replace(
            &path,
            Some(DraftHistoryState {
                draftWorkspaceId: None,
                draftEntry: None,
                draftKey: Some(key.clone()),
            }),
        );
        key
    }

    pub fn watch_draft_entry(&mut self, host: &mut dyn SessionRouteHost) -> Option<String> {
        let clean = route_location(&host.pathname());
        let on_draft = !clean.starts_with("/admin/sessions") && !clean.starts_with("/session/");
        if !on_draft {
            return None;
        }
        let landed = host.landed_state();
        Some(landed.draftKey.unwrap_or_else(|| self.key_draft_entry(host)))
    }

    pub fn write_url(
        &mut self,
        host: &mut dyn SessionRouteHost,
        target: &str,
        mode: &str,
        state: Option<DraftHistoryState>,
    ) {
        let same_entry = route_location(&host.pathname()) == target;
        let decision = url_write_decision(mode, same_entry, state.is_some());
        if matches!(decision, UrlWrite::None) {
            return;
        }
        let _ = host.begin_navigation();
        match decision {
            UrlWrite::Push => host.history_push(target, state),
            UrlWrite::Replace => host.history_replace(target, state),
            UrlWrite::None => {}
        }
    }

    pub fn write_session_url(
        &mut self,
        host: &mut dyn SessionRouteHost,
        session_id: Option<&str>,
        mode: &str,
    ) {
        if host.main_view() != "chat" {
            return;
        }
        let target = session_id
            .map(|id| format!("/session/{id}"))
            .unwrap_or_else(|| "/".to_string());
        let state = if session_id.is_none() {
            current_draft_state(
                host.active_workspace_id().as_deref(),
                Some(host.draft_entry()),
                &host.new_uuid(),
            )
        } else {
            None
        };
        self.write_url(host, &target, mode, state);
    }

    pub fn open_draft(&mut self, host: &mut dyn SessionRouteHost, entry: Option<DraftEntry>) {
        if let Some(e) = entry {
            host.set_draft_entry(e);
        }
        host.set_main_view("chat");
        self.show_draft(host);
        self.write_session_url(host, None, "push");
    }

    pub fn leave_to_draft(&mut self, host: &mut dyn SessionRouteHost) {
        self.show_draft(host);
        self.write_session_url(host, None, "replace");
    }

    pub fn leave_session(&mut self, host: &mut dyn SessionRouteHost) {
        if let Some(next) = host.sessions().into_iter().next() {
            host.select_session(&next, "replace", true);
        } else {
            self.leave_to_draft(host);
        }
    }

    pub fn open_main_view(&mut self, host: &mut dyn SessionRouteHost, view: &str) {
        if view == "sessionAdmin" && !can_open_session_admin(host.is_mobile()) {
            return;
        }
        let path = if view == "sessionAdmin" {
            "/admin/sessions"
        } else {
            return;
        };
        host.set_main_view(view);
        self.write_url(host, path, "push", None);
    }

    pub fn close_main_view(&mut self, host: &mut dyn SessionRouteHost, mode: &str) {
        if host.main_view() == "chat" {
            return;
        }
        host.set_main_view("chat");
        let active = host.active_session_id();
        self.write_session_url(host, active.as_deref(), mode);
    }

    pub fn open_session_admin(&mut self, host: &mut dyn SessionRouteHost) {
        self.open_main_view(host, "sessionAdmin");
    }

    pub fn close_session_admin(&mut self, host: &mut dyn SessionRouteHost, mode: &str) {
        if host.main_view() != "sessionAdmin" {
            return;
        }
        self.close_main_view(host, mode);
    }

    pub fn bind_session_route(&mut self, host: &mut dyn SessionRouteHost) {
        if self.bound {
            return;
        }
        self.session_router();
        let path = host.pathname();
        self.apply_location(host, &path);
        self.bound = true;
        self.listening = true;
    }
}

pub fn create_session_route() -> SessionRouteController {
    SessionRouteController::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn normalizes_history_state() {
        let state = json!({ "draftWorkspaceId": "w1", "draftEntry": "workspace", "draftKey": "k1" });
        let landed = landed_draft_state(Some(&state));
        assert_eq!(landed.draftWorkspaceId.as_deref(), Some("w1"));
        assert_eq!(landed.draftEntry, Some(DraftEntry::Workspace));
        assert_eq!(landed.draftKey.as_deref(), Some("k1"));
        let wrong_types = landed_draft_state(Some(&json!({ "draftWorkspaceId": 5, "draftEntry": "other", "draftKey": null })));
        assert_eq!(wrong_types, DraftHistoryState::default());
        assert_eq!(landed_draft_state(None), DraftHistoryState::default());
        assert_eq!(current_draft_state(None, None, "k"), None);
        let current = current_draft_state(Some("w1"), Some(DraftEntry::NewChat), "k2").unwrap();
        assert_eq!(current.draftEntry, Some(DraftEntry::NewChat));
        assert_eq!(current.draftKey.as_deref(), Some("k2"));
    }

    #[core::prelude::v1::test]
    fn decides_url_writes() {
        assert_eq!(url_write_decision("none", false, false), UrlWrite::None);
        assert_eq!(url_write_decision("push", true, false), UrlWrite::None);
        assert_eq!(url_write_decision("push", true, true), UrlWrite::Replace);
        assert_eq!(url_write_decision("push", false, false), UrlWrite::Push);
        assert_eq!(url_write_decision("replace", false, false), UrlWrite::Replace);
        assert!(on_draft_path("/", false, None));
        assert!(!on_draft_path("/", true, None));
        assert!(!on_draft_path("/", false, Some("s1")));
    }

    #[core::prelude::v1::test]
    fn resolves_routed_sessions() {
        // Known or not routed: allow.
        assert_eq!(resolve_unknown_session(false, false, false, 0, "error", true, false, None, None), RouteResolution::Allow);
        assert_eq!(resolve_unknown_session(true, true, false, 0, "error", true, false, None, None), RouteResolution::Allow);
        // Gone sessions replace with the first session.
        assert_eq!(resolve_unknown_session(true, false, true, 0, "ok", true, false, Some("s0"), None), RouteResolution::ReplaceWith(Some("s0".into())));
        // Pop navigation defers to the background load.
        assert_eq!(resolve_unknown_session(true, false, false, -1, "ok", true, false, None, None), RouteResolution::Defer);
        // Failed fetch: not-found replaces; error keeps admin or the active session.
        assert_eq!(resolve_unknown_session(true, false, false, 0, "not-found", true, false, Some("s0"), None), RouteResolution::ReplaceWith(Some("s0".into())));
        assert_eq!(resolve_unknown_session(true, false, false, 0, "error", true, true, None, None), RouteResolution::ReplaceWithAdmin);
        assert_eq!(resolve_unknown_session(true, false, false, 0, "error", true, false, None, Some("s9")), RouteResolution::ReplaceWith(Some("s9".into())));
        // A superseded navigation allows the route.
        assert_eq!(resolve_unknown_session(true, false, false, 0, "error", false, false, None, None), RouteResolution::Allow);
    }

    #[core::prelude::v1::test]
    fn retries_and_restores_drafts() {
        assert_eq!(load_then_retry_decision("error", true), RetryDecision::Stop);
        assert_eq!(load_then_retry_decision("ok", false), RetryDecision::Stop);
        assert_eq!(load_then_retry_decision("not-found", true), RetryDecision::AddGone);
        assert_eq!(load_then_retry_decision("ok", true), RetryDecision::GoBack(0));

        assert_eq!(draft_restore_decision(None, Some("w1"), true, false), DraftRestore::Nothing);
        assert_eq!(draft_restore_decision(Some("w1"), Some("w1"), true, false), DraftRestore::SameWorkspace);
        assert_eq!(draft_restore_decision(Some("w2"), Some("w1"), true, false), DraftRestore::SwitchWorkspace);
        assert_eq!(draft_restore_decision(Some("w2"), Some("w1"), false, false), DraftRestore::Blocked);
        assert_eq!(draft_restore_decision(Some("w2"), Some("w1"), true, true), DraftRestore::Blocked);

        assert!(draft_watch_entry(true, Some("k"), "k"));
        assert!(!draft_watch_entry(false, Some("k"), "k"));
        assert!(!draft_watch_entry(true, Some("other"), "k"));
    }
}
