//! Port of `packages/app-client/src/panel/sideChatCloseGuard.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::Cell;

pub const TS_SOURCE: &str = "packages/app-client/src/panel/sideChatCloseGuard.ts";
pub const TS_LINES: usize = 43;

#[derive(Clone, Debug, PartialEq)]
pub struct ClosingPanelTabCandidate {
    pub id: String,
    pub tab_type: String,
    pub payload: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideChatConfirmOptions {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub variant: String,
}

pub struct SideChatCloseGuard {
    has_activity: Box<dyn Fn(&str) -> bool>,
    confirm: Box<dyn Fn(&SideChatConfirmOptions) -> bool>,
    t: Box<dyn Fn(&str, Option<usize>) -> String>,
    pending: Cell<bool>,
}

impl SideChatCloseGuard {
    pub fn new(
        has_activity: impl Fn(&str) -> bool + 'static,
        confirm: impl Fn(&SideChatConfirmOptions) -> bool + 'static,
        t: impl Fn(&str, Option<usize>) -> String + 'static,
    ) -> Self {
        Self { has_activity: Box::new(has_activity), confirm: Box::new(confirm), t: Box::new(t), pending: Cell::new(false) }
    }

    pub fn check(&self, tabs: &[ClosingPanelTabCandidate]) -> bool {
        if self.pending.get() {
            return false;
        }
        let active: Vec<&ClosingPanelTabCandidate> = tabs
            .iter()
            .filter(|tab| {
                if tab.tab_type != "btw" { return false; }
                let Some(payload) = tab.payload.as_ref() else { return false };
                let Some(agent_id) = payload.get("agentId").and_then(|v| v.as_str()) else { return false };
                !agent_id.is_empty() && (self.has_activity)(agent_id)
            })
            .collect();
        if active.is_empty() {
            return true;
        }
        self.pending.set(true);
        let message = if active.len() > 1 {
            (self.t)("sideChat.closeConfirmMultipleMessage", Some(active.len()))
        } else {
            (self.t)("sideChat.closeConfirmMessage", None)
        };
        let opts = SideChatConfirmOptions {
            title: (self.t)("sideChat.closeConfirmTitle", None),
            message,
            confirm_label: (self.t)("sideChat.closeConfirmAction", None),
            cancel_label: (self.t)("common.cancel", None),
            variant: "danger".to_string(),
        };
        let result = (self.confirm)(&opts);
        self.pending.set(false);
        result
    }
}

pub fn create_side_chat_close_guard(
    has_activity: impl Fn(&str) -> bool + 'static,
    confirm: impl Fn(&SideChatConfirmOptions) -> bool + 'static,
    t: impl Fn(&str, Option<usize>) -> String + 'static,
) -> SideChatCloseGuard {
    SideChatCloseGuard::new(has_activity, confirm, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn prompts_when_agent_has_activity() {
        let guard = SideChatCloseGuard::new(
            |id| id == "a1",
            |opts| opts.message == "multi:2",
            |key, count| match (key, count) {
                ("sideChat.closeConfirmMultipleMessage", Some(n)) => format!("multi:{n}"),
                (k, _) => k.to_string(),
            },
        );
        let tab = ClosingPanelTabCandidate { id: "t".into(), tab_type: "btw".into(), payload: Some(json!({"agentId":"a1"})) };
        let none = ClosingPanelTabCandidate { id: "x".into(), tab_type: "file".into(), payload: None };
        assert!(guard.check(&[none.clone()]));
        assert!(guard.check(&[tab.clone(), tab]));
    }
}