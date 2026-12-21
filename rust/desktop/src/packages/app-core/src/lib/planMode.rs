use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static PLAN_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default)]
pub struct PlanModeState {
    pub plan_mode_by_session: HashMap<String, bool>,
    pub pending_plan_by_session: HashMap<String, u64>,
}

pub fn mark_plan_pending(state: &mut PlanModeState, session_id: &str) -> u64 {
    let token = PLAN_WRITE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    state.pending_plan_by_session.insert(session_id.to_string(), token);
    token
}

pub fn ack_plan_pending(state: &mut PlanModeState, session_id: &str, token: Option<u64>) -> bool {
    let Some(token) = token else { return false };
    if state.pending_plan_by_session.get(session_id) != Some(&token) {
        return false;
    }
    state.pending_plan_by_session.remove(session_id);
    true
}

pub fn fold_daemon_plan_mode(state: &mut PlanModeState, session_id: &str, daemon_mode: bool) {
    if state.pending_plan_by_session.contains_key(session_id) {
        return;
    }
    state.plan_mode_by_session.insert(session_id.to_string(), daemon_mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn ignores_daemon_updates_until_pending_token_acked() {
        let mut state = PlanModeState::default();
        let token = mark_plan_pending(&mut state, "s1");
        fold_daemon_plan_mode(&mut state, "s1", false);
        assert_eq!(state.plan_mode_by_session.get("s1"), None);
        assert!(!ack_plan_pending(&mut state, "s1", Some(token + 1)));
        assert!(ack_plan_pending(&mut state, "s1", Some(token)));
        fold_daemon_plan_mode(&mut state, "s1", true);
        assert_eq!(state.plan_mode_by_session.get("s1"), Some(&true));
        assert!(!ack_plan_pending(&mut state, "s1", None));
    }
}