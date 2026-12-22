//! Port of `packages/app-client/src/client/sessionRoute.ts`.
//!
//! The TS module drives a vue-router instance and browser history. Rust keeps
//! the pure decisions: draft history state normalization, URL-write rules,
//! route resolution for unknown sessions, and the draft restore gate.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/client/sessionRoute.ts";
pub const TS_LINES: usize = 257;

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
