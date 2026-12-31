//! Port of packages/app-client/src/stores/sessionRuntime.ts (pure state).

use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRuntime {
    pub pending_model: Option<u64>,
    pub subagent_card_serials: Option<HashMap<String, f64>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRuntimeStore {
    pub runtimes: HashMap<String, SessionRuntime>,
    pub last_turn_reason_change_by_session: HashMap<String, u32>,
    pub fork_in_flight_by_session: HashMap<String, bool>,
    pub session_status_settled_by_session: HashMap<String, bool>,
    pub unavailable_model_by_session: HashMap<String, String>,
    model_write_seq: u64,
}

impl SessionRuntimeStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn runtime_for(&mut self, session_id: &str) -> &mut SessionRuntime {
        self.runtimes.entry(session_id.to_string()).or_default()
    }

    pub fn peek_runtime(&self, session_id: &str) -> Option<&SessionRuntime> {
        self.runtimes.get(session_id)
    }

    pub fn mark_model_pending(&mut self, session_id: &str) -> u64 {
        self.model_write_seq += 1;
        let token = self.model_write_seq;
        self.runtime_for(session_id).pending_model = Some(token);
        token
    }

    pub fn ack_model_pending(&mut self, session_id: &str, token: Option<u64>) {
        let Some(token) = token else {
            return;
        };
        if let Some(entry) = self.runtimes.get_mut(session_id) {
            if entry.pending_model == Some(token) {
                entry.pending_model = None;
            }
        }
    }

    pub fn dispose(&mut self, session_id: &str) {
        self.runtimes.remove(session_id);
        self.last_turn_reason_change_by_session.remove(session_id);
        self.fork_in_flight_by_session.remove(session_id);
        self.session_status_settled_by_session.remove(session_id);
        self.unavailable_model_by_session.remove(session_id);
    }

    pub fn note_last_turn_reason_change(&mut self, session_id: &str) {
        let count = self
            .last_turn_reason_change_by_session
            .entry(session_id.to_string())
            .or_insert(0);
        *count += 1;
    }
}

fn create_session_runtime() -> SessionRuntime {
    SessionRuntime {
        pending_model: None,
        subagent_card_serials: None,
    }
}

#[cfg(test)]
mod tests {
    use super::SessionRuntimeStore;

    #[core::prelude::v1::test]
    fn tracks_pending_model_tokens_and_ignores_stale_acks() {
        let mut store = SessionRuntimeStore::new();
        let first = store.mark_model_pending("s1");
        let second = store.mark_model_pending("s1");
        assert_eq!(store.peek_runtime("s1").unwrap().pending_model, Some(second));
        store.ack_model_pending("s1", Some(first));
        assert_eq!(store.peek_runtime("s1").unwrap().pending_model, Some(second));
        store.ack_model_pending("s1", Some(second));
        assert_eq!(store.peek_runtime("s1").unwrap().pending_model, None);
        store.ack_model_pending("missing", Some(second));
    }

    #[core::prelude::v1::test]
    fn counts_turn_reason_changes_and_disposes_session_state() {
        let mut store = SessionRuntimeStore::new();
        store.note_last_turn_reason_change("s1");
        store.note_last_turn_reason_change("s1");
        store.fork_in_flight_by_session.insert("s1".to_string(), true);
        assert_eq!(store.last_turn_reason_change_by_session.get("s1"), Some(&2));
        store.dispose("s1");
        assert!(store.peek_runtime("s1").is_none());
        assert!(!store.last_turn_reason_change_by_session.contains_key("s1"));
        assert!(!store.fork_in_flight_by_session.contains_key("s1"));
    }
}


pub fn session_runtime_store() -> std::sync::Arc<std::sync::Mutex<SessionRuntimeStore>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<SessionRuntimeStore>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(SessionRuntimeStore::new()))).clone()
}

pub fn sessionRuntimeStore() -> std::sync::Arc<std::sync::Mutex<SessionRuntimeStore>> {
    session_runtime_store()
}
