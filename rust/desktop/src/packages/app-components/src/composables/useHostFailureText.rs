//! Port of `packages/app-components/src/composables/useHostFailureText.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useHostFailureText.ts";
pub const TS_LINES: usize = 33;

pub trait Translator {
    fn t(&self, key: &str, params: Option<&HashMap<String, String>>) -> String;
}

pub trait ConfirmDialog {
    fn confirm(&mut self, title: &str, message: &str, confirm_label: &str) -> bool;
}

pub fn host_failure_label(
    t: &impl Translator,
    failure: Option<&str>,
    remote_version: Option<&str>,
) -> String {
    let Some(failure) = failure else { return String::new() };
    if failure == "unknown" {
        return String::new();
    }
    if failure == "executor_outdated" {
        if let Some(v) = remote_version {
            if v != "unknown" {
                let mut params = HashMap::new();
                params.insert("version".to_string(), v.to_string());
                return t.t("workspace.connectFailureOutdatedVersion", Some(&params));
            }
        }
    }
    t.t(&format!("workspace.connectFailure.{failure}"), None)
}

pub fn host_failure_hint(
    t: &impl Translator,
    failure: Option<&str>,
    host: Option<&str>,
    name: Option<&str>,
) -> String {
    let Some(failure) = failure else { return String::new() };
    if failure == "unknown" {
        return String::new();
    }
    let mut params = HashMap::new();
    if let Some(h) = host {
        params.insert("host".to_string(), h.to_string());
    }
    let resolved_name = name.filter(|s| !s.is_empty()).or(host).unwrap_or("");
    params.insert("name".to_string(), resolved_name.to_string());
    t.t(&format!("workspace.connectFailureHint.{failure}"), Some(&params))
}

pub fn confirm_copy_host(t: &impl Translator, dialog: &mut impl ConfirmDialog, host: &str) -> bool {
    let mut params = HashMap::new();
    params.insert("host".to_string(), host.to_string());
    let title = t.t("settings.hosts.copyConfirmTitle", Some(&params));
    let message = t.t("settings.hosts.copyConfirmMessage", None);
    let label = t.t("settings.hosts.copyConfirm", None);
    dialog.confirm(&title, &message, &label)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct T;
    impl Translator for T {
        fn t(&self, key: &str, params: Option<&HashMap<String, String>>) -> String {
            match params.and_then(|p| p.get("version").or_else(|| p.get("host")).or_else(|| p.get("name"))) {
                Some(v) => format!("{key}:{v}"),
                None => key.to_string(),
            }
        }
    }
    struct D;
    impl ConfirmDialog for D {
        fn confirm(&mut self, title: &str, _: &str, label: &str) -> bool {
            assert_eq!(title, "settings.hosts.copyConfirmTitle:w1");
            assert_eq!(label, "settings.hosts.copyConfirm");
            true
        }
    }

    #[core::prelude::v1::test]
    fn formats_failure_label_and_hint() {
        assert_eq!(host_failure_label(&T, None, None), "");
        assert_eq!(host_failure_label(&T, Some("unknown"), None), "");
        assert_eq!(host_failure_label(&T, Some("executor_outdated"), Some("2.0")), "workspace.connectFailureOutdatedVersion:2.0");
        assert_eq!(host_failure_label(&T, Some("executor_outdated"), Some("unknown")), "workspace.connectFailure.executor_outdated");
        assert_eq!(host_failure_label(&T, Some("timeout"), None), "workspace.connectFailure.timeout");
        assert_eq!(host_failure_hint(&T, Some("timeout"), Some("h1"), None), "workspace.connectFailureHint.timeout:h1");
        assert!(confirm_copy_host(&T, &mut D, "w1"));
    }
}