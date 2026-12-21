//! Port of apps/desktop/src/shared/failure-feedback.ts.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopFailureKind {
    ExternalLink,
    ScreenshotSave,
}

impl DesktopFailureKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ExternalLink => "external-link",
            Self::ScreenshotSave => "screenshot-save",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "external-link" => Some(Self::ExternalLink),
            "screenshot-save" => Some(Self::ScreenshotSave),
            _ => None,
        }
    }
}

pub fn is_desktop_failure_kind(value: &Value) -> bool {
    value
        .as_str()
        .and_then(DesktopFailureKind::from_str)
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn recognizes_desktop_failure_kinds() {
        assert!(is_desktop_failure_kind(&json!("external-link")));
        assert!(is_desktop_failure_kind(&json!("screenshot-save")));
        assert!(!is_desktop_failure_kind(&json!("other")));
        assert_eq!(DesktopFailureKind::ScreenshotSave.as_str(), "screenshot-save");
    }
}