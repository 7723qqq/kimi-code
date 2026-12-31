//! Mirror of `packages/app-i18n/src/locales/zh/worktree.ts` (locale data, 31 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/worktree.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Git worktree",
  "menu": "Worktree…",
  "noWorkspace": "请选择一个工作区来管理它的 worktree。",
  "remoteDisabled": "只有本地工作区支持 worktree。",
  "repoRoot": "仓库",
  "currentCheckout": "当前检出",
  "current": "当前",
  "managed": "托管",
  "branch": "分支",
  "refresh": "刷新",
  "empty": "还没有 worktree。",
  "missing": "缺失",
  "openSession": "在新会话中打开",
  "moveSession": "移动当前会话",
  "sessionBusy": "当前会话正忙，请先等待其结束。",
  "delete": "删除",
  "createTitle": "创建 worktree",
  "namePlaceholder": "名称（可选）",
  "basePlaceholder": "base 分支或 commit（可选）",
  "branchPlaceholder": "分支（可选）",
  "create": "创建",
  "creating": "创建中…",
  "deleteTitle": "删除 {name}",
  "deleteSummary": "{uncommitted} 个未提交文件，{commits} 个独有 commit，{sessions} 个打开中的会话。",
  "hasSubmodules": "该 worktree 包含子模块。",
  "locked": "该 worktree 已被锁定。",
  "discardAll": "丢弃所有本地修改",
  "force": "强制删除",
  "confirmDelete": "删除 worktree",
  "cancel": "取消",
  "close": "关闭"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Git worktree"),
        ("menu", "Worktree…"),
        ("noWorkspace", "请选择一个工作区来管理它的 worktree。"),
        ("remoteDisabled", "只有本地工作区支持 worktree。"),
        ("repoRoot", "仓库"),
        ("currentCheckout", "当前检出"),
        ("current", "当前"),
        ("managed", "托管"),
        ("branch", "分支"),
        ("refresh", "刷新"),
        ("empty", "还没有 worktree。"),
        ("missing", "缺失"),
        ("openSession", "在新会话中打开"),
        ("moveSession", "移动当前会话"),
        ("sessionBusy", "当前会话正忙，请先等待其结束。"),
        ("delete", "删除"),
        ("createTitle", "创建 worktree"),
        ("namePlaceholder", "名称（可选）"),
        ("basePlaceholder", "base 分支或 commit（可选）"),
        ("branchPlaceholder", "分支（可选）"),
        ("create", "创建"),
        ("creating", "创建中…"),
        ("deleteTitle", "删除 {name}"),
        ("deleteSummary", "{uncommitted} 个未提交文件，{commits} 个独有 commit，{sessions} 个打开中的会话。"),
        ("hasSubmodules", "该 worktree 包含子模块。"),
        ("locked", "该 worktree 已被锁定。"),
        ("discardAll", "丢弃所有本地修改"),
        ("force", "强制删除"),
        ("confirmDelete", "删除 worktree"),
        ("cancel", "取消"),
        ("close", "关闭"),
    ]
}
