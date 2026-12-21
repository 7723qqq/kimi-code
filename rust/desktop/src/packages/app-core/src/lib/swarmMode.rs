use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static SWARM_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default)]
pub struct SwarmModeState {
    pub swarm_mode_by_session: HashMap<String, bool>,
    pub pending_swarm_by_session: HashMap<String, u64>,
}

pub fn mark_swarm_pending(state: &mut SwarmModeState, session_id: &str) -> u64 {
    let token = SWARM_WRITE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    state.pending_swarm_by_session.insert(session_id.to_string(), token);
    token
}

pub fn ack_swarm_pending(state: &mut SwarmModeState, session_id: &str, token: Option<u64>) -> bool {
    let Some(token) = token else { return false };
    if state.pending_swarm_by_session.get(session_id) != Some(&token) {
        return false;
    }
    state.pending_swarm_by_session.remove(session_id);
    true
}

pub fn fold_daemon_swarm_mode(state: &mut SwarmModeState, session_id: &str, daemon_mode: bool) {
    if state.pending_swarm_by_session.contains_key(session_id) {
        return;
    }
    state.swarm_mode_by_session.insert(session_id.to_string(), daemon_mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn applies_daemon_mode_only_without_pending_write() {
        let mut state = SwarmModeState::default();
        fold_daemon_swarm_mode(&mut state, "s1", true);
        assert_eq!(state.swarm_mode_by_session.get("s1"), Some(&true));
        let token = mark_swarm_pending(&mut state, "s2");
        fold_daemon_swarm_mode(&mut state, "s2", true);
        assert_eq!(state.swarm_mode_by_session.get("s2"), None);
        assert!(ack_swarm_pending(&mut state, "s2", Some(token)));
        fold_daemon_swarm_mode(&mut state, "s2", true);
        assert_eq!(state.swarm_mode_by_session.get("s2"), Some(&true));
    }
}