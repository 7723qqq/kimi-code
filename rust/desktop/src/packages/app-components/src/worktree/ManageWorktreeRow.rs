//! Port of `packages/app-components/src/worktree/ManageWorktreeRow.vue` (203 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/ManageWorktreeRow.vue";
pub const TS_LINES: usize = 203;

pub const TS_FUNCTIONS: &[&str] = &["canDeleteRow", "joinDetails"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn can_delete_row(deletable: bool, pending: bool) -> bool {
    deletable && !pending
}

pub fn join_details(size: &str, note: &str) -> String {
    [size, note]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn manage_worktree_row_el(
    name: &str,
    size: &str,
    note: &str,
    selected: bool,
    th: Theme,
    trailing: Option<AnyElement>,
) -> Div {
    let details = join_details(size, note);
    let mut info = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w_0()
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).truncate().child(name.to_string()));
    if !details.is_empty() {
        info = info.child(div().text_size(px(11.)).text_color(th.faint).truncate().child(details));
    }
    let mut row = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if selected { th.accent } else { th.line })
        .bg(if selected { th.accent_soft } else { th.surface })
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(info);
    if let Some(t) = trailing {
        row = row.child(t);
    }
    row
}

use crate::packages::app_client::src::lib::worktree_manage::{
    format_worktree_size, worktree_failure_text, WorktreeManageRow, WorktreeManageRowStatus,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq)]
pub struct ManageWorktreeRowProps {
    pub row: WorktreeManageRow,
    pub batch_mode: bool,
    pub selected: bool,
    pub output_open: bool,
    pub pending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageWorktreeRowEvent {
    ToggleSelect,
    OpenSession(String),
    Delete,
    ToggleOutput,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManageWorktreeRowState {
    pub props: ManageWorktreeRowProps,
    pub locale: Locale,
    pub events: Vec<ManageWorktreeRowEvent>,
}

impl ManageWorktreeRowState {
    pub fn new(props: ManageWorktreeRowProps, locale: Locale) -> Self {
        Self { props, locale, events: Vec::new() }
    }

    pub fn sync_props(&mut self, props: ManageWorktreeRowProps) {
        self.props = props;
    }

    pub fn size(&self) -> String {
        format_worktree_size(self.props.row.size_bytes)
    }

    pub fn note(&self) -> String {
        let row = &self.props.row;
        if row.no_session {
            return t(self.locale, "worktreeManage.noSession").to_string();
        }
        if row.sessions_in_use > 1 {
            return t(self.locale, "worktreeManage.sessionsInUse")
                .replace("{n}", &row.sessions_in_use.to_string());
        }
        String::new()
    }

    pub fn details(&self) -> String {
        join_details(&self.size(), &self.note())
    }

    pub fn blocked_hint(&self) -> Option<String> {
        self.props
            .row
            .busy
            .then(|| t(self.locale, "worktreeManage.sessionRunning").to_string())
    }

    pub fn failure(&self) -> Option<String> {
        if self.props.row.status != WorktreeManageRowStatus::Failed {
            return None;
        }
        let tr = |key: &str, _params: &[(&str, String)]| t(self.locale, key).to_string();
        Some(worktree_failure_text(self.props.row.failure_reason, &tr))
    }

    pub fn on_delete(&mut self) -> bool {
        if !can_delete_row(self.props.row.deletable, self.props.pending) {
            return false;
        }
        self.events.push(ManageWorktreeRowEvent::Delete);
        true
    }

    pub fn on_select(&mut self) -> bool {
        if !self.props.row.deletable {
            return false;
        }
        self.events.push(ManageWorktreeRowEvent::ToggleSelect);
        true
    }

    pub fn on_open_session(&mut self) -> bool {
        let Some(session_id) = self.props.row.open_session_id.clone() else {
            return false;
        };
        self.events.push(ManageWorktreeRowEvent::OpenSession(session_id));
        true
    }

    pub fn on_toggle_output(&mut self) -> bool {
        if self.props.row.output.is_none() {
            return false;
        }
        self.events.push(ManageWorktreeRowEvent::ToggleOutput);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn joins_row_details_and_gates_delete() {
        assert_eq!(join_details("12 MB", ""), "12 MB");
        assert_eq!(join_details("12 MB", "2 sessions"), "12 MB · 2 sessions");
        assert!(can_delete_row(true, false));
        assert!(!can_delete_row(true, true));
        assert!(!can_delete_row(false, false));
    }
}
