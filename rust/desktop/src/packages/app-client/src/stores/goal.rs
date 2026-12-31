//! Port of `packages/app-client/src/stores/goal.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/goal.ts";
pub const TS_LINES: usize = 271;

pub const GOAL_ERROR_KEYS: &[(i64, &str)] = &[
    (40913, "warnings.goal.alreadyExists"),
    (40914, "warnings.goal.notFound"),
    (40915, "warnings.goal.statusInvalid"),
    (40916, "warnings.goal.notResumable"),
    (40917, "warnings.goal.objectiveEmpty"),
    (40918, "warnings.goal.objectiveTooLong"),
];

pub const GOAL_EDIT_ERROR_KEYS: &[(i64, &str)] = &[
    (40913, "warnings.goal.alreadyExists"),
    (40914, "warnings.goal.notFound"),
    (40915, "warnings.goal.editComplete"),
    (40916, "warnings.goal.notResumable"),
    (40917, "warnings.goal.objectiveEmpty"),
    (40918, "warnings.goal.objectiveTooLong"),
];

pub fn goal_error_key<'a>(code: i64, keys: &[(i64, &'a str)]) -> Option<&'a str> {
    keys.iter().find(|(c, _)| *c == code).map(|(_, k)| *k)
}

pub fn goal_error_message<F>(translate: F, code: Option<i64>, edit: bool) -> Option<String>
where
    F: Fn(&str) -> String,
{
    let code = code?;
    let keys = if edit {
        GOAL_EDIT_ERROR_KEYS
    } else {
        GOAL_ERROR_KEYS
    };
    goal_error_key(code, keys).map(translate)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalStoreState {
    pub goal_by_session: HashMap<String, Value>,
    pub goal_judge_by_session: HashMap<String, Value>,
    pub goal_version_by_session: HashMap<String, u64>,
}

impl GoalStoreState {
    pub fn has_loaded_goal(&self, session_id: &str) -> bool {
        self.goal_by_session.contains_key(session_id)
    }

    pub fn apply_goal_frame(
        &mut self,
        session_id: &str,
        goal: Option<Value>,
        judge: Option<Value>,
    ) {
        let next = self
            .goal_version_by_session
            .get(session_id)
            .copied()
            .unwrap_or(0)
            + 1;
        self.goal_version_by_session
            .insert(session_id.to_string(), next);
        match goal {
            None => {
                self.goal_by_session.remove(session_id);
                self.goal_judge_by_session.remove(session_id);
            }
            Some(g) if g.get("status").and_then(Value::as_str) == Some("complete") => {
                self.goal_by_session.remove(session_id);
            }
            Some(g) => {
                self.goal_by_session.insert(session_id.to_string(), g);
            }
        }
        if let Some(j) = judge {
            self.goal_judge_by_session
                .insert(session_id.to_string(), j);
        }
    }

    pub fn apply_goal_judge_frame(&mut self, session_id: &str, judge: Option<Value>) {
        if let Some(j) = judge {
            self.goal_judge_by_session
                .insert(session_id.to_string(), j);
        }
    }

    pub fn forget_session_goal(&mut self, session_id: &str) {
        self.goal_by_session.remove(session_id);
        self.goal_judge_by_session.remove(session_id);
        self.goal_version_by_session.remove(session_id);
    }

    pub fn reset_session(&mut self, session_id: &str) {
        self.forget_session_goal(session_id);
    }

    pub fn reset_goals(&mut self) {
        self.goal_by_session.clear();
        self.goal_judge_by_session.clear();
        self.goal_version_by_session.clear();
    }
}

pub fn parse_goal_rows(data: &Value) -> Vec<GoalRow> {
    data.get("goals")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|g| GoalRow {
                    id: g.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    objective: g
                        .get("objective")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    completion_criterion: g
                        .get("completion_criterion")
                        .or_else(|| g.get("completionCriterion"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    created_at: g
                        .get("created_at")
                        .or_else(|| g.get("createdAt"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    updated_at: g
                        .get("updated_at")
                        .or_else(|| g.get("updatedAt"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Default)]
pub struct GoalHooks {
    pub on_goal_changed: Option<Box<dyn FnMut(&str)>>,
}

thread_local! {
    static GOAL_HOOKS: std::cell::RefCell<Option<GoalHooks>> =
        const { std::cell::RefCell::new(None) };
}

pub fn set_goal_hooks(hooks: Option<GoalHooks>) {
    GOAL_HOOKS.with(|slot| *slot.borrow_mut() = hooks);
}

pub fn get_goal_hooks<R>(f: impl FnOnce(Option<&mut GoalHooks>) -> R) -> R {
    with_goal_hooks(f)
}

pub fn goal_store() -> GoalStoreState {
    GoalStoreState::default()
}

pub fn with_goal_hooks<R>(f: impl FnOnce(Option<&mut GoalHooks>) -> R) -> R {
    GOAL_HOOKS.with(|slot| f(slot.borrow_mut().as_mut()))
}

impl GoalStoreState {
    pub fn apply_goal_diff(&mut self, session_id: &str, goal: Option<Value>, judge: Option<Value>) {
        self.apply_goal_frame(session_id, goal, judge);
        with_goal_hooks(|hooks| {
            if let Some(h) = hooks {
                if let Some(cb) = h.on_goal_changed.as_mut() {
                    cb(session_id);
                }
            }
        });
    }

    pub fn create_goal(
        &mut self,
        session_id: &str,
        objective: &str,
        create: &mut dyn FnMut(&str, &str) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let goal = create(session_id, objective)?;
        self.apply_goal_diff(session_id, Some(goal.clone()), None);
        Ok(goal)
    }

    pub fn create_goal_objective(
        &mut self,
        session_id: &str,
        objective: &str,
        create: &mut dyn FnMut(&str, &str) -> Result<Value, String>,
    ) -> Result<Value, String> {
        self.create_goal(session_id, objective, create)
    }

    pub fn edit_goal_objective(
        &mut self,
        session_id: &str,
        objective: &str,
        edit: &mut dyn FnMut(&str, &str) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let goal = edit(session_id, objective)?;
        self.apply_goal_diff(session_id, Some(goal.clone()), None);
        Ok(goal)
    }

    pub fn control_goal(
        &mut self,
        session_id: &str,
        action: &str,
        run: &mut dyn FnMut(&str, &str) -> Result<Option<Value>, String>,
    ) -> Result<Option<Value>, String> {
        let goal = run(session_id, action)?;
        self.apply_goal_diff(session_id, goal.clone(), None);
        Ok(goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_goal_error_keys_for_create_and_edit() {
        assert_eq!(
            goal_error_message(|k| k.to_string(), Some(40915), false).as_deref(),
            Some("warnings.goal.statusInvalid")
        );
        assert_eq!(
            goal_error_message(|k| k.to_string(), Some(40915), true).as_deref(),
            Some("warnings.goal.editComplete")
        );
        assert_eq!(goal_error_message(|k| k.to_string(), Some(50000), false), None);
        assert_eq!(goal_error_message(|k| k.to_string(), None, false), None);
    }

    #[core::prelude::v1::test]
    fn applies_goal_frames_and_clears_completed_or_removed_goals() {
        let mut store = GoalStoreState::default();
        store.apply_goal_frame(
            "s1",
            Some(json!({"id": "g1", "status": "active"})),
            Some(json!({"phase": "started"})),
        );
        assert!(store.has_loaded_goal("s1"));
        assert_eq!(store.goal_version_by_session.get("s1"), Some(&1));

        store.apply_goal_frame("s1", Some(json!({"id": "g1", "status": "complete"})), None);
        assert!(!store.has_loaded_goal("s1"));
        assert!(store.goal_judge_by_session.contains_key("s1"));
        assert_eq!(store.goal_version_by_session.get("s1"), Some(&2));

        store.apply_goal_frame("s1", None, None);
        assert!(!store.goal_judge_by_session.contains_key("s1"));
        assert_eq!(store.goal_version_by_session.get("s1"), Some(&3));

        store.forget_session_goal("s1");
        assert!(!store.goal_version_by_session.contains_key("s1"));
    }
}
