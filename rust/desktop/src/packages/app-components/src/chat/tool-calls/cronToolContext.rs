//! Port of `packages/app-components/src/chat/tool-calls/cronToolContext.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::normalize_tool_name::normalize_tool_name;
use crate::packages::app_core::src::lib::parse_cron_tool_result::{
    parseCronCreateResult, parseCronDeleteResult, parseCronListResult, CronJobFields,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/cronToolContext.ts";
pub const TS_LINES: usize = 45;
pub const CRON_TOOL_CONTEXT_KEY: &str = "symbol:CronToolContext";

fn str_field(tool: &Value, key: &str) -> Option<String> {
    tool.get(key).and_then(Value::as_str).map(str::to_string)
}

fn output_segments(tool: &Value) -> Option<Vec<String>> {
    tool.get("output").and_then(Value::as_array).map(|arr| {
        arr.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect()
    })
}

pub fn cron_tool_contexts(turns: &[Value]) -> BTreeMap<String, CronJobFields> {
    let mut jobs: BTreeMap<String, CronJobFields> = BTreeMap::new();
    let mut contexts: BTreeMap<String, CronJobFields> = BTreeMap::new();
    for turn in turns {
        let mut tools: Vec<Value> = Vec::new();
        if let Some(blocks) = turn.get("blocks").and_then(Value::as_array) {
            for block in blocks {
                if block.get("kind").and_then(Value::as_str) == Some("tool") {
                    if let Some(tool) = block.get("tool") {
                        tools.push(tool.clone());
                    }
                }
            }
        } else if let Some(list) = turn.get("tools").and_then(Value::as_array) {
            tools.extend(list.iter().cloned());
        }
        for tool in tools {
            let name = str_field(&tool, "name").unwrap_or_default();
            let kind = normalize_tool_name(&name);
            if str_field(&tool, "status").as_deref() != Some("ok") {
                continue;
            }
            let output = output_segments(&tool);
            if kind == "croncreate" {
                let Some(fields) = parseCronCreateResult(output.as_deref()) else { continue };
                let Some(id) = fields.get("id").filter(|s| !s.is_empty()).cloned() else { continue };
                let mut entry = fields;
                if let Some(arg) = str_field(&tool, "arg") {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&arg) {
                        if let Some(prompt) = parsed.get("prompt").and_then(Value::as_str) {
                            entry.insert("prompt".to_string(), prompt.to_string());
                        }
                    }
                }
                jobs.insert(id, entry);
            } else if kind == "cronlist" {
                let Some(list) = parseCronListResult(output.as_deref()) else { continue };
                for fields in list.jobs {
                    let Some(id) = fields.get("id").filter(|s| !s.is_empty()).cloned() else { continue };
                    let mut fields = fields;
                    if let Some(prompt) = fields.get("prompt").cloned() {
                        if let Ok(Value::String(value)) = serde_json::from_str::<Value>(&prompt) {
                            fields.insert("prompt".to_string(), value);
                        }
                    }
                    let mut merged = jobs.get(&id).cloned().unwrap_or_default();
                    for (k, v) in fields {
                        merged.insert(k, v);
                    }
                    jobs.insert(id, merged);
                }
            } else if kind == "crondelete" {
                let Some(deleted) = parseCronDeleteResult(output.as_deref()) else { continue };
                let Some(id) = deleted.get("id").filter(|s| !s.is_empty()).cloned() else { continue };
                let Some(fields) = jobs.get(&id) else { continue };
                let mut context = fields.clone();
                context.remove("nextFireAt");
                if let Some(tool_id) = str_field(&tool, "id") {
                    contexts.insert(tool_id, context);
                }
            }
        }
    }
    contexts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_contexts_for_deleted_cron_jobs() {
        let turns = vec![
            json!({"tools": [{
                "id": "t1", "name": "CronCreate", "status": "ok",
                "arg": "{\"prompt\":\"daily\"}",
                "output": ["id: job1\ncron: 0 9 * * *"]
            }]}),
            json!({"tools": [{
                "id": "t2", "name": "CronDelete", "status": "ok",
                "output": ["Deleted cron job job1."]
            }]}),
        ];
        let contexts = cron_tool_contexts(&turns);
        assert!(contexts.contains_key("t2"));
        let ctx = &contexts["t2"];
        assert_eq!(ctx.get("id").map(String::as_str), Some("job1"));
        assert_eq!(ctx.get("prompt").map(String::as_str), Some("daily"));
        assert!(!ctx.contains_key("nextFireAt"));
        assert_eq!(CRON_TOOL_CONTEXT_KEY, "symbol:CronToolContext");
        let list = vec![json!({"tools": [{
            "id": "t3", "name": "cron_list", "status": "ok",
            "output": ["cron_jobs: 1\nid: j2\ncron: * * * * *\nprompt: \"run\"\nrecurring: true"]
        }]})];
        assert!(cron_tool_contexts(&list).is_empty());
    }
}