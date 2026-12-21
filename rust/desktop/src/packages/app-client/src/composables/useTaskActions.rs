//! Port of `packages/app-client/src/composables/useTaskActions.ts`.

use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use crate::packages::app_client::src::stores::connection::{get_event_conn, EventConnection};
use crate::packages::app_client::src::stores::sessions::active_session_id;
use crate::packages::app_client::src::stores::tasks::{
    action_generation, begin_task_cancellation, begin_task_detachment, end_task_cancellation,
    end_task_detachment, tasks_store_lock, MAIN_AGENT_ID, TASK_NOT_FOUND_CODE,
};
use crate::packages::app_core::src::api::types::TaskCommandResult;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useTaskActions.ts";
pub const TS_LINES: usize = 73;

pub type OperationFailureReporter = Box<dyn FnMut(&str, &str, Option<&Value>) + Send + 'static>;

fn failure_reporter_slot() -> &'static Mutex<Option<OperationFailureReporter>> {
    static REPORTER: OnceLock<Mutex<Option<OperationFailureReporter>>> = OnceLock::new();
    REPORTER.get_or_init(|| Mutex::new(None))
}

pub fn set_task_actions_failure_reporter(next: Option<OperationFailureReporter>) {
    *failure_reporter_slot().lock().unwrap_or_else(|p| p.into_inner()) = next;
}

fn push_operation_failure(operation: &str, error: &str, session_id: &str) {
    let mut guard = failure_reporter_slot().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(reporter) = guard.as_mut() {
        let opts = json!({ "sessionId": session_id });
        reporter(operation, error, Some(&opts));
    }
}

fn result_error(result: TaskCommandResult) -> Option<String> {
    if result.code == 0.0 || result.code == TASK_NOT_FOUND_CODE {
        return None;
    }
    if result.msg.is_empty() {
        let code = if result.code.fract() == 0.0 {
            format!("{}", result.code as i64)
        } else {
            format!("{}", result.code)
        };
        Some(format!("code {code}"))
    } else {
        Some(result.msg)
    }
}

pub fn run_task_command(
    operation: &str,
    session_id: &str,
    connection: Option<std::sync::Arc<dyn EventConnection>>,
    send: impl FnOnce(&dyn EventConnection) -> TaskCommandResult,
) {
    let Some(connection) = connection.or_else(get_event_conn) else {
        push_operation_failure(operation, "WebSocket is not connected", session_id);
        return;
    };
    if let Some(message) = result_error(send(connection.as_ref())) {
        push_operation_failure(operation, &message, session_id);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TaskActions;

pub fn cancel_task(task_id: &str) {
    let Some(sid) = active_session_id() else { return; };
    cancel_task_for(&sid, task_id);
}

pub fn cancel_task_for(sid: &str, task_id: &str) {
    let sid = sid.to_string();
    let generation = {
        let mut tasks = tasks_store_lock();
        if !tasks.begin_task_cancellation(&sid, task_id) {
            return;
        }
        tasks.action_generation(&sid)
    };
    let task_id_owned = task_id.to_string();
    let sid_for_send = sid.clone();
    run_task_command("cancelTask", &sid, get_event_conn(), move |connection| {
        connection.stop_task(&sid_for_send, MAIN_AGENT_ID, &task_id_owned)
    });
    let mut tasks = tasks_store_lock();
    if tasks.action_generation(&sid) == generation {
        tasks.end_task_cancellation(task_id);
    }
}

pub fn detach_task(tool_call_id: &str) {
    let Some(sid) = active_session_id() else { return; };
    detach_task_for(&sid, tool_call_id);
}

pub fn detach_task_for(sid: &str, tool_call_id: &str) {
    let sid = sid.to_string();
    let (generation, target_task_id) = {
        let mut tasks = tasks_store_lock();
        if tasks.pendingTaskDetachments.contains(tool_call_id) {
            return;
        }
        let target = tasks.tasks_of(&sid, MAIN_AGENT_ID).into_iter().find(|task| {
            task.parentToolCallId == tool_call_id && task.state == "running" && !task.detached
        });
        let Some(target) = target else { return; };
        if !tasks.begin_task_detachment(&sid, tool_call_id) {
            return;
        }
        (tasks.action_generation(&sid), target.taskId)
    };
    let sid_for_send = sid.clone();
    run_task_command("detachTask", &sid, get_event_conn(), move |connection| {
        connection.background_task(&sid_for_send, MAIN_AGENT_ID, &target_task_id)
    });
    let mut tasks = tasks_store_lock();
    if tasks.action_generation(&sid) == generation {
        tasks.end_task_detachment(tool_call_id);
    }
}

impl TaskActions {
    pub fn new() -> Self {
        Self
    }

    pub fn cancelTask(&self, task_id: &str) {
        cancel_task(task_id);
    }

    pub fn detachTask(&self, tool_call_id: &str) {
        detach_task(tool_call_id);
    }

    pub fn cancel_task(&self, task_id: &str) {
        cancel_task(task_id);
    }

    pub fn detach_task(&self, tool_call_id: &str) {
        detach_task(tool_call_id);
    }
}

pub fn use_task_actions() -> TaskActions {
    TaskActions
}

pub fn useTaskActions() -> TaskActions {
    TaskActions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::connection::set_event_conn;
    use crate::packages::app_client::src::stores::sessions::set_active_session_id;
    use crate::packages::app_client::src::stores::tasks::{reset_tasks, set_tasks};
    use crate::packages::app_core::src::api::types::SessionTask;
    use std::sync::{Arc, Mutex as StdMutex};

    struct SeqConn {
        stop_code: f64,
        stop_msg: String,
        bg_code: f64,
        calls: Arc<StdMutex<Vec<String>>>,
        on_stop: Option<Box<dyn Fn() + Send + Sync>>,
    }

    impl EventConnection for SeqConn {
        fn stop_task(&self, s: &str, a: &str, t: &str) -> TaskCommandResult {
            self.calls.lock().unwrap().push(format!("stop:{s}:{a}:{t}"));
            if let Some(cb) = &self.on_stop {
                cb();
            }
            TaskCommandResult { code: self.stop_code, msg: self.stop_msg.clone() }
        }
        fn background_task(&self, s: &str, a: &str, t: &str) -> TaskCommandResult {
            self.calls.lock().unwrap().push(format!("bg:{s}:{a}:{t}"));
            TaskCommandResult { code: self.bg_code, msg: self.stop_msg.clone() }
        }
    }

    fn task(id: &str, state: &str, tool: &str, detached: bool) -> SessionTask {
        SessionTask {
            taskId: id.to_string(),
            state: state.to_string(),
            parentToolCallId: tool.to_string(),
            detached,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn cancel_runs_with_guard_generation_and_reports_errors() {
        let _global = crate::packages::app_client::src::stores::tasks::test_global_lock();
        reset_tasks();
        let reports: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
        let sink = reports.clone();
        set_task_actions_failure_reporter(Some(Box::new(move |op, err, opts| {
            let sid = opts.and_then(|v| v.get("sessionId")).and_then(Value::as_str).unwrap_or("");
            sink.lock().unwrap().push(format!("{op}:{err}:{sid}"));
        })));
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let conn: Arc<dyn EventConnection> = Arc::new(SeqConn {
            stop_code: 500.0,
            stop_msg: String::new(),
            bg_code: 0.0,
            calls: calls.clone(),
            on_stop: None,
        });
        set_event_conn(Some(conn));
        let actions = use_task_actions();
        cancel_task_for("s1", "t1");
        assert_eq!(*calls.lock().unwrap(), vec!["stop:s1:main:t1"]);
        assert_eq!(*reports.lock().unwrap(), vec!["cancelTask:code 500:s1"]);
        assert!(!tasks_store_lock().pendingTaskCancellations.contains("t1"));
        // Duplicate pending while the first action is still in-flight returns.
        let calls2 = calls.clone();
        let conn: Arc<dyn EventConnection> = Arc::new(SeqConn {
            stop_code: 0.0,
            stop_msg: String::new(),
            bg_code: 0.0,
            calls: calls2,
            on_stop: Some(Box::new(|| {
                // Re-entrant cancel while t2 is pending must return immediately.
                cancel_task_for("s1", "t2");
            })),
        });
        set_event_conn(Some(conn));
        cancel_task_for("s1", "t2");
        assert_eq!(calls.lock().unwrap().len(), 2);
        // Reset during flight makes finally skip endTaskCancellation.
        let calls3 = Arc::new(StdMutex::new(Vec::new()));
        let conn: Arc<dyn EventConnection> = Arc::new(SeqConn {
            stop_code: 0.0,
            stop_msg: String::new(),
            bg_code: 0.0,
            calls: calls3.clone(),
            on_stop: Some(Box::new(|| {
                crate::packages::app_client::src::stores::tasks::reset_session("s1");
            })),
        });
        set_event_conn(Some(conn));
        cancel_task_for("s1", "t3");
        // reset_session cleared t3; finally sees a newer generation and leaves it cleared.
        assert!(!tasks_store_lock().pendingTaskCancellations.contains("t3"));
        set_task_actions_failure_reporter(None);
        set_event_conn(None);
    }

    #[core::prelude::v1::test]
    fn detach_finds_running_non_detached_target_and_reports_disconnected() {
        let _global = crate::packages::app_client::src::stores::tasks::test_global_lock();
        reset_tasks();
        set_tasks("s2", MAIN_AGENT_ID, vec![
            task("done", "completed", "tc0", false),
            task("running", "running", "tc1", false),
            task("iso", "running", "tc2", true),
        ]);
        let reports: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
        let sink = reports.clone();
        set_task_actions_failure_reporter(Some(Box::new(move |op, err, _| {
            sink.lock().unwrap().push(format!("{op}:{err}"));
        })));
        set_event_conn(None);
        let actions = TaskActions::new();
        detach_task_for("s2", "tc0");
        detach_task_for("s2", "tc2");
        assert!(reports.lock().unwrap().is_empty());
        detach_task_for("s2", "tc1");
        assert_eq!(*reports.lock().unwrap(), vec!["detachTask:WebSocket is not connected"]);
        assert!(!tasks_store_lock().pendingTaskDetachments.contains("tc1"));
        set_task_actions_failure_reporter(None);
    }
}
