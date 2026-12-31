//! Port of `packages/app-client/src/composables/useTaskViews.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use serde_json::Value;

use crate::packages::app_core::src::api::types::AppTask;
use crate::packages::app_core::src::client::types::TaskItem;
use crate::packages::app_core::src::lib::format_duration::format_duration_ms;
use crate::packages::product::src::resource_configs::common::rules::parse_iso_time_ms;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useTaskViews.ts";
pub const TS_LINES: usize = 192;

pub const TS_FUNCTIONS: &[&str] = &["useTaskViews"];

pub fn bash_command_index(turns: &[Value]) -> HashMap<String, String> {
    let mut index = HashMap::new();
    for turn in turns {
        let Some(items) = turn.get("items").and_then(Value::as_array) else { continue };
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("tool_call") {
                continue;
            }
            let name = item.get("name").and_then(Value::as_str);
            if name != Some("Bash") && name != Some("bash") {
                continue;
            }
            let Some(command) = item.get("input").and_then(|input| input.get("command")).and_then(Value::as_str) else {
                continue;
            };
            if let Some(task_id) = item.get("task_id").and_then(Value::as_str) {
                index.insert(task_id.to_string(), command.to_string());
            }
        }
    }
    index
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentPromptEntry {
    Prompt(String),
    Items(Vec<String>),
}

pub fn agent_prompt_index(turns: &[Value]) -> HashMap<String, AgentPromptEntry> {
    let mut index = HashMap::new();
    for turn in turns {
        let Some(items) = turn.get("items").and_then(Value::as_array) else { continue };
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("tool_call") {
                continue;
            }
            let Some(item_id) = item.get("item_id").and_then(Value::as_str) else { continue };
            if index.contains_key(item_id) {
                continue;
            }
            let input = item.get("input");
            if let Some(prompt) = input.and_then(|input| input.get("prompt")).and_then(Value::as_str) {
                if !prompt.is_empty() {
                    index.insert(item_id.to_string(), AgentPromptEntry::Prompt(prompt.to_string()));
                }
                continue;
            }
            if let Some(items) = input.and_then(|input| input.get("items")).and_then(Value::as_array) {
                let texts: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                if !texts.is_empty() {
                    index.insert(item_id.to_string(), AgentPromptEntry::Items(texts));
                }
            }
        }
    }
    index
}

pub fn subagent_prompt_for_task(
    task: &AppTask,
    prompts: &HashMap<String, AgentPromptEntry>,
) -> Option<String> {
    if task.parentToolCallId.is_empty() {
        return None;
    }
    let entry = prompts.get(&task.parentToolCallId)?;
    match entry {
        AgentPromptEntry::Prompt(prompt) => Some(prompt.clone()),
        AgentPromptEntry::Items(items) => {
            if task.swarmIndex.is_finite() && task.swarmIndex >= 0.0 {
                items.get(task.swarmIndex as usize).cloned()
            } else {
                None
            }
        }
    }
}

pub fn task_item_state(status: &str) -> &'static str {
    match status {
        "running" => "run",
        "completed" => "done",
        "cancelled" => "cancelled",
        _ => "fail",
    }
}

pub fn to_ui_task(
    task: &AppTask,
    commands: &HashMap<String, String>,
    prompts: &HashMap<String, AgentPromptEntry>,
    now_ms: f64,
    translate: &mut dyn FnMut(&str, &str) -> String,
    format_duration: &mut dyn FnMut(f64) -> String,
) -> TaskItem {
    let state = task_item_state(&task.status).to_string();
    let started = parse_iso_time_ms(&task.startedAt);
    let completed = parse_iso_time_ms(&task.completedAt);
    let mut duration_ms: f64 = 0.0;
    let timing = if task.status == "running" && task.startedAt.is_empty() == false {
        let elapsed_ms = (now_ms - started.unwrap_or(now_ms)).max(0.0);
        duration_ms = elapsed_ms;
        let elapsed_secs = (duration_ms / 1000.0).round() as i64;
        let minutes = elapsed_secs / 60;
        let seconds = elapsed_secs % 60;
        translate("tasks.timingRunning", &format!("{minutes}:{:02}", seconds))
    } else if let (Some(completed_ms), Some(started_ms)) = (completed, started) {
        duration_ms = completed_ms - started_ms;
        translate("tasks.timingDone", &format_duration(duration_ms))
    } else {
        task.status.clone()
    };
    let command = if !task.command.is_empty() {
        Some(task.command.clone())
    } else {
        commands.get(&task.id).cloned()
    };
    let meta = if task.kind == "bash" {
        command.map(|cmd| format!("$ {cmd}"))
    } else if task.kind == "subagent" {
        subagent_prompt_for_task(task, prompts).or_else(|| (!task.subagentType.is_empty()).then(|| task.subagentType.clone()))
    } else {
        None
    };
    TaskItem {
        id: task.id.clone(),
        agentId: task.agentId.clone(),
        name: task.description.clone(),
        kind: task.kind.clone(),
        state,
        timing,
        durationMs: duration_ms,
        meta: meta.unwrap_or_default(),
        output: if task.outputLines.is_empty() { Vec::new() } else { task.outputLines.clone() },
        runInBackground: task.runInBackground,
        parentToolCallId: task.parentToolCallId.clone(),
        swarmIndex: task.swarmIndex,
        completedAt: task.completedAt.clone(),
        createdAt: task.createdAt.clone(),
        model: task.model.clone(),
        thinkingEffort: task.thinkingEffort.clone(),
    }
}

pub fn assign_subagent_card_serials(
    items: &mut [TaskItem],
    serials: &mut HashMap<String, i64>,
) {
    let mut unnumbered: Vec<(usize, String)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.kind == "subagent" && item.runInBackground {
            let key = if item.agentId.is_empty() { item.id.clone() } else { item.agentId.clone() };
            if !serials.contains_key(&key) {
                unnumbered.push((index, key));
            }
        }
    }
    unnumbered.sort_by(|a, b| items[a.0].createdAt.cmp(&items[b.0].createdAt));
    let mut next = serials.values().copied().max().map(|max| max + 1).unwrap_or(0);
    for (_, key) in unnumbered {
        serials.insert(key, next);
        next += 1;
    }
    for item in items.iter_mut() {
        if item.kind == "subagent" && item.runInBackground {
            let key = if item.agentId.is_empty() { &item.id } else { &item.agentId };
            if let Some(serial) = serials.get(key) {
                item.swarmIndex = *serial as f64;
            }
        }
    }
}

pub fn format_task_duration_ms(duration_ms: f64) -> String {
    format_duration_ms(duration_ms.max(0.0) as u64)
}

/// `findBashCommandForTask(task, turns)`.
pub fn find_bash_command_for_task(task: &AppTask, turns: &[Value]) -> Option<String> {
    if !task.command.is_empty() {
        return Some(task.command.clone());
    }
    for turn in turns.iter().rev() {
        let Some(items) = turn.get("items").and_then(Value::as_array) else { continue };
        for item in items.iter().rev() {
            if item.get("item_id").and_then(Value::as_str) == Some(task.id.as_str()) {
                if let Some(cmd) = item
                    .get("input")
                    .and_then(|i| i.get("command"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Some(cmd.to_string());
                }
            }
        }
    }
    None
}

/// `findSubagentPromptForTask(task, turns)`.
pub fn find_subagent_prompt_for_task(task: &AppTask, turns: &[Value]) -> Option<String> {
    for turn in turns.iter().rev() {
        let Some(items) = turn.get("items").and_then(Value::as_array) else { continue };
        for item in items.iter().rev() {
            let id_match = item.get("item_id").and_then(Value::as_str) == Some(task.id.as_str())
                || (!task.agentId.is_empty()
                    && item.get("agent_id").and_then(Value::as_str) == Some(task.agentId.as_str()));
            if id_match {
                if let Some(prompt) = item
                    .get("input")
                    .and_then(|i| i.get("prompt"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Some(prompt.to_string());
                }
            }
        }
    }
    None
}

/// `hidesBtwRow(task)`.
pub fn hides_btw_row(task: &AppTask) -> bool {
    task.kind == "btw" && task.status != "running"
}

pub struct TaskViewsController;

pub fn create_task_views() -> TaskViewsController {
    TaskViewsController
}

pub fn use_task_views() -> TaskViewsController {
    create_task_views()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn task(id: &str, kind: &str, status: &str) -> AppTask {
        AppTask {
            id: id.into(),
            agentId: id.into(),
            kind: kind.into(),
            status: status.into(),
            description: "desc".into(),
            command: String::new(),
            startedAt: "2026-01-01T00:00:00.000Z".into(),
            completedAt: "2026-01-01T00:00:05.000Z".into(),
            createdAt: "2026-01-01T00:00:00.000Z".into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn builds_bash_and_subagent_indices() {
        let turns = vec![json!({"items": [
            {"type": "tool_call", "name": "Bash", "task_id": "b1", "input": {"command": "ls"}},
            {"type": "tool_call", "name": "bash", "task_id": "b2", "input": {"command": "pwd"}},
            {"type": "tool_call", "name": "Bash", "task_id": "b3", "input": {"command": 42}},
            {"type": "tool_call", "item_id": "a1", "input": {"prompt": "do things"}},
            {"type": "tool_call", "item_id": "a2", "input": {"items": ["one", 2, "two"]}}
        ]})];
        let commands = bash_command_index(&turns);
        assert_eq!(commands.get("b1").map(String::as_str), Some("ls"));
        assert_eq!(commands.get("b2").map(String::as_str), Some("pwd"));
        assert!(!commands.contains_key("b3"));
        let prompts = agent_prompt_index(&turns);
        assert_eq!(prompts.get("a1"), Some(&AgentPromptEntry::Prompt("do things".into())));
        assert_eq!(prompts.get("a2"), Some(&AgentPromptEntry::Items(vec!["one".into(), "two".into()])));
        let mut sub = task("s1", "subagent", "running");
        sub.parentToolCallId = "a2".into();
        sub.swarmIndex = 1.0;
        assert_eq!(subagent_prompt_for_task(&sub, &prompts).as_deref(), Some("two"));
        sub.parentToolCallId.clear();
        assert_eq!(subagent_prompt_for_task(&sub, &prompts), None);
    }

    #[core::prelude::v1::test]
    fn maps_tasks_to_ui_items_and_assigns_serials() {
        let mut bash = task("b1", "bash", "running");
        let now = parse_iso_time_ms("2026-01-01T00:01:05.000Z").unwrap();
        let mut commands = HashMap::new();
        commands.insert("b1".to_string(), "ls -la".to_string());
        let item = to_ui_task(
            &bash,
            &commands,
            &HashMap::new(),
            now,
            &mut |key, value| format!("{key}:{value}"),
            &mut |ms| format!("{:.1}s", ms / 1000.0),
        );
        assert_eq!(item.state, "run");
        assert_eq!(item.timing, "tasks.timingRunning:1:05");
        assert_eq!(item.durationMs, 65000.0);
        assert_eq!(item.meta, "$ ls -la");
        assert_eq!(task_item_state("completed"), "done");
        assert_eq!(task_item_state("cancelled"), "cancelled");
        assert_eq!(task_item_state("failed"), "fail");
        bash.status = "completed".into();
        let done = to_ui_task(&bash, &commands, &HashMap::new(), now, &mut |k, v| format!("{k}:{v}"), &mut |ms| format_duration_ms(ms as u64));
        assert_eq!(done.durationMs, 5000.0);
        assert_eq!(done.timing, "tasks.timingDone:5s");
        assert!(!format_task_duration_ms(5000.0).is_empty());

        let mut items = vec![
            {
                let mut t = task("s2", "subagent", "running");
                t.runInBackground = true;
                t.createdAt = "2026-01-01T00:00:02.000Z".into();
                to_ui_task(&t, &HashMap::new(), &HashMap::new(), now, &mut |k, _| k.to_string(), &mut |_| "d".into())
            },
            {
                let mut t = task("s1", "subagent", "running");
                t.runInBackground = true;
                t.createdAt = "2026-01-01T00:00:01.000Z".into();
                to_ui_task(&t, &HashMap::new(), &HashMap::new(), now, &mut |k, _| k.to_string(), &mut |_| "d".into())
            },
        ];
        let mut serials = HashMap::new();
        assign_subagent_card_serials(&mut items, &mut serials);
        assert_eq!(serials.get("s1").copied(), Some(0));
        assert_eq!(serials.get("s2").copied(), Some(1));
        assert_eq!(items[0].swarmIndex, 1.0);
        assert_eq!(items[1].swarmIndex, 0.0);
        assign_subagent_card_serials(&mut items, &mut serials);
        assert_eq!(serials.len(), 2);
    }
}
