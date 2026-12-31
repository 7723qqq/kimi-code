//! Port of `packages/app-client/src/composables/useWorkspaceTrust.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceTrust.ts";
pub const TS_LINES: usize = 113;

pub trait WorkspaceTrustClient {
    fn active_workspace_id(&self) -> Option<String>;
    fn active_workspace_trust_error(&self) -> Option<String>;
    fn active_workspace_trust_loading(&self) -> bool;
    fn active_workspace_trust(&self) -> Option<bool>;
    fn trust_workspace(&mut self, workspace_id: &str) -> Result<bool, String>;
    fn ensure_workspace_trust(&mut self, workspace_id: &str) -> Result<Option<bool>, String>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspaceTrustClient {
    pub active_workspace: Option<String>,
    pub trust_error: Option<String>,
    pub loading: bool,
    pub trusted: Option<bool>,
}

impl WorkspaceTrustClient for DesktopWorkspaceTrustClient {
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone() }
    fn active_workspace_trust_error(&self) -> Option<String> { self.trust_error.clone() }
    fn active_workspace_trust_loading(&self) -> bool { self.loading }
    fn active_workspace_trust(&self) -> Option<bool> { self.trusted }
    fn trust_workspace(&mut self, _workspace_id: &str) -> Result<bool, String> {
        self.trusted = Some(true);
        Ok(true)
    }
    fn ensure_workspace_trust(&mut self, _workspace_id: &str) -> Result<Option<bool>, String> {
        Ok(self.trusted)
    }
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceTrustState {
    rejected_ids: HashSet<String>,
    trust_gate_open: bool,
    busy_by_workspace_id: HashMap<String, bool>,
    pub shared_watch_installed: bool,
}

impl WorkspaceTrustState {
    pub fn new() -> Self { Self::default() }
    pub fn trust_gate_open(&self) -> bool { self.trust_gate_open }

    fn install_shared_watch(&mut self) {
        if !self.shared_watch_installed { self.shared_watch_installed = true; }
    }

    pub fn on_active_workspace_changed(&mut self) {
        self.trust_gate_open = false;
    }

    pub fn dispose_scope(&mut self) {
        if self.shared_watch_installed { self.shared_watch_installed = false; }
    }

    pub fn trust_error(&self, client: &dyn WorkspaceTrustClient) -> Option<String> { client.active_workspace_trust_error() }

    pub fn busy(&self, client: &dyn WorkspaceTrustClient) -> bool {
        let Some(id) = client.active_workspace_id() else { return false; };
        client.active_workspace_trust_loading() || self.busy_by_workspace_id.get(&id).copied().unwrap_or(false)
    }

    pub fn show_trust_card(&self, client: &dyn WorkspaceTrustClient) -> bool {
        client.active_workspace_id().is_some() && (client.active_workspace_trust() != Some(true) || client.active_workspace_trust_error().is_some())
    }

    pub fn trust_denied(&self, client: &dyn WorkspaceTrustClient) -> bool {
        client.active_workspace_trust() == Some(false) || client.active_workspace_trust_error().is_some()
    }

    pub fn trust_read_pending(&self, client: &dyn WorkspaceTrustClient) -> bool {
        self.show_trust_card(client) && !self.trust_denied(client)
    }

    pub fn trust_rejected(&self, client: &dyn WorkspaceTrustClient) -> bool {
        client.active_workspace_id().is_some_and(|id| self.rejected_ids.contains(&id))
    }

    fn set_busy(&mut self, id: &str, value: bool) {
        self.busy_by_workspace_id.insert(id.to_string(), value);
    }

    pub fn trust_workspace(&mut self, client: &mut dyn WorkspaceTrustClient) -> bool {
        self.install_shared_watch();
        let Some(id) = client.active_workspace_id() else { return false; };
        if client.active_workspace_trust_loading() || self.busy_by_workspace_id.get(&id).copied().unwrap_or(false) { return false; }
        self.set_busy(&id, true);
        let result = client.trust_workspace(&id);
        let still_active = client.active_workspace_id().as_deref() == Some(id.as_str());
        let outcome = if !still_active { false } else {
            match result {
                Ok(true) => { self.trust_gate_open = false; true }
                _ => { self.trust_gate_open = true; false }
            }
        };
        self.set_busy(&id, false);
        outcome
    }

    pub fn reject_trust(&mut self, client: &dyn WorkspaceTrustClient) {
        let Some(id) = client.active_workspace_id() else { return; };
        if self.rejected_ids.contains(&id) { return; }
        self.rejected_ids.insert(id);
    }

    pub fn retry_trust_read(&mut self, client: &mut dyn WorkspaceTrustClient) {
        let Some(id) = client.active_workspace_id() else { return; };
        if client.active_workspace_trust_loading() || self.busy_by_workspace_id.get(&id).copied().unwrap_or(false) { return; }
        self.set_busy(&id, true);
        let result = client.ensure_workspace_trust(&id);
        if client.active_workspace_id().as_deref() != Some(id.as_str()) {
            self.set_busy(&id, false);
            return;
        }
        match result {
            Err(_) => self.trust_gate_open = true,
            Ok(Some(false)) => self.trust_gate_open = true,
            Ok(Some(true)) => self.trust_gate_open = false,
            Ok(None) => self.trust_gate_open = true,
        }
        self.set_busy(&id, false);
    }

    pub fn gate_submit_for_trust(&mut self, client: &mut dyn WorkspaceTrustClient) -> bool {
        if !self.show_trust_card(client) { return true; }
        if self.trust_denied(client) {
            self.trust_gate_open = true;
            if client.active_workspace_trust_error().is_some() { self.retry_trust_read(client); }
        } else {
            self.retry_trust_read(client);
        }
        false
    }
}

pub fn use_workspace_trust() -> WorkspaceTrustState { WorkspaceTrustState::new() }

#[cfg(test)]
mod tests {
    use super::*;

    struct Client { id: Option<String>, error: Option<String>, loading: bool, trust: Option<bool>, write_result: Result<bool, String>, ensure_result: OkEnsure }
    type OkEnsure = Result<Option<bool>, String>;
    impl WorkspaceTrustClient for Client {
        fn active_workspace_id(&self) -> Option<String> { self.id.clone() }
        fn active_workspace_trust_error(&self) -> Option<String> { self.error.clone() }
        fn active_workspace_trust_loading(&self) -> bool { self.loading }
        fn active_workspace_trust(&self) -> Option<bool> { self.trust }
        fn trust_workspace(&mut self, _: &str) -> Result<bool, String> { let r = self.write_result.clone(); if let Ok(true) = r { self.trust = Some(true); } r }
        fn ensure_workspace_trust(&mut self, _: &str) -> OkEnsure { let r = self.ensure_result.clone(); if let Ok(Some(true)) = r { self.trust = Some(true); } r }
    }

    #[core::prelude::v1::test]
    fn derives_trust_state_and_gates_submit() {
        let mut state = use_workspace_trust();
        let mut client = Client { id: Some("w1".into()), error: None, loading: false, trust: None, write_result: Ok(true), ensure_result: Ok(Some(true)) };
        assert!(state.show_trust_card(&client));
        assert!(state.trust_read_pending(&client));
        assert!(!state.trust_denied(&client));
        assert!(!state.gate_submit_for_trust(&mut client));
        assert!(!state.show_trust_card(&client));
        assert_eq!(client.trust, Some(true));
        assert!(state.trust_workspace(&mut client));
        state.reject_trust(&client);
        assert!(state.trust_rejected(&client));
        client.trust = Some(false);
        assert!(state.trust_denied(&client));
        client.write_result = Ok(false);
        assert!(!state.trust_workspace(&mut client));
        assert!(state.trust_gate_open());
        state.on_active_workspace_changed();
        assert!(!state.trust_gate_open());
        client.id = None;
        assert!(!state.show_trust_card(&client));
        assert!(!state.trust_workspace(&mut client));
        assert!(state.gate_submit_for_trust(&mut client));
        state.dispose_scope();
    }
}