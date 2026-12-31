//! Port of `packages/app-components/src/dialogs/TasksBrowserDialog.vue` (236 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::SessionTask;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/TasksBrowserDialog.vue";
pub const TS_LINES: usize = 236;

pub const TS_FUNCTIONS: &[&str] = &[
    "pickInitialTaskId",
    "isActivityItem",
    "releaseWatched",
    "watchSelected",
    "pickInitial",
    "select",
    "activityLabel",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MAIN_AGENT_ID: &str = "main";

pub fn pick_initial_task_id<'a>(tasks: &'a [(String, String)]) -> Option<&'a str> {
    tasks
        .iter()
        .find(|(_, state)| state == "running")
        .or_else(|| tasks.first())
        .map(|(id, _)| id.as_str())
}

pub fn is_activity_item(item_type: &str) -> bool {
    matches!(item_type, "assistant_message" | "reasoning" | "tool_call")
}

pub fn tasks_browser_dialog_el(
    tasks: &[SessionTask],
    selected_task_id: Option<&str>,
    th: Theme,
) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.));
    for task in tasks {
        let selected = selected_task_id == Some(task.taskId.as_str());
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .bg(if selected { th.accent_soft } else { th.sunken })
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(task.taskId.clone()),
        );
    }
    dialog
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchedTask {
    pub session_id: String,
    pub task_id: String,
    pub agent_id: Option<String>,
}

pub trait TasksBrowserDialogHost {
    fn tasks_of(&self, session_id: &str, agent_id: &str) -> Vec<SessionTask>;
    fn task_output_of(
        &self,
        session_id: &str,
        agent_id: &str,
        task_id: &str,
    ) -> Option<Value>;
    fn auxiliary_activity_turns(
        &self,
        session_id: &str,
        agent_id: &str,
    ) -> Vec<Value>;
    fn watch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str);
    fn unwatch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str);
    fn activate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str);
    fn deactivate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str);
}

pub struct DesktopTasksBrowserDialogHost<'a> {
    pub outputs: &'a mut crate::packages::app_client::src::client::useTaskOutputStream::TaskOutputStream,
    pub connection: &'a mut dyn crate::packages::app_client::src::client::useTaskOutputStream::TaskOutputStreamConnection,
    pub conversations: &'a crate::packages::app_client::src::composables::useConversations::ConversationPool,
}

impl TasksBrowserDialogHost for DesktopTasksBrowserDialogHost<'_> {
    fn tasks_of(&self, session_id: &str, agent_id: &str) -> Vec<SessionTask> { crate::packages::app_client::src::stores::tasks::tasks_of(session_id, agent_id) }
    fn task_output_of(&self, session_id: &str, agent_id: &str, task_id: &str) -> Option<Value> {
        use crate::packages::app_client::src::client::useTaskOutputStream::TaskOutputState;
        Some(match self.outputs.output_of(session_id, agent_id, task_id)? {
            TaskOutputState::Loading => serde_json::json!({ "status": "loading" }),
            TaskOutputState::Failed => serde_json::json!({ "status": "failed" }),
            TaskOutputState::Ready { text } => serde_json::json!({ "status": "ready", "text": text }),
        })
    }
    fn auxiliary_activity_turns(&self, session_id: &str, agent_id: &str) -> Vec<Value> { self.conversations.get_entry(session_id, agent_id).map(|entry| entry.view.turns).unwrap_or_default() }
    fn watch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) { self.outputs.watch(&mut Some(&mut *self.connection), session_id, agent_id, task_id); }
    fn unwatch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) { self.outputs.unwatch(&mut Some(&mut *self.connection), session_id, agent_id, task_id); }
    fn activate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str) { self.conversations.activate(session_id, agent_id); }
    fn deactivate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str) { self.conversations.deactivate(session_id, agent_id); }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TasksBrowserDialogEvent {
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TasksBrowserDialogState {
    pub open: bool,
    pub session_id: Option<String>,
    pub tasks: Vec<SessionTask>,
    pub selected_task_id: Option<String>,
    pub watched: Option<WatchedTask>,
    pub events: Vec<TasksBrowserDialogEvent>,
}

impl Default for TasksBrowserDialogState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            tasks: Vec::new(),
            selected_task_id: None,
            watched: None,
            events: Vec::new(),
        }
    }
}

impl TasksBrowserDialogState {
    pub fn new(open: bool, session_id: Option<&str>) -> Self {
        Self {
            open,
            session_id: session_id.map(str::to_string),
            ..Self::default()
        }
    }

    pub fn sync_from_host(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        self.tasks = match self.session_id.as_deref() {
            Some(session_id) => host.tasks_of(session_id, MAIN_AGENT_ID),
            None => Vec::new(),
        };
    }

    pub fn on_mounted(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        self.sync_from_host(host);
        self.on_props_changed(host, self.open, self.session_id.clone());
        self.watch_selected(host);
    }

    pub fn on_props_changed(
        &mut self,
        host: &mut dyn TasksBrowserDialogHost,
        open: bool,
        session_id: Option<String>,
    ) -> bool {
        let changed = self.open != open || self.session_id != session_id;
        self.open = open;
        self.session_id = session_id;
        if !changed {
            return false;
        }
        self.sync_from_host(host);
        if !self.open {
            self.release_watched(host);
            self.selected_task_id = None;
            return true;
        }
        self.pick_initial();
        self.watch_selected(host);
        true
    }

    pub fn on_tasks_changed(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        self.sync_from_host(host);
        let still_exists = self.selected_task_id.as_ref().is_some_and(|id| {
            self.tasks.iter().any(|task| &task.taskId == id)
        });
        if still_exists || !self.open {
            return;
        }
        self.pick_initial();
        self.watch_selected(host);
    }

    pub fn pick_initial(&mut self) {
        let pairs: Vec<(String, String)> = self
            .tasks
            .iter()
            .map(|task| (task.taskId.clone(), task.state.clone()))
            .collect();
        let picked = pairs
            .iter()
            .find(|(_, state)| state == "running")
            .or_else(|| pairs.first())
            .map(|(id, _)| id.clone());
        self.selected_task_id = picked;
    }

    pub fn selected_task(&self) -> Option<&SessionTask> {
        let id = self.selected_task_id.as_deref()?;
        self.tasks.iter().find(|task| task.taskId == id)
    }

    pub fn output(&self, host: &dyn TasksBrowserDialogHost) -> Option<Value> {
        let session_id = self.session_id.as_deref()?;
        let task_id = self.selected_task_id.as_deref()?;
        host.task_output_of(session_id, MAIN_AGENT_ID, task_id)
    }

    pub fn activity_turns(&self, host: &dyn TasksBrowserDialogHost) -> Vec<Value> {
        let Some(session_id) = self.session_id.as_deref() else {
            return Vec::new();
        };
        let Some(agent_id) = self
            .selected_task()
            .map(|task| task.agentId.as_str())
            .filter(|id| !id.is_empty())
        else {
            return Vec::new();
        };
        host.auxiliary_activity_turns(session_id, agent_id)
    }

    pub fn activity_items(&self, host: &dyn TasksBrowserDialogHost) -> Vec<Value> {
        let mut items = Vec::new();
        for turn in self.activity_turns(host) {
            if let Some(turn_items) = turn.get("items").and_then(Value::as_array) {
                for item in turn_items {
                    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                    if is_activity_item(item_type) {
                        items.push(item.clone());
                    }
                }
            }
        }
        items
    }

    pub fn activity_label(item: &Value) -> String {
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        if item_type == "tool_call" {
            let failed = item
                .get("error")
                .and_then(Value::as_str)
                .is_some_and(|error| !error.is_empty());
            let ended = item.get("ended_at").and_then(Value::as_str);
            let mark = if failed {
                "✗"
            } else if ended.is_none() {
                "•"
            } else {
                "✓"
            };
            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
            return format!("{mark} {name}");
        }
        if item_type == "reasoning" || item_type == "assistant_message" {
            return item
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
        String::new()
    }

    pub fn release_watched(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        if let Some(watched) = self.watched.take() {
            host.unwatch_task_output(&watched.session_id, MAIN_AGENT_ID, &watched.task_id);
            if let Some(agent_id) = watched.agent_id {
                host.deactivate_auxiliary_conversation(&watched.session_id, &agent_id);
            }
        }
    }

    pub fn watch_selected(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        self.release_watched(host);
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        if !self.open {
            return;
        }
        let task = self.selected_task().cloned();
        let Some(task) = task else {
            return;
        };
        host.watch_task_output(&session_id, MAIN_AGENT_ID, &task.taskId);
        let agent_id = (!task.agentId.is_empty()).then_some(task.agentId.clone());
        if let Some(agent_id) = agent_id.as_deref() {
            host.activate_auxiliary_conversation(&session_id, agent_id);
        }
        self.watched = Some(WatchedTask {
            session_id,
            task_id: task.taskId,
            agent_id,
        });
    }

    pub fn select(&mut self, host: &mut dyn TasksBrowserDialogHost, task_id: &str) {
        self.selected_task_id = Some(task_id.to_string());
        self.watch_selected(host);
    }

    pub fn on_before_unmount(&mut self, host: &mut dyn TasksBrowserDialogHost) {
        self.release_watched(host);
    }

    pub fn close(&mut self) {
        self.events.push(TasksBrowserDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct Host {
        tasks: Vec<SessionTask>,
        watchers: Vec<(String, String, String)>,
        unwatchers: Vec<(String, String, String)>,
        activated: Vec<(String, String)>,
        deactivated: Vec<(String, String)>,
        turns: Vec<Value>,
    }

    impl TasksBrowserDialogHost for Host {
        fn tasks_of(&self, _session_id: &str, _agent_id: &str) -> Vec<SessionTask> {
            self.tasks.clone()
        }
        fn task_output_of(
            &self,
            _session_id: &str,
            _agent_id: &str,
            task_id: &str,
        ) -> Option<Value> {
            Some(json!({"task": task_id}))
        }
        fn auxiliary_activity_turns(&self, _session_id: &str, _agent_id: &str) -> Vec<Value> {
            self.turns.clone()
        }
        fn watch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) {
            self.watchers
                .push((session_id.into(), agent_id.into(), task_id.into()));
        }
        fn unwatch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str) {
            self.unwatchers
                .push((session_id.into(), agent_id.into(), task_id.into()));
        }
        fn activate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str) {
            self.activated.push((session_id.into(), agent_id.into()));
        }
        fn deactivate_auxiliary_conversation(&mut self, session_id: &str, agent_id: &str) {
            self.deactivated.push((session_id.into(), agent_id.into()));
        }
    }

    fn task(id: &str, state: &str, agent: &str) -> SessionTask {
        SessionTask {
            taskId: id.into(),
            state: state.into(),
            agentId: agent.into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn prefers_running_task_else_first_and_filters_activity_items() {
        let tasks = vec![("t1".into(), "done".into()), ("t2".into(), "running".into())];
        assert_eq!(pick_initial_task_id(&tasks), Some("t2"));
        assert_eq!(pick_initial_task_id(&[("t1".into(), "done".into())]), Some("t1"));
        assert_eq!(pick_initial_task_id(&[]), None);
        assert!(is_activity_item("tool_call"));
        assert!(!is_activity_item("user_message"));
    }

    #[core::prelude::v1::test]
    fn picks_tasks_watches_outputs_and_formats_activity() {
        let mut host = Host {
            tasks: vec![task("t1", "done", "agent1"), task("t2", "running", "")],
            turns: vec![json!({"items": [
                {"type": "tool_call", "name": "Read", "ended_at": "x"},
                {"type": "tool_call", "name": "Bash"},
                {"type": "tool_call", "name": "Edit", "error": "bad"},
                {"type": "reasoning", "text": "thinking"},
                {"type": "user_message", "text": "hi"}
            ]})],
            ..Default::default()
        };
        let mut state = TasksBrowserDialogState::default();
        state.on_mounted(&mut host);
        assert!(!state.open);
        assert!(state.on_props_changed(&mut host, true, Some("s1".into())));
        assert_eq!(state.selected_task_id.as_deref(), Some("t2"));
        assert_eq!(state.watched.as_ref().unwrap().task_id, "t2");
        assert_eq!(host.watchers.len(), 1);
        assert!(state.output(&host).is_some());

        state.select(&mut host, "t1");
        assert_eq!(state.selected_task_id.as_deref(), Some("t1"));
        assert_eq!(host.unwatchers.len(), 1);
        assert_eq!(host.activated.last().unwrap(), &("s1".into(), "agent1".into()));
        let items = state.activity_items(&host);
        assert_eq!(items.len(), 4);
        assert_eq!(TasksBrowserDialogState::activity_label(&items[0]), "✓ Read");
        assert_eq!(TasksBrowserDialogState::activity_label(&items[1]), "• Bash");
        assert_eq!(TasksBrowserDialogState::activity_label(&items[2]), "✗ Edit");
        assert_eq!(TasksBrowserDialogState::activity_label(&items[3]), "thinking");

        host.tasks = vec![task("t3", "done", "")];
        state.on_tasks_changed(&mut host);
        assert_eq!(state.selected_task_id.as_deref(), Some("t3"));
        assert!(state.on_props_changed(&mut host, false, Some("s1".into())));
        assert!(state.selected_task_id.is_none());
        assert!(state.watched.is_none());
        state.close();
        assert_eq!(state.events, vec![TasksBrowserDialogEvent::Close]);
    }
}
