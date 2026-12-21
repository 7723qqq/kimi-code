//! Port of `apps/desktop/src/main/browser/browser-subagent-control.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use serde_json::{json, Value};

use crate::apps::desktop::src::main::browser::browser_control_ownership::{
    BrowserControlError, BrowserControlErrorCode,
};
use crate::apps::desktop::src::shared::browser_run::BrowserSubagentRun;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-subagent-control.ts";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBrowserSubagentRun", "interface"),
    ("BrowserSubagentAgentState", "interface"),
    ("BrowserSubagentAgent", "interface"),
    ("DESKTOP_BROWSER_SUBAGENT_RUN", "const"),
    ("DESKTOP_BROWSER_SUBAGENT_RUN_REASON", "const"),
];

pub const DESKTOP_BROWSER_SUBAGENT_RUN: &str = "__kimiDesktopSubagentRun";
pub const DESKTOP_BROWSER_SUBAGENT_RUN_REASON: &str = "This subagent run is not currently running with built-in browser control enabled, so `mcp__desktop_browser__run` is unavailable.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSubagentAgentState {
    pub running: bool,
    pub turn_id: Option<u64>,
    pub profile: Option<String>,
    pub eligible: bool,
}

pub trait BrowserSubagentAgent {
    fn agent_id(&self) -> &str;
    fn generation(&self) -> u64;
    fn state(&self) -> BrowserSubagentAgentState;
}

#[derive(Clone)]
struct AgentEntry {
    agent: Rc<dyn BrowserSubagentAgent>,
    description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lease {
    session_id: String,
    run: BrowserSubagentRun,
}

pub type RevokeListener = Rc<dyn Fn(&str, &BrowserSubagentRun)>;

struct RegistryState {
    agents: Vec<(String, AgentEntry)>,
    leased: Vec<(String, Lease)>,
    listeners: Vec<RevokeListener>,
}

pub struct BrowserSubagentRunRegistry {
    state: Rc<RefCell<RegistryState>>,
    enabled: Rc<dyn Fn() -> bool>,
}

pub struct DesktopBrowserSubagentRun {
    pub run: BrowserSubagentRun,
    pub profile: Option<String>,
    pub description: Option<String>,
    session_id: String,
    registry: BrowserSubagentRunRegistry,
}

impl DesktopBrowserSubagentRun {
    pub fn assert_active(&self) -> Result<(), BrowserControlError> {
        if self.registry.resolve(&self.session_id, &self.run).is_none() {
            return Err(BrowserControlError::new(
                BrowserControlErrorCode::BrowserSubagentUnavailable,
                DESKTOP_BROWSER_SUBAGENT_RUN_REASON,
            ));
        }
        Ok(())
    }
}

pub struct BrowserSubagentRevokeSubscription {
    state: Weak<RefCell<RegistryState>>,
    listener: RevokeListener,
}

impl BrowserSubagentRevokeSubscription {
    pub fn unsubscribe(&self) {
        if let Some(state) = self.state.upgrade() {
            let mut state = state.borrow_mut();
            if let Some(index) = state
                .listeners
                .iter()
                .position(|existing| Rc::ptr_eq(existing, &self.listener))
            {
                state.listeners.remove(index);
            }
        }
    }
}

fn key(session_id: &str, run: &BrowserSubagentRun) -> String {
    serde_json::to_string(&json!([
        session_id,
        run.agent_id,
        run.generation,
        run.turn_id
    ]))
    .unwrap_or_default()
}

fn agent_key(session_id: &str, agent_id: &str) -> String {
    serde_json::to_string(&json!([session_id, agent_id])).unwrap_or_default()
}

fn is_js_whitespace(character: char) -> bool {
    character.is_whitespace() || character == '\u{feff}'
}

fn display_text(value: Option<&str>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim_matches(is_js_whitespace);
    let mut units = 0usize;
    let mut text = String::new();
    for character in trimmed.chars() {
        let width = character.len_utf16();
        if units + width > 500 {
            break;
        }
        units += width;
        text.push(character);
    }
    let text = text.trim_matches(is_js_whitespace);
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

impl BrowserSubagentRunRegistry {
    pub fn new(enabled: impl Fn() -> bool + 'static) -> Self {
        Self {
            state: Rc::new(RefCell::new(RegistryState {
                agents: Vec::new(),
                leased: Vec::new(),
                listeners: Vec::new(),
            })),
            enabled: Rc::new(enabled),
        }
    }

    fn agent_key(session_id: &str, agent_id: &str) -> String {
        agent_key(session_id, agent_id)
    }

    pub fn attach(&self, session_id: &str, agent: Rc<dyn BrowserSubagentAgent>) {
        let key = Self::agent_key(session_id, agent.agent_id());
        let mut state = self.state.borrow_mut();
        if let Some((_, existing)) = state.agents.iter_mut().find(|(existing, _)| *existing == key) {
            *existing = AgentEntry { agent, description: None };
        } else {
            state.agents.push((key, AgentEntry { agent, description: None }));
        }
    }

    pub fn describe(
        &self,
        session_id: &str,
        agent_id: &str,
        generation: u64,
        description: Option<&str>,
    ) {
        let key = Self::agent_key(session_id, agent_id);
        let mut state = self.state.borrow_mut();
        if let Some((_, entry)) = state.agents.iter_mut().find(|(existing, _)| *existing == key) {
            if entry.agent.generation() == generation {
                entry.description = description.map(str::to_string);
            }
        }
    }

    pub fn resolve(
        &self,
        session_id: &str,
        run: &BrowserSubagentRun,
    ) -> Option<DesktopBrowserSubagentRun> {
        if !(self.enabled)() {
            return None;
        }
        let entry_key = Self::agent_key(session_id, &run.agent_id);
        let (entry, state) = {
            let state = self.state.borrow();
            let Some((_, entry)) = state.agents.iter().find(|(existing, _)| *existing == entry_key) else {
                drop(state);
                self.finish(session_id, run);
                return None;
            };
            let entry = entry.clone();
            let agent_state = if entry.agent.generation() == run.generation {
                Some(entry.agent.state())
            } else {
                None
            };
            (entry, agent_state)
        };
        let valid = match &state {
            Some(agent_state) => {
                agent_state.eligible && agent_state.running && agent_state.turn_id == Some(run.turn_id)
            }
            None => false,
        };
        if !valid {
            self.finish(session_id, run);
            return None;
        }
        let identity = BrowserSubagentRun {
            agent_id: run.agent_id.clone(),
            generation: run.generation,
            turn_id: run.turn_id,
        };
        let profile = display_text(state.as_ref().and_then(|value| value.profile.as_deref()));
        let description = display_text(entry.description.as_deref());
        let lease_key = key(session_id, &identity);
        {
            let mut leased = self.state.borrow_mut();
            if let Some((_, lease)) = leased.leased.iter_mut().find(|(existing, _)| *existing == lease_key) {
                lease.session_id = session_id.to_string();
                lease.run = identity.clone();
            } else {
                leased.leased.push((
                    lease_key,
                    Lease { session_id: session_id.to_string(), run: identity.clone() },
                ));
            }
        }
        Some(DesktopBrowserSubagentRun {
            run: identity,
            profile,
            description,
            session_id: session_id.to_string(),
            registry: self.clone(),
        })
    }

    pub fn finish(&self, session_id: &str, run: &BrowserSubagentRun) {
        let lease_key = key(session_id, run);
        let removed = {
            let mut state = self.state.borrow_mut();
            if let Some(index) = state.leased.iter().position(|(existing, _)| *existing == lease_key) {
                state.leased.remove(index);
                true
            } else {
                false
            }
        };
        if !removed {
            return;
        }
        let listeners = self.state.borrow().listeners.clone();
        for listener in listeners {
            listener(session_id, run);
        }
    }

    pub fn close_agent(&self, session_id: &str, agent_id: &str, generation: u64) {
        let key = Self::agent_key(session_id, agent_id);
        let leases: Vec<Lease> = {
            let mut state = self.state.borrow_mut();
            state.agents.retain(|(existing, _)| *existing != key);
            state
                .leased
                .iter()
                .map(|(_, lease)| lease.clone())
                .filter(|lease| {
                    lease.session_id == session_id
                        && lease.run.agent_id == agent_id
                        && lease.run.generation == generation
                })
                .collect()
        };
        for lease in leases {
            self.finish(&lease.session_id, &lease.run);
        }
    }

    pub fn close_session(&self, session_id: &str) {
        let leases: Vec<Lease> = self
            .state
            .borrow()
            .leased
            .iter()
            .map(|(_, lease)| lease.clone())
            .filter(|lease| lease.session_id == session_id)
            .collect();
        for lease in leases {
            self.finish(&lease.session_id, &lease.run);
        }
        let keys: Vec<String> = self.state.borrow().agents.iter().map(|(key, _)| key.clone()).collect();
        for entry_key in keys {
            let owner = serde_json::from_str::<Value>(&entry_key)
                .ok()
                .and_then(|value| value.get(0).and_then(Value::as_str).map(str::to_string));
            if owner.as_deref() == Some(session_id) {
                self.state.borrow_mut().agents.retain(|(existing, _)| *existing != entry_key);
            }
        }
    }

    pub fn revoke_all(&self) {
        let leases: Vec<Lease> = self
            .state
            .borrow()
            .leased
            .iter()
            .map(|(_, lease)| lease.clone())
            .collect();
        for lease in leases {
            self.finish(&lease.session_id, &lease.run);
        }
    }

    pub fn on_did_revoke(&self, listener: RevokeListener) -> BrowserSubagentRevokeSubscription {
        {
            let mut state = self.state.borrow_mut();
            if !state.listeners.iter().any(|existing| Rc::ptr_eq(existing, &listener)) {
                state.listeners.push(listener.clone());
            }
        }
        BrowserSubagentRevokeSubscription {
            state: Rc::downgrade(&self.state),
            listener,
        }
    }
}

impl Clone for BrowserSubagentRunRegistry {
    fn clone(&self) -> Self {
        Self { state: self.state.clone(), enabled: self.enabled.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct MockAgent {
        agent_id: String,
        generation: u64,
        state: Rc<RefCell<BrowserSubagentAgentState>>,
    }

    impl BrowserSubagentAgent for MockAgent {
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
        fn generation(&self) -> u64 {
            self.generation
        }
        fn state(&self) -> BrowserSubagentAgentState {
            self.state.borrow().clone()
        }
    }

    #[core::prelude::v1::test]
    fn resolve_leases_asserts_active_and_revokes_on_state_loss() {
        let enabled = Rc::new(Cell::new(true));
        let enabled_flag = enabled.clone();
        let registry = BrowserSubagentRunRegistry::new(move || enabled_flag.get());
        let agent_state = Rc::new(RefCell::new(BrowserSubagentAgentState {
            running: true,
            turn_id: Some(4),
            profile: Some("  work profile  ".into()),
            eligible: true,
        }));
        let agent = Rc::new(MockAgent {
            agent_id: "agent-1".into(),
            generation: 2,
            state: agent_state.clone(),
        });
        registry.attach("s1", agent);
        registry.describe("s1", "agent-1", 2, Some("  plan work  "));

        let run = BrowserSubagentRun { agent_id: "agent-1".into(), generation: 2, turn_id: 4 };
        let leased = registry.resolve("s1", &run).expect("lease");
        assert_eq!(leased.profile.as_deref(), Some("work profile"));
        assert_eq!(leased.description.as_deref(), Some("plan work"));
        assert!(leased.assert_active().is_ok());

        let events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let events_flag = events.clone();
        let subscription = registry.on_did_revoke(Rc::new(move |session_id, run| {
            events_flag.borrow_mut().push(format!("{session_id}:{}:{}", run.agent_id, run.turn_id));
        }));

        agent_state.borrow_mut().running = false;
        let error = leased.assert_active().unwrap_err();
        assert_eq!(error.code, BrowserControlErrorCode::BrowserSubagentUnavailable);
        assert_eq!(events.borrow().as_slice(), ["s1:agent-1:4"]);
        assert!(registry.resolve("s1", &run).is_none());
        assert_eq!(events.borrow().len(), 1);
        subscription.unsubscribe();
        agent_state.borrow_mut().running = true;
        registry.close_agent("s1", "agent-1", 2);
        assert!(registry.resolve("s1", &run).is_none());
        assert_eq!(events.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn display_text_truncates_and_blank_is_none() {
        assert_eq!(display_text(Some("   ")), None);
        assert_eq!(display_text(None), None);
        assert_eq!(display_text(Some(" abc ")), Some("abc".into()));
        let long = "a".repeat(600);
        assert_eq!(display_text(Some(&long)).unwrap().chars().count(), 500);
        let unicode = "😀".repeat(300);
        assert_eq!(display_text(Some(&unicode)).unwrap().encode_utf16().count(), 500);
    }
}