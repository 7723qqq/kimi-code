//! Port of `apps/desktop/src/renderer/lib/browserExecutionReadiness.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserExecutionReadiness.ts";
pub const TS_LINES: usize = 72;

pub trait ExecutionLease {
    fn ready(&mut self, remaining_ms: u64) -> Result<(), String>;
    fn release(self: Box<Self>);
}

pub fn prepare_browser_execution(
    retain: impl FnOnce() -> Box<dyn ExecutionLease>,
    timeout_ms: u64,
    now: impl Fn() -> u64 + 'static,
    settle: Option<&mut dyn FnMut(u64) -> Result<(), String>>,
) -> Result<Box<dyn ExecutionLease>, String> {
    let mut lease = retain();
    let deadline = now().saturating_add(timeout_ms);
    let ready = lease.ready(timeout_ms);
    let outcome: Result<(), String> = match ready {
        Err(_) => Err("Session state loading timed out".to_string()),
        Ok(()) => {
            if now() >= deadline {
                Err("Session state loading timed out".to_string())
            } else if let Some(settle) = settle {
                settle(deadline.saturating_sub(now()))
            } else {
                Ok(())
            }
        }
    };
    match outcome {
        Ok(()) => Ok(lease),
        Err(error) => {
            lease.release();
            Err(error)
        }
    }
}

pub fn browser_command_takes_control(action: &str) -> bool {
    action == "create_tab" || action == "activate_tab"
}

pub fn browser_control_turn(
    main_turn_number: Option<u64>,
    execution: &crate::packages::app_client::src::lib::session_execution_readiness::SessionExecutionState,
    blocked: bool,
) -> Result<String, String> {
    use crate::packages::app_client::src::lib::session_execution_readiness::SessionExecutionStatus;
    if main_turn_number.is_none() || execution.status != SessionExecutionStatus::Running || execution.turn_id.is_none() {
        return Err("Browser control requires a running turn.".to_string());
    }
    if blocked {
        return Err("Browser control changed; request a new operation under the current control.".to_string());
    }
    Ok(execution.turn_id.clone().unwrap_or_default())
}

pub trait BrowserCommandSession {
    fn received_at(&self) -> u64;
    fn controlled(&self) -> bool;
    fn resolving(&self) -> bool;
    fn prepare(&mut self, timeout_ms: u64) -> Result<Box<dyn ExecutionLease>, String>;
}

pub fn create_browser_command_gate(
    timeout_ms: u64,
    now: impl Fn() -> u64 + 'static,
    mut watch_resolving: impl FnMut(&str, &mut dyn FnMut()) -> Box<dyn FnOnce()> + 'static,
) -> BrowserCommandGate {
    BrowserCommandGate { timeout_ms, now: Box::new(now), windows: HashMap::new(), watch_resolving: Box::new(move |id, end| watch_resolving(id, end)) }
}

pub struct BrowserCommandGate {
    timeout_ms: u64,
    now: Box<dyn Fn() -> u64>,
    windows: HashMap<String, CommandWindow>,
    watch_resolving: Box<dyn FnMut(&str, &mut dyn FnMut()) -> Box<dyn FnOnce()>>,
}

struct CommandWindow {
    deadline: u64,
    stop: Box<dyn FnOnce()>,
}

impl BrowserCommandGate {
    fn end(&mut self, session_id: &str) {
        if let Some(window) = self.windows.remove(session_id) {
            (window.stop)();
        }
    }

    fn budget(&mut self, session_id: &str, session: &dyn BrowserCommandSession) -> u64 {
        let mut deadline = session.received_at().saturating_add(self.timeout_ms);
        if session.resolving() {
            if let Some(window) = self.windows.get(session_id) {
                deadline = deadline.min(window.deadline);
            } else {
                let mut end_this = || {};
                let stop = (self.watch_resolving)(session_id, &mut end_this);
                self.windows.insert(session_id.to_string(), CommandWindow { deadline, stop });
            }
        } else {
            self.end(session_id);
        }
        deadline.saturating_sub((self.now)())
    }

    pub fn enter(
        &mut self,
        action: &str,
        session_id: &str,
        session: &mut dyn BrowserCommandSession,
        allow_idle_run: bool,
    ) -> Result<Option<Box<dyn ExecutionLease>>, String> {
        if allow_idle_run {
            return Ok(None);
        }
        if browser_command_takes_control(action) {
            let remaining = self.budget(session_id, session);
            return session.prepare(remaining).map(Some);
        }
        if action != "get_state" || !session.controlled() || !session.resolving() {
            if !session.resolving() {
                self.end(session_id);
            }
            return Ok(None);
        }
        let remaining = self.budget(session_id, session);
        if remaining == 0 {
            return Ok(None);
        }
        let release = session.prepare(remaining).ok();
        if !session.resolving() {
            self.end(session_id);
        }
        Ok(release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lease { ready: Result<(), String>, released: std::rc::Rc<std::cell::Cell<usize>> }
    impl ExecutionLease for Lease {
        fn ready(&mut self, _: u64) -> Result<(), String> { self.ready.clone() }
        fn release(self: Box<Self>) { self.released.set(self.released.get() + 1); }
    }
    struct Session { received: u64, controlled: bool, resolving: bool, released: std::rc::Rc<std::cell::Cell<usize>>, fail: bool }
    impl BrowserCommandSession for Session {
        fn received_at(&self) -> u64 { self.received }
        fn controlled(&self) -> bool { self.controlled }
        fn resolving(&self) -> bool { self.resolving }
        fn prepare(&mut self, _: u64) -> Result<Box<dyn ExecutionLease>, String> {
            if self.fail { return Err("failed".into()); }
            Ok(Box::new(Lease { ready: Ok(()), released: self.released.clone() }))
        }
    }

    #[core::prelude::v1::test]
    fn prepares_and_gates_commands() {
        assert!(browser_command_takes_control("create_tab"));
        assert!(browser_command_takes_control("activate_tab"));
        assert!(!browser_command_takes_control("get_state"));
        let released = std::rc::Rc::new(std::cell::Cell::new(0));
        let lease = prepare_browser_execution(|| Box::new(Lease { ready: Ok(()), released: released.clone() }), 100, || 10, None).unwrap();
        drop(lease);
        let err = match prepare_browser_execution(|| Box::new(Lease { ready: Ok(()), released: released.clone() }), 100, || 10, Some(&mut |_| Err("settle".into()))) { Ok(_) => panic!("expected error"), Err(e) => e };
        assert_eq!(err, "settle");
        assert_eq!(released.get(), 1);
        let err = match prepare_browser_execution(|| Box::new(Lease { ready: Err("x".into()), released: released.clone() }), 100, || 10, None) { Ok(_) => panic!("expected error"), Err(e) => e };
        assert_eq!(err, "Session state loading timed out");
        assert_eq!(released.get(), 2);
        let mut gate = create_browser_command_gate(3000, || 100, |_, _| Box::new(|| {}));
        let rel = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut session = Session { received: 0, controlled: true, resolving: true, released: rel.clone(), fail: false };
        let out = gate.enter("get_state", "s1", &mut session, false).map_err(|e| e).unwrap();
        assert!(out.is_some());
        let out = gate.enter("create_tab", "s1", &mut session, true).map_err(|e| e).unwrap();
        assert!(out.is_none());
        let mut fail_session = Session { received: 0, controlled: true, resolving: false, released: rel.clone(), fail: true };
        assert!(gate.enter("create_tab", "s2", &mut fail_session, false).is_err());
        use crate::packages::app_client::src::lib::session_execution_readiness::{SessionExecutionState, SessionExecutionStatus};
        let running = SessionExecutionState { turn_id: Some("turn-7".into()), status: SessionExecutionStatus::Running, resolving: false };
        assert_eq!(browser_control_turn(Some(1), &running, false), Ok("turn-7".into()));
        assert_eq!(browser_control_turn(None, &running, false), Err("Browser control requires a running turn.".into()));
        assert_eq!(browser_control_turn(Some(1), &running, true), Err("Browser control changed; request a new operation under the current control.".into()));
        let paused = SessionExecutionState { status: SessionExecutionStatus::Paused, ..running.clone() };
        assert_eq!(browser_control_turn(Some(1), &paused, false), Err("Browser control requires a running turn.".into()));
        let no_turn = SessionExecutionState { turn_id: None, ..running };
        assert_eq!(browser_control_turn(Some(1), &no_turn, false), Err("Browser control requires a running turn.".into()));
    }
}