//! Port of `apps/desktop/src/backend/browser/host.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use std::fmt;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/host.ts";
pub const TS_LINES: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDialogStopHeader {
    pub tab_id: String,
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogReminder {
    pub tabs: Vec<BrowserDialogStopHeader>,
    pub pending_dialogs: Vec<Value>,
    pub handled_dialogs: Vec<Value>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopBrowserHostState {
    pub agent_control: bool,
    pub subagent_control: bool,
    pub local_files: bool,
}

pub trait DesktopBrowserHost {
    fn url(&self) -> &str;
    fn token(&self) -> &str;
    fn state(&self) -> DesktopBrowserHostState;
    fn local_files_enabled(&self) -> bool;
    fn run(
        &mut self,
        input: &Value,
        session_id: Option<&str>,
        run: Option<&Value>,
        image_max_edge_px: Option<u32>,
    ) -> Result<Value, BrowserControlError>;
    fn collect_dialogs(&mut self, session_id: &str) -> Option<BrowserDialogReminder>;
    fn forget_session(&mut self, session_id: &str);
    fn observe_main_turn(&mut self, _session_id: &str, _turn_id: u64) {}
    fn takeover_refusal(
        &mut self,
        _input: &Value,
        _session_id: &str,
        _run: Option<&Value>,
    ) -> Result<Option<Value>, BrowserControlError> {
        Ok(None)
    }
    fn restore_subagent_runs(&mut self);
    fn revoke_subagent_run(&mut self, session_id: &str, run: &Value);
    fn track(&mut self, event: &str, properties: Option<&Value>);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserControlErrorCode {
    UserTakeover,
    SubagentUnavailable,
    PageNotReady,
    TabNotActive,
}

impl BrowserControlErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UserTakeover => "BROWSER_USER_TAKEOVER",
            Self::SubagentUnavailable => "BROWSER_SUBAGENT_UNAVAILABLE",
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
        f.write_str(&self.message)
    }
}

impl std::error::Error for BrowserControlError {}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserHostAdapter {
    pub url: String,
    pub token: String,
    pub state: DesktopBrowserHostState,
    pub tracked: Vec<(String, Option<Value>)>,
    pub forgotten_sessions: Vec<String>,
    pub observed_turns: Vec<(String, u64)>,
    pub restored_runs: usize,
    pub revoked_runs: Vec<(String, Value)>,
}

impl DesktopBrowserHost for DesktopBrowserHostAdapter {
    fn url(&self) -> &str {
        &self.url
    }
    fn token(&self) -> &str {
        &self.token
    }
    fn state(&self) -> DesktopBrowserHostState {
        self.state.clone()
    }
    fn local_files_enabled(&self) -> bool {
        self.state.local_files
    }
    fn run(
        &mut self,
        _input: &Value,
        _session_id: Option<&str>,
        _run: Option<&Value>,
        _image_max_edge_px: Option<u32>,
    ) -> Result<Value, BrowserControlError> {
        Err(BrowserControlError::new(
            BrowserControlErrorCode::PageNotReady,
            "Native browser host is not attached",
        ))
    }
    fn collect_dialogs(&mut self, _session_id: &str) -> Option<BrowserDialogReminder> {
        None
    }
    fn forget_session(&mut self, session_id: &str) {
        self.forgotten_sessions.push(session_id.to_string());
    }
    fn observe_main_turn(&mut self, session_id: &str, turn_id: u64) {
        self.observed_turns.push((session_id.to_string(), turn_id));
    }
    fn restore_subagent_runs(&mut self) {
        self.restored_runs += 1;
    }
    fn revoke_subagent_run(&mut self, session_id: &str, run: &Value) {
        self.revoked_runs.push((session_id.to_string(), run.clone()));
    }
    fn track(&mut self, event: &str, properties: Option<&Value>) {
        self.tracked.push((event.to_string(), properties.cloned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn error_codes_and_display() {
        assert_eq!(BrowserControlErrorCode::UserTakeover.as_str(), "BROWSER_USER_TAKEOVER");
        assert_eq!(BrowserControlErrorCode::SubagentUnavailable.as_str(), "BROWSER_SUBAGENT_UNAVAILABLE");
        assert_eq!(BrowserControlErrorCode::PageNotReady.as_str(), "PAGE_NOT_READY");
        assert_eq!(BrowserControlErrorCode::TabNotActive.as_str(), "TAB_NOT_ACTIVE");
        let err = BrowserControlError::new(BrowserControlErrorCode::PageNotReady, "not ready");
        assert_eq!(err.to_string(), "not ready");
        assert_eq!(err.code, BrowserControlErrorCode::PageNotReady);
        let state = DesktopBrowserHostState { agent_control: true, ..Default::default() };
        assert!(state.agent_control);
    }
}