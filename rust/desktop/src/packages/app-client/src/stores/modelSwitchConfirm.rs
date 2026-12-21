//! Port of packages/app-client/src/stores/modelSwitchConfirm.ts (pure state).

use std::collections::HashMap;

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitchConfirmState {
    pending: Option<ModelSwitchConfirmRequest>,
    compaction_waits: HashMap<u64, CompactionWait>,
    wait_by_session: HashMap<String, u64>,
    next_wait_id: u64,
}

impl ModelSwitchConfirmState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending(&self) -> Option<&ModelSwitchConfirmRequest> {
        self.pending.as_ref()
    }

    pub fn request_confirm(&mut self, request: ModelSwitchConfirmRequest) -> Option<ModelSwitchAction> {
        let previous = self.pending.replace(request);
        previous.map(|_| ModelSwitchAction::Cancel)
    }

    pub fn settle(&mut self, _action: ModelSwitchAction) -> Option<ModelSwitchConfirmRequest> {
        self.pending.take()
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

    pub fn has_compaction_wait(&self, session_id: &str) -> bool {
        self.wait_by_session.contains_key(session_id)
    }

    pub fn reset_for_test(&mut self) {
        self.pending = None;
        self.compaction_waits.clear();
        self.wait_by_session.clear();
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