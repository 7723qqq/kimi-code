//! Port of `packages/app-client/src/composables/useWorkspaceTrustState.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceTrustState.ts";
pub const TS_LINES: usize = 97;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceTrustState"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustOutcome {
    pub status: String,
    pub trusted: bool,
}

impl TrustOutcome {
    pub fn success(trusted: bool) -> Self {
        Self { status: "success".into(), trusted }
    }
}

pub fn active_workspace_trust(
    active_workspace_id: Option<&str>,
    trust_by_workspace_id: &HashMap<String, bool>,
) -> Option<bool> {
    let id = active_workspace_id.filter(|id| !id.is_empty())?;
    trust_by_workspace_id.get(id).copied()
}

pub fn active_workspace_trust_error<'a, T>(
    active_workspace_id: Option<&str>,
    trust_error_by_workspace_id: &'a HashMap<String, T>,
) -> Option<&'a T> {
    active_workspace_id.and_then(|id| trust_error_by_workspace_id.get(id))
}

pub fn active_workspace_trust_loading(
    active_workspace_id: Option<&str>,
    trust_loading_by_workspace_id: &BTreeMap<String, bool>,
) -> bool {
    active_workspace_id.is_some_and(|id| trust_loading_by_workspace_id.get(id).copied() == Some(true))
}

pub fn should_load_skills_after_ensure(
    result: &TrustOutcome,
    active_workspace_id: Option<&str>,
    target_id: &str,
    aborted: bool,
) -> bool {
    result.status == "success" && result.trusted && active_workspace_id == Some(target_id) && !aborted
}

pub fn should_load_skills_after_trust(result: &TrustOutcome) -> bool {
    result.status == "success" && result.trusted
}

pub fn session_needs_skill_load(
    active_session_id: Option<&str>,
    belongs_to_workspace: bool,
    skills_by_session_has_key: bool,
) -> Option<String> {
    let sid = active_session_id?;
    (belongs_to_workspace && !skills_by_session_has_key).then(|| sid.to_string())
}

/// Controller mirroring `createWorkspaceTrustState()` in `useWorkspaceTrustState.ts`.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceTrustStateController {
    pub trust_by_workspace: HashMap<String, bool>,
    pub error_by_workspace: HashMap<String, String>,
    pub loading_by_workspace: HashMap<String, bool>,
}

impl WorkspaceTrustStateController {
    pub fn ensure_workspace_trust(
        &mut self,
        workspace_id: &str,
        active_workspace_id: Option<&str>,
        aborted: bool,
        fetch_trust: &mut dyn FnMut(&str) -> TrustOutcome,
        load_skills: &mut dyn FnMut(&str),
    ) -> TrustOutcome {
        self.loading_by_workspace.insert(workspace_id.to_string(), true);
        let outcome = fetch_trust(workspace_id);
        self.loading_by_workspace.insert(workspace_id.to_string(), false);
        if outcome.status == "success" {
            self.trust_by_workspace.insert(workspace_id.to_string(), outcome.trusted);
            self.error_by_workspace.remove(workspace_id);
        } else {
            self.error_by_workspace.insert(workspace_id.to_string(), outcome.status.clone());
        }
        if should_load_skills_after_ensure(&outcome, active_workspace_id, workspace_id, aborted) {
            load_skills(workspace_id);
        }
        outcome
    }

    pub fn trust_workspace(
        &mut self,
        workspace_id: &str,
        apply_trust: &mut dyn FnMut(&str) -> TrustOutcome,
        load_skills: &mut dyn FnMut(&str),
    ) -> TrustOutcome {
        let outcome = apply_trust(workspace_id);
        if outcome.status == "success" {
            self.trust_by_workspace.insert(workspace_id.to_string(), outcome.trusted);
            self.error_by_workspace.remove(workspace_id);
        }
        if should_load_skills_after_trust(&outcome) {
            load_skills(workspace_id);
        }
        outcome
    }

    pub fn observe_workspace(&mut self, workspace_id: &str, trusted: bool) {
        self.trust_by_workspace.insert(workspace_id.to_string(), trusted);
    }

    pub fn observe_active_workspace(
        &mut self,
        active_workspace_id: Option<&str>,
        ensure: &mut dyn FnMut(&mut Self, &str),
    ) {
        if let Some(id) = active_workspace_id {
            if !self.trust_by_workspace.contains_key(id) {
                ensure(self, id);
            }
        }
    }
}

pub fn create_workspace_trust_state() -> WorkspaceTrustStateController {
    WorkspaceTrustStateController::default()
}

pub fn use_workspace_trust_state() -> WorkspaceTrustStateController {
    create_workspace_trust_state()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_active_trust_error_and_loading() {
        let mut trust = HashMap::new();
        trust.insert("w1".to_string(), true);
        assert_eq!(active_workspace_trust(None, &trust), None);
        assert_eq!(active_workspace_trust(Some("w2"), &trust), None);
        assert_eq!(active_workspace_trust(Some("w1"), &trust), Some(true));
        let mut errors = HashMap::new();
        errors.insert("w1".to_string(), "denied".to_string());
        assert_eq!(active_workspace_trust_error(Some("w1"), &errors).map(String::as_str), Some("denied"));
        assert_eq!(active_workspace_trust_error(Some("w2"), &errors), None);
        let mut loading = BTreeMap::new();
        loading.insert("w1".to_string(), true);
        assert!(active_workspace_trust_loading(Some("w1"), &loading));
        assert!(!active_workspace_trust_loading(Some("w2"), &loading));
        assert!(!active_workspace_trust_loading(None, &loading));
    }

    #[core::prelude::v1::test]
    fn gates_skill_loading_on_trust_outcome() {
        let ok = TrustOutcome::success(true);
        let failed = TrustOutcome { status: "error".into(), trusted: false };
        assert!(should_load_skills_after_ensure(&ok, Some("w1"), "w1", false));
        assert!(!should_load_skills_after_ensure(&ok, Some("w2"), "w1", false));
        assert!(!should_load_skills_after_ensure(&ok, Some("w1"), "w1", true));
        assert!(!should_load_skills_after_ensure(&failed, Some("w1"), "w1", false));
        assert!(should_load_skills_after_trust(&ok));
        assert!(!should_load_skills_after_trust(&failed));
        assert_eq!(session_needs_skill_load(Some("s1"), true, false).as_deref(), Some("s1"));
        assert_eq!(session_needs_skill_load(Some("s1"), true, true), None);
        assert_eq!(session_needs_skill_load(Some("s1"), false, false), None);
        assert_eq!(session_needs_skill_load(None, true, false), None);
    }
}
