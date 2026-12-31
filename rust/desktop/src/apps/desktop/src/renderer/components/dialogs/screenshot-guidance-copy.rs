//! Port of `apps/desktop/src/renderer/components/dialogs/screenshot-guidance-copy.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_i18n::src::locales::en::screenshot::locale_tree as en_screenshot;
use crate::packages::app_i18n::src::locales::zh::screenshot::locale_tree as zh_screenshot;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/screenshot-guidance-copy.ts";
pub const TS_LINES: usize = 102;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const GUIDANCE_COPY_KEYS: &[&str] = &[
    "permissionTitle", "captureTitle", "readyTitle", "helpTitle", "permissionBefore",
    "requestBefore", "permissionAfter", "captureDescription", "restricted", "settingsPath",
    "olderSettings", "addApp", "reveal", "macRecovery", "windowsRecovery", "windowsFallback",
    "windowsHelp", "linuxRecovery", "checking", "ready", "blocked", "unavailable",
    "settingsFailed", "actionFailed", "settings", "request", "check", "retry", "continue",
    "close", "help", "restart", "restartTitle", "restartDescription", "restartConfirm", "back",
];

/// `screenshotGuidanceCopy` = `{ zh: guidance, en: guidance }` (identical to the
/// `guidance` section of the screenshot locale data).
pub fn screenshot_guidance_copy() -> Value {
    let zh = zh_screenshot().get("guidance").cloned().unwrap_or(Value::Null);
    let en = en_screenshot().get("guidance").cloned().unwrap_or(Value::Null);
    json!({ "zh": zh, "en": en })
}

pub fn screenshot_guidance_copy_for(locale: &str) -> Value {
    let key = if locale.trim().to_lowercase().starts_with("zh") { "zh" } else { "en" };
    screenshot_guidance_copy().get(key).cloned().unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_localized_guidance_copy() {
        let copy = screenshot_guidance_copy();
        for locale in ["zh", "en"] {
            let guidance = copy.get(locale).and_then(Value::as_object).expect("guidance object");
            for key in GUIDANCE_COPY_KEYS {
                let value = guidance.get(*key).and_then(Value::as_str).expect("guidance string");
                assert!(!value.is_empty(), "{locale}.{key}");
            }
            assert_eq!(guidance.len(), GUIDANCE_COPY_KEYS.len());
        }
        assert_eq!(screenshot_guidance_copy_for("zh-CN")["settings"], "打开系统设置");
        assert_eq!(screenshot_guidance_copy_for("en-US")["settings"], "Open settings");
    }
}
