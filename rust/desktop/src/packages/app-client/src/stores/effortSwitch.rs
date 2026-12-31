//! Port of packages/app-client/src/stores/effortSwitch.ts.

use std::sync::{Arc, Mutex, OnceLock};
use super::client_config_loader::ClientConfigLoader;
use crate::packages::app_core::src::lib::effort_switch::{EffortSwitchConfig, EFFORT_SWITCH_CONFIG_NAME, parse_effort_switch_config};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffortSwitchAction {
    Continue,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffortSwitchSessionType {
    Old,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffortSwitchConfirmRequest {
    pub from_effort: String,
    pub to_effort: String,
    pub session_type: EffortSwitchSessionType,
    pub hint: Option<String>,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEffortSwitch {
    pub request: EffortSwitchConfirmRequest,
}

#[derive(Debug, Default)]
pub struct EffortSwitchState {
    pub config: ClientConfigLoader<EffortSwitchConfig>,
    pending: Option<PendingEffortSwitch>,
    pending_completion: Option<std::sync::mpsc::Sender<EffortSwitchAction>>,
}

impl EffortSwitchState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending(&self) -> Option<&PendingEffortSwitch> {
        self.pending.as_ref()
    }

    pub fn request_confirm(&mut self, request: EffortSwitchConfirmRequest) -> Option<EffortSwitchAction> {
        if let Some(completion) = self.pending_completion.take() { let _ = completion.send(EffortSwitchAction::Cancel); }
        let previous = self.pending.replace(PendingEffortSwitch { request });
        previous.map(|_| EffortSwitchAction::Cancel)
    }

    pub fn request_confirm_with_completion(&mut self, request: EffortSwitchConfirmRequest) -> std::sync::mpsc::Receiver<EffortSwitchAction> {
        self.request_confirm(request);
        let (sender, receiver) = std::sync::mpsc::channel();
        self.pending_completion = Some(sender);
        receiver
    }

    pub fn settle(&mut self, action: EffortSwitchAction) -> Option<EffortSwitchConfirmRequest> {
        let pending = self.pending.take()?;
        if let Some(completion) = self.pending_completion.take() { let _ = completion.send(action); }
        Some(pending.request)
    }

    pub fn reset_for_test(&mut self) {
        self.config.reset();
        self.pending = None;
        self.pending_completion = None;
    }

    pub fn peek(&self) -> Option<&EffortSwitchConfig> { self.config.value() }
    pub fn needs_load(&self) -> bool { self.config.needs_load() }
    pub fn refresh(&mut self) -> Result<(), String> {
        self.config.refresh(EFFORT_SWITCH_CONFIG_NAME, |raw| parse_effort_switch_config(Some(raw)), None, true, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(to: &str) -> EffortSwitchConfirmRequest {
        EffortSwitchConfirmRequest {
            from_effort: "low".to_string(),
            to_effort: to.to_string(),
            session_type: EffortSwitchSessionType::New,
            hint: None,
            warning: None,
        }
    }

    #[core::prelude::v1::test]
    fn replaces_pending_with_cancel_and_settles_once() {
        let mut state = EffortSwitchState::new();
        assert_eq!(state.request_confirm(request("high")), None);
        assert_eq!(state.pending().unwrap().request.to_effort, "high");
        assert_eq!(state.request_confirm(request("max")), Some(EffortSwitchAction::Cancel));
        assert_eq!(state.pending().unwrap().request.to_effort, "max");
        let settled = state.settle(EffortSwitchAction::Continue).unwrap();
        assert_eq!(settled.to_effort, "max");
        assert!(state.settle(EffortSwitchAction::Cancel).is_none());
        state.request_confirm(request("low"));
        state.reset_for_test();
        assert!(state.pending().is_none());
    }
}


pub fn effort_switch_store() -> Arc<Mutex<EffortSwitchState>> {
    static STORE: OnceLock<Arc<Mutex<EffortSwitchState>>> = OnceLock::new();
    STORE.get_or_init(|| Arc::new(Mutex::new(EffortSwitchState::new()))).clone()
}

pub fn effortSwitchStore() -> Arc<Mutex<EffortSwitchState>> { effort_switch_store() }
