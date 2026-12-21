//! Mirror of `packages/app-i18n/src/locales/en/model.ts` (locale data, 19 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/model.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "close": "Close (Esc)",
  "capabilityContext": "{size} context",
  "capabilityImageInput": "Vision",
  "capabilityToolUse": "Tool use",
  "capabilityThinking": "Thinking",
  "capabilityAlwaysThinking": "Always thinking",
  "switchConfirmTitle": "Confirm model switch?",
  "switchConfirmPrompt": "Switch to {model}. How should this session continue?",
  "switchEffortConfirmTitle": "Confirm effort switch from {from} to {to}?",
  "switchConfirmConfirm": "Confirm switch",
  "switchConfirmNew": "Start a new session",
  "switchConfirmNewDesc": "No extra cost · best for a new task",
  "switchConfirmCompact": "Compact and continue",
  "switchConfirmCompactDesc": "Continue this session with lower cost and better results",
  "switchConfirmContinue": "Continue as-is",
  "switchConfirmContinueDesc": "Quality may degrade {'|'} cache miss, higher token usage",
  "switchConfirmCancel": "Cancel",
  "switchCompactAborted": "Compaction did not finish — model unchanged.",
  "switchModelUnavailable": "Model {model} is not in the current model list — model unchanged."
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("close", "Close (Esc)"),
        ("capabilityContext", "{size} context"),
        ("capabilityImageInput", "Vision"),
        ("capabilityToolUse", "Tool use"),
        ("capabilityThinking", "Thinking"),
        ("capabilityAlwaysThinking", "Always thinking"),
        ("switchConfirmTitle", "Confirm model switch?"),
        ("switchConfirmPrompt", "Switch to {model}. How should this session continue?"),
        ("switchEffortConfirmTitle", "Confirm effort switch from {from} to {to}?"),
        ("switchConfirmConfirm", "Confirm switch"),
        ("switchConfirmNew", "Start a new session"),
        ("switchConfirmNewDesc", "No extra cost · best for a new task"),
        ("switchConfirmCompact", "Compact and continue"),
        ("switchConfirmCompactDesc", "Continue this session with lower cost and better results"),
        ("switchConfirmContinue", "Continue as-is"),
        ("switchConfirmContinueDesc", "Quality may degrade {'|'} cache miss, higher token usage"),
        ("switchConfirmCancel", "Cancel"),
        ("switchCompactAborted", "Compaction did not finish — model unchanged."),
        ("switchModelUnavailable", "Model {model} is not in the current model list — model unchanged."),
    ]
}
