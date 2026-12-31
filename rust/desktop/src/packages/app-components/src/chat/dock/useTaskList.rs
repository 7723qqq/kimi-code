//! Port of `packages/app-components/src/chat/dock/useTaskList.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/useTaskList.ts";
pub const TS_LINES: usize = 42;

#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    pub id: String,
    pub state: String,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct TaskListProps {
    pub tasks: Vec<TaskItem>,
    pub cancelling_task_ids: HashMap<String, bool>,
}

pub fn is_cancelling(props: &TaskListProps, task: &TaskItem) -> bool {
    is_cancelling_task(props, task)
}

pub fn state_label(state: &str, t: &impl Fn(&str) -> String) -> String {
    task_state_label(state, t)
}

pub fn duration_label(task: &TaskItem, t: &impl Fn(&str) -> String) -> String {
    task_duration_label(task, t)
}

#[derive(Clone, Debug)]
pub struct TaskListHandle<'a> {
    pub props: &'a TaskListProps,
}

impl<'a> TaskListHandle<'a> {
    pub fn is_cancelling(&self, task: &TaskItem) -> bool {
        is_cancelling_task(self.props, task)
    }

    pub fn state_label(&self, state: &str, t: &impl Fn(&str) -> String) -> String {
        task_state_label(state, t)
    }

    pub fn duration_label(&self, task: &TaskItem, t: &impl Fn(&str) -> String) -> String {
        task_duration_label(task, t)
    }
}

pub fn use_task_list(props: &TaskListProps) -> TaskListHandle<'_> {
    TaskListHandle { props }
}

pub fn is_cancelling_task(props: &TaskListProps, task: &TaskItem) -> bool {
    props.cancelling_task_ids.get(&task.id).copied().unwrap_or(false)
}

pub fn task_state_label(state: &str, t: &impl Fn(&str) -> String) -> String {
    match state {
        "done" => t("tasks.stateDone"),
        "fail" => t("tasks.stateFail"),
        "cancelled" => t("tasks.stateCancelled"),
        _ => t("tasks.running"),
    }
}

pub fn format_task_duration(ms: f64, h: &str, m: &str, s: &str) -> String {
    let total_seconds = (ms / 1000.0).floor().max(0.0) as u64;
    if total_seconds < 60 {
        return if total_seconds == 0 { String::new() } else { format!("{total_seconds}{s}") };
    }
    let minutes = total_seconds / 60;
    if minutes < 60 {
        let rest = total_seconds % 60;
        return if rest == 0 { format!("{minutes}{m}") } else { format!("{minutes}{m}{rest}{s}") };
    }
    let hours = minutes / 60;
    let rest = minutes % 60;
    if rest == 0 { format!("{hours}{h}") } else { format!("{hours}{h}{rest}{m}") }
}

pub fn task_duration_label(task: &TaskItem, t: &impl Fn(&str) -> String) -> String {
    let Some(ms) = task.duration_ms else { return String::new() };
    let _ = t;
    let opts = crate::FormatDurationOptions::default();
    crate::format_duration(ms, "en", &opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn labels_states_and_durations() {
        let t = |k: &str| k.to_string();
        assert_eq!(task_state_label("done", &t), "tasks.stateDone");
        assert_eq!(task_state_label("other", &t), "tasks.running");
        let task = TaskItem { id: "1".into(), state: "done".into(), duration_ms: Some(3_723_000.0) };
        assert_eq!(task_duration_label(&task, &t), "1h2m");
        assert_eq!(format_task_duration(0.0, "h", "m", "s"), "");
        assert_eq!(format_task_duration(61_000.0, "h", "m", "s"), "1m1s");
        assert_eq!(format_task_duration(120_000.0, "h", "m", "s"), "2m");
        let mut props = TaskListProps::default();
        props.cancelling_task_ids.insert("1".into(), true);
        assert!(is_cancelling_task(&props, &task));
    }
}