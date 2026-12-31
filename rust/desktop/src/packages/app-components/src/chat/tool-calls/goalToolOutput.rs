//! Port of packages/app-components/src/chat/tool-calls/goalToolOutput.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::contracts::{translate, Translator};
use serde_json::{Map, Value};

pub const GOAL_TOOL_CREATE: &str = "creategoal";
pub const GOAL_TOOL_UPDATE: &str = "updategoal";
pub const GOAL_TOOL_BUDGET: &str = "setgoalbudget";

const GOAL_BUDGET_UNITS: [&str; 6] = ["turns", "tokens", "milliseconds", "seconds", "minutes", "hours"];

pub fn goal_headline(kind: &str, args: Option<&Map<String, Value>>, t: &Translator<'_>) -> String {
    match kind {
        GOAL_TOOL_CREATE => args
            .and_then(|a| a.get("objective"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_string(),
        GOAL_TOOL_UPDATE => {
            let status = args
                .and_then(|a| a.get("status"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("");
            let key = match status {
                "active" => Some("status.goalStatusActive"),
                "blocked" => Some("status.goalStatusBlocked"),
                "complete" => Some("status.goalStatusComplete"),
                _ => None,
            };
            match key {
                Some(key) => translate(t, key, &[]),
                None => status.to_string(),
            }
        }
        GOAL_TOOL_BUDGET => {
            let Some(value) = args.and_then(|a| a.get("value")).and_then(Value::as_f64).filter(|v| v.is_finite()) else {
                return String::new();
            };
            let Some(unit) = args.and_then(|a| a.get("unit")).and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                return String::new();
            };
            if GOAL_BUDGET_UNITS.contains(&unit) {
                translate(t, &format!("tools.goal.{}", unit), &[("value", Value::from(value))])
            } else {
                translate(
                    t,
                    "tools.goal.budget",
                    &[("value", Value::from(value)), ("unit", Value::String(unit.to_string()))],
                )
            }
        }
        _ => String::new(),
    }
}

pub fn update_goal_visible_output(lines: &[String]) -> Vec<String> {
    match lines.iter().position(|line| line.trim().is_empty()) {
        Some(blank) if blank > 0 => lines[..blank].to_vec(),
        _ => lines.to_vec(),
    }
}

pub fn goal_visible_output(lines: &[String], kind: &str) -> Vec<String> {
    if kind == GOAL_TOOL_UPDATE {
        update_goal_visible_output(lines)
    } else {
        lines.to_vec()
    }
}

pub fn use_goal_tool_card(kind: &str, lines: &[String]) -> Vec<String> {
    goal_visible_output(lines, kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::contracts::Translator;
    use serde_json::{json, Map, Value};

    fn t(key: &str, params: Option<&Map<String, Value>>) -> String {
        match params {
            None => key.to_string(),
            Some(map) => format!("{}:Some({:?})", key, map.get("value").and_then(Value::as_f64)),
        }
    }

    #[core::prelude::v1::test]
    fn builds_goal_headlines_and_trims_update_output() {
        let tr: Box<Translator<'_>> = Box::new(t);
        let args: Map<String, Value> = serde_json::from_value(json!({"objective": "Ship it", "status": "active", "value": 3, "unit": "turns"})).unwrap();
        assert_eq!(goal_headline("creategoal", Some(&args), tr.as_ref()), "Ship it");
        assert_eq!(goal_headline("updategoal", Some(&args), tr.as_ref()), "status.goalStatusActive");
        assert_eq!(goal_headline(GOAL_TOOL_BUDGET, Some(&args), tr.as_ref()), "tools.goal.turns:Some(Some(3.0))");
        let lines = vec!["line1".to_string(), "".to_string(), "noise".to_string()];
        assert_eq!(update_goal_visible_output(&lines), vec!["line1"]);
        assert_eq!(goal_visible_output(&lines, "creategoal").len(), 3);
    }
}