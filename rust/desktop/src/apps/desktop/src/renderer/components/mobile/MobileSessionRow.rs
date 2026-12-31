//! Port of `apps/desktop/src/renderer/components/mobile/MobileSessionRow.vue` (214 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileSessionRow.vue";
pub const TS_LINES: usize = 214;

pub const TS_FUNCTIONS: &[&str] = &["rowBadgeKind", "projectSubtitle"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub session: Value,
    pub active: bool,
    pub showProject: bool,
    pub attentionCount: usize,
    pub unread: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowBadgeKind {
    Approval,
    Running,
    Unread,
    Time,
}

pub fn mobile_session_row_el(title: &str, active: bool, badge: RowBadgeKind, th: Theme) -> Div {
    let dot_color = match badge {
        RowBadgeKind::Approval => Some(th.warning),
        RowBadgeKind::Running => Some(th.accent),
        RowBadgeKind::Unread => Some(th.success),
        RowBadgeKind::Time => None,
    };
    div()
        .rounded(px(8.))
        .bg(if active { th.accent_soft } else { th.surface })
        .px(px(12.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .when_some(dot_color, |d, c| d.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(c)))
        .child(div().flex_1().min_w_0().truncate().text_color(if active { th.accent } else { th.text }).child(title.to_string()))
}

pub fn row_badge_kind(
    pending_interaction: Option<&str>,
    attention_count: usize,
    busy: bool,
    unread: bool,
) -> RowBadgeKind {
    if pending_interaction == Some("approval") || attention_count > 0 {
        RowBadgeKind::Approval
    } else if busy {
        RowBadgeKind::Running
    } else if unread {
        RowBadgeKind::Unread
    } else {
        RowBadgeKind::Time
    }
}

pub fn project_subtitle<'a>(workspace_name: Option<&'a str>, cwd_label: Option<&'a str>) -> &'a str {
    workspace_name.or(cwd_label).unwrap_or("-")
}


use crate::packages::app_i18n::src::i18n::t;
use crate::packages::app_core::src::lib::session_display_status::{
    session_display_status, LastTurnReason, PendingInteraction, SessionDisplayStatus,
    SessionDisplayStatusInput,
};
use crate::packages::app_core::src::lib::session_emoji::split_session_emoji;
use crate::packages::app_core::src::lib::session_worktree::{
    classify_session_environment, SessionEnvironmentKind, SessionWorktree,
};

#[derive(Clone, Debug, PartialEq)]
pub enum MobileSessionRowEvent {
    Select(String),
    Menu(Value),
}

#[derive(Clone, Debug)]
pub struct MobileSessionRowState {
    pub props: Props,
    pub locale: Locale,
    pub events: Vec<MobileSessionRowEvent>,
}

impl Default for MobileSessionRowState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl MobileSessionRowState {
    pub fn session_id(&self) -> String {
        self.props
            .session
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn session_title(&self) -> String {
        self.props
            .session
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn display_title(&self) -> String {
        let title = self.session_title();
        if title.trim().is_empty() {
            return t(self.locale, "sidebar.untitledSession").to_string();
        }
        split_session_emoji(&title)
            .emoji
            .and_then(|emoji| title.strip_prefix(&emoji).map(|rest| rest.to_string()))
            .unwrap_or(title)
    }

    fn session_str(&self, key: &str) -> Option<&str> {
        self.props.session.get(key).and_then(Value::as_str)
    }

    fn session_bool(&self, key: &str) -> bool {
        self.props
            .session
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn subtitle(&self) -> String {
        project_subtitle(
            self.session_str("workspaceName"),
            self.session_str("cwdLabel"),
        )
        .to_string()
    }

    pub fn badge_kind(&self) -> RowBadgeKind {
        let attention = self
            .props
            .session
            .get("pendingApprovalCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize
            + self
                .props
                .session
                .get("pendingQuestionCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
        row_badge_kind(
            self.session_str("pendingInteraction"),
            self.props.attentionCount.max(attention),
            self.session_bool("busy"),
            self.props.unread,
        )
    }

    pub fn display_status(&self) -> SessionDisplayStatus {
        let pending = match self.session_str("pendingInteraction") {
            Some("approval") => Some(PendingInteraction::Approval),
            Some("question") => Some(PendingInteraction::Question),
            _ => None,
        };
        let last_reason = match self.session_str("lastTurnReason") {
            Some("completed") => Some(LastTurnReason::Completed),
            Some("cancelled") => Some(LastTurnReason::Cancelled),
            Some("failed") => Some(LastTurnReason::Failed),
            _ => None,
        };
        session_display_status(SessionDisplayStatusInput {
            busy: self.session_bool("busy"),
            unread: self.props.unread,
            question_count: self
                .props
                .session
                .get("pendingQuestionCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            approval_count: self
                .props
                .session
                .get("pendingApprovalCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            pending_interaction: pending,
            last_turn_reason: last_reason,
        })
    }

    pub fn environment(&self) -> SessionEnvironmentKind {
        let worktree = self.props.session.get("worktree").map(|value| SessionWorktree {
            path: value
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_string),
            setup: crate::packages::app_core::src::lib::session_worktree::WorktreeSetup {
                status: value
                    .get("setup")
                    .and_then(|setup| setup.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("local")
                    .to_string(),
                failure: None,
            },
            missing: value
                .get("missing")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            branch_missing: false,
        });
        classify_session_environment(worktree.as_ref())
    }

    pub fn on_select(&mut self) -> String {
        let id = self.session_id();
        self.events.push(MobileSessionRowEvent::Select(id.clone()));
        id
    }

    pub fn on_menu(&mut self) -> bool {
        self.events
            .push(MobileSessionRowEvent::Menu(self.props.session.clone()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn prioritizes_approval_running_unread_then_time() {
        assert_eq!(row_badge_kind(Some("approval"), 0, true, true), RowBadgeKind::Approval);
        assert_eq!(row_badge_kind(None, 2, true, true), RowBadgeKind::Approval);
        assert_eq!(row_badge_kind(None, 0, true, true), RowBadgeKind::Running);
        assert_eq!(row_badge_kind(None, 0, false, true), RowBadgeKind::Unread);
        assert_eq!(row_badge_kind(None, 0, false, false), RowBadgeKind::Time);
        assert_eq!(project_subtitle(Some("kimi"), Some("/w")), "kimi");
        assert_eq!(project_subtitle(None, Some("/w")), "/w");
        assert_eq!(project_subtitle(None, None), "-");
    }
}
