//! Port of `apps/desktop/src/backend/browser/browser-host.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-host.ts";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &["createDesktopBrowserHost"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBrowserHost", "interface"),
    ("DESKTOP_BROWSER_REMINDER_VARIANT", "const"),
    ("DESKTOP_BROWSER_ENABLED_REMINDER", "const"),
    ("DESKTOP_BROWSER_DIRECT_REMINDER", "const"),
    ("DESKTOP_BROWSER_DISABLED_REMINDER", "const"),
    ("createDesktopBrowserHost", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserHost {
    pub control: Value,
    pub subagentControl: Value,
    pub kept: Value,
    pub runs: Value,
}
pub const DESKTOP_BROWSER_REMINDER_VARIANT: &str = "desktop_browser";
pub const DESKTOP_BROWSER_ROUTING_GUIDANCE: &str = "- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";
pub const DESKTOP_BROWSER_ENABLED_REMINDER: &str = "The Kimi Code Desktop built-in browser is available. With on-demand tool loading, call select_tools with `mcp__desktop_browser__run` to load it before use.\n\n- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";
pub const DESKTOP_BROWSER_DIRECT_REMINDER: &str = "The Kimi Code Desktop built-in browser is available. Call `mcp__desktop_browser__run` directly to use it.\n\n- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";

/// Session-kept bookkeeping from `createDesktopBrowserHost`: a session stays
/// allowed after browser control turns off only while it is in `kept`, and a
/// re-enable clears the set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptSessions {
    kept: std::collections::HashSet<String>,
    control_enabled: bool,
}

impl KeptSessions {
    pub fn new(control_enabled: bool) -> Self {
        Self { kept: std::collections::HashSet::new(), control_enabled }
    }

    pub fn allows(&self, session_id: &str) -> bool {
        self.control_enabled || self.kept.contains(session_id)
    }

    pub fn keep_session(&mut self, session_id: &str) {
        self.kept.insert(session_id.to_string());
    }

    pub fn close_session(&mut self, session_id: &str) {
        self.kept.remove(session_id);
    }

    pub fn on_control_changed(&mut self, enabled: bool) {
        self.control_enabled = enabled;
        if enabled {
            self.kept.clear();
        }
    }

    pub fn kept(&self) -> Vec<String> {
        let mut items: Vec<String> = self.kept.iter().cloned().collect();
        items.sort();
        items
    }

    /// `syncSubagentRuns`: restore runs only while both controls are enabled.
    pub fn should_restore_subagent_runs(main_enabled: bool, subagent_enabled: bool) -> bool {
        main_enabled && subagent_enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_kept_sessions_across_control_changes() {
        let mut kept = KeptSessions::new(false);
        assert!(!kept.allows("s1"));
        kept.keep_session("s1");
        assert!(kept.allows("s1"));
        assert!(!kept.allows("s2"));
        kept.close_session("s1");
        assert!(!kept.allows("s1"));

        kept.keep_session("s1");
        kept.keep_session("s2");
        kept.on_control_changed(true);
        assert!(kept.allows("s1"));
        assert_eq!(kept.kept(), Vec::<String>::new());
        kept.on_control_changed(false);
        assert!(!kept.allows("s1"));
        kept.keep_session("s3");
        kept.on_control_changed(false);
        assert_eq!(kept.kept(), vec!["s3".to_string()]);
        assert!(KeptSessions::should_restore_subagent_runs(true, true));
        assert!(!KeptSessions::should_restore_subagent_runs(true, false));
    }
}
