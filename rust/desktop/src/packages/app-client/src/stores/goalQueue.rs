//! Port of `packages/app-client/src/stores/goalQueue.ts`.
//!
//! Keeps the queued goals per session and the promotion state machine
//! (request -> readiness gates -> promote with rollback) over injectable stores.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/goalQueue.ts";
pub const TS_LINES: usize = 258;

pub const TS_FUNCTIONS: &[&str] = &["useGoalQueueStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("useGoalQueueStore", "function"),
    ("goalQueueStore", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalEntry {
    pub id: String,
    pub objective: String,
    pub completionCriterion: Option<String>,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalMoveDirection {
    Up,
    Down,
}

/// Everything `isReadyForPromotion` reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromotionContext {
    pub active_session_id: Option<String>,
    pub has_current_goal: bool,
    pub prompt_in_flight: bool,
    pub main_turn_active: bool,
    pub queued_prompts: usize,
}

/// TS `isReadyForPromotion`: only the active session, no goal, no in-flight or
/// queued prompt and no running main turn.
pub fn is_ready_for_promotion(session_id: &str, context: &PromotionContext) -> bool {
    context.active_session_id.as_deref() == Some(session_id)
        && !context.has_current_goal
        && !context.prompt_in_flight
        && !context.main_turn_active
        && context.queued_prompts == 0
}

/// Manual (or unknown) permission modes ask before starting a goal.
pub fn promotion_needs_confirm(permission_mode: Option<&str>) -> bool {
    matches!(permission_mode, None | Some("manual"))
}

#[derive(Clone, Debug, PartialEq)]
pub enum GoalFrameEffect {
    /// A completed goal sets the completion marker.
    MarkCompletion { session_id: String },
    /// The goal is still present: nothing changes.
    Keep,
    /// The goal disappeared after completion: request a promotion.
    RequestPromotion { session_id: String },
    /// The goal disappeared but was never marked complete.
    ClearRequest { session_id: String },
}

/// TS `noteGoalFrame` transition table.
pub fn note_goal_frame(session_id: &str, goal: Option<&GoalEntry>, completion_marked: bool) -> GoalFrameEffect {
    match goal {
        Some(goal) if goal.status == "complete" => GoalFrameEffect::MarkCompletion { session_id: session_id.to_string() },
        Some(_) => GoalFrameEffect::Keep,
        None if completion_marked => GoalFrameEffect::RequestPromotion { session_id: session_id.to_string() },
        None => GoalFrameEffect::ClearRequest { session_id: session_id.to_string() },
    }
}

/// Why a promotion stopped, in TS order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromotionStep {
    AlreadyPromoting,
    EmptyQueue,
    NoHooks,
    NotReady,
    NeedsConfirm,
    ConfirmDeclined,
    NotReadyAfterConfirm,
    ObjectiveFailed,
    NotReadyAfterCreate,
    RemoveFailed,
    NotReadyAfterRemove,
    Sent,
}

/// The side effects a promote step triggers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PromotionEffects {
    pub cancel_goal: bool,
    pub restore_goal: bool,
    pub send_prompt: bool,
}

pub struct PromotionPlan {
    pub step: PromotionStep,
    pub effects: PromotionEffects,
}

/// The `promote` sequence given the readiness at each checkpoint and the
/// outcomes of confirm/create/remove.
pub fn promote_plan(
    already_promoting: bool,
    has_next: bool,
    has_hooks: bool,
    ready_start: bool,
    needs_confirm: bool,
    confirmed: bool,
    ready_after_confirm: bool,
    objective_created: bool,
    ready_after_create: bool,
    removed: bool,
    ready_after_remove: bool,
) -> PromotionPlan {
    let plan = |step, effects| PromotionPlan { step, effects };
    if already_promoting {
        return plan(PromotionStep::AlreadyPromoting, PromotionEffects::default());
    }
    if !has_next {
        return plan(PromotionStep::EmptyQueue, PromotionEffects::default());
    }
    if !has_hooks {
        return plan(PromotionStep::NoHooks, PromotionEffects::default());
    }
    if !ready_start {
        return plan(PromotionStep::NotReady, PromotionEffects::default());
    }
    if needs_confirm && !confirmed {
        return if confirmed {
            plan(PromotionStep::NeedsConfirm, PromotionEffects::default())
        } else {
            plan(PromotionStep::ConfirmDeclined, PromotionEffects::default())
        };
    }
    if !ready_after_confirm {
        return plan(PromotionStep::NotReadyAfterConfirm, PromotionEffects::default());
    }
    if !objective_created {
        return plan(PromotionStep::ObjectiveFailed, PromotionEffects::default());
    }
    if !ready_after_create {
        return plan(PromotionStep::NotReadyAfterCreate, PromotionEffects { cancel_goal: true, ..Default::default() });
    }
    if !removed {
        return plan(PromotionStep::RemoveFailed, PromotionEffects { cancel_goal: true, ..Default::default() });
    }
    if !ready_after_remove {
        return plan(PromotionStep::NotReadyAfterRemove, PromotionEffects { cancel_goal: true, restore_goal: true, ..Default::default() });
    }
    plan(PromotionStep::Sent, PromotionEffects { send_prompt: true, ..Default::default() })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueBookkeeping {
    pub queue_by_session: BTreeMap<String, Vec<GoalEntry>>,
    pub loaded_by_session: BTreeMap<String, bool>,
    pub completion_by_session: BTreeMap<String, bool>,
    pub promotion_requested_by_session: BTreeMap<String, bool>,
    pub promoting_by_session: BTreeMap<String, bool>,
}

impl QueueBookkeeping {
    pub fn set_queue(&mut self, session_id: &str, goals: Vec<GoalEntry>) {
        self.queue_by_session.insert(session_id.to_string(), goals);
        self.loaded_by_session.insert(session_id.to_string(), true);
    }

    pub fn request_promotion(&mut self, session_id: &str) {
        self.promotion_requested_by_session.insert(session_id.to_string(), true);
    }

    pub fn clear_promotion_request(&mut self, session_id: &str) {
        self.promotion_requested_by_session.remove(session_id);
    }

    pub fn forget_session(&mut self, session_id: &str) {
        self.queue_by_session.remove(session_id);
        self.loaded_by_session.remove(session_id);
        self.completion_by_session.remove(session_id);
        self.promoting_by_session.remove(session_id);
        self.promotion_requested_by_session.remove(session_id);
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Applies one `noteGoalFrame` effect to the bookkeeping.
    pub fn apply_goal_frame(&mut self, session_id: &str, effect: &GoalFrameEffect) {
        match effect {
            GoalFrameEffect::MarkCompletion { .. } => {
                self.completion_by_session.insert(session_id.to_string(), true);
            }
            GoalFrameEffect::RequestPromotion { .. } => {
                self.completion_by_session.insert(session_id.to_string(), false);
                self.request_promotion(session_id);
            }
            GoalFrameEffect::ClearRequest { .. } | GoalFrameEffect::Keep => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(id: &str, status: &str) -> GoalEntry {
        GoalEntry { id: id.to_string(), objective: id.to_string(), completionCriterion: None, status: status.to_string() }
    }

    #[core::prelude::v1::test]
    fn readiness_gates() {
        let ready = PromotionContext {
            active_session_id: Some("s1".into()),
            ..Default::default()
        };
        assert!(is_ready_for_promotion("s1", &ready));
        assert!(!is_ready_for_promotion("s2", &ready));
        for blocked in [
            PromotionContext { has_current_goal: true, ..ready.clone() },
            PromotionContext { prompt_in_flight: true, ..ready.clone() },
            PromotionContext { main_turn_active: true, ..ready.clone() },
            PromotionContext { queued_prompts: 1, ..ready.clone() },
        ] {
            assert!(!is_ready_for_promotion("s1", &blocked));
        }
        assert!(promotion_needs_confirm(None));
        assert!(promotion_needs_confirm(Some("manual")));
        assert!(!promotion_needs_confirm(Some("auto")));
    }

    #[core::prelude::v1::test]
    fn goal_frame_transitions() {
        assert_eq!(note_goal_frame("s1", Some(&goal("g1", "complete")), false), GoalFrameEffect::MarkCompletion { session_id: "s1".into() });
        assert_eq!(note_goal_frame("s1", Some(&goal("g1", "active")), true), GoalFrameEffect::Keep);
        assert_eq!(note_goal_frame("s1", None, true), GoalFrameEffect::RequestPromotion { session_id: "s1".into() });
        assert_eq!(note_goal_frame("s1", None, false), GoalFrameEffect::ClearRequest { session_id: "s1".into() });

        let mut bookkeeping = QueueBookkeeping::default();
        bookkeeping.apply_goal_frame("s1", &GoalFrameEffect::MarkCompletion { session_id: "s1".into() });
        assert_eq!(bookkeeping.completion_by_session.get("s1"), Some(&true));
        bookkeeping.apply_goal_frame("s1", &GoalFrameEffect::RequestPromotion { session_id: "s1".into() });
        assert_eq!(bookkeeping.completion_by_session.get("s1"), Some(&false));
        assert_eq!(bookkeeping.promotion_requested_by_session.get("s1"), Some(&true));
    }

    #[core::prelude::v1::test]
    fn promote_sequence_stops_and_rolls_back() {
        let plan = promote_plan(true, true, true, true, false, false, true, true, true, true, true);
        assert_eq!(plan.step, PromotionStep::AlreadyPromoting);
        assert_eq!(promote_plan(false, false, true, true, false, false, true, true, true, true, true).step, PromotionStep::EmptyQueue);
        assert_eq!(promote_plan(false, true, false, true, false, false, true, true, true, true, true).step, PromotionStep::NoHooks);
        assert_eq!(promote_plan(false, true, true, false, false, false, true, true, true, true, true).step, PromotionStep::NotReady);
        assert_eq!(promote_plan(false, true, true, true, true, false, true, true, true, true, true).step, PromotionStep::ConfirmDeclined);

        let created_failed = promote_plan(false, true, true, true, false, false, true, false, true, true, true);
        assert_eq!(created_failed.step, PromotionStep::ObjectiveFailed);
        assert!(!created_failed.effects.cancel_goal);

        let create_race = promote_plan(false, true, true, true, false, false, true, true, false, true, true);
        assert_eq!(create_race.step, PromotionStep::NotReadyAfterCreate);
        assert!(create_race.effects.cancel_goal);

        let remove_failed = promote_plan(false, true, true, true, false, false, true, true, true, false, true);
        assert_eq!(remove_failed.step, PromotionStep::RemoveFailed);
        assert!(remove_failed.effects.cancel_goal);

        let remove_race = promote_plan(false, true, true, true, false, false, true, true, true, true, false);
        assert_eq!(remove_race.step, PromotionStep::NotReadyAfterRemove);
        assert!(remove_race.effects.cancel_goal && remove_race.effects.restore_goal);

        let sent = promote_plan(false, true, true, true, false, false, true, true, true, true, true);
        assert_eq!(sent.step, PromotionStep::Sent);
        assert!(sent.effects.send_prompt);
    }

    #[core::prelude::v1::test]
    fn bookkeeping_sets_and_forgets() {
        let mut bookkeeping = QueueBookkeeping::default();
        bookkeeping.set_queue("s1", vec![goal("g1", "active")]);
        assert_eq!(bookkeeping.loaded_by_session.get("s1"), Some(&true));
        bookkeeping.request_promotion("s1");
        bookkeeping.clear_promotion_request("s1");
        assert!(!bookkeeping.promotion_requested_by_session.contains_key("s1"));
        bookkeeping.request_promotion("s1");
        bookkeeping.forget_session("s1");
        assert!(bookkeeping.queue_by_session.is_empty());
        assert!(bookkeeping.promotion_requested_by_session.is_empty());
        bookkeeping.set_queue("s2", vec![]);
        bookkeeping.reset();
        assert!(bookkeeping.loaded_by_session.is_empty());
    }
}
