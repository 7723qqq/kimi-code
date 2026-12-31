//! Mirror of `packages/app-i18n/src/locales/zh/theme.ts` (locale data, 4 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/theme.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "colorSchemeLabel": "外观",
  "light": "月之亮面",
  "dark": "月之暗面",
  "system": "跟随系统"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("colorSchemeLabel", "外观"),
        ("light", "月之亮面"),
        ("dark", "月之暗面"),
        ("system", "跟随系统"),
    ]
}
