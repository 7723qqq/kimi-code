//! Port of `apps/desktop/src/main/browser/browser-control-ownership.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::fmt;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::json;

use crate::apps::desktop::src::main::diagnostics::track::try_send_desktop_event;
use crate::apps::desktop::src::shared::browser_control::{
    BrowserControlOwnership, BrowserControlPresentation,
};
use crate::apps::desktop::src::shared::browser_run::{BrowserController, BrowserSubagentRun};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-control-ownership.ts";
pub const TS_LINES: usize = 186;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserControlError", "class"),
    ("BrowserControlOwnershipState", "class"),
    ("browserControlOwnership", "const"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserControlErrorCode {
    BrowserUserTakeover,
    BrowserSubagentUnavailable,
    PageNotReady,
    TabNotActive,
}

impl BrowserControlErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::BrowserUserTakeover => "BROWSER_USER_TAKEOVER",
            Self::BrowserSubagentUnavailable => "BROWSER_SUBAGENT_UNAVAILABLE",
            Self::PageNotReady => "PAGE_NOT_READY",
            Self::TabNotActive => "TAB_NOT_ACTIVE",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserControlError {
    pub code: BrowserControlErrorCode,
    pub message: String,
}

impl BrowserControlError {
    pub fn new(code: BrowserControlErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for BrowserControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for BrowserControlError {}

const USER_TAKEOVER_MESSAGE: &str = "The user has manually taken over the browser. Stop browser actions and ask the user what they would like to do next. Do not retry or reacquire control during this turn. Browser control is available again when the user starts a new turn.";
const TAB_NOT_ACTIVE_MESSAGE: &str = "Browser control changed; request a new operation under the current control.";

pub fn browser_user_takeover_error() -> BrowserControlError {
    BrowserControlError::new(
        BrowserControlErrorCode::BrowserUserTakeover,
        USER_TAKEOVER_MESSAGE,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockedController {
    pub session_id: String,
    pub run: Option<BrowserSubagentRun>,
    pub user_takeover: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Clock {
    started_at: f64,
    paused_at: Option<f64>,
}

fn om_get<'a, V>(entries: &'a [(String, V)], key: &str) -> Option<&'a V> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn om_get_mut<'a, V>(entries: &'a mut [(String, V)], key: &str) -> Option<&'a mut V> {
    entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn om_set<V>(entries: &mut Vec<(String, V)>, key: String, value: V) {
    if let Some(existing) = om_get_mut(entries, &key) {
        *existing = value;
    } else {
        entries.push((key, value));
    }
}

fn om_remove<V>(entries: &mut Vec<(String, V)>, key: &str) -> Option<V> {
    let position = entries.iter().position(|(k, _)| k == key)?;
    Some(entries.remove(position).1)
}

fn om_contains<V>(entries: &[(String, V)], key: &str) -> BoolMut {
    BoolMut(entries.iter().any(|(k, _)| k == key))
}

struct BoolMut(bool);

struct Inner {
    sessions: Vec<(String, String)>,
    active: Vec<(String, BrowserControlPresentation)>,
    blocked: Vec<(String, BlockedController)>,
    revisions: Vec<(String, u64)>,
    takeover_revisions: Vec<(String, u64)>,
    turns: Vec<(String, String)>,
    clocks: Vec<(String, Clock)>,
    agent_closing: Vec<(String, u32)>,
}

impl Inner {
    fn new() -> Self {
        Self {
            sessions: Vec::new(),
            active: Vec::new(),
            blocked: Vec::new(),
            revisions: Vec::new(),
            takeover_revisions: Vec::new(),
            turns: Vec::new(),
            clocks: Vec::new(),
            agent_closing: Vec::new(),
        }
    }

    fn key(session_id: &str, run: Option<&BrowserSubagentRun>) -> String {
        match run {
            None => format!("session:{session_id}"),
            Some(run) => format!(
                "run:{session_id}:{}:{}:{}",
                run.agent_id, run.generation, run.turn_id
            ),
        }
    }

    fn control_key_for(control: &BrowserControlPresentation) -> String {
        let run = control.controller.as_ref().map(|controller| &controller.run);
        Self::key(&control.session_id, run)
    }

    fn revision_of(&self, session_id: &str, run: Option<&BrowserSubagentRun>) -> u64 {
        om_get(&self.revisions, &Self::key(session_id, run)).copied().unwrap_or(0)
    }

    fn observe_turn(&mut self, session_id: &str, turn_id: Option<&str>) {
        let Some(turn_id) = turn_id else { return; };
        let previous = om_get(&self.turns, session_id).cloned();
        om_set(&mut self.turns, session_id.to_string(), turn_id.to_string());
        if let Some(previous) = previous {
            if previous != turn_id {
                let key = Self::key(session_id, None);
                if om_remove(&mut self.blocked, &key).is_some() {
                    try_send_desktop_event(
                        "browser_control_changed",
                        Some(json!({
                            "action": "handback",
                            "trigger": "new_turn",
                            "session_id": session_id,
                        })),
                    );
                }
                let next_revision = self.revision_of(session_id, None) + 1;
                om_set(&mut self.revisions, key.clone(), next_revision);
                om_remove(&mut self.clocks, &key);
            }
        }
    }
}

pub struct BrowserControlOwnershipState {
    inner: Arc<Mutex<Inner>>,
}

impl Default for BrowserControlOwnershipState {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserControlOwnershipState {
    pub fn new() -> Self {
        Self { inner: Arc::new(Mutex::new(Inner::new())) }
    }

    pub fn sync(&self, controls: &[BrowserControlPresentation], now: f64) {
        let mut inner = self.inner.lock().unwrap();
        let mut active: Vec<(String, BrowserControlPresentation)> = Vec::new();
        for control in controls {
            om_set(
                &mut inner.sessions,
                control.browser_id.clone(),
                control.session_id.clone(),
            );
            if control.controller.is_none() {
                inner.observe_turn(&control.session_id, control.turn_id.as_deref());
            }
            if control.status != "idle"
                && (control.controller.is_some() || control.turn_id.is_some())
            {
                om_set(&mut active, control.session_id.clone(), control.clone());
            }
        }
        let previous_active = inner.active.clone();
        for (session_id, previous) in &previous_active {
            let next = om_get(&active, session_id);
            let previous_key = Inner::control_key_for(previous);
            let next_key = next.map(Inner::control_key_for);
            if Some(&previous_key) == next_key.as_ref() {
                continue;
            }
            if previous.controller.is_some()
                || next.and_then(|control| control.controller.as_ref()).is_some()
            {
                let count = om_get(&inner.revisions, &previous_key).copied().unwrap_or(0) + 1;
                om_set(&mut inner.revisions, previous_key.clone(), count);
            }
            om_remove(&mut inner.clocks, &previous_key);
            if let Some(next_key) = next_key {
                om_remove(&mut inner.clocks, &next_key);
            }
        }
        let active_keys: Vec<String> = active
            .iter()
            .map(|(_, control)| Inner::control_key_for(control))
            .collect();
        let clocks = std::mem::take(&mut inner.clocks);
        for (key, clock) in clocks {
            if active_keys.iter().any(|active_key| active_key == &key) {
                om_set(&mut inner.clocks, key, clock);
            }
        }
        for (_, control) in &active {
            let key = Inner::control_key_for(control);
            if om_get(&inner.clocks, &key).is_none() {
                om_set(&mut inner.clocks, key.clone(), Clock { started_at: now, paused_at: None });
            }
            let clock = om_get_mut(&mut inner.clocks, &key).unwrap();
            if control.status == "running" {
                if let Some(paused_at) = clock.paused_at {
                    clock.started_at += now - paused_at;
                }
                clock.paused_at = None;
            } else if clock.paused_at.is_none() {
                clock.paused_at = Some(now);
            }
        }
        inner.active = active;
    }

    pub fn session_for(&self, browser_id: &str) -> Option<String> {
        om_get(&self.inner.lock().unwrap().sessions, browser_id).cloned()
    }

    pub fn revision(&self, session_id: Option<&str>, run: Option<&BrowserSubagentRun>) -> u64 {
        let Some(session_id) = session_id else { return 0; };
        let inner = self.inner.lock().unwrap();
        inner.revision_of(session_id, run)
    }

    pub fn control_key(&self, browser_id: &str) -> Option<String> {
        let inner = self.inner.lock().unwrap();
        let session_id = om_get(&inner.sessions, browser_id)?;
        let control = om_get(&inner.active, session_id)?;
        let key = Inner::control_key_for(control);
        if om_get(&inner.clocks, &key).is_none() {
            return None;
        }
        Some(match control.controller.as_ref().map(|controller| &controller.run) {
            None => format!(
                "{}:{}",
                session_id,
                control.turn_id.as_deref().unwrap_or("")
            ),
            Some(run) => format!(
                "{}:{}:{}:{}",
                session_id, run.agent_id, run.generation, run.turn_id
            ),
        })
    }

    pub fn started_at(&self, session_id: &str, run: Option<&BrowserSubagentRun>) -> f64 {
        self.started_at_at(session_id, run, now_ms())
    }

    pub fn started_at_at(
        &self,
        session_id: &str,
        run: Option<&BrowserSubagentRun>,
        now: f64,
    ) -> f64 {
        let inner = self.inner.lock().unwrap();
        om_get(&inner.clocks, &Inner::key(session_id, run))
            .map(|clock| clock.started_at)
            .unwrap_or(now)
    }

    pub fn is_blocked(&self, session_id: Option<&str>, run: Option<&BrowserSubagentRun>) -> bool {
        let Some(session_id) = session_id else { return false; };
        let inner = self.inner.lock().unwrap();
        let key = Inner::key(session_id, run);
        inner.blocked.iter().any(|(k, _)| k == &key)
    }

    pub fn is_taken_over(&self, session_id: &str, run: Option<&BrowserSubagentRun>) -> bool {
        let inner = self.inner.lock().unwrap();
        let key = Inner::key(session_id, run);
        om_get(&inner.blocked, &key)
            .map(|item| item.user_takeover)
            .unwrap_or(false)
    }

    pub fn take_over(&self, browser_id: &str) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let Some(session_id) = om_get(&inner.sessions, browser_id).cloned() else { return false; };
        let Some(control) = om_get(&inner.active, &session_id).cloned() else { return false; };
        let run = control.controller.as_ref().map(|controller| controller.run.clone());
        let key = Inner::key(&session_id, run.as_ref());
        let revoked = {
            if inner.blocked.iter().any(|(k, _)| k == &key) {
                false
            } else {
                om_set(
                    &mut inner.blocked,
                    key.clone(),
                    BlockedController { session_id: session_id.clone(), run: run.clone(), user_takeover: false },
                );
                let next = inner.revision_of(&session_id, run.as_ref()) + 1;
                om_set(&mut inner.revisions, key.clone(), next);
                om_remove(&mut inner.clocks, &key);
                true
            }
        };
        om_set(
            &mut inner.blocked,
            key.clone(),
            BlockedController { session_id: session_id.clone(), run: run.clone(), user_takeover: true },
        );
        if revoked {
            let rev = inner.revision_of(&session_id, run.as_ref());
            om_set(&mut inner.takeover_revisions, key, rev);
        }
        revoked
    }

    pub fn restore_revoked_runs(&self) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let blocked = std::mem::take(&mut inner.blocked);
        let mut restored = false;
        for (key, item) in blocked {
            if item.run.is_some() && !item.user_takeover {
                restored = true;
            } else {
                inner.blocked.push((key, item));
            }
        }
        restored
    }

    pub fn revoke(&self, session_id: &str, run: Option<&BrowserSubagentRun>) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let key = Inner::key(session_id, run);
        if inner.blocked.iter().any(|(k, _)| k == &key) {
            return false;
        }
        om_set(
            &mut inner.blocked,
            key.clone(),
            BlockedController { session_id: session_id.to_string(), run: run.cloned(), user_takeover: false },
        );
        let next = inner.revision_of(session_id, run) + 1;
        om_set(&mut inner.revisions, key.clone(), next);
        om_remove(&mut inner.clocks, &key);
        true
    }

    pub fn expect_agent_close(self: &Arc<Self>, browser_id: &str) -> Box<dyn Fn() + Send + 'static> {
        {
            let mut inner = self.inner.lock().unwrap();
            let current = om_get(&inner.agent_closing, browser_id).copied().unwrap_or(0);
            om_set(&mut inner.agent_closing, browser_id.to_string(), current + 1);
        }
        let state = Arc::clone(self);
        let browser_id = browser_id.to_string();
        let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
        Box::new(move || {
            if released.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let mut inner = state.inner.lock().unwrap();
            let current = om_get(&inner.agent_closing, &browser_id).copied().unwrap_or(1);
            let remaining = current.saturating_sub(1);
            if remaining > 0 {
                om_set(&mut inner.agent_closing, browser_id.clone(), remaining);
            } else {
                om_remove(&mut inner.agent_closing, &browser_id);
            }
        })
    }

    pub fn is_agent_closing(&self, browser_id: &str) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.agent_closing.iter().any(|(key, _)| key == browser_id)
    }

    pub fn observe_turn(&self, session_id: &str, turn_id: Option<&str>) {
        self.inner.lock().unwrap().observe_turn(session_id, turn_id);
    }

    pub fn assert_allowed(
        &self,
        session_id: Option<&str>,
        revision: Option<u64>,
        run: Option<&BrowserSubagentRun>,
        allow_release: bool,
    ) -> Result<(), BrowserControlError> {
        let inner = self.inner.lock().unwrap();
        let current_revision = session_id
            .map(|session_id| inner.revision_of(session_id, run))
            .unwrap_or(0);
        let own_release = allow_release
            && revision.is_some()
            && current_revision == revision.unwrap() + 1
            && session_id.is_some()
            && !inner
                .active
                .iter()
                .any(|(session, _)| Some(session.as_str()) == session_id);
        let blocked = match session_id {
            None => false,
            Some(session_id) => {
                let key = Inner::key(session_id, run);
                inner.blocked.iter().any(|(k, _)| k == &key)
            }
        };
        let takeover_revision = session_id.and_then(|session_id| {
            om_get(&inner.takeover_revisions, &Inner::key(session_id, run)).copied()
        });
        if blocked
            || (revision.is_some()
                && takeover_revision.is_some()
                && revision.unwrap() < takeover_revision.unwrap())
        {
            return Err(browser_user_takeover_error());
        }
        if revision.is_some() && revision.unwrap() != current_revision && !own_release {
            return Err(BrowserControlError::new(
                BrowserControlErrorCode::TabNotActive,
                TAB_NOT_ACTIVE_MESSAGE,
            ));
        }
        Ok(())
    }

    pub fn snapshot(&self) -> BrowserControlOwnership {
        let inner = self.inner.lock().unwrap();
        let mut session_ids: Vec<String> = Vec::new();
        let mut runs: Vec<(String, BrowserSubagentRun)> = Vec::new();
        for (_, item) in &inner.blocked {
            match &item.run {
                None => {
                    if !session_ids.iter().any(|id| id == &item.session_id) {
                        session_ids.push(item.session_id.clone());
                    }
                }
                Some(run) => runs.push((item.session_id.clone(), run.clone())),
            }
        }
        let mut browser_ids = Vec::new();
        for (browser_id, session_id) in &inner.sessions {
            if let Some(control) = om_get(&inner.active, session_id) {
                let key = Inner::control_key_for(control);
                if inner.blocked.iter().any(|(k, _)| k == &key) {
                    browser_ids.push(browser_id.clone());
                }
            }
        }
        BrowserControlOwnership { session_ids, runs, browser_ids }
    }

    pub fn reset(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.sessions.clear();
        inner.active.clear();
        inner.blocked.clear();
        inner.revisions.clear();
        inner.takeover_revisions.clear();
        inner.turns.clear();
        inner.clocks.clear();
        inner.agent_closing.clear();
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

pub fn browser_control_ownership() -> Arc<BrowserControlOwnershipState> {
    static INSTANCE: OnceLock<Arc<BrowserControlOwnershipState>> = OnceLock::new();
    Arc::clone(INSTANCE.get_or_init(|| Arc::new(BrowserControlOwnershipState::new())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_run::BrowserController;

    fn run(agent: &str, generation: u64, turn: u64) -> BrowserSubagentRun {
        BrowserSubagentRun { agent_id: agent.into(), generation, turn_id: turn }
    }

    fn control(browser: &str, session: &str, status: &str, turn: Option<&str>, run: Option<BrowserSubagentRun>) -> BrowserControlPresentation {
        BrowserControlPresentation {
            browser_id: browser.into(),
            session_id: session.into(),
            turn_id: turn.map(str::to_string),
            status: status.into(),
            controller: run.map(|run| BrowserController { run, profile: None, description: None }),
        }
    }

    #[test]
    fn tracks_revisions_clocks_and_takeover() {
        let _guard = crate::apps::desktop::src::backend::diagnostics::track::test_lock();
        let state = BrowserControlOwnershipState::new();
        state.sync(&[control("b1", "s1", "running", Some("t1"), None)], 1000.0);
        assert_eq!(state.session_for("b1").as_deref(), Some("s1"));
        assert_eq!(state.control_key("b1").as_deref(), Some("s1:t1"));
        assert_eq!(state.started_at_at("s1", None, 9999.0), 1000.0);
        assert_eq!(state.revision(Some("s1"), None), 0);
        assert!(state.assert_allowed(Some("s1"), Some(0), None, false).is_ok());
        assert!(state.take_over("b1"));
        assert!(state.is_blocked(Some("s1"), None));
        assert!(state.is_taken_over("s1", None));
        let err = state.assert_allowed(Some("s1"), Some(1), None, false).unwrap_err();
        assert_eq!(err.code, BrowserControlErrorCode::BrowserUserTakeover);
        assert!(state.take_over("missing") == false);
        // Changing turn clears session block and bumps revision.
        state.observe_turn("s1", Some("t1"));
        state.observe_turn("s1", Some("t2"));
        assert!(!state.is_blocked(Some("s1"), None));
        assert!(!state.is_taken_over("s1", None));
        assert_eq!(state.revision(Some("s1"), None), 2);
        // Old revisions below takeoverRevision still fail after turn change? takeover revision recorded at take_over (1), rev 2 >= 1.
    }

    #[test]
    fn run_keys_pause_clock_and_snapshot() {
        let state = BrowserControlOwnershipState::new();
        let r = run("agent1", 2, 3);
        state.sync(&[control("b1", "s1", "running", Some("t1"), Some(r.clone()))], 100.0);
        let key = state.control_key("b1").unwrap();
        assert_eq!(key, "s1:agent1:2:3");
        assert_eq!(state.started_at_at("s1", Some(&r), 0.0), 100.0);
        state.sync(&[control("b1", "s1", "paused", Some("t1"), Some(r.clone()))], 150.0);
        assert_eq!(state.started_at_at("s1", Some(&r), 0.0), 100.0);
        state.sync(&[control("b1", "s1", "running", Some("t1"), Some(r.clone()))], 250.0);
        assert_eq!(state.started_at_at("s1", Some(&r), 0.0), 200.0);
        assert!(state.revoke("s1", Some(&r)));
        assert!(!state.revoke("s1", Some(&r)));
        let snap = state.snapshot();
        assert!(snap.session_ids.is_empty());
        assert_eq!(snap.runs, vec![("s1".to_string(), r.clone())]);
        assert_eq!(snap.browser_ids, vec!["b1".to_string()]);
        assert!(state.restore_revoked_runs());
        assert!(!state.is_blocked(Some("s1"), Some(&r)));
        assert!(!state.restore_revoked_runs());
    }

    #[test]
    fn agent_close_reference_counting_and_reset() {
        let state = Arc::new(BrowserControlOwnershipState::new());
        let release1 = state.expect_agent_close("b1");
        let release2 = state.expect_agent_close("b1");
        assert!(state.is_agent_closing("b1"));
        release1();
        assert!(state.is_agent_closing("b1"));
        release2();
        assert!(!state.is_agent_closing("b1"));
        state.sync(&[control("b1", "s1", "running", Some("t1"), None)], 1.0);
        state.revoke("s1", None);
        state.reset();
        assert_eq!(state.session_for("b1"), None);
        assert!(state.snapshot().browser_ids.is_empty());
        assert!(!state.is_blocked(Some("s1"), None));
    }
}
