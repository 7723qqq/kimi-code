//! Mirror of `packages/app-i18n/src/locales/zh/mention.ts` (locale data, 21 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/mention.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "searching": "搜索中…",
  "searchingFor": "正在搜索“{query}”…",
  "noMatch": "无匹配",
  "skills": "技能",
  "sessions": "会话",
  "backToMentions": "返回",
  "project": "项目",
  "global": "全局",
  "builtin": "内置",
  "plugin": "插件",
  "openSkill": "打开技能文件",
  "copyPath": "复制路径",
  "attachmentUploadFailed": "添加附件失败，删除该附件或重新拖入文件重试",
  "attachmentUploadInterrupted": "添加附件中断，删除该附件或重新拖入文件重试",
  "viewFullscreen": "全屏查看",
  "mediaPreviewLoading": "预览加载中…",
  "mediaPreviewUploading": "正在添加附件，完成后可预览",
  "mediaPreviewUnavailable": "预览不可用",
  "stateUploading": "准备中",
  "stateUploaded": "待发送",
  "stateUploadFailed": "准备失败"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("searching", "搜索中…"),
        ("searchingFor", "正在搜索“{query}”…"),
        ("noMatch", "无匹配"),
        ("skills", "技能"),
        ("sessions", "会话"),
        ("backToMentions", "返回"),
        ("project", "项目"),
        ("global", "全局"),
        ("builtin", "内置"),
        ("plugin", "插件"),
        ("openSkill", "打开技能文件"),
        ("copyPath", "复制路径"),
        ("attachmentUploadFailed", "添加附件失败，删除该附件或重新拖入文件重试"),
        ("attachmentUploadInterrupted", "添加附件中断，删除该附件或重新拖入文件重试"),
        ("viewFullscreen", "全屏查看"),
        ("mediaPreviewLoading", "预览加载中…"),
        ("mediaPreviewUploading", "正在添加附件，完成后可预览"),
        ("mediaPreviewUnavailable", "预览不可用"),
        ("stateUploading", "准备中"),
        ("stateUploaded", "待发送"),
        ("stateUploadFailed", "准备失败"),
    ]
}
