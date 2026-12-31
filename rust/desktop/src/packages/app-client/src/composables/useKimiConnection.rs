//! Port of `packages/app-client/src/composables/useKimiConnection.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useKimiConnection.ts";
pub const TS_LINES: usize = 125;

pub const TS_FUNCTIONS: &[&str] = &["useKimiConnection"];

pub const MAIN_AGENT_ID: &str = "main";

pub trait KimiConnectionHost {
    fn has_connection(&self) -> bool;
    fn websocket_available(&self) -> bool;
    fn trace_connecting(&mut self);
    fn mark_connecting(&mut self);
    fn connect(&mut self, debug_context: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopKimiConnectionHost {
    pub connected: bool,
    pub ws_available: bool,
    pub connecting: bool,
    pub connect_calls: u64,
}

impl KimiConnectionHost for DesktopKimiConnectionHost {
    fn has_connection(&self) -> bool { self.connected }
    fn websocket_available(&self) -> bool { self.ws_available }
    fn trace_connecting(&mut self) {}
    fn mark_connecting(&mut self) { self.connecting = true; }
    fn connect(&mut self, _debug_context: bool) { self.connect_calls += 1; }
}

/// Returns whether a new event connection was initiated.
pub fn connect_events_if_needed(host: &mut dyn KimiConnectionHost, show_debug_context: bool) -> bool {
    if host.has_connection() {
        return false;
    }
    if !host.websocket_available() {
        return false;
    }
    host.trace_connecting();
    host.mark_connecting();
    host.connect(show_debug_context);
    true
}

pub trait KimiAgentStateEventHost {
    fn forget_agent(&mut self, session_id: &str, agent_id: &str);
    fn handle_agent_ended(&mut self, session_id: &str, agent_id: &str);
    fn set_state(&mut self, session_id: &str, agent_id: &str, status: &str) -> Option<String>;
    fn set_pending_compaction(&mut self, session_id: &str, pending: Option<&str>);
    fn settle_continue_turn_start(&mut self, session_id: &str);
    fn apply_main_agent_state(&mut self, session_id: &str, pending_compaction: Option<&str>);
    fn observe_main_compaction(&mut self, session_id: &str);
    fn prune_settled_optimistic_prompts(&mut self, session_id: &str);
    fn resume_queue_if_idle(&mut self, session_id: &str);
    fn promote_goal_queue_if_requested(&mut self, session_id: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopKimiAgentStateEventHost {
    pub states: std::collections::BTreeMap<(String, String), String>,
}

impl KimiAgentStateEventHost for DesktopKimiAgentStateEventHost {
    fn forget_agent(&mut self, session_id: &str, agent_id: &str) {
        self.states.remove(&(session_id.to_string(), agent_id.to_string()));
    }
    fn handle_agent_ended(&mut self, session_id: &str, agent_id: &str) {
        self.states.remove(&(session_id.to_string(), agent_id.to_string()));
    }
    fn set_state(&mut self, session_id: &str, agent_id: &str, status: &str) -> Option<String> {
        self.states.insert((session_id.to_string(), agent_id.to_string()), status.to_string())
    }
    fn set_pending_compaction(&mut self, _session_id: &str, _pending: Option<&str>) {}
    fn settle_continue_turn_start(&mut self, _session_id: &str) {}
    fn apply_main_agent_state(&mut self, _session_id: &str, _pending_compaction: Option<&str>) {}
    fn observe_main_compaction(&mut self, _session_id: &str) {}
    fn prune_settled_optimistic_prompts(&mut self, _session_id: &str) {}
    fn resume_queue_if_idle(&mut self, _session_id: &str) {}
    fn promote_goal_queue_if_requested(&mut self, _session_id: &str) {}
}

pub fn handle_agent_state_event(
    session_id: &str,
    agent_id: &str,
    status: &str,
    pending_compaction: Option<&str>,
    host: &mut dyn KimiAgentStateEventHost,
) {
    if status == "ended" {
        host.forget_agent(session_id, agent_id);
        host.handle_agent_ended(session_id, agent_id);
        return;
    }
    let applied = host.set_state(session_id, agent_id, status);
    if agent_id != MAIN_AGENT_ID {
        return;
    }
    let _ = applied;
    host.set_pending_compaction(session_id, pending_compaction);
    host.settle_continue_turn_start(session_id);
    host.apply_main_agent_state(session_id, pending_compaction);
    host.observe_main_compaction(session_id);
    if status == "idle" {
        host.prune_settled_optimistic_prompts(session_id);
        host.resume_queue_if_idle(session_id);
        host.promote_goal_queue_if_requested(session_id);
    }
}

/// `conversationConnection(host)`.
pub fn conversation_connection<'a>(host: &'a dyn KimiConnectionHost) -> &'a dyn KimiConnectionHost {
    host
}

pub fn create_kimi_connection() -> bool {
    true
}

pub fn use_kimi_connection() -> bool {
    create_kimi_connection()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct ConnHost {
        has: bool,
        ws: bool,
        calls: Vec<String>,
    }
    impl KimiConnectionHost for ConnHost {
        fn has_connection(&self) -> bool {
            self.has
        }
        fn websocket_available(&self) -> bool {
            self.ws
        }
        fn trace_connecting(&mut self) {
            self.calls.push("trace".into());
        }
        fn mark_connecting(&mut self) {
            self.calls.push("connecting".into());
        }
        fn connect(&mut self, debug: bool) {
            self.calls.push(format!("connect:{debug}"));
            self.has = true;
        }
    }

    #[core::prelude::v1::test]
    fn connects_only_without_existing_socket_and_when_available() {
        let mut host = ConnHost::default();
        assert!(!connect_events_if_needed(&mut host, true));
        assert!(host.calls.is_empty());
        let mut host = ConnHost { ws: true, ..Default::default() };
        assert!(connect_events_if_needed(&mut host, true));
        assert_eq!(host.calls, vec!["trace", "connecting", "connect:true"]);
        assert!(!connect_events_if_needed(&mut host, false));
    }

    #[derive(Default)]
    struct AgentHost {
        calls: Vec<String>,
    }
    impl KimiAgentStateEventHost for AgentHost {
        fn forget_agent(&mut self, s: &str, a: &str) {
            self.calls.push(format!("forget:{s}:{a}"));
        }
        fn handle_agent_ended(&mut self, s: &str, a: &str) {
            self.calls.push(format!("ended:{s}:{a}"));
        }
        fn set_state(&mut self, s: &str, a: &str, status: &str) -> Option<String> {
            self.calls.push(format!("state:{s}:{a}:{status}"));
            Some(status.into())
        }
        fn set_pending_compaction(&mut self, s: &str, pending: Option<&str>) {
            self.calls.push(format!("pending:{s}:{}", pending.unwrap_or("")));
        }
        fn settle_continue_turn_start(&mut self, s: &str) {
            self.calls.push(format!("continue:{s}"));
        }
        fn apply_main_agent_state(&mut self, s: &str, pending: Option<&str>) {
            self.calls.push(format!("apply:{s}:{}", pending.unwrap_or("")));
        }
        fn observe_main_compaction(&mut self, s: &str) {
            self.calls.push(format!("compact:{s}"));
        }
        fn prune_settled_optimistic_prompts(&mut self, s: &str) {
            self.calls.push(format!("prune:{s}"));
        }
        fn resume_queue_if_idle(&mut self, s: &str) {
            self.calls.push(format!("resume:{s}"));
        }
        fn promote_goal_queue_if_requested(&mut self, s: &str) {
            self.calls.push(format!("goal:{s}"));
        }
    }

    #[core::prelude::v1::test]
    fn routes_agent_state_events_and_main_idle_side_effects() {
        let mut host = AgentHost::default();
        handle_agent_state_event("s1", MAIN_AGENT_ID, "ended", None, &mut host);
        assert_eq!(host.calls, vec!["forget:s1:main", "ended:s1:main"]);

        let mut host = AgentHost::default();
        handle_agent_state_event("s1", "sub", "running", None, &mut host);
        assert_eq!(host.calls, vec!["state:s1:sub:running"]);

        let mut host = AgentHost::default();
        handle_agent_state_event("s1", MAIN_AGENT_ID, "idle", Some("pc"), &mut host);
        assert_eq!(
            host.calls,
            vec![
                "state:s1:main:idle",
                "pending:s1:pc",
                "continue:s1",
                "apply:s1:pc",
                "compact:s1",
                "prune:s1",
                "resume:s1",
                "goal:s1"
            ]
        );
    }
}
