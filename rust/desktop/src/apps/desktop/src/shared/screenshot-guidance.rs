//! Port of apps/desktop/src/shared/screenshot-guidance.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidanceLocale {
    En,
    Zh,
}

impl ScreenshotGuidanceLocale {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidanceKind {
    Permission,
    Restricted,
    Capture,
}

impl ScreenshotGuidanceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Restricted => "restricted",
            Self::Capture => "capture",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidancePhase {
    Idle,
    Checking,
    Ready,
}

impl ScreenshotGuidancePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::Ready => "ready",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidanceNotice {
    None,
    SettingsFailed,
    NotReady,
}

impl ScreenshotGuidanceNotice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::SettingsFailed => "settings-failed",
            Self::NotReady => "not-ready",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotGuidance {
    pub capture_id: String,
    pub locale: ScreenshotGuidanceLocale,
    pub platform: String,
    pub app_name: String,
    pub kind: ScreenshotGuidanceKind,
    pub phase: ScreenshotGuidancePhase,
    pub can_request: bool,
    pub can_reveal_app: bool,
    pub settings_opened: bool,
    pub notice: ScreenshotGuidanceNotice,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidanceAction {
    Settings,
    Check,
    Request,
    Reveal,
    Continue,
    Restart,
    Cancel,
}

impl ScreenshotGuidanceAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Check => "check",
            Self::Request => "request",
            Self::Reveal => "reveal",
            Self::Continue => "continue",
            Self::Restart => "restart",
            Self::Cancel => "cancel",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn serializes_guidance_contract_values() {
        assert_eq!(ScreenshotGuidanceLocale::Zh.as_str(), "zh");
        assert_eq!(ScreenshotGuidanceKind::Restricted.as_str(), "restricted");
        assert_eq!(ScreenshotGuidancePhase::Checking.as_str(), "checking");
        assert_eq!(ScreenshotGuidanceNotice::SettingsFailed.as_str(), "settings-failed");
        assert_eq!(ScreenshotGuidanceAction::Reveal.as_str(), "reveal");
    }
}