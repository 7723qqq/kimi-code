//! Port of apps/desktop/src/shared/prevent-sleep.ts.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepPreventionMode {
    AllowSleep,
    PreventAppSuspension,
    PreventDisplaySleep,
}

impl SleepPreventionMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AllowSleep => "allow-sleep",
            Self::PreventAppSuspension => "prevent-app-suspension",
            Self::PreventDisplaySleep => "prevent-display-sleep",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "allow-sleep" => Some(Self::AllowSleep),
            "prevent-app-suspension" => Some(Self::PreventAppSuspension),
            "prevent-display-sleep" => Some(Self::PreventDisplaySleep),
            _ => None,
        }
    }
}

pub fn is_sleep_prevention_mode(value: &Value) -> bool {
    value
        .as_str()
        .and_then(SleepPreventionMode::from_str)
        .is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreventSleepState {
    pub system: SleepPreventionMode,
    pub lid: bool,
    pub lid_supported: bool,
    pub lid_needs_repair: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn recognizes_sleep_prevention_modes() {
        assert_eq!(SleepPreventionMode::from_str("allow-sleep"), Some(SleepPreventionMode::AllowSleep));
        assert_eq!(SleepPreventionMode::PreventDisplaySleep.as_str(), "prevent-display-sleep");
        assert!(is_sleep_prevention_mode(&json!("prevent-app-suspension")));
        assert!(!is_sleep_prevention_mode(&json!("no-sleep")));
        assert!(!is_sleep_prevention_mode(&json!(true)));
    }
}