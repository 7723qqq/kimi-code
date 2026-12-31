//! Port of `packages/app-client/src/client/useTaskOutputStream.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::task_output::{apply_task_output_chunk, TaskOutputBuffer};
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-client/src/client/useTaskOutputStream.ts";
pub const TS_LINES: usize = 84;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskOutputState { Loading, Failed, Ready { text: String } }

#[derive(Clone, Debug)]
enum TaskOutputEntry { Loading, Failed, Ready { buffer: TaskOutputBuffer } }

pub trait TaskOutputStreamConnection {
    fn watch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str);
    fn unwatch_task_output(&mut self, session_id: &str, agent_id: &str, task_id: &str);
}

pub struct TaskOutputStream {
    entries: HashMap<String, TaskOutputEntry>,
    frame_scheduled: bool,
    pending_notifies: usize,
}

fn key(session_id: &str, agent_id: &str, task_id: &str) -> String {
    format!("{session_id}\0{agent_id}\0{task_id}")
}

impl TaskOutputStream {
    pub fn new() -> Self { Self { entries: HashMap::new(), frame_scheduled: false, pending_notifies: 0 } }

    fn schedule_frame(&mut self) {
        self.notify_next_frame();
    }

    fn notify_next_frame(&mut self) {
        if self.frame_scheduled { return; }
        self.frame_scheduled = true;
        self.pending_notifies += 1;
    }

    pub fn flush_frame(&mut self) {
        self.frame_scheduled = false;
    }

    pub fn watch(&mut self, connection: &mut Option<&mut dyn TaskOutputStreamConnection>, session_id: &str, agent_id: &str, task_id: &str) {
        let k = key(session_id, agent_id, task_id);
        if self.entries.contains_key(&k) { return; }
        self.entries.insert(k, TaskOutputEntry::Loading);
        if let Some(connection) = connection.as_deref_mut() { connection.watch_task_output(session_id, agent_id, task_id); }
    }

    pub fn unwatch(&mut self, connection: &mut Option<&mut dyn TaskOutputStreamConnection>, session_id: &str, agent_id: &str, task_id: &str) {
        if self.entries.remove(&key(session_id, agent_id, task_id)).is_none() { return; }
        if let Some(connection) = connection.as_deref_mut() { connection.unwatch_task_output(session_id, agent_id, task_id); }
    }

    pub fn receive(&mut self, session_id: &str, agent_id: &str, task_id: &str, offset: usize, text: &str) {
        let k = key(session_id, agent_id, task_id);
        let Some(entry) = self.entries.get(&k) else { return; };
        let previous = if let TaskOutputEntry::Ready { buffer } = entry { Some(buffer) } else { None };
        let buffer = apply_task_output_chunk(previous, offset, text);
        self.entries.insert(k, TaskOutputEntry::Ready { buffer });
        self.notify_next_frame();
    }

    pub fn fail(&mut self, session_id: &str, agent_id: &str, task_id: &str) {
        let k = key(session_id, agent_id, task_id);
        if !self.entries.contains_key(&k) { return; }
        self.entries.insert(k, TaskOutputEntry::Failed);
    }

    pub fn output_of(&self, session_id: &str, agent_id: &str, task_id: &str) -> Option<TaskOutputState> {
        match self.entries.get(&key(session_id, agent_id, task_id))? {
            TaskOutputEntry::Loading => Some(TaskOutputState::Loading),
            TaskOutputEntry::Failed => Some(TaskOutputState::Failed),
            TaskOutputEntry::Ready { buffer } => Some(TaskOutputState::Ready { text: buffer.text.clone() }),
        }
    }

    pub fn frame_scheduled(&self) -> bool { self.frame_scheduled }
    pub fn pending_frame_notifications(&self) -> usize { self.pending_notifies }
}

impl Default for TaskOutputStream { fn default() -> Self { Self::new() } }

pub fn use_task_output_stream() -> TaskOutputStream {
    TaskOutputStream::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Conn { calls: Vec<String> }
    impl TaskOutputStreamConnection for Conn {
        fn watch_task_output(&mut self, s: &str, a: &str, t: &str) { self.calls.push(format!("watch:{s}:{a}:{t}")); }
        fn unwatch_task_output(&mut self, s: &str, a: &str, t: &str) { self.calls.push(format!("unwatch:{s}:{a}:{t}")); }
    }

    #[core::prelude::v1::test]
    fn watches_receives_batches_frames_and_fails() {
        let mut stream = TaskOutputStream::new();
        let mut conn = Conn::default();
        { let mut c = Some(&mut conn as &mut dyn TaskOutputStreamConnection); stream.watch(&mut c, "s", "a", "t"); }
        assert_eq!(conn.calls, vec!["watch:s:a:t"]);
        assert_eq!(stream.output_of("s", "a", "t"), Some(TaskOutputState::Loading));
        stream.receive("s", "a", "t", 0, "hello ");
        stream.receive("s", "a", "t", 6, "world");
        assert_eq!(stream.output_of("s", "a", "t"), Some(TaskOutputState::Ready { text: "hello world".into() }));
        assert!(stream.frame_scheduled());
        assert_eq!(stream.pending_frame_notifications(), 1);
        stream.flush_frame();
        assert!(!stream.frame_scheduled());
        stream.fail("s", "a", "t");
        assert_eq!(stream.output_of("s", "a", "t"), Some(TaskOutputState::Failed));
        { let mut c = Some(&mut conn as &mut dyn TaskOutputStreamConnection); stream.unwatch(&mut c, "s", "a", "t"); }
        assert_eq!(conn.calls[1], "unwatch:s:a:t");
        assert_eq!(stream.output_of("s", "a", "t"), None);
        stream.receive("missing", "a", "t", 0, "x");
        { let mut c = Some(&mut conn as &mut dyn TaskOutputStreamConnection); stream.unwatch(&mut c, "missing", "a", "t"); }
        assert_eq!(conn.calls.len(), 2);
    }
}