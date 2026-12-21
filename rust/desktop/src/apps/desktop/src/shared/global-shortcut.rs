//! Port of apps/desktop/src/shared/global-shortcut.ts.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlobalShortcutFailureReason {
    ChannelDisabled,
    Conflicted,
    Invalid,
}

impl GlobalShortcutFailureReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ChannelDisabled => "channel-disabled",
            Self::Conflicted => "conflicted",
            Self::Invalid => "invalid",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "channel-disabled" => Some(Self::ChannelDisabled),
            "conflicted" => Some(Self::Conflicted),
            "invalid" => Some(Self::Invalid),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlobalShortcutResult {
    Ok,
    Failed(GlobalShortcutFailureReason),
}

pub fn as_global_shortcut_result(value: &Value) -> Option<GlobalShortcutResult> {
    let object = value.as_object()?;
    match object.get("ok") {
        Some(Value::Bool(true)) => Some(GlobalShortcutResult::Ok),
        Some(Value::Bool(false)) => {
            let reason = object.get("reason").and_then(Value::as_str)?;
            GlobalShortcutFailureReason::from_str(reason).map(GlobalShortcutResult::Failed)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_shortcut_results_and_rejects_unknown_reasons() {
        assert_eq!(as_global_shortcut_result(&json!({"ok": true})), Some(GlobalShortcutResult::Ok));
        assert_eq!(
            as_global_shortcut_result(&json!({"ok": false, "reason": "conflicted"})),
            Some(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted))
        );
        assert_eq!(as_global_shortcut_result(&json!({"ok": false, "reason": "other"})), None);
        assert_eq!(as_global_shortcut_result(&json!({"ok": 1})), None);
        assert_eq!(as_global_shortcut_result(&json!("true")), None);
    }
}