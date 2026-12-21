//! Port of `apps/desktop/src/backend/browser/browser-host.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-host.ts";
pub const TS_LINES: usize = 110;

pub const TS_FUNCTIONS: &[&str] = &["createDesktopBrowserHost"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBrowserHost", "interface"),
    ("DESKTOP_BROWSER_REMINDER_VARIANT", "const"),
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
