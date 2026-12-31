//! Mirror of `packages/app-i18n/src/locales/zh/serverAuth.ts` (locale data, 5 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/serverAuth.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "需要服务器 token",
  "hint": "此服务器已开启访问保护。输入服务器启动时打印的 bearer token（或通过 {env} 设置的密码）。",
  "tokenPlaceholder": "Token",
  "connect": "连接",
  "connecting": "连接中…"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "需要服务器 token"),
        ("hint", "此服务器已开启访问保护。输入服务器启动时打印的 bearer token（或通过 {env} 设置的密码）。"),
        ("tokenPlaceholder", "Token"),
        ("connect", "连接"),
        ("connecting", "连接中…"),
    ]
}
