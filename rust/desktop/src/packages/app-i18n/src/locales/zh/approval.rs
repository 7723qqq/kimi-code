//! Mirror of `packages/app-i18n/src/locales/zh/approval.ts` (locale data, 39 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/approval.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "browserDetails": "操作参数",
  "allowOp": "允许 Kimi Code {verb} {name}",
  "opVerb": {
    "read": "读取",
    "grep": "搜索",
    "glob": "查找",
    "edit": "编辑",
    "write": "写入",
    "delete": "删除"
  },
  "field": {
    "op": "操作：{value}",
    "tool": "工具：{value}",
    "base": "路径：{value}",
    "cwd": "工作目录：{value}"
  },
  "title": {
    "browser": "浏览器操作",
    "shell": "运行命令?",
    "diff": "应用修改?",
    "file": "写入文件?",
    "fileop": "文件操作?",
    "url": "抓取 URL?",
    "search": "搜索?",
    "invocation": "调用?",
    "todo": "更新 todo?",
    "plan_review": "按这份 plan 开始实现?",
    "generic": "批准操作?"
  },
  "subagentBadge": "子 agent · {name}",
  "danger": "危险: {detail}",
  "searchQueryLabel": "查询",
  "searchScope": "范围：{scope}",
  "feedbackPlaceholder": "说明拒绝原因…",
  "approve": "批准",
  "approveSession": "本会话内批准",
  "reject": "拒绝",
  "feedback": "反馈",
  "feedbackSubmit": "提交并拒绝",
  "feedbackCancel": "取消",
  "approvePlan": "批准 plan",
  "revise": "修改",
  "rejectAndExit": "拒绝并退出",
  "expandPlan": "放大",
  "collapsePlan": "还原"
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("browserDetails", "操作参数"),
        ("allowOp", "允许 Kimi Code {verb} {name}"),
        ("opVerb.read", "读取"),
        ("opVerb.grep", "搜索"),
        ("opVerb.glob", "查找"),
        ("opVerb.edit", "编辑"),
        ("opVerb.write", "写入"),
        ("opVerb.delete", "删除"),
        ("field.op", "操作：{value}"),
        ("field.tool", "工具：{value}"),
        ("field.base", "路径：{value}"),
        ("field.cwd", "工作目录：{value}"),
        ("title.browser", "浏览器操作"),
        ("title.shell", "运行命令?"),
        ("title.diff", "应用修改?"),
        ("title.file", "写入文件?"),
        ("title.fileop", "文件操作?"),
        ("title.url", "抓取 URL?"),
        ("title.search", "搜索?"),
        ("title.invocation", "调用?"),
        ("title.todo", "更新 todo?"),
        ("title.plan_review", "按这份 plan 开始实现?"),
        ("title.generic", "批准操作?"),
        ("subagentBadge", "子 agent · {name}"),
        ("danger", "危险: {detail}"),
        ("searchQueryLabel", "查询"),
        ("searchScope", "范围：{scope}"),
        ("feedbackPlaceholder", "说明拒绝原因…"),
        ("approve", "批准"),
        ("approveSession", "本会话内批准"),
        ("reject", "拒绝"),
        ("feedback", "反馈"),
        ("feedbackSubmit", "提交并拒绝"),
        ("feedbackCancel", "取消"),
        ("approvePlan", "批准 plan"),
        ("revise", "修改"),
        ("rejectAndExit", "拒绝并退出"),
        ("expandPlan", "放大"),
        ("collapsePlan", "还原"),
    ]
}
