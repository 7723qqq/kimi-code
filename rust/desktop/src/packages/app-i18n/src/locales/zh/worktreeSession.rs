//! Mirror of `packages/app-i18n/src/locales/zh/worktreeSession.ts` (locale data, 29 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/worktreeSession.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "mainDirectory": "主目录",
  "createdFrom": "基于 {ref} 创建",
  "remoteBase": "基于最新远端代码创建",
  "worktreeMissing": "工作树目录不存在",
  "directoryMissing": "目录不存在",
  "notPushed": "未推送",
  "detachedHead": "HEAD {'@'} {sha}",
  "detachedTooltip": "当前不在任何分支上，新提交可能会丢失。",
  "loadFailed": "信息加载失败。",
  "statsErrorTitle": "无法统计改动",
  "statsErrorBody": "统计改动时出错，暂时无法显示改动行数。",
  "prErrorTitle": "PR 状态未更新",
  "prErrorBody": "读取 PR 状态超时，暂时无法显示 PR。",
  "refreshErrorTitle": "状态未更新",
  "refreshErrorBody": "刷新超时，以下为上次更新的数据。",
  "retry": "重试",
  "copyOutput": "复制输出",
  "outputCopied": "已复制",
  "copyFailed": "复制失败",
  "refresh": "刷新",
  "showError": "查看详情",
  "rowWorktree": "工作树",
  "rowSettingUp": "正在创建工作树",
  "rowInvalid": "工作树目录不存在",
  "prState": {
    "open": "开放",
    "closed": "已关闭",
    "merged": "已合并",
    "draft": "草稿",
    "unknown": "未知"
  }
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("mainDirectory", "主目录"),
        ("createdFrom", "基于 {ref} 创建"),
        ("remoteBase", "基于最新远端代码创建"),
        ("worktreeMissing", "工作树目录不存在"),
        ("directoryMissing", "目录不存在"),
        ("notPushed", "未推送"),
        ("detachedHead", "HEAD {'@'} {sha}"),
        ("detachedTooltip", "当前不在任何分支上，新提交可能会丢失。"),
        ("loadFailed", "信息加载失败。"),
        ("statsErrorTitle", "无法统计改动"),
        ("statsErrorBody", "统计改动时出错，暂时无法显示改动行数。"),
        ("prErrorTitle", "PR 状态未更新"),
        ("prErrorBody", "读取 PR 状态超时，暂时无法显示 PR。"),
        ("refreshErrorTitle", "状态未更新"),
        ("refreshErrorBody", "刷新超时，以下为上次更新的数据。"),
        ("retry", "重试"),
        ("copyOutput", "复制输出"),
        ("outputCopied", "已复制"),
        ("copyFailed", "复制失败"),
        ("refresh", "刷新"),
        ("showError", "查看详情"),
        ("rowWorktree", "工作树"),
        ("rowSettingUp", "正在创建工作树"),
        ("rowInvalid", "工作树目录不存在"),
        ("prState.open", "开放"),
        ("prState.closed", "已关闭"),
        ("prState.merged", "已合并"),
        ("prState.draft", "草稿"),
        ("prState.unknown", "未知"),
    ]
}
