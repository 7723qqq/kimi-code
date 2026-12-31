//! Mirror of `packages/app-i18n/src/locales/en/terminal.ts` (locale data, 20 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/terminal.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "closeRunningTitle": "Close running terminals?",
  "closeRunningMessage": "The following tabs still have running programs. Closing will terminate them:",
  "closeRunningConfirm": "Terminate and close",
  "closeUnknown": "Could not determine process status",
  "panelAria": "Terminal",
  "toolbarAria": "Terminal tabs",
  "resizeAria": "Resize terminal panel height",
  "open": "Open terminal",
  "close": "Close terminal",
  "newTab": "New terminal",
  "closeTab": "Close terminal",
  "restartTab": "Restart terminal",
  "collapse": "Collapse terminal panel",
  "dropToOpen": "Drop to open in the bottom terminal panel",
  "moveToRightPanel": "Move to Right Panel",
  "moveToBottomPanel": "Move to Bottom Panel",
  "empty": "No terminal yet — click to start one",
  "outputTruncated": "[Earlier background output was truncated; showing the latest output]",
  "processExited": "[process exited]",
  "processExitedWithCode": "[process exited with code {code}]"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("closeRunningTitle", "Close running terminals?"),
        ("closeRunningMessage", "The following tabs still have running programs. Closing will terminate them:"),
        ("closeRunningConfirm", "Terminate and close"),
        ("closeUnknown", "Could not determine process status"),
        ("panelAria", "Terminal"),
        ("toolbarAria", "Terminal tabs"),
        ("resizeAria", "Resize terminal panel height"),
        ("open", "Open terminal"),
        ("close", "Close terminal"),
        ("newTab", "New terminal"),
        ("closeTab", "Close terminal"),
        ("restartTab", "Restart terminal"),
        ("collapse", "Collapse terminal panel"),
        ("dropToOpen", "Drop to open in the bottom terminal panel"),
        ("moveToRightPanel", "Move to Right Panel"),
        ("moveToBottomPanel", "Move to Bottom Panel"),
        ("empty", "No terminal yet — click to start one"),
        ("outputTruncated", "[Earlier background output was truncated; showing the latest output]"),
        ("processExited", "[process exited]"),
        ("processExitedWithCode", "[process exited with code {code}]"),
    ]
}
