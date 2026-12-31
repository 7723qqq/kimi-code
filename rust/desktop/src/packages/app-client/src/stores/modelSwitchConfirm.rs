//! Port of packages/app-client/src/stores/modelSwitchConfirm.ts.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use super::client_config_loader::ClientConfigLoader;
use crate::packages::app_core::src::lib::model_switch_confirm::{ModelSwitchConfirmConfig, MODEL_SWITCH_CONFIRM_CONFIG_NAME, parse_model_switch_confirm_config};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSwitchAction {
    Compact,
    Continue,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSwitchSessionType {
    Old,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSwitchConfirmRequest {
    pub from_model: String,
    pub to_model: String,
    pub session_type: ModelSwitchSessionType,
    pub hint: Option<String>,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSwitchCompactionOutcome {
    Completed,
    Cancelled,
    Timeout,
    RequestFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionWait {
    pub id: u64,
    pub session_id: String,
    pub timeout_ms: u64,
    pub outcome: Option<ModelSwitchCompactionOutcome>,
}

#[derive(Debug, Default)]
pub struct ModelSwitchConfirmState {
    pending: Option<ModelSwitchConfirmRequest>,
    pending_completion: Option<std::sync::mpsc::Sender<ModelSwitchAction>>,
    pub config: ClientConfigLoader<ModelSwitchConfirmConfig>,
    compaction_waits: HashMap<u64, CompactionWait>,
    wait_by_session: HashMap<String, u64>,
    prompt_queue_holds: HashMap<String, HashSet<u64>>,
    next_hold_id: u64,
    next_wait_id: u64,
}

impl ModelSwitchConfirmState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn peek(&self) -> Option<&ModelSwitchConfirmConfig> { self.config.value() }

    pub fn needs_load(&self) -> bool { self.config.needs_load() }

    pub fn refresh(&mut self) -> Result<(), String> {
        self.config.refresh(MODEL_SWITCH_CONFIRM_CONFIG_NAME, |raw| parse_model_switch_confirm_config(Some(raw)), None, true, false)
    }

    pub fn hold_prompt_queue(&mut self, session_id: &str) -> u64 {
        self.next_hold_id = self.next_hold_id.wrapping_add(1);
        let id = self.next_hold_id;
        self.prompt_queue_holds.entry(session_id.to_string()).or_default().insert(id);
        id
    }

    pub fn release_prompt_queue(&mut self, session_id: &str, id: u64) -> bool {
        let Some(holds) = self.prompt_queue_holds.get_mut(session_id) else { return false; };
        if !holds.remove(&id) { return false; }
        if holds.is_empty() { self.prompt_queue_holds.remove(session_id); }
        true
    }

    pub fn holds_prompt_queue(&self, session_id: &str) -> bool {
        self.prompt_queue_holds.get(session_id).is_some_and(|holds| !holds.is_empty())
    }

    pub fn pending(&self) -> Option<&ModelSwitchConfirmRequest> {
        self.pending.as_ref()
    }

    pub fn request_confirm(&mut self, request: ModelSwitchConfirmRequest) -> Option<ModelSwitchAction> {
        if let Some(completion) = self.pending_completion.take() { let _ = completion.send(ModelSwitchAction::Cancel); }
        let previous = self.pending.replace(request);
        previous.map(|_| ModelSwitchAction::Cancel)
    }

    pub fn request_confirm_with_completion(&mut self, request: ModelSwitchConfirmRequest) -> std::sync::mpsc::Receiver<ModelSwitchAction> {
        self.request_confirm(request);
        let (sender, receiver) = std::sync::mpsc::channel();
        self.pending_completion = Some(sender);
        receiver
    }

    pub fn settle(&mut self, action: ModelSwitchAction) -> Option<ModelSwitchConfirmRequest> {
        let request = self.pending.take()?;
        if let Some(completion) = self.pending_completion.take() { let _ = completion.send(action); }
        Some(request)
    }

    pub fn wait_compaction_settled(&mut self, session_id: &str, timeout_ms: u64) -> u64 {
        if let Some(existing) = self.wait_by_session.get(session_id) {
            return *existing;
        }
        self.next_wait_id += 1;
        let id = self.next_wait_id;
        self.compaction_waits.insert(
            id,
            CompactionWait {
                id,
                session_id: session_id.to_string(),
                timeout_ms,
                outcome: None,
            },
        );
        self.wait_by_session.insert(session_id.to_string(), id);
        id
    }

    pub fn note_compaction_settled(
        &mut self,
        session_id: &str,
        outcome: ModelSwitchCompactionOutcome,
    ) -> bool {
        let Some(id) = self.wait_by_session.remove(session_id) else {
            return false;
        };
        if let Some(wait) = self.compaction_waits.get_mut(&id) {
            wait.outcome = Some(outcome);
        }
        true
    }

    pub fn timeout_compaction_wait(&mut self, wait_id: u64) -> bool {
        let Some(wait) = self.compaction_waits.get_mut(&wait_id) else {
            return false;
        };
        if wait.outcome.is_some() {
            return false;
        }
        wait.outcome = Some(ModelSwitchCompactionOutcome::Timeout);
        if self.wait_by_session.get(&wait.session_id) == Some(&wait_id) {
            self.wait_by_session.remove(&wait.session_id);
        }
        true
    }

    pub fn wait_outcome(&self, wait_id: u64) -> Option<ModelSwitchCompactionOutcome> {
        self.compaction_waits.get(&wait_id).and_then(|wait| wait.outcome)
    }

    pub fn take_wait_outcome(&mut self, wait_id: u64) -> Option<ModelSwitchCompactionOutcome> {
        let outcome = self.wait_outcome(wait_id)?;
        self.compaction_waits.remove(&wait_id);
        Some(outcome)
    }

    pub fn has_compaction_wait(&self, session_id: &str) -> bool {
        self.wait_by_session.contains_key(session_id)
    }

    pub fn reset_for_test(&mut self) {
        self.config.reset();
        self.pending = None;
        self.pending_completion = None;
        self.compaction_waits.clear();
        self.wait_by_session.clear();
        self.prompt_queue_holds.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(to: &str) -> ModelSwitchConfirmRequest {
        ModelSwitchConfirmRequest {
            from_model: "old".to_string(),
            to_model: to.to_string(),
            session_type: ModelSwitchSessionType::Old,
            hint: None,
            warning: None,
        }
    }

    #[core::prelude::v1::test]
    fn replaces_pending_confirmation_with_cancel() {
        let mut state = ModelSwitchConfirmState::new();
        assert_eq!(state.request_confirm(request("m1")), None);
        assert_eq!(state.request_confirm(request("m2")), Some(ModelSwitchAction::Cancel));
        assert_eq!(state.pending().unwrap().to_model, "m2");
        assert_eq!(state.settle(ModelSwitchAction::Compact).unwrap().to_model, "m2");
        assert!(state.settle(ModelSwitchAction::Continue).is_none());
    }

    #[core::prelude::v1::test]
    fn prompt_holds_count_independently_of_compaction_waits() {
        let mut state = ModelSwitchConfirmState::new();
        let wait = state.wait_compaction_settled("s1", 5000);
        assert!(!state.holds_prompt_queue("s1"));
        let first = state.hold_prompt_queue("s1");
        let second = state.hold_prompt_queue("s1");
        let other = state.hold_prompt_queue("s2");
        assert!(state.release_prompt_queue("s1", first));
        assert!(!state.release_prompt_queue("s1", first));
        assert!(state.holds_prompt_queue("s1"));
        assert!(state.note_compaction_settled("s1", ModelSwitchCompactionOutcome::Completed));
        assert!(state.holds_prompt_queue("s1"));
        assert_eq!(state.take_wait_outcome(wait), Some(ModelSwitchCompactionOutcome::Completed));
        assert_eq!(state.take_wait_outcome(wait), None);
        assert!(state.release_prompt_queue("s1", second));
        assert!(!state.holds_prompt_queue("s1"));
        assert!(state.holds_prompt_queue("s2"));
        assert!(state.release_prompt_queue("s2", other));
        assert!(state.prompt_queue_holds.is_empty());
    }

    #[core::prelude::v1::test]
    fn confirmation_completion_resolves_replacement_and_selection_once() {
        let mut state = ModelSwitchConfirmState::new();
        let first = state.request_confirm_with_completion(request("m1"));
        let second = state.request_confirm_with_completion(request("m2"));
        assert_eq!(first.try_recv(), Ok(ModelSwitchAction::Cancel));
        assert_eq!(second.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
        assert_eq!(state.settle(ModelSwitchAction::Continue).unwrap().to_model, "m2");
        assert_eq!(second.try_recv(), Ok(ModelSwitchAction::Continue));
        assert!(state.settle(ModelSwitchAction::Compact).is_none());
    }

    #[core::prelude::v1::test]
    fn coalesces_compaction_waits_and_settles_or_times_out_once() {
        let mut state = ModelSwitchConfirmState::new();
        let first = state.wait_compaction_settled("s1", 5000);
        let same = state.wait_compaction_settled("s1", 1000);
        assert_eq!(first, same);
        assert!(state.has_compaction_wait("s1"));
        assert!(state.note_compaction_settled("s1", ModelSwitchCompactionOutcome::Completed));
        assert!(!state.note_compaction_settled("s1", ModelSwitchCompactionOutcome::Cancelled));
        assert!(!state.has_compaction_wait("s1"));
        assert_eq!(state.wait_outcome(first), Some(ModelSwitchCompactionOutcome::Completed));
        assert!(!state.timeout_compaction_wait(first));

        let wait = state.wait_compaction_settled("s2", 2000);
        assert!(state.timeout_compaction_wait(wait));
        assert_eq!(state.wait_outcome(wait), Some(ModelSwitchCompactionOutcome::Timeout));
        assert!(!state.has_compaction_wait("s2"));
        state.reset_for_test();
        assert!(state.pending().is_none());
        assert!(state.compaction_waits.is_empty());
    }
}


pub fn model_switch_confirm_store() -> Arc<Mutex<ModelSwitchConfirmState>> {
    static STORE: OnceLock<Arc<Mutex<ModelSwitchConfirmState>>> = OnceLock::new();
    STORE.get_or_init(|| Arc::new(Mutex::new(ModelSwitchConfirmState::new()))).clone()
}

pub fn modelSwitchConfirmStore() -> Arc<Mutex<ModelSwitchConfirmState>> { model_switch_confirm_store() }

pub struct PromptQueueHold {
    store: Arc<Mutex<ModelSwitchConfirmState>>,
    session_id: String,
    id: u64,
    released: bool,
}

impl PromptQueueHold {
    pub fn release(&mut self) {
        if self.released { return; }
        self.released = true;
        self.store.lock().unwrap_or_else(|error| error.into_inner()).release_prompt_queue(&self.session_id, self.id);
    }
}

impl Drop for PromptQueueHold { fn drop(&mut self) { self.release(); } }

pub fn hold_prompt_queue(session_id: &str) -> PromptQueueHold {
    let store = model_switch_confirm_store();
    let id = store.lock().unwrap_or_else(|error| error.into_inner()).hold_prompt_queue(session_id);
    PromptQueueHold { store, session_id: session_id.to_string(), id, released: false }
}

pub fn holds_prompt_queue(session_id: &str) -> bool {
    model_switch_confirm_store().lock().unwrap_or_else(|error| error.into_inner()).holds_prompt_queue(session_id)
}
