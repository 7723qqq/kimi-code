//! Desktop methods ported from client/sessionTasks.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn tasks_of(&self, session_id: &str, agent_id: &str) -> Vec<TaskRow> {
        self.tasks_by_session
            .get(session_id)
            .and_then(|agents| agents.get(agent_id))
            .cloned()
            .unwrap_or_default()
    }

    pub fn replace_running_tasks(&mut self, session_id: &str, agent_id: &str, running: Vec<TaskRow>) {
        let listed: std::collections::HashSet<String> =
            running.iter().map(|task| task.task_id.clone()).collect();
        let mut ended: Vec<TaskRow> = self
            .tasks_of(session_id, agent_id)
            .into_iter()
            .filter(|task| task.state != "running" && !listed.contains(&task.task_id))
            .collect();
        ended.extend(running);
        self.tasks_by_session
            .entry(session_id.to_string())
            .or_default()
            .insert(agent_id.to_string(), ended);
    }

    pub fn upsert_task(&mut self, session_id: &str, agent_id: &str, task: TaskRow) {
        let tasks = self.tasks_of(session_id, agent_id);
        match tasks.iter().position(|existing| existing.task_id == task.task_id) {
            Some(index) => {
                if tasks[index] == task {
                    return;
                }
                let mut next = tasks;
                next[index] = task;
                self.tasks_by_session
                    .entry(session_id.to_string())
                    .or_default()
                    .insert(agent_id.to_string(), next);
            }
            None => {
                let mut next = tasks;
                next.push(task);
                self.tasks_by_session
                    .entry(session_id.to_string())
                    .or_default()
                    .insert(agent_id.to_string(), next);
            }
        }
    }

    pub fn forget_session_tasks(&mut self, session_id: &str) {
        self.tasks_by_session.remove(session_id);
    }

    pub fn cancel_task(&mut self, task_id: &str) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        if self.pending_task_cancellations.contains(task_id) {
            return;
        }
        self.pending_task_cancellations.insert(task_id.to_string());
        let _ = self.cmd_tx.send(UiCmd::TaskStop(sid, "main".to_string(), task_id.to_string()));
    }

    pub fn detach_task(&mut self, tool_call_id: &str) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let target = self
            .tasks_of(&sid, "main")
            .into_iter()
            .find(|task| {
                task.parent_tool_call_id == tool_call_id
                    && task.state == "running"
                    && !task.detached
            });
        let Some(target) = target else {
            return;
        };
        if self.pending_task_detachments.contains(&target.task_id) {
            return;
        }
        self.pending_task_detachments.insert(target.task_id.clone());
        let _ = self.cmd_tx.send(UiCmd::TaskBackground(
            sid,
            "main".to_string(),
            target.task_id,
        ));
    }

    pub fn watch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) {
        let key = (
            session_id.to_string(),
            agent_id.to_string(),
            task_id.to_string(),
        );
        if self.task_outputs.contains_key(&key) {
            return;
        }
        self.task_outputs.insert(key, TaskOutputEntry::Loading);
        let _ = self.cmd_tx.send(UiCmd::TaskWatch(
            session_id.to_string(),
            agent_id.to_string(),
            task_id.to_string(),
        ));
    }

    pub fn unwatch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) {
        let key = (
            session_id.to_string(),
            agent_id.to_string(),
            task_id.to_string(),
        );
        if self.task_outputs.remove(&key).is_none() {
            return;
        }
        let _ = self.cmd_tx.send(UiCmd::TaskUnwatch(
            session_id.to_string(),
            agent_id.to_string(),
            task_id.to_string(),
        ));
    }

    pub fn set_dock_task_open(&mut self, task_id: Option<String>) {
        if self.dock_task_open == task_id {
            return;
        }
        if let (Some(open_id), Some(sid)) = (self.dock_task_open.take(), self.selected.clone()) {
            self.unwatch_task_output(&sid, "main", &open_id);
        }
        self.dock_task_open = task_id.clone();
        if let (Some(open_id), Some(sid)) = (task_id, self.selected.clone()) {
            self.watch_task_output(&sid, "main", &open_id);
        }
    }

    pub fn task_state_label(&self, state: &str) -> String {
        match state {
            "running" => t(self.locale(), "tasks.running"),
            "completed" => t(self.locale(), "tasks.stateDone"),
            "killed" => t(self.locale(), "tasks.stateCancelled"),
            _ => t(self.locale(), "tasks.stateFail"),
        }
        .to_string()
    }

    pub fn task_duration_label(&self, task: &TaskRow) -> String {
        let (Some(start), Some(end)) = (parse_iso_secs(&task.started_at), parse_iso_secs(&task.ended_at)) else {
            return String::new();
        };
        if end < start {
            return String::new();
        }
        format_duration_ms(((end - start) * 1000) as u64)
    }

    pub fn task_name_of(task: &TaskRow) -> String {
        if !task.description.trim().is_empty() {
            task.description.clone()
        } else if !task.command.trim().is_empty() {
            task.command.clone()
        } else if !task.child_agent_id.is_empty() {
            task.child_agent_id.clone()
        } else {
            task.task_id.clone()
        }
    }
}
