//! Port of `packages/app-components/src/chat/GoalNotice.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn split_goal_criterion(text: &str) -> (String, Option<String>) {
    match text.find(" --done ") {
        Some(idx) => {
            let crit = text[idx + " --done ".len()..].trim().to_string();
            (
                text[..idx].trim().to_string(),
                if crit.is_empty() { None } else { Some(crit) },
            )
        }
        None => (text.to_string(), None),
    }
}
