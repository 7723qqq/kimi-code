//! Port of `packages/app-client/src/stores/goal.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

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
