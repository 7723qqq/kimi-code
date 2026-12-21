//! Port of `packages/app-components/src/worktree/createBlockMemory.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::VecDeque;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/createBlockMemory.ts";
pub const TS_LINES: usize = 19;

pub const TS_FUNCTIONS: &[&str] = &["rememberCreateRun", "recallCreateRun", "forgetCreateRuns"];
pub const MAX_REMEMBERED: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeSetup {
    pub purpose: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSessionWorktree {
    pub setup: WorktreeSetup,
}

static ORIGINALS: Mutex<VecDeque<(String, AppSessionWorktree)>> = Mutex::new(VecDeque::new());

pub fn remember_create_run(session_id: &str, worktree: AppSessionWorktree) {
    if worktree.setup.purpose != "create" || worktree.setup.status != "ready" {
        return;
    }
    let mut originals = ORIGINALS.lock().unwrap();
    originals.retain(|(id, _)| id != session_id);
    originals.push_back((session_id.to_string(), worktree));
    while originals.len() > MAX_REMEMBERED {
        originals.pop_front();
    }
}

pub fn recall_create_run(session_id: &str) -> Option<AppSessionWorktree> {
    ORIGINALS
        .lock()
        .unwrap()
        .iter()
        .find(|(id, _)| id == session_id)
        .map(|(_, w)| w.clone())
}

pub fn forget_create_runs() {
    ORIGINALS.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::{
        forget_create_runs, recall_create_run, remember_create_run, AppSessionWorktree, WorktreeSetup,
        MAX_REMEMBERED,
    };

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn remembers_only_ready_create_and_recalls() {
        let _guard = TEST_LOCK.lock().unwrap();
        forget_create_runs();
        let ready = AppSessionWorktree {
            setup: WorktreeSetup { purpose: "create".into(), status: "ready".into() },
        };
        let pending = AppSessionWorktree {
            setup: WorktreeSetup { purpose: "create".into(), status: "pending".into() },
        };
        remember_create_run("s1", pending);
        assert!(recall_create_run("s1").is_none());
        remember_create_run("s1", ready.clone());
        assert_eq!(recall_create_run("s1"), Some(ready));
    }

    #[test]
    fn caps_memory_at_sixty_four() {
        let _guard = TEST_LOCK.lock().unwrap();
        forget_create_runs();
        let wt = AppSessionWorktree {
            setup: WorktreeSetup { purpose: "create".into(), status: "ready".into() },
        };
        for i in 0..(MAX_REMEMBERED + 2) {
            remember_create_run(&format!("s{i}"), wt.clone());
        }
        assert!(recall_create_run("s0").is_none());
        assert!(recall_create_run(&format!("s{}", MAX_REMEMBERED + 1)).is_some());
        forget_create_runs();
    }
}