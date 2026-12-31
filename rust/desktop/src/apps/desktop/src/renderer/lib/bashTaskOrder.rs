//! Port of `apps/desktop/src/renderer/lib/bashTaskOrder.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::TaskItem;
use crate::packages::product::src::resource_configs::common::rules::parse_iso_time_ms;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/bashTaskOrder.ts";
pub const TS_LINES: usize = 23;

pub const TS_FUNCTIONS: &[&str] = &["sortBashTasks"];

fn timestamp_ms(value: &str) -> f64 {
    parse_iso_time_ms(value).filter(|ms| ms.is_finite()).unwrap_or(0.0)
}

pub fn sort_bash_tasks(tasks: &[TaskItem]) -> Vec<TaskItem> {
    let mut indexed: Vec<(usize, &TaskItem)> = tasks.iter().enumerate().collect();
    indexed.sort_by(|(a_index, a_task), (b_index, b_task)| {
        let a_running = a_task.state == "run";
        let b_running = b_task.state == "run";
        if a_running != b_running {
            return if a_running { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
        }
        let a_time = if a_running {
            timestamp_ms(&a_task.createdAt)
        } else {
            let completed = timestamp_ms(&a_task.completedAt);
            if completed != 0.0 {
                completed
            } else {
                timestamp_ms(&a_task.createdAt)
            }
        };
        let b_time = if b_running {
            timestamp_ms(&b_task.createdAt)
        } else {
            let completed = timestamp_ms(&b_task.completedAt);
            if completed != 0.0 {
                completed
            } else {
                timestamp_ms(&b_task.createdAt)
            }
        };
        b_time
            .partial_cmp(&a_time)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a_index.cmp(b_index))
    });
    indexed.into_iter().map(|(_, task)| task.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, state: &str, created: &str, completed: &str) -> TaskItem {
        TaskItem {
            id: id.into(),
            state: state.into(),
            createdAt: created.into(),
            completedAt: completed.into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn puts_running_tasks_first_then_newest_completed() {
        let tasks = vec![
            task("old-done", "done", "2026-01-01T00:00:00Z", "2026-01-01T01:00:00Z"),
            task("new-done", "done", "2026-01-01T00:00:00Z", "2026-01-02T00:00:00Z"),
            task("run-old", "run", "2026-01-01T00:00:00Z", ""),
            task("run-new", "run", "2026-01-01T02:00:00Z", ""),
            task("no-complete", "fail", "2026-01-03T00:00:00Z", ""),
            task("tie-a", "done", "2026-01-01T00:00:00Z", "2026-01-02T00:00:00Z"),
        ];
        let sorted_tasks = sort_bash_tasks(&tasks);
        let sorted: Vec<&str> = sorted_tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            sorted,
            vec!["run-new", "run-old", "no-complete", "new-done", "tie-a", "old-done"]
        );
    }

    #[core::prelude::v1::test]
    fn treats_unparseable_timestamps_as_zero() {
        let tasks = vec![
            task("unknown", "done", "", ""),
            task("stamp", "done", "", "2026-01-01T00:00:00Z"),
            task("bad", "done", "not-a-date", "not-a-date"),
        ];
        let sorted_tasks = sort_bash_tasks(&tasks);
        let sorted: Vec<&str> = sorted_tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(sorted, vec!["stamp", "unknown", "bad"]);
    }
}
