//! Mirror of `packages/app-i18n/src/locales/zh/common.ts` (locale data, 13 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/common.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "confirm": "确认",
  "cancel": "取消",
  "close": "关闭",
  "dismiss": "关闭",
  "loading": "加载中",
  "copy": "复制",
  "decrease": "减小",
  "increase": "增大",
  "errorBoundaryTitle": "出错了",
  "errorBoundaryRetry": "重试",
  "mascotLabel": "Kimi 吉祥物",
  "browserControlTitle": "Kimi 浏览器控制",
  "browserOverlayTitle": "Kimi 浏览器浮层"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("confirm", "确认"),
        ("cancel", "取消"),
        ("close", "关闭"),
        ("dismiss", "关闭"),
        ("loading", "加载中"),
        ("copy", "复制"),
        ("decrease", "减小"),
        ("increase", "增大"),
        ("errorBoundaryTitle", "出错了"),
        ("errorBoundaryRetry", "重试"),
        ("mascotLabel", "Kimi 吉祥物"),
        ("browserControlTitle", "Kimi 浏览器控制"),
        ("browserOverlayTitle", "Kimi 浏览器浮层"),
    ]
}
