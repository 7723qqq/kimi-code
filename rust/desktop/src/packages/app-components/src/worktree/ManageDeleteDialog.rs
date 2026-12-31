//! Port of `packages/app-components/src/worktree/ManageDeleteDialog.vue` (165 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/ManageDeleteDialog.vue";
pub const TS_LINES: usize = 165;

pub const TS_FUNCTIONS: &[&str] = &["isBatch", "showsBranchOption"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_batch(kind: &str, phase: &str, target_count: usize, progress_total: usize) -> bool {
    if kind == "session" {
        return false;
    }
    if phase == "confirm" {
        target_count > 1
    } else {
        progress_total > 1
    }
}

pub fn shows_branch_option(
    kind: &str,
    phase: &str,
    has_branch: bool,
    other_sessions: usize,
) -> bool {
    if kind == "session" {
        has_branch && other_sessions == 0
    } else {
        phase == "confirm" && has_branch
    }
}

pub fn manage_delete_dialog_el(
    title: &str,
    body: AnyElement,
    footer_actions: Vec<AnyElement>,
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
        .gap(px(12.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
        .child(body);
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

use crate::packages::app_client::src::lib::worktree_manage::{
    worktree_delete_rows, worktree_removal_state_text, worktree_removal_summary_text,
    worktree_session_delete_rows, Translate, WorktreeDeleteListItem, WorktreeDeleteRisk,
    WorktreeDeleteRow, WorktreeDeleteRowIcon, WorktreeDeleteRowKind, WorktreeDeleteRowTone,
    WorktreeDeleteTarget, WorktreeRemovalProgress, WorktreeRemovalState,
    WorktreeSessionDeleteInput,
};
use crate::packages::app_components::src::dialogs::confirm_dialog_row::{
    ConfirmDialogCancelSource, ConfirmDialogRow, ConfirmDialogRowTone,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq)]
pub enum WorktreeDeleteDialogState {
    Session {
        session_id: String,
        title: String,
        branch: Option<String>,
        other_sessions: f64,
        risk: Option<WorktreeDeleteRisk>,
        delete_branch: bool,
        busy: bool,
    },
    Confirm {
        targets: Vec<WorktreeDeleteTarget>,
        delete_branch: bool,
    },
    Progress { batch_id: u64 },
    Result { batch_id: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManageDeleteDialogProps {
    pub state: WorktreeDeleteDialogState,
    pub progress: Option<WorktreeRemovalProgress>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageDeleteDialogEvent {
    SetDeleteBranch(bool),
    Confirm,
    Retry,
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManageDeleteDialogState {
    pub props: ManageDeleteDialogProps,
    pub locale: Locale,
    pub events: Vec<ManageDeleteDialogEvent>,
}

impl ManageDeleteDialogState {
    pub fn new(props: ManageDeleteDialogProps, locale: Locale) -> Self {
        Self { props, locale, events: Vec::new() }
    }

    pub fn sync_props(&mut self, props: ManageDeleteDialogProps) {
        self.props = props;
    }

    fn tr(&self, key: &str, params: &[(&str, String)]) -> String {
        let mut text = t(self.locale, key).to_string();
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    fn translate(&self) -> impl Fn(&str, &[(&str, String)]) -> String + '_ {
        move |key, params| self.tr(key, params)
    }

    pub fn view(&self) -> &'static str {
        match &self.props.state {
            WorktreeDeleteDialogState::Session { .. } => "session",
            WorktreeDeleteDialogState::Confirm { .. } => "confirm",
            WorktreeDeleteDialogState::Progress { .. } => "progress",
            WorktreeDeleteDialogState::Result { .. } => "result",
        }
    }

    pub fn is_batch(&self) -> bool {
        match &self.props.state {
            WorktreeDeleteDialogState::Session { .. } => false,
            WorktreeDeleteDialogState::Confirm { targets, .. } => targets.len() > 1,
            _ => self
                .props
                .progress
                .as_ref()
                .map(|progress| progress.total > 1)
                .unwrap_or(false),
        }
    }

    pub fn title(&self) -> String {
        match &self.props.state {
            WorktreeDeleteDialogState::Session { .. } => {
                t(self.locale, "sidebar.deleteConfirmTitle").to_string()
            }
            _ => t(
                self.locale,
                if self.is_batch() {
                    "worktreeManage.dialogTitleBatch"
                } else {
                    "worktreeManage.dialogTitle"
                },
            )
            .to_string(),
        }
    }

    pub fn copy_rows(&self) -> Vec<WorktreeDeleteRow> {
        let tr = self.translate();
        match &self.props.state {
            WorktreeDeleteDialogState::Session {
                title,
                other_sessions,
                risk,
                delete_branch,
                ..
            } => worktree_session_delete_rows(
                &WorktreeSessionDeleteInput {
                    title,
                    other_sessions: *other_sessions,
                    risk: risk.clone(),
                    delete_branch: *delete_branch,
                },
                &tr,
            ),
            WorktreeDeleteDialogState::Confirm {
                targets,
                delete_branch,
            } => worktree_delete_rows(targets, *delete_branch, &tr),
            _ => Vec::new(),
        }
    }

    fn confirm_row_from_worktree(&self, row: &WorktreeDeleteRow) -> ConfirmDialogRow {
        let tone = match row.tone {
            WorktreeDeleteRowTone::Muted => Some(ConfirmDialogRowTone::Muted),
            WorktreeDeleteRowTone::Warning => Some(ConfirmDialogRowTone::Warning),
        };
        ConfirmDialogRow {
            key: Some(row.key.as_str().to_string()),
            icon: row.icon.as_str().to_string(),
            text: row.text.clone(),
            tone,
            trailing: row.trailing.clone(),
            spinning: false,
        }
    }

    pub fn rows(&self) -> Vec<ConfirmDialogRow> {
        let progress = self.props.progress.as_ref();
        if self.view() == "progress" {
            if let Some(progress) = progress {
                return vec![ConfirmDialogRow {
                    key: Some("progress".into()),
                    icon: "refresh".into(),
                    text: t(self.locale, "worktreeManage.progressTitle").to_string(),
                    tone: None,
                    trailing: Some(self.tr(
                        "worktreeManage.progressCount",
                        &[
                            ("done", progress.completed.to_string()),
                            ("total", progress.total.to_string()),
                        ],
                    )),
                    spinning: true,
                }];
            }
        }
        if self.view() == "result" {
            if let Some(progress) = progress {
                let tr = self.translate();
                return vec![ConfirmDialogRow {
                    key: Some("result".into()),
                    icon: "alert-triangle".into(),
                    text: worktree_removal_summary_text(&progress.items, &tr),
                    tone: Some(ConfirmDialogRowTone::Warning),
                    trailing: None,
                    spinning: false,
                }];
            }
        }
        self.copy_rows()
            .iter()
            .map(|row| self.confirm_row_from_worktree(row))
            .collect()
    }

    pub fn list_items(&self) -> Vec<WorktreeDeleteListItem> {
        let progress = self.props.progress.as_ref();
        if (self.view() == "progress" || self.view() == "result") && progress.is_some() {
            let progress = progress.unwrap();
            let tr = self.translate();
            return progress
                .items
                .iter()
                .map(|item| WorktreeDeleteListItem {
                    key: item.path.clone(),
                    name: item.name.clone(),
                    name_is_directory: item.name_is_directory,
                    meta: None,
                    loss: None,
                    state: Some(item.state),
                    state_text: Some(worktree_removal_state_text(item.state, &tr)),
                })
                .collect();
        }
        let rows = self.copy_rows();
        rows.iter()
            .find_map(|row| row.items.clone())
            .unwrap_or_default()
    }

    pub fn branch_option(&self) -> Option<String> {
        match &self.props.state {
            WorktreeDeleteDialogState::Session {
                branch,
                other_sessions,
                ..
            } => {
                let branch = branch.as_ref()?;
                if *other_sessions > 0.0 {
                    return None;
                }
                Some(self.tr(
                    "worktreeManage.alsoDeleteNamedBranch",
                    &[("branch", branch.clone())],
                ))
            }
            WorktreeDeleteDialogState::Confirm { targets, .. } => {
                if tab_targets_none_branch(targets) {
                    return None;
                }
                Some(t(self.locale, "worktreeManage.alsoDeleteBranch").to_string())
            }
            _ => None,
        }
    }

    pub fn delete_branch(&self) -> bool {
        match &self.props.state {
            WorktreeDeleteDialogState::Session { delete_branch, .. }
            | WorktreeDeleteDialogState::Confirm { delete_branch, .. } => *delete_branch,
            _ => false,
        }
    }

    pub fn confirm_label(&self) -> String {
        match &self.props.state {
            WorktreeDeleteDialogState::Session { .. } => {
                t(self.locale, "sidebar.deleteConfirmButton").to_string()
            }
            WorktreeDeleteDialogState::Confirm { targets, .. } => {
                if self.is_batch() {
                    self.tr(
                        "worktreeManage.confirmDeleteBatch",
                        &[("n", targets.len().to_string())],
                    )
                } else {
                    t(self.locale, "worktreeManage.confirmDelete").to_string()
                }
            }
            WorktreeDeleteDialogState::Progress { .. } => {
                t(self.locale, "worktreeManage.continueInBackground").to_string()
            }
            WorktreeDeleteDialogState::Result { .. } => {
                t(self.locale, "worktreeManage.done").to_string()
            }
        }
    }

    pub fn cancel_label(&self) -> String {
        if self.view() == "result" {
            t(self.locale, "worktreeManage.retryFailed").to_string()
        } else {
            t(self.locale, "common.cancel").to_string()
        }
    }

    pub fn variant(&self) -> &'static str {
        match self.view() {
            "progress" => "secondary",
            "result" => "primary",
            _ => "danger",
        }
    }

    pub fn loading(&self) -> bool {
        matches!(
            &self.props.state,
            WorktreeDeleteDialogState::Session { busy: true, .. }
        )
    }

    pub fn on_confirm(&mut self) {
        if self.view() == "progress" || self.view() == "result" {
            self.events.push(ManageDeleteDialogEvent::Close);
        } else {
            self.events.push(ManageDeleteDialogEvent::Confirm);
        }
    }

    pub fn on_cancel(&mut self, source: ConfirmDialogCancelSource) {
        if self.view() == "result" && source == ConfirmDialogCancelSource::Button {
            self.events.push(ManageDeleteDialogEvent::Retry);
        } else {
            self.events.push(ManageDeleteDialogEvent::Close);
        }
    }

    pub fn set_delete_branch(&mut self, value: bool) {
        match &mut self.props.state {
            WorktreeDeleteDialogState::Session { delete_branch, .. }
            | WorktreeDeleteDialogState::Confirm { delete_branch, .. } => {
                *delete_branch = value;
            }
            _ => {}
        }
        self.events.push(ManageDeleteDialogEvent::SetDeleteBranch(value));
    }
}

fn tab_targets_none_branch(targets: &[WorktreeDeleteTarget]) -> bool {
    !targets.iter().any(|target| target.branch.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_batch_mode_and_branch_deletion_option() {
        assert!(!is_batch("session", "confirm", 3, 3));
        assert!(is_batch("worktree", "confirm", 2, 0));
        assert!(is_batch("worktree", "progress", 0, 2));
        assert!(shows_branch_option("session", "confirm", true, 0));
        assert!(!shows_branch_option("session", "confirm", true, 1));
        assert!(!shows_branch_option("worktree", "result", true, 0));
    }
}
