//! Port of `packages/app-client/src/composables/useInteractionNotifications.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useInteractionNotifications.ts";
pub const TS_LINES: usize = 158;

pub const TS_FUNCTIONS: &[&str] = &[
    "useInteractionNotifications",
    "forgetInteractionNotifications",
];

#[derive(Default)]
pub struct InteractionNotifiedRegistry {
    by_session: HashMap<String, HashSet<String>>,
}

impl InteractionNotifiedRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_interaction_notified(&mut self, session_id: &str, interaction_id: &str) -> bool {
        self.by_session
            .entry(session_id.to_string())
            .or_default()
            .insert(interaction_id.to_string())
    }

    pub fn clear_interaction_notified(&mut self, session_id: &str, interaction_id: &str) {
        if let Some(set) = self.by_session.get_mut(session_id) {
            set.remove(interaction_id);
        }
    }

    pub fn forget_interaction_notifications(&mut self, session_id: &str) {
        self.by_session.remove(session_id);
    }

    pub fn was_notified(&self, session_id: &str, interaction_id: &str) -> bool {
        self.by_session
            .get(session_id)
            .is_some_and(|set| set.contains(interaction_id))
    }
}

pub fn is_user_watching(
    session_id: &str,
    active_session_id: Option<&str>,
    document_visible: bool,
    document_has_focus: bool,
) -> bool {
    Some(session_id) == active_session_id && document_visible && document_has_focus
}

pub fn question_preview(header: &str, question: &str) -> String {
    let header = header.trim();
    let question_text = question.trim();
    if !header.is_empty() && !question_text.is_empty() {
        format!("{header}: {question_text}")
    } else if !question_text.is_empty() {
        question_text.to_string()
    } else {
        header.to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEndStatus {
    Idle,
    Aborted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MainTurnEndNotification {
    pub maybe_generate_title: bool,
    pub note_rating_turn_id: Option<String>,
    pub mark_active_unread: bool,
    pub mark_offscreen_unread: bool,
    pub notify_completion: bool,
}

pub fn plan_main_turn_end_notifications(
    session_id: &str,
    active_session_id: Option<&str>,
    status: TurnEndStatus,
    first_turn: bool,
    rating_turn_id: Option<&str>,
    goal_active: bool,
    compaction_pending: bool,
    window_hidden: bool,
    has_pending_interaction: bool,
    continuation_present: bool,
) -> MainTurnEndNotification {
    let is_active = Some(session_id) == active_session_id;
    let mut plan = MainTurnEndNotification {
        maybe_generate_title: first_turn,
        note_rating_turn_id: rating_turn_id.map(str::to_string),
        ..Default::default()
    };
    let idle_ready = status == TurnEndStatus::Idle && !goal_active && !compaction_pending;
    if is_active {
        plan.mark_active_unread = idle_ready && window_hidden;
    } else {
        plan.mark_offscreen_unread = idle_ready;
    }
    plan.notify_completion = !goal_active
        && !compaction_pending
        && !has_pending_interaction
        && status == TurnEndStatus::Idle
        && continuation_present;
    plan
}

/// Controller mirroring `useInteractionNotifications()`.
#[derive(Default)]
pub struct InteractionNotificationsController {
    pub registry: InteractionNotifiedRegistry,
}

impl InteractionNotificationsController {
    pub fn is_window_hidden(hidden: bool, focused: bool) -> bool {
        hidden || !focused
    }

    pub fn open_notified_session(
        &mut self,
        session_id: &str,
        select_session: &mut dyn FnMut(&str),
        focus_window: &mut dyn FnMut(),
    ) {
        focus_window();
        select_session(session_id);
    }

    pub fn on_main_turn_end(
        &self,
        session_id: &str,
        active_session_id: Option<&str>,
        status: TurnEndStatus,
        first_turn: bool,
        rating_turn_id: Option<&str>,
        goal_active: bool,
        compaction_pending: bool,
        window_hidden: bool,
        has_pending_interaction: bool,
        continuation_present: bool,
    ) -> MainTurnEndNotification {
        plan_main_turn_end_notifications(
            session_id,
            active_session_id,
            status,
            first_turn,
            rating_turn_id,
            goal_active,
            compaction_pending,
            window_hidden,
            has_pending_interaction,
            continuation_present,
        )
    }

    pub fn on_question_requested(&mut self, session_id: &str, interaction_id: &str) -> bool {
        self.registry.mark_interaction_notified(session_id, interaction_id)
    }

    pub fn on_approval_requested(&mut self, session_id: &str, interaction_id: &str) -> bool {
        self.registry.mark_interaction_notified(session_id, interaction_id)
    }
}

pub fn use_interaction_notifications() -> InteractionNotificationsController {
    InteractionNotificationsController::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_notified_interactions_per_session() {
        let mut registry = InteractionNotifiedRegistry::new();
        assert!(registry.mark_interaction_notified("s1", "i1"));
        assert!(!registry.mark_interaction_notified("s1", "i1"));
        assert!(registry.was_notified("s1", "i1"));
        registry.clear_interaction_notified("s1", "i1");
        assert!(!registry.was_notified("s1", "i1"));
        registry.mark_interaction_notified("s1", "i2");
        registry.forget_interaction_notifications("s1");
        assert!(registry.by_session.is_empty());
        assert!(is_user_watching("s1", Some("s1"), true, true));
        assert!(!is_user_watching("s1", Some("s2"), true, true));
        assert!(!is_user_watching("s1", Some("s1"), true, false));
        assert_eq!(question_preview(" Header ", " Question "), "Header: Question");
        assert_eq!(question_preview("", " Question "), "Question");
        assert_eq!(question_preview(" Header ", ""), "Header");
    }

    #[core::prelude::v1::test]
    fn plans_turn_end_notifications_and_unread_marks() {
        let plan = plan_main_turn_end_notifications(
            "s1",
            Some("s1"),
            TurnEndStatus::Idle,
            true,
            Some("t1"),
            false,
            false,
            true,
            false,
            true,
        );
        assert!(plan.maybe_generate_title);
        assert_eq!(plan.note_rating_turn_id.as_deref(), Some("t1"));
        assert!(plan.mark_active_unread);
        assert!(!plan.mark_offscreen_unread);
        assert!(plan.notify_completion);

        let offscreen = plan_main_turn_end_notifications(
            "s1",
            Some("s2"),
            TurnEndStatus::Idle,
            false,
            None,
            false,
            false,
            true,
            false,
            false,
        );
        assert!(offscreen.mark_offscreen_unread);
        assert!(!offscreen.notify_completion);

        let goal = plan_main_turn_end_notifications(
            "s1",
            None,
            TurnEndStatus::Idle,
            false,
            None,
            true,
            false,
            false,
            false,
            true,
        );
        assert!(!goal.mark_offscreen_unread);
        assert!(!goal.notify_completion);
        let pending = plan_main_turn_end_notifications(
            "s1",
            None,
            TurnEndStatus::Idle,
            false,
            None,
            false,
            false,
            false,
            true,
            true,
        );
        assert!(!pending.notify_completion);
        let aborted = plan_main_turn_end_notifications(
            "s1",
            None,
            TurnEndStatus::Aborted,
            false,
            None,
            false,
            false,
            false,
            false,
            true,
        );
        assert!(!aborted.notify_completion);
        assert!(!aborted.mark_offscreen_unread);
    }
}
