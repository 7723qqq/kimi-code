//! Port of `apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue` (319 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/WorktreeDialog.vue";
pub const TS_LINES: usize = 319;

pub const TS_FUNCTIONS: &[&str] = &[
    "isRemote",
    "canMove",
    "normalizedCreateInput",
    "removalDiscardPayload",
    "shortHead",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub workspace: Value,
    pub activeSessionId: Option<String>,
    pub sessionBusy: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateWorktreeInput {
    pub name: Option<String>,
    pub base: Option<String>,
    pub branch: Option<String>,
}

pub fn is_remote_workspace(workspace: &Value) -> bool {
    workspace
        .get("hostId")
        .map(|v| !v.is_null())
        .unwrap_or(false)
}

pub fn can_move_session(workspace: &Value, active_session_id: Option<&str>, session_busy: bool) -> bool {
    !is_remote_workspace(workspace) && active_session_id.is_some() && !session_busy
}

fn opt_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
}

pub fn normalized_create_input(name: &str, base: &str, branch: &str) -> CreateWorktreeInput {
    CreateWorktreeInput {
        name: opt_trimmed(name),
        base: opt_trimmed(base),
        branch: opt_trimmed(branch),
    }
}

pub fn removal_discard_payload(discard_all: bool, uncommitted_files: u64, unique_commits: u64) -> Value {
    if discard_all {
        json!("all")
    } else {
        json!({
            "uncommittedFiles": uncommitted_files,
            "uniqueCommits": unique_commits,
        })
    }
}

pub fn short_head(head: &str) -> String {
    head.chars().take(8).collect()
}

pub fn is_current_checkout(worktree_path: &str, current_checkout_root: Option<&str>) -> bool {
    current_checkout_root == Some(worktree_path)
}


#[derive(Clone, Debug, PartialEq)]
pub enum WorktreeDialogEvent {
    Close,
    Refresh(String),
    Create { workspace_id: String, input: CreateWorktreeInput },
    InspectRemoval { workspace_id: String, path: String },
    Remove { workspace_id: String, payload: Value },
    OpenSession { workspace_id: String, path: String },
    SessionOpened(String),
    MoveSession { session_id: String, path: String },
    SessionMoved(String),
    LogWarn(String),
}

#[derive(Clone, Debug)]
pub struct WorktreeDialogState {
    pub props: Props,
    pub name: String,
    pub base: String,
    pub branch: String,
    pub pending_removal: Option<Value>,
    pub discard_all: bool,
    pub force: bool,
    pub action_busy: bool,
    pub listing_current_checkout_root: Option<String>,
    pub events: Vec<WorktreeDialogEvent>,
}

impl Default for WorktreeDialogState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            name: String::new(),
            base: String::new(),
            branch: String::new(),
            pending_removal: None,
            discard_all: false,
            force: false,
            action_busy: false,
            listing_current_checkout_root: None,
            events: Vec::new(),
        }
    }
}

impl WorktreeDialogState {
    pub fn remote(&self) -> bool {
        is_remote_workspace(&self.props.workspace)
    }

    pub fn can_move(&self) -> bool {
        can_move_session(
            &self.props.workspace,
            self.props.activeSessionId.as_deref(),
            self.props.sessionBusy,
        )
    }

    pub fn on_open_or_workspace_change(&mut self) {
        self.pending_removal = None;
        self.discard_all = false;
        self.force = false;
        if self.props.open {
            if let Some(id) = self
                .props
                .workspace
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            {
                self.events
                    .push(WorktreeDialogEvent::Refresh(id.to_string()));
            }
        }
    }

    pub fn begin_create(&mut self) -> Option<(String, CreateWorktreeInput)> {
        if self.props.workspace.is_null() {
            return None;
        }
        let workspace_id = self
            .props
            .workspace
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let input = normalized_create_input(&self.name, &self.base, &self.branch);
        self.events.push(WorktreeDialogEvent::Create {
            workspace_id: workspace_id.clone(),
            input: input.clone(),
        });
        Some((workspace_id, input))
    }

    pub fn finish_create(&mut self, created: bool) {
        if created {
            self.name.clear();
            self.base.clear();
            self.branch.clear();
        }
    }

    pub fn begin_inspect_removal(&mut self, worktree: &Value) -> Option<(String, String)> {
        let workspace_id = self
            .props
            .workspace
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())?
            .to_string();
        let path = worktree
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.events.push(WorktreeDialogEvent::InspectRemoval {
            workspace_id: workspace_id.clone(),
            path: path.clone(),
        });
        Some((workspace_id, path))
    }

    pub fn apply_inspect_removal(&mut self, pending: Value) {
        self.pending_removal = Some(pending);
        self.discard_all = false;
        self.force = false;
    }

    pub fn begin_confirm_removal(&mut self) -> Option<(String, Value)> {
        let target = self.pending_removal.as_ref()?.clone();
        let workspace_id = self
            .props
            .workspace
            .get("id")
            .and_then(Value::as_str)?
            .to_string();
        let path = target.get("path").and_then(Value::as_str)?.to_string();
        let uncommitted = target
            .get("uncommittedFiles")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unique = target
            .get("uniqueCommits")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let payload = json!({
            "path": path,
            "discard": removal_discard_payload(self.discard_all, uncommitted, unique),
            "force": self.force,
        });
        self.action_busy = true;
        self.events.push(WorktreeDialogEvent::Remove {
            workspace_id: workspace_id.clone(),
            payload: payload.clone(),
        });
        Some((workspace_id, payload))
    }

    pub fn finish_removal(&mut self, removed: bool) {
        self.action_busy = false;
        if removed {
            self.pending_removal = None;
        }
    }

    pub fn begin_open_session(&mut self, worktree: &Value) -> Option<(String, String)> {
        let workspace_id = self
            .props
            .workspace
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let path = worktree
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.action_busy = true;
        self.events.push(WorktreeDialogEvent::OpenSession {
            workspace_id: workspace_id.clone(),
            path: path.clone(),
        });
        Some((workspace_id, path))
    }

    pub fn finish_open_session(&mut self, created_id: Option<&str>, failed: bool) {
        self.action_busy = false;
        if let Some(id) = created_id {
            self.events
                .push(WorktreeDialogEvent::SessionOpened(id.to_string()));
        } else if failed {
            self.events
                .push(WorktreeDialogEvent::LogWarn("[worktree-dialog] openSession failed".into()));
        }
    }

    pub fn begin_move_session(&mut self, worktree: &Value) -> Option<(String, String)> {
        let session_id = self.props.activeSessionId.clone()?;
        let path = worktree
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.action_busy = true;
        self.events.push(WorktreeDialogEvent::MoveSession {
            session_id,
            path: path.clone(),
        });
        Some((path, String::new()))
    }

    pub fn finish_move_session(&mut self, moved_id: Option<&str>) {
        self.action_busy = false;
        if let Some(id) = moved_id {
            self.events
                .push(WorktreeDialogEvent::SessionMoved(id.to_string()));
        }
    }

    pub fn close(&mut self) {
        self.events.push(WorktreeDialogEvent::Close);
    }

    pub fn create(&mut self) -> Option<(String, CreateWorktreeInput)> {
        self.begin_create()
    }

    pub fn inspect_removal(&mut self, worktree: &Value) -> Option<(String, String)> {
        self.begin_inspect_removal(worktree)
    }

    pub fn confirm_removal(&mut self) -> Option<(String, Value)> {
        self.begin_confirm_removal()
    }

    pub fn open_session(&mut self, worktree: &Value) -> Option<(String, String)> {
        self.begin_open_session(worktree)
    }

    pub fn move_session(&mut self, worktree: &Value) -> Option<(String, String)> {
        self.begin_move_session(worktree)
    }
}

pub fn worktree_dialog_el(state: &WorktreeDialogState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !state.props.open {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let remote = state.remote();
    let can_move = state.can_move();
    let mut card = div()
        .w(px(480.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_sm()
                .text_color(th.text_strong)
                .child(if remote { "Worktrees (Remote)" } else { "Worktrees" }),
        )
        .child(
            div()
                .text_xs()
                .text_color(th.muted)
                .child(format!(
                    "name={} base={} branch={}",
                    state.name, state.base, state.branch
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(if can_move { th.link } else { th.faint })
                .child(if can_move { "Can move session" } else { "Move unavailable" }),
        );
    if state.pending_removal.is_some() {
        card = card.child(
            div()
                .p(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.danger_bd)
                .bg(th.danger_soft)
                .text_xs()
                .text_color(th.danger)
                .child(if state.discard_all {
                    "Pending removal (discard all)"
                } else {
                    "Pending removal"
                }),
        );
    }
    card.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn enforces_remote_and_busy_guards_and_builds_payloads() {
        let local = json!({ "id": "w1" });
        let remote = json!({ "id": "w2", "hostId": "ssh-1" });
        assert!(!is_remote_workspace(&local));
        assert!(is_remote_workspace(&remote));
        assert!(can_move_session(&local, Some("s1"), false));
        assert!(!can_move_session(&local, Some("s1"), true));
        assert!(!can_move_session(&local, None, false));
        assert!(!can_move_session(&remote, Some("s1"), false));

        let input = normalized_create_input(" feat ", "  ", "main");
        assert_eq!(input.name.as_deref(), Some("feat"));
        assert_eq!(input.base, None);
        assert_eq!(input.branch.as_deref(), Some("main"));
        assert_eq!(removal_discard_payload(true, 1, 2), json!("all"));
        assert_eq!(removal_discard_payload(false, 3, 4), json!({ "uncommittedFiles": 3, "uniqueCommits": 4 }));
        assert_eq!(short_head("1234567890abcdef"), "12345678");
        assert!(is_current_checkout("/repo/wt", Some("/repo/wt")));
    }
}
