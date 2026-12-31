//! Port of `apps/desktop/src/renderer/lib/feedbackDiagnostics.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/feedbackDiagnostics.ts";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &["canCollectFeedbackDiagnostics", "collectFeedbackDiagnostics"];

pub trait FeedbackDiagnosticsBridge {
    fn collect_feedback_diagnostics(&self) -> Result<(String, Vec<u8>), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeedbackFile {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub mime: String,
}

pub fn can_collect_feedback_diagnostics(bridge: Option<&dyn FeedbackDiagnosticsBridge>) -> bool {
    bridge.is_some()
}

pub fn collect_feedback_diagnostics(bridge: Option<&dyn FeedbackDiagnosticsBridge>) -> Result<FeedbackFile, String> {
    let Some(bridge) = bridge else {
        return Err("Feedback diagnostics are unavailable".into());
    };
    let (file_name, bytes) = bridge.collect_feedback_diagnostics()?;
    Ok(FeedbackFile { file_name, bytes, mime: "application/zip".into() })
}

#[derive(Clone, Debug)]
pub struct DesktopFeedbackDiagnosticsBridge {
    pub server_version: String,
    pub endpoint_addr: String,
    pub locale: String,
    pub theme: String,
    pub prevent_sleep: String,
    pub session_count: usize,
    pub selected: Option<String>,
    pub shortcut_overrides: usize,
}

impl Default for DesktopFeedbackDiagnosticsBridge {
    fn default() -> Self {
        Self {
            server_version: String::new(),
            endpoint_addr: String::new(),
            locale: "en".to_string(),
            theme: "system".to_string(),
            prevent_sleep: "allow-sleep".to_string(),
            session_count: 0,
            selected: None,
            shortcut_overrides: 0,
        }
    }
}

impl FeedbackDiagnosticsBridge for DesktopFeedbackDiagnosticsBridge {
    fn collect_feedback_diagnostics(&self) -> Result<(String, Vec<u8>), String> {
        let archive = crate::apps::desktop::src::main::diagnostics::diagnostics_export::collect_feedback_diagnostics_archive()?;
        Ok((archive.file_name, archive.bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::{can_collect_feedback_diagnostics, collect_feedback_diagnostics, FeedbackDiagnosticsBridge};

    struct Bridge;
    impl FeedbackDiagnosticsBridge for Bridge {
        fn collect_feedback_diagnostics(&self) -> Result<(String, Vec<u8>), String> {
            Ok(("diag.zip".into(), vec![1, 2, 3]))
        }
    }

    #[test]
    fn wraps_archive_as_zip_file() {
        assert!(!can_collect_feedback_diagnostics(None));
        let file = collect_feedback_diagnostics(Some(&Bridge)).unwrap();
        assert_eq!(file.file_name, "diag.zip");
        assert_eq!(file.mime, "application/zip");
        assert_eq!(file.bytes, vec![1, 2, 3]);
        assert!(collect_feedback_diagnostics(None).is_err());
    }
}