//! Mirror of `packages/app-i18n/src/locales/zh/mediaPreview.ts` (locale data, 13 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/mediaPreview.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "copyImage": "复制图片",
  "copyPath": "复制路径",
  "saveAs": "另存为…",
  "reveal": "在文件夹中显示",
  "openDefault": "用默认应用打开",
  "prevImage": "上一张",
  "nextImage": "下一张",
  "copyFailed": "复制失败",
  "saveFailed": "保存失败",
  "revealFailed": "无法打开所在文件夹",
  "openFailed": "无法打开文件",
  "mute": "静音",
  "unmute": "取消静音"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("copyImage", "复制图片"),
        ("copyPath", "复制路径"),
        ("saveAs", "另存为…"),
        ("reveal", "在文件夹中显示"),
        ("openDefault", "用默认应用打开"),
        ("prevImage", "上一张"),
        ("nextImage", "下一张"),
        ("copyFailed", "复制失败"),
        ("saveFailed", "保存失败"),
        ("revealFailed", "无法打开所在文件夹"),
        ("openFailed", "无法打开文件"),
        ("mute", "静音"),
        ("unmute", "取消静音"),
    ]
}
