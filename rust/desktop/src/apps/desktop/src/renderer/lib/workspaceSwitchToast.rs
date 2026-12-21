//! Port of `apps/desktop/src/renderer/lib/workspaceSwitchToast.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/workspaceSwitchToast.ts";
pub const TS_LINES: usize = 29;
pub const BUSINESS_WORKSPACE_DISABLED_ERROR_CODE: &str = "business_workspace_disabled";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FailedSwitchOutcome {
    pub revoked: bool,
    pub error_code: Option<String>,
    pub message: Option<String>,
}

pub fn workspace_switch_failure_toast(
    outcome: &FailedSwitchOutcome,
    t: &impl Fn(&str) -> String,
) -> Option<Value> {
    if outcome.revoked {
        return None;
    }
    if outcome.error_code.as_deref() == Some(BUSINESS_WORKSPACE_DISABLED_ERROR_CODE) {
        return Some(json!({
            "variant": "danger",
            "position": "bottom-right",
            "title": t("account.workspaceDisabledTitle"),
            "message": t("account.workspaceDisabledHint"),
        }));
    }
    if let Some(message) = outcome.message.as_ref().filter(|m| !m.is_empty()) {
        return Some(json!({
            "variant": "danger",
            "position": "bottom-right",
            "title": t("account.switchFailedTitle"),
            "message": message,
        }));
    }
    None
}

pub fn show_workspace_switch_failure_toast(
    outcome: &FailedSwitchOutcome,
    t: &impl Fn(&str) -> String,
    toast: &impl Fn(Value),
) {
    if let Some(opts) = workspace_switch_failure_toast(outcome, t) {
        toast(opts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn emits_expected_toasts() {
        let t = |k: &str| k.to_string();
        let disabled = FailedSwitchOutcome { error_code: Some(BUSINESS_WORKSPACE_DISABLED_ERROR_CODE.into()), ..Default::default() };
        let v = workspace_switch_failure_toast(&disabled, &t).unwrap();
        assert_eq!(v["title"], "account.workspaceDisabledTitle");
        let revoked = FailedSwitchOutcome { revoked: true, message: Some("m".into()), ..Default::default() };
        assert!(workspace_switch_failure_toast(&revoked, &t).is_none());
        let plain = FailedSwitchOutcome { message: Some("boom".into()), ..Default::default() };
        assert_eq!(workspace_switch_failure_toast(&plain, &t).unwrap()["message"], "boom");
        assert!(workspace_switch_failure_toast(&FailedSwitchOutcome::default(), &t).is_none());
    }
}