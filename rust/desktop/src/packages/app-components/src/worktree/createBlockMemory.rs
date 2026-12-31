//! Port of `packages/app-components/src/worktree/createBlockMemory.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::packages::app_core::src::api::types::AppSessionWorktree;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/createBlockMemory.ts";
pub const TS_LINES: usize = 19;

pub const TS_FUNCTIONS: &[&str] = &["rememberCreateRun", "recallCreateRun", "forgetCreateRuns"];
pub const MAX_REMEMBERED: usize = 64;

static ORIGINALS: Mutex<VecDeque<(String, AppSessionWorktree)>> = Mutex::new(VecDeque::new());

pub fn remember_create_run(session_id: &str, worktree: AppSessionWorktree) {
    if worktree.setup.purpose != "create" || worktree.setup.status.as_str() != Some("ready") {
        return;
    }
    let mut originals = ORIGINALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    originals.retain(|(id, _)| id != session_id);
    originals.push_back((session_id.to_string(), worktree));
    while originals.len() > MAX_REMEMBERED {
        originals.pop_front();
    }
}

pub fn recall_create_run(session_id: &str) -> Option<AppSessionWorktree> {
    ORIGINALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .find(|(id, _)| id == session_id)
        .map(|(_, worktree)| worktree.clone())
}

pub fn forget_create_runs() {
    ORIGINALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

#[cfg(test)]
mod tests {
    use super::{
        forget_create_runs, recall_create_run, remember_create_run, MAX_REMEMBERED,
    };
    use crate::packages::app_core::src::api::types::{AppSessionWorktree, AppWorktreeSetup};
    use crate::prelude::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn worktree(purpose: &str, status: &str) -> AppSessionWorktree {
        AppSessionWorktree {
            setup: AppWorktreeSetup {
                purpose: purpose.to_string(),
                status: json!(status),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn remembers_only_ready_create_and_recalls() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        forget_create_runs();
        let ready = worktree("create", "ready");
        let pending = worktree("create", "pending");
        remember_create_run("s1", pending);
        assert!(recall_create_run("s1").is_none());
        remember_create_run("s1", ready.clone());
        assert_eq!(recall_create_run("s1"), Some(ready));
        remember_create_run("s2", worktree("recreate", "ready"));
        assert!(recall_create_run("s2").is_none());
    }

    #[core::prelude::v1::test]
    fn caps_memory_at_sixty_four() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        forget_create_runs();
        let wt = worktree("create", "ready");
        for i in 0..(MAX_REMEMBERED + 2) {
            remember_create_run(&format!("s{i}"), wt.clone());
        }
        assert!(recall_create_run("s0").is_none());
        assert!(recall_create_run(&format!("s{}", MAX_REMEMBERED + 1)).is_some());
        forget_create_runs();
    }
}
