//! Port of `packages/app-client/src/stores/auth.ts`.
//!
//! The TS store binds Vue refs to the managed-provider API. Rust keeps the
//! pure logic: workspace nickname normalization, the recent-workspace LRU,
//! workspace-result classification, and the checkAuth retry/epoch rules.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/auth.ts";
pub const TS_LINES: usize = 576;

pub const TS_FUNCTIONS: &[&str] = &["setAuthHooks", "useAuthStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AuthCheckResult", "type"),
    ("SwitchManagedWorkspaceOutcome", "type"),
    ("AuthHooks", "interface"),
    ("useAuthStore", "function"),
    ("authStore", "function"),
];

pub const MAX_RECENT_WORKSPACE_KEYS: usize = 10;

/// `SwitchManagedWorkspaceOutcome`: the result of switching managed workspaces.
#[derive(Clone, Debug, PartialEq)]
pub enum SwitchManagedWorkspaceOutcome {
    Ok { warning: Option<String> },
    Failed { revoked: Option<bool>, errorCode: Option<String>, message: Option<String> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManagedWorkspace {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub current: bool,
}

/// `normalizeWorkspacesWithNickname`: the personal workspace named "Personal"
/// takes the trimmed nickname when one is set.
pub fn normalize_workspaces_with_nickname(workspaces: &[ManagedWorkspace], nickname: Option<&str>) -> Vec<ManagedWorkspace> {
    let trimmed = nickname.unwrap_or("").trim();
    if trimmed.is_empty() {
        return workspaces.to_vec();
    }
    workspaces
        .iter()
        .map(|entry| {
            if entry.kind == "personal" && entry.name == "Personal" {
                ManagedWorkspace { name: trimmed.to_string(), ..entry.clone() }
            } else {
                entry.clone()
            }
        })
        .collect()
}

/// `recordRecentWorkspaceKey`: move-to-front with a 10-entry cap; empty keys
/// are ignored.
pub fn record_recent_workspace_key(recent: &[String], key: Option<&str>) -> Vec<String> {
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return recent.to_vec();
    };
    let mut next: Vec<String> = vec![key.to_string()];
    next.extend(recent.iter().filter(|existing| existing.as_str() != key).cloned());
    next.truncate(MAX_RECENT_WORKSPACE_KEYS);
    next
}

/// Managed workspace listing outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ManagedWorkspacesResult {
    Ok { workspaces: Vec<ManagedWorkspace> },
    Err { error_code: Option<String>, message: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspacesApplied {
    /// True when the error is a revoked business membership.
    pub revoked: bool,
    pub workspaces: Vec<ManagedWorkspace>,
    pub loaded: bool,
    pub error: Option<String>,
    /// The recent-workspace list after the update.
    pub recent: Vec<String>,
}

/// `applyWorkspacesResult`: success normalizes and records the current key;
/// failure keeps the message and reports whether membership was revoked.
pub fn apply_workspaces_result(result: &ManagedWorkspacesResult, nickname: Option<&str>, recent: &[String]) -> WorkspacesApplied {
    match result {
        ManagedWorkspacesResult::Ok { workspaces } => {
            let normalized = normalize_workspaces_with_nickname(workspaces, nickname);
            let current = normalized.iter().find(|entry| entry.current).map(|entry| entry.key.clone());
            WorkspacesApplied {
                revoked: false,
                recent: record_recent_workspace_key(recent, current.as_deref()),
                workspaces: normalized,
                loaded: true,
                error: None,
            }
        }
        ManagedWorkspacesResult::Err { error_code, message } => WorkspacesApplied {
            revoked: is_business_membership_revoked_code(error_code.as_deref()),
            error: Some(message.clone()),
            ..Default::default()
        },
    }
}

/// `isBusinessMembershipRevokedCode` over the string code the API returns.
pub fn is_business_membership_revoked_code(code: Option<&str>) -> bool {
    matches!(code, Some("40310"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthCheckResult {
    Proceed,
    Retry,
    ServerAuthRequired,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthError {
    pub api_code: Option<i64>,
    pub message: String,
}

pub const SERVER_AUTH_UNAUTHORIZED_CODE: i64 = 40101;

/// `runCheckAuth` outcome classification for a settled request.
pub fn classify_auth_result(flight_epoch: u64, epoch: u64, error: Result<(), &AuthError>) -> AuthCheckResult {
    if flight_epoch != epoch {
        return AuthCheckResult::Retry;
    }
    match error {
        Ok(()) => AuthCheckResult::Proceed,
        Err(error) if matches!(error.api_code, Some(401) | Some(SERVER_AUTH_UNAUTHORIZED_CODE)) => AuthCheckResult::ServerAuthRequired,
        Err(_) => AuthCheckResult::Retry,
    }
}

/// The post-check side effects when signed in or out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuthSideEffects {
    pub probe_membership: bool,
    pub reload_workspaces: bool,
    pub clear_managed_state: bool,
}

pub fn auth_side_effects(authenticated: bool, skip_membership_probe: bool, switching_workspace: bool) -> AuthSideEffects {
    if !authenticated {
        return AuthSideEffects { clear_managed_state: true, ..Default::default() };
    }
    AuthSideEffects {
        probe_membership: !skip_membership_probe && !switching_workspace,
        reload_workspaces: !skip_membership_probe && !switching_workspace,
        clear_managed_state: false,
    }
}

/// Single-flight `checkAuth` bookkeeping: a call during a flight marks it
/// dirty, and the trailing call re-runs after the first settles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckAuthFlight {
    pub flight: Option<u64>,
    pub dirty: bool,
    next: u64,
}

impl CheckAuthFlight {
    pub fn call(&mut self) -> FlightDecision {
        if self.flight.is_some() {
            self.dirty = true;
            return FlightDecision::JoinExisting;
        }
        self.next += 1;
        self.flight = Some(self.next);
        FlightDecision::Launch { flight: self.next }
    }

    /// The finally block: clears the slot and re-runs if dirty.
    pub fn settle(&mut self, launched: u64) -> Option<u64> {
        if self.flight != Some(launched) {
            return None;
        }
        self.flight = None;
        if self.dirty {
            self.dirty = false;
            return Some(self.next + 1);
        }
        None
    }

    pub fn mark_dirty(&mut self) {
        if self.flight.is_some() {
            self.dirty = true;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightDecision {
    JoinExisting,
    Launch { flight: u64 },
}

/// `resetAuth` keep-revoked-modal rule.
pub fn revoked_modal_after_reset(keep_revoked_modal: bool) -> bool {
    keep_revoked_modal
}

/// `signedIn` / `isFree` / `hasBusinessWorkspace` derivations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthView {
    pub managed_provider_status: Option<String>,
    pub membership: Option<String>,
    pub workspaces: Vec<ManagedWorkspace>,
    pub workspace_name: Option<String>,
}

impl AuthView {
    pub fn signed_in(&self) -> bool {
        self.managed_provider_status.as_deref() == Some("authenticated")
    }

    pub fn is_free(&self) -> bool {
        self.membership.as_deref() == Some("free")
    }

    pub fn has_business_workspace(&self) -> bool {
        self.workspaces.iter().any(|entry| entry.kind == "business")
            || self.workspace_name.as_deref().map(|name| !name.is_empty()).unwrap_or(false)
    }

    pub fn current_managed_workspace(&self) -> Option<&ManagedWorkspace> {
        self.workspaces.iter().find(|entry| entry.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(key: &str, name: &str, kind: &str, current: bool) -> ManagedWorkspace {
        ManagedWorkspace { key: key.into(), name: name.into(), kind: kind.into(), current }
    }

    #[core::prelude::v1::test]
    fn normalizes_nicknames_and_recents() {
        let list = vec![workspace("p", "Personal", "personal", true), workspace("b", "Biz", "business", false)];
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("  Alice "))[0].name, "Alice");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("Biz"))[1].name, "Biz");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("Biz"))[0].name, "Biz");
        assert_eq!(normalize_workspaces_with_nickname(&list, Some("  ")), list);
        assert_eq!(normalize_workspaces_with_nickname(&list, None), list);

        let recent = vec!["a".to_string(), "b".to_string()];
        assert_eq!(record_recent_workspace_key(&recent, Some("b")), vec!["b".to_string(), "a".to_string()]);
        assert_eq!(record_recent_workspace_key(&recent, None), recent);
        assert_eq!(record_recent_workspace_key(&recent, Some("")), recent);
        let many: Vec<String> = (0..12).map(|i| format!("k{i}")).collect();
        let capped = record_recent_workspace_key(&many, Some("new"));
        assert_eq!(capped.len(), MAX_RECENT_WORKSPACE_KEYS);
        assert_eq!(capped[0], "new");
    }

    #[core::prelude::v1::test]
    fn applies_workspace_results() {
        let nickname = Some("Nick");
        let ok = ManagedWorkspacesResult::Ok { workspaces: vec![workspace("p", "Personal", "personal", true)] };
        let applied = apply_workspaces_result(&ok, nickname, &[]);
        assert!(applied.loaded);
        assert!(!applied.revoked);
        assert_eq!(applied.workspaces[0].name, "Nick");
        let err = ManagedWorkspacesResult::Err { error_code: Some("40310".into()), message: "gone".into() };
        let applied = apply_workspaces_result(&err, nickname, &[]);
        assert!(applied.revoked);
        assert_eq!(applied.error.as_deref(), Some("gone"));
        assert!(!applied.loaded);
        let other = ManagedWorkspacesResult::Err { error_code: Some("500".into()), message: "x".into() };
        assert!(!apply_workspaces_result(&other, nickname, &[]).revoked);
        assert!(is_business_membership_revoked_code(Some("40310")));
        assert!(!is_business_membership_revoked_code(None));
    }

    #[core::prelude::v1::test]
    fn classifies_auth_results_and_side_effects() {
        assert_eq!(classify_auth_result(2, 1, Ok(())), AuthCheckResult::Retry);
        assert_eq!(classify_auth_result(1, 1, Ok(())), AuthCheckResult::Proceed);
        let unauthorized = AuthError { api_code: Some(401), message: "u".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&unauthorized)), AuthCheckResult::ServerAuthRequired);
        let server = AuthError { api_code: Some(SERVER_AUTH_UNAUTHORIZED_CODE), message: "u".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&server)), AuthCheckResult::ServerAuthRequired);
        let offline = AuthError { api_code: None, message: "offline".into() };
        assert_eq!(classify_auth_result(1, 1, Err(&offline)), AuthCheckResult::Retry);

        let signed_out = auth_side_effects(false, false, false);
        assert!(signed_out.clear_managed_state && !signed_out.probe_membership);
        let signed_in = auth_side_effects(true, false, false);
        assert!(signed_in.probe_membership && signed_in.reload_workspaces);
        let switching = auth_side_effects(true, false, true);
        assert!(!switching.probe_membership && !switching.reload_workspaces);
        let skipped = auth_side_effects(true, true, false);
        assert!(!skipped.probe_membership);
    }

    #[core::prelude::v1::test]
    fn tracks_single_flight_check_auth() {
        let mut flights = CheckAuthFlight::default();
        let FlightDecision::Launch { flight: first } = flights.call() else {
            panic!("expected launch");
        };
        assert_eq!(flights.call(), FlightDecision::JoinExisting);
        assert!(flights.dirty);
        // A newer launch supersedes; the older finally is ignored.
        assert_eq!(flights.settle(first), Some(2));
        assert_eq!(flights.settle(first), None);
        flights.mark_dirty();
        assert!(!flights.dirty, "no flight is running");
        let FlightDecision::Launch { flight: second } = flights.call() else {
            panic!("expected launch");
        };
        flights.mark_dirty();
        assert_eq!(flights.settle(second), Some(3));
        assert_eq!(flights.settle(second), None);
        assert!(!revoked_modal_after_reset(false));
        assert!(revoked_modal_after_reset(true));
    }

    #[core::prelude::v1::test]
    fn derives_auth_view() {
        let mut view = AuthView { managed_provider_status: Some("authenticated".into()), ..Default::default() };
        assert!(view.signed_in());
        assert!(!view.is_free());
        view.membership = Some("free".into());
        assert!(view.is_free());
        assert!(!view.has_business_workspace());
        view.workspaces = vec![workspace("b", "Biz", "business", true)];
        assert!(view.has_business_workspace());
        assert_eq!(view.current_managed_workspace().map(|w| w.key.as_str()), Some("b"));
        view.workspaces.clear();
        view.workspace_name = Some("Named".into());
        assert!(view.has_business_workspace());
        view.workspace_name = Some(String::new());
        assert!(!view.has_business_workspace());
        view.managed_provider_status = Some("anonymous".into());
        assert!(!view.signed_in());
    }
}
