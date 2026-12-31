//! Mirror of `packages/app-i18n/src/locales/en/serverAuth.ts` (locale data, 5 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/serverAuth.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Server token required",
  "hint": "This server is protected. Enter the bearer token printed when the server started (or the password set via {env}).",
  "tokenPlaceholder": "Token",
  "connect": "Connect",
  "connecting": "Connecting…"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Server token required"),
        ("hint", "This server is protected. Enter the bearer token printed when the server started (or the password set via {env})."),
        ("tokenPlaceholder", "Token"),
        ("connect", "Connect"),
        ("connecting", "Connecting…"),
    ]
}
