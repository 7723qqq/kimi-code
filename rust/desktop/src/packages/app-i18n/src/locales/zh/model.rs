//! Mirror of `packages/app-i18n/src/locales/zh/model.ts` (locale data, 19 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/model.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "close": "关闭 (Esc)",
  "capabilityContext": "{size} 上下文",
  "capabilityImageInput": "图片理解",
  "capabilityToolUse": "工具调用",
  "capabilityThinking": "思考",
  "capabilityAlwaysThinking": "始终思考",
  "switchConfirmTitle": "确认切换模型？",
  "switchConfirmPrompt": "切换到 {model}，当前会话怎么继续？",
  "switchEffortConfirmTitle": "确认把思考强度由 {from} 切换到 {to}？",
  "switchConfirmConfirm": "确认切换",
  "switchConfirmNew": "新建会话",
  "switchConfirmNewDesc": "无额外消耗 · 新任务首选",
  "switchConfirmCompact": "压缩后继续",
  "switchConfirmCompactDesc": "继续当前会话，成本更低、效果更好",
  "switchConfirmContinue": "直接继续",
  "switchConfirmContinueDesc": "质量可能下降｜缓存失效，Token 消耗更高",
  "switchConfirmCancel": "取消",
  "switchCompactAborted": "压缩未完成，模型未变更。",
  "switchModelUnavailable": "模型 {model} 不在当前模型列表中，模型未变更。"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("close", "关闭 (Esc)"),
        ("capabilityContext", "{size} 上下文"),
        ("capabilityImageInput", "图片理解"),
        ("capabilityToolUse", "工具调用"),
        ("capabilityThinking", "思考"),
        ("capabilityAlwaysThinking", "始终思考"),
        ("switchConfirmTitle", "确认切换模型？"),
        ("switchConfirmPrompt", "切换到 {model}，当前会话怎么继续？"),
        ("switchEffortConfirmTitle", "确认把思考强度由 {from} 切换到 {to}？"),
        ("switchConfirmConfirm", "确认切换"),
        ("switchConfirmNew", "新建会话"),
        ("switchConfirmNewDesc", "无额外消耗 · 新任务首选"),
        ("switchConfirmCompact", "压缩后继续"),
        ("switchConfirmCompactDesc", "继续当前会话，成本更低、效果更好"),
        ("switchConfirmContinue", "直接继续"),
        ("switchConfirmContinueDesc", "质量可能下降｜缓存失效，Token 消耗更高"),
        ("switchConfirmCancel", "取消"),
        ("switchCompactAborted", "压缩未完成，模型未变更。"),
        ("switchModelUnavailable", "模型 {model} 不在当前模型列表中，模型未变更。"),
    ]
}
