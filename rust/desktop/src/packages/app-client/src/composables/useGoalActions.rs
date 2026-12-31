//! Port of `packages/app-client/src/composables/useGoalActions.ts`.
//!
//! The TS composable talks to Pinia stores and the prompt pipeline. Rust keeps
//! the pure core: goal error-code mapping, objective validation, the race guards
//! around draft-session creation, and the delivery decision for a created goal's
//! prompt.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::api::errors::DaemonApiError;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useGoalActions.ts";
pub const TS_LINES: usize = 223;

pub const TS_FUNCTIONS: &[&str] = &["goalErrorMessage", "useGoalActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("GoalPromptPipeline", "interface"),
    ("UseGoalActionsOptions", "interface"),
    ("goalErrorMessage", "function"),
    ("useGoalActions", "function"),
];

/// The KAP limit on a goal objective (`GOAL_OBJECTIVE_MAX_LENGTH`).
pub const GOAL_OBJECTIVE_MAX_LENGTH: usize =
    crate::packages::app_core::src::api::types::GOAL_OBJECTIVE_MAX_LENGTH as usize;

pub const GOAL_ERROR_KEYS: &[(i64, &str)] = &[
    (40913, "warnings.goal.alreadyExists"),
    (40914, "warnings.goal.notFound"),
    (40915, "warnings.goal.statusInvalid"),
    (40916, "warnings.goal.notResumable"),
    (40917, "warnings.goal.objectiveEmpty"),
    (40918, "warnings.goal.objectiveTooLong"),
];

/// Edit-specific table: 40915 becomes "edit complete".
pub fn goal_edit_error_keys() -> Vec<(i64, &'static str)> {
    let mut keys: Vec<(i64, &'static str)> = GOAL_ERROR_KEYS.to_vec();
    for entry in &mut keys {
        if entry.0 == 40915 {
            entry.1 = "warnings.goal.editComplete";
        }
    }
    keys
}

fn key_for<'a>(keys: &'a [(i64, &'a str)], code: i64) -> Option<&'a str> {
    keys.iter().find(|(candidate, _)| *candidate == code).map(|(_, key)| *key)
}

/// TS `goalErrorMessage`: a known daemon error code maps through `translate`.
pub fn goal_error_message(
    translate: impl Fn(&str) -> String,
    error: Option<&DaemonApiError>,
    keys: &[(i64, &str)],
) -> Option<String> {
    let code = error?.code?;
    key_for(keys, code).map(translate)
}

pub fn goal_error_message_default(translate: impl Fn(&str) -> String, error: Option<&DaemonApiError>) -> Option<String> {
    goal_error_message(translate, error, GOAL_ERROR_KEYS)
}

/// `editGoalObjective` validation: trimmed text within the KAP limit.
pub fn valid_goal_objective(objective: &str) -> Option<String> {
    let trimmed = objective.trim();
    if trimmed.is_empty() || trimmed.encode_utf16().count() > GOAL_OBJECTIVE_MAX_LENGTH {
        return None;
    }
    Some(trimmed.to_string())
}

/// The stale-state snapshot captured before a goal starts without a session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalStartBaseline {
    pub active_workspace_id: Option<String>,
    pub draft_generation: u64,
    pub active_session_id: Option<String>,
}

/// State read back after the confirmation dialog; any change aborts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalStartCurrent {
    pub active_workspace_id: Option<String>,
    pub draft_generation: u64,
    pub active_session_id: Option<String>,
    pub active_session_exists: bool,
}

/// TS guards in order after the manual-mode confirmation:
/// a vanished active session, a new active session, a workspace switch, or a
/// new draft generation all cancel the start.
pub fn goal_start_guards(
    active_sid: Option<&str>,
    baseline: &GoalStartBaseline,
    current: &GoalStartCurrent,
) -> Result<(), &'static str> {
    if active_sid.is_some() && !current.active_session_exists {
        return Err("active-session-missing");
    }
    if active_sid.is_none() && current.active_session_id.is_some() {
        return Err("session-appeared");
    }
    if active_sid.is_none() && current.active_workspace_id != baseline.active_workspace_id {
        return Err("workspace-changed");
    }
    if active_sid.is_none() && current.draft_generation != baseline.draft_generation {
        return Err("draft-generation-changed");
    }
    Ok(())
}

/// How a created goal's prompt is delivered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalDelivery {
    Steer,
    Queue,
    /// Active session: send through the pipeline (`forceQueue` when queued).
    Send,
    /// Inactive session with in-flight/queued work: enqueue, maybe flush the head.
    Enqueue { flush: bool },
    /// Inactive idle session: submit internally.
    Submit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionBusy {
    pub in_flight: bool,
    pub turn_active: bool,
    pub queued: usize,
}

/// TS `createGoal` delivery decision once the goal objective is created.
pub fn goal_delivery(delivery_option: Option<&str>, active_session_is_target: bool, busy: SessionBusy) -> GoalDelivery {
    if delivery_option == Some("steer") {
        return GoalDelivery::Steer;
    }
    if active_session_is_target {
        return GoalDelivery::Send;
    }
    if busy.in_flight || busy.turn_active || busy.queued > 0 {
        return GoalDelivery::Enqueue { flush: !busy.in_flight && !busy.turn_active };
    }
    GoalDelivery::Submit
}

/// `forceQueue` for a queued send on the active session.
pub fn send_options_for(delivery_option: Option<&str>) -> Option<&'static str> {
    if delivery_option == Some("queue") {
        Some("recover-conflicts-and-force-queue")
    } else {
        None
    }
}

/// The permission mode used for the goal-start confirmation.
pub fn permission_mode_for<'a>(active_sid: Option<&str>, for_session: impl Fn(&str) -> Option<&'a str>, for_draft: impl Fn() -> Option<&'a str>) -> Option<&'a str> {
    match active_sid {
        Some(sid) => for_session(sid),
        None => for_draft(),
    }
}

/// Manual (or unknown) permission asks first.
pub fn needs_goal_start_confirmation(permission_mode: Option<&str>) -> bool {
    match permission_mode {
        None => true,
        Some(mode) => mode == "manual",
    }
}

/// The control action a goal row sends.
pub fn goal_control_patch(action: &str) -> Value {
    if action == "resume" {
        serde_json::json!({ "goalControl": action, "towerMode": false })
    } else {
        serde_json::json!({ "goalControl": action })
    }
}

/// Objective creation patch: goal fields plus plan/tower off.
pub fn goal_objective_patch(objective: &str, completion_criterion: Option<&str>) -> Value {
    let mut patch = serde_json::Map::new();
    patch.insert("goalObjective".into(), serde_json::json!(objective));
    if let Some(criterion) = completion_criterion {
        patch.insert("goalCompletionCriterion".into(), serde_json::json!(criterion));
    }
    patch.insert("planMode".into(), serde_json::json!(false));
    patch.insert("towerMode".into(), serde_json::json!(false));
    Value::Object(patch)
}

/// Objective text for the confirmation dialog: the snapshot's display text,
/// falling back to the trimmed plain text.
pub fn objective_text(snapshot_display: Option<&str>, trimmed: &str) -> String {
    match snapshot_display.map(str::trim).filter(|text| !text.is_empty()) {
        Some(display) => display.to_string(),
        None => trimmed.to_string(),
    }
}

pub fn create_goal_objective(objective: &str, completion_criterion: Option<&str>) -> Option<Value> {
    let trimmed = valid_goal_objective(objective)?;
    Some(goal_objective_patch(&trimmed, completion_criterion))
}

pub fn control_goal(active_session_id: Option<&str>, action: &str) -> Option<Value> {
    active_session_id?;
    Some(goal_control_patch(action))
}

pub fn edit_goal_objective(active_session_id: Option<&str>, objective: &str) -> Option<Value> {
    active_session_id?;
    let trimmed = valid_goal_objective(objective)?;
    Some(serde_json::json!({ "goalControl": "edit", "goalObjective": trimmed }))
}

pub fn create_goal(
    objective: &str,
    snapshot_display: Option<&str>,
    permission_mode: Option<&str>,
    delivery_option: Option<&str>,
    active_session_is_target: bool,
    busy: SessionBusy,
) -> Option<(String, bool, GoalDelivery)> {
    let trimmed = objective.trim();
    if trimmed.is_empty() {
        return None;
    }
    let text = objective_text(snapshot_display, trimmed);
    let confirm = needs_goal_start_confirmation(permission_mode);
    let delivery = goal_delivery(delivery_option, active_session_is_target, busy);
    Some((text, confirm, delivery))
}

#[derive(Clone, Debug, Default)]
pub struct GoalActions;

pub fn use_goal_actions() -> GoalActions {
    GoalActions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn daemon_error(code: Option<i64>) -> DaemonApiError {
        DaemonApiError { code, message: "x".into(), request_id: "r".into(), details: None, timestamp: None, duration_ms: None }
    }

    #[core::prelude::v1::test]
    fn maps_goal_error_codes() {
        let translate = |key: &str| format!("T:{key}");
        assert_eq!(goal_error_message_default(translate, Some(&daemon_error(Some(40913)))), Some("T:warnings.goal.alreadyExists".to_string()));
        assert_eq!(goal_error_message_default(translate, Some(&daemon_error(Some(99999)))), None);
        assert_eq!(goal_error_message_default(translate, Some(&daemon_error(None))), None);
        assert_eq!(goal_error_message_default(translate, None), None);
        let edit_keys = goal_edit_error_keys();
        assert_eq!(goal_error_message(translate, Some(&daemon_error(Some(40915))), &edit_keys), Some("T:warnings.goal.editComplete".to_string()));
        assert_eq!(goal_error_message(translate, Some(&daemon_error(Some(40915))), GOAL_ERROR_KEYS), Some("T:warnings.goal.statusInvalid".to_string()));
    }

    #[core::prelude::v1::test]
    fn validates_objectives_and_text() {
        assert_eq!(valid_goal_objective("  ship it  "), Some("ship it".to_string()));
        assert_eq!(valid_goal_objective("   "), None);
        let long = "x".repeat(GOAL_OBJECTIVE_MAX_LENGTH + 1);
        assert_eq!(valid_goal_objective(&long), None);
        let edge = "x".repeat(GOAL_OBJECTIVE_MAX_LENGTH);
        assert!(valid_goal_objective(&edge).is_some());
        assert_eq!(objective_text(Some("  snapshot text "), "plain"), "snapshot text");
        assert_eq!(objective_text(Some("   "), "plain"), "plain");
        assert_eq!(objective_text(None, "plain"), "plain");
    }

    #[core::prelude::v1::test]
    fn applies_goal_start_guards() {
        let baseline = GoalStartBaseline { active_workspace_id: Some("w1".into()), draft_generation: 3, active_session_id: None };
        let current = GoalStartCurrent { active_workspace_id: Some("w1".into()), draft_generation: 3, active_session_id: None, active_session_exists: true };
        assert_eq!(goal_start_guards(None, &baseline, &current), Ok(()));
        assert_eq!(goal_start_guards(Some("s1"), &baseline, &GoalStartCurrent { active_session_exists: false, ..current.clone() }), Err("active-session-missing"));
        assert_eq!(goal_start_guards(None, &baseline, &GoalStartCurrent { active_session_id: Some("s9".into()), ..current.clone() }), Err("session-appeared"));
        assert_eq!(goal_start_guards(None, &baseline, &GoalStartCurrent { active_workspace_id: Some("w2".into()), ..current.clone() }), Err("workspace-changed"));
        assert_eq!(goal_start_guards(None, &baseline, &GoalStartCurrent { draft_generation: 4, ..current.clone() }), Err("draft-generation-changed"));
        // Guards not keyed on the active session still run when one exists.
        assert_eq!(goal_start_guards(Some("s1"), &baseline, &GoalStartCurrent { active_workspace_id: Some("w2".into()), ..current.clone() }), Ok(()));
    }

    #[core::prelude::v1::test]
    fn decides_delivery_and_confirmation() {
        let idle = SessionBusy::default();
        assert_eq!(goal_delivery(Some("steer"), true, idle), GoalDelivery::Steer);
        assert_eq!(goal_delivery(None, true, idle), GoalDelivery::Send);
        assert_eq!(goal_delivery(Some("queue"), true, idle), GoalDelivery::Send);
        assert_eq!(goal_delivery(None, false, idle), GoalDelivery::Submit);
        assert_eq!(goal_delivery(None, false, SessionBusy { in_flight: true, ..idle }), GoalDelivery::Enqueue { flush: false });
        assert_eq!(goal_delivery(None, false, SessionBusy { turn_active: true, ..idle }), GoalDelivery::Enqueue { flush: false });
        assert_eq!(goal_delivery(None, false, SessionBusy { queued: 2, ..idle }), GoalDelivery::Enqueue { flush: true });
        assert_eq!(send_options_for(Some("queue")), Some("recover-conflicts-and-force-queue"));
        assert_eq!(send_options_for(None), None);

        assert_eq!(permission_mode_for(Some("s1"), |_| Some("auto"), || Some("manual")), Some("auto"));
        assert_eq!(permission_mode_for(None, |_| Some("auto"), || Some("manual")), Some("manual"));
        assert!(needs_goal_start_confirmation(None));
        assert!(needs_goal_start_confirmation(Some("manual")));
        assert!(!needs_goal_start_confirmation(Some("auto")));
        assert_eq!(goal_control_patch("resume"), serde_json::json!({ "goalControl": "resume", "towerMode": false }));
        assert_eq!(goal_control_patch("pause"), serde_json::json!({ "goalControl": "pause" }));
        assert_eq!(
            goal_objective_patch("obj", Some("when done")),
            serde_json::json!({ "goalObjective": "obj", "goalCompletionCriterion": "when done", "planMode": false, "towerMode": false })
        );
        assert!(goal_objective_patch("obj", None).get("goalCompletionCriterion").is_none());
    }
}
