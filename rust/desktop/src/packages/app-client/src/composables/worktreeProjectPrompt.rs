//! Port of `packages/app-client/src/composables/worktreeProjectPrompt.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/worktreeProjectPrompt.ts";
pub const TS_LINES: usize = 30;
pub const WORKTREE_RESULT_TOAST_MS: u64 = 8000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeProjectPromptState {
    pub project: String,
    pub branch: Option<String>,
    pub session_count: i64,
}

pub type WorktreeProjectPromptChoice = String;

struct PromptState {
    current: Option<WorktreeProjectPromptState>,
    resolver: Option<Sender<String>>,
}

fn state() -> &'static Mutex<PromptState> {
    static STATE: OnceLock<Mutex<PromptState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(PromptState { current: None, resolver: None }))
}

pub fn ask_existing_worktree_project(info: WorktreeProjectPromptState) -> Receiver<String> {
    let mut st = state().lock().unwrap();
    if let Some(prev) = st.resolver.take() {
        let _ = prev.send("dismiss".to_string());
    }
    let (tx, rx) = channel();
    st.resolver = Some(tx);
    st.current = Some(info);
    rx
}

pub fn answer_existing_worktree_project(choice: &str) {
    let mut st = state().lock().unwrap();
    let resolver = st.resolver.take();
    st.current = None;
    if let Some(tx) = resolver {
        let _ = tx.send(choice.to_string());
    }
}

pub fn current_worktree_project_prompt() -> Option<WorktreeProjectPromptState> {
    state().lock().unwrap().current.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn supersedes_pending_and_resolves_choice() {
        let first = ask_existing_worktree_project(WorktreeProjectPromptState { project: "p1".into(), branch: None, session_count: 1 });
        let second = ask_existing_worktree_project(WorktreeProjectPromptState { project: "p2".into(), branch: Some("main".into()), session_count: 2 });
        assert_eq!(first.recv().unwrap(), "dismiss");
        assert_eq!(current_worktree_project_prompt().unwrap().project, "p2");
        answer_existing_worktree_project("create");
        assert_eq!(second.recv().unwrap(), "create");
        assert!(current_worktree_project_prompt().is_none());
    }
}