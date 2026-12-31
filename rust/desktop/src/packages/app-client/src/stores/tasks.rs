//! Port of `packages/app-client/src/stores/tasks.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{json, Value};

use crate::packages::app_client::src::stores::connection::{get_event_conn, set_event_conn, EventConnection};
use crate::packages::app_client::src::stores::sessions::active_session_id;
use crate::packages::app_core::src::api::types::{SessionTask, TaskCommandResult};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/tasks.ts";
pub const TS_LINES: usize = 182;

pub const MAIN_AGENT_ID: &str = "main";
pub const TASK_NOT_FOUND_CODE: f64 = 40406.0;

pub type OperationFailureReporter =
    Box<dyn FnMut(&str, &str, Option<&Value>) + Send + 'static>;

pub struct TasksHooks {
    pub pushOperationFailure: OperationFailureReporter,
}

fn hooks_slot() -> &'static Mutex<Option<TasksHooks>> {
    static HOOKS: OnceLock<Mutex<Option<TasksHooks>>> = OnceLock::new();
    HOOKS.get_or_init(|| Mutex::new(None))
}

pub fn set_tasks_hooks(next: Option<TasksHooks>) {
    *hooks_slot().lock().unwrap_or_else(|p| p.into_inner()) = next;
}

fn report_operation_failure(operation: &str, error: &str, session_id: &str) {
    let mut guard = hooks_slot().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(hooks) = guard.as_mut() {
        let opts = json!({ "sessionId": session_id });
        (hooks.pushOperationFailure)(operation, error, Some(&opts));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TasksStore {
    pub tasksBySession: HashMap<String, HashMap<String, Vec<SessionTask>>>,
    pub pendingTaskCancellations: HashSet<String>,
    pub pendingTaskDetachments: HashSet<String>,
    actionGenerationBySession: HashMap<String, u64>,
    pendingCancellationSessionById: HashMap<String, String>,
    pendingDetachmentSessionById: HashMap<String, String>,
}

impl TasksStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tasks_of(&self, session_id: &str, agent_id: &str) -> Vec<SessionTask> {
        self.tasksBySession
            .get(session_id)
            .and_then(|agents| agents.get(agent_id))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_tasks(&mut self, session_id: &str, agent_id: &str, tasks: Vec<SessionTask>) {
        self.tasksBySession
            .entry(session_id.to_string())
            .or_default()
            .insert(agent_id.to_string(), tasks);
    }

    pub fn replace_running_tasks(
        &mut self,
        session_id: &str,
        agent_id: &str,
        running: Vec<SessionTask>,
    ) {
        let listed: HashSet<String> = running.iter().map(|task| task.taskId.clone()).collect();
        let mut ended: Vec<SessionTask> = self
            .tasks_of(session_id, agent_id)
            .into_iter()
            .filter(|task| task.state != "running" && !listed.contains(&task.taskId))
            .collect();
        ended.extend(running);
        self.set_tasks(session_id, agent_id, ended);
    }

    pub fn upsert_task(&mut self, session_id: &str, agent_id: &str, task: SessionTask) {
        let mut tasks = self.tasks_of(session_id, agent_id);
        if let Some(index) = tasks.iter().position(|existing| existing.taskId == task.taskId) {
            if tasks[index] == task {
                return;
            }
            tasks[index] = task;
        } else {
            tasks.push(task);
        }
        self.set_tasks(session_id, agent_id, tasks);
    }

    pub fn run_task_command(
        &mut self,
        operation: &str,
        session_id: &str,
        connection: Option<std::sync::Arc<dyn EventConnection>>,
        send: impl FnOnce(&dyn EventConnection) -> TaskCommandResult,
    ) {
        let Some(connection) = connection.or_else(get_event_conn) else {
            report_operation_failure(operation, "WebSocket is not connected", session_id);
            return;
        };
        let result = send(connection.as_ref());
        if result.code == 0.0 || result.code == TASK_NOT_FOUND_CODE {
            return;
        }
        let message = if result.msg.is_empty() {
            format!("code {}", format_code(result.code))
        } else {
            result.msg
        };
        report_operation_failure(operation, &message, session_id);
    }

    pub fn cancel_task(&mut self, task_id: &str) {
        let sid = match active_session_id() {
            Some(sid) => sid,
            None => return,
        };
        self.cancel_task_for(&sid, task_id);
    }

    pub fn cancel_task_for(&mut self, sid: &str, task_id: &str) {
        let sid = sid.to_string();
        if self.pendingTaskCancellations.contains(task_id) {
            return;
        }
        self.pendingTaskCancellations.insert(task_id.to_string());
        let connection = get_event_conn();
        let task_id_owned = task_id.to_string();
        let sid_for_send = sid.clone();
        self.run_task_command("cancelTask", &sid, connection, move |connection| {
            connection.stop_task(&sid_for_send, MAIN_AGENT_ID, &task_id_owned)
        });
        self.pendingTaskCancellations.remove(task_id);
    }

    pub fn detach_task(&mut self, tool_call_id: &str) {
        let sid = match active_session_id() {
            Some(sid) => sid,
            None => return,
        };
        self.detach_task_for(&sid, tool_call_id);
    }

    pub fn detach_task_for(&mut self, sid: &str, tool_call_id: &str) {
        let sid = sid.to_string();
        if self.pendingTaskDetachments.contains(tool_call_id) {
            return;
        }
        let target = self.tasks_of(&sid, MAIN_AGENT_ID).into_iter().find(|task| {
            task.parentToolCallId == tool_call_id && task.state == "running" && !task.detached
        });
        let Some(target) = target else { return; };
        self.pendingTaskDetachments.insert(tool_call_id.to_string());
        let connection = get_event_conn();
        let task_id = target.taskId.clone();
        let sid_for_send = sid.clone();
        self.run_task_command("detachTask", &sid, connection, move |connection| {
            connection.background_task(&sid_for_send, MAIN_AGENT_ID, &task_id)
        });
        self.pendingTaskDetachments.remove(tool_call_id);
    }

    pub fn forget_session_tasks(&mut self, session_id: &str) {
        self.tasksBySession.remove(session_id);
    }

    pub fn action_generation(&self, session_id: &str) -> u64 {
        self.actionGenerationBySession.get(session_id).copied().unwrap_or(0)
    }

    pub fn begin_task_cancellation(&mut self, session_id: &str, task_id: &str) -> bool {
        if self.pendingTaskCancellations.contains(task_id) {
            return false;
        }
        self.pendingTaskCancellations.insert(task_id.to_string());
        self.pendingCancellationSessionById
            .insert(task_id.to_string(), session_id.to_string());
        true
    }

    pub fn end_task_cancellation(&mut self, task_id: &str) {
        self.pendingTaskCancellations.remove(task_id);
        self.pendingCancellationSessionById.remove(task_id);
    }

    pub fn begin_task_detachment(&mut self, session_id: &str, tool_call_id: &str) -> bool {
        if self.pendingTaskDetachments.contains(tool_call_id) {
            return false;
        }
        self.pendingTaskDetachments.insert(tool_call_id.to_string());
        self.pendingDetachmentSessionById
            .insert(tool_call_id.to_string(), session_id.to_string());
        true
    }

    pub fn end_task_detachment(&mut self, tool_call_id: &str) {
        self.pendingTaskDetachments.remove(tool_call_id);
        self.pendingDetachmentSessionById.remove(tool_call_id);
    }

    pub fn reset_session(&mut self, session_id: &str) {
        let next = self.action_generation(session_id) + 1;
        self.actionGenerationBySession.insert(session_id.to_string(), next);
        let cancels: Vec<String> = self
            .pendingCancellationSessionById
            .iter()
            .filter(|(_, owner)| owner.as_str() == session_id)
            .map(|(task_id, _)| task_id.clone())
            .collect();
        for task_id in cancels {
            self.end_task_cancellation(&task_id);
        }
        let detaches: Vec<String> = self
            .pendingDetachmentSessionById
            .iter()
            .filter(|(_, owner)| owner.as_str() == session_id)
            .map(|(tool_call_id, _)| tool_call_id.clone())
            .collect();
        for tool_call_id in detaches {
            self.end_task_detachment(&tool_call_id);
        }
        self.tasksBySession.remove(session_id);
    }

    pub fn reset_tasks(&mut self) {
        self.tasksBySession.clear();
        self.pendingTaskCancellations.clear();
        self.pendingTaskDetachments.clear();
    }
}

fn format_code(code: f64) -> String {
    if code.fract() == 0.0 {
        format!("{}", code as i64)
    } else {
        format!("{code}")
    }
}

fn store_slot() -> &'static Mutex<TasksStore> {
    static STORE: OnceLock<Mutex<TasksStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(TasksStore::new()))
}

pub fn tasks_store() -> MutexGuard<'static, TasksStore> {
    tasks_store_lock()
}

pub fn tasks_store_lock() -> MutexGuard<'static, TasksStore> {
    store_slot().lock().unwrap_or_else(|p| p.into_inner())
}

pub fn tasks_of(session_id: &str, agent_id: &str) -> Vec<SessionTask> {
    tasks_store_lock().tasks_of(session_id, agent_id)
}

pub fn set_tasks(session_id: &str, agent_id: &str, tasks: Vec<SessionTask>) {
    tasks_store_lock().set_tasks(session_id, agent_id, tasks);
}

pub fn replace_running_tasks(session_id: &str, agent_id: &str, running: Vec<SessionTask>) {
    tasks_store_lock().replace_running_tasks(session_id, agent_id, running);
}

pub fn upsert_task(session_id: &str, agent_id: &str, task: SessionTask) {
    tasks_store_lock().upsert_task(session_id, agent_id, task);
}

pub fn cancel_task(task_id: &str) {
    tasks_store_lock().cancel_task(task_id);
}

pub fn detach_task(tool_call_id: &str) {
    tasks_store_lock().detach_task(tool_call_id);
}

pub fn forget_session_tasks(session_id: &str) {
    tasks_store_lock().forget_session_tasks(session_id);
}

pub fn action_generation(session_id: &str) -> u64 {
    tasks_store_lock().action_generation(session_id)
}

pub fn begin_task_cancellation(session_id: &str, task_id: &str) -> bool {
    tasks_store_lock().begin_task_cancellation(session_id, task_id)
}

pub fn end_task_cancellation(task_id: &str) {
    tasks_store_lock().end_task_cancellation(task_id);
}

pub fn begin_task_detachment(session_id: &str, tool_call_id: &str) -> bool {
    tasks_store_lock().begin_task_detachment(session_id, tool_call_id)
}

pub fn end_task_detachment(tool_call_id: &str) {
    tasks_store_lock().end_task_detachment(tool_call_id);
}

pub fn reset_session(session_id: &str) {
    tasks_store_lock().reset_session(session_id);
}

pub fn reset_tasks() {
    tasks_store_lock().reset_tasks();
}

#[cfg(test)]
pub fn test_global_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex as StdMutex};

    fn task(id: &str, state: &str) -> SessionTask {
        SessionTask { taskId: id.to_string(), state: state.to_string(), ..Default::default() }
    }

    fn clear_hooks() {
        set_tasks_hooks(None);
    }

    #[core::prelude::v1::test]
    fn task_queries_replacement_and_upsert() {
        let mut store = TasksStore::new();
        assert!(store.tasks_of("s", "main").is_empty());
        store.set_tasks("s", "main", vec![task("a", "done"), task("b", "running")]);
        store.replace_running_tasks("s", "main", vec![task("c", "running")]);
        let ids: Vec<String> = store.tasks_of("s", "main").into_iter().map(|t| t.taskId).collect();
        assert_eq!(ids, vec!["a", "c"]);
        let mut updated = task("c", "completed");
        updated.description = "done".into();
        store.upsert_task("s", "main", updated.clone());
        assert_eq!(store.tasks_of("s", "main")[1], updated);
        store.upsert_task("s", "main", updated);
        assert_eq!(store.tasks_of("s", "main").len(), 2);
    }

    #[core::prelude::v1::test]
    fn pending_guards_and_reset_session_generation() {
        let mut store = TasksStore::new();
        assert!(store.begin_task_cancellation("s1", "t1"));
        assert!(!store.begin_task_cancellation("s2", "t1"));
        assert!(store.begin_task_detachment("s1", "tc1"));
        assert!(store.begin_task_detachment("s2", "tc2"));
        store.set_tasks("s1", "main", vec![task("t1", "running")]);
        store.reset_session("s1");
        assert_eq!(store.action_generation("s1"), 1);
        assert!(!store.pendingTaskCancellations.contains("t1"));
        assert!(!store.pendingTaskDetachments.contains("tc1"));
        assert!(store.pendingTaskDetachments.contains("tc2"));
        assert!(store.tasks_of("s1", "main").is_empty());
        store.reset_tasks();
        assert!(store.tasksBySession.is_empty());
        assert!(store.pendingTaskDetachments.is_empty());
    }

    #[core::prelude::v1::test]
    fn cancel_task_reports_unconnected_and_uses_hook() {
        let _global = test_global_lock();
        let captured: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
        let sink = captured.clone();
        set_tasks_hooks(Some(TasksHooks {
            pushOperationFailure: Box::new(move |op, err, opts| {
                let sid = opts
                    .and_then(|v| v.get("sessionId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                sink.lock().unwrap().push(format!("{op}|{err}|{sid}"));
            }),
        }));
        set_event_conn(None);
        let mut store = TasksStore::new();
        store.cancel_task_for("s1", "t1");
        assert_eq!(captured.lock().unwrap()[0], "cancelTask|WebSocket is not connected|s1");
        clear_hooks();
    }

    struct FakeConn { stop_code: f64, stop_msg: String, bg_code: f64, calls: Arc<StdMutex<Vec<String>>> }
    impl EventConnection for FakeConn {
        fn stop_task(&self, s: &str, a: &str, t: &str) -> TaskCommandResult {
            self.calls.lock().unwrap().push(format!("stop:{s}:{a}:{t}"));
            TaskCommandResult { code: self.stop_code, msg: self.stop_msg.clone() }
        }
        fn background_task(&self, s: &str, a: &str, t: &str) -> TaskCommandResult {
            self.calls.lock().unwrap().push(format!("bg:{s}:{a}:{t}"));
            TaskCommandResult { code: self.bg_code, msg: self.stop_msg.clone() }
        }
    }

    #[core::prelude::v1::test]
    fn cancel_and_detach_dispatch_to_connection_and_ignore_not_found() {
        let _global = test_global_lock();
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let conn: Arc<dyn EventConnection> = Arc::new(FakeConn {
            stop_code: 40406.0,
            stop_msg: String::new(),
            bg_code: 0.0,
            calls: calls.clone(),
        });
        set_event_conn(Some(conn));
        let mut store = TasksStore::new();
        store.cancel_task_for("s2", "t9");
        assert!(!store.pendingTaskCancellations.contains("t9"));
        let mut running = task("t10", "running");
        running.parentToolCallId = "tc10".into();
        let mut detached = task("t11", "running");
        detached.parentToolCallId = "tc11".into();
        detached.detached = true;
        store.set_tasks("s2", MAIN_AGENT_ID, vec![running, detached]);
        store.detach_task_for("s2", "tc10");
        assert_eq!(*calls.lock().unwrap(), vec!["stop:s2:main:t9", "bg:s2:main:t10"]);
        store.detach_task_for("s2", "tc11");
        assert_eq!(calls.lock().unwrap().len(), 2);
        set_event_conn(None);
    }
}
