//! Port of packages/app-client/src/lib/dockPills.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

pub const DOCK_PILL_EXPAND_MARGIN_PX: f64 = 48.0;
pub const LIVE_PILL_PRIORITY: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockPillKey {
    Goal,
    Plan,
    Bash,
    Subagent,
    Todos,
}

#[derive(Clone, Debug)]
pub struct DockPillMeasure {
    pub key: DockPillKey,
    pub priority: f64,
    pub expanded_width: f64,
    pub collapsed_width: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockPillCollapsePlan {
    pub collapsed: Vec<DockPillKey>,
    pub collapsed_at: HashMap<DockPillKey, f64>,
}

pub struct DockTaskInfo<'a> {
    pub state: &'a str,
    pub completed_at: Option<&'a str>,
    pub created_at: Option<&'a str>,
}

pub fn dock_tasks_pill_priority(tasks: &[DockTaskInfo<'_>]) -> f64 {
    if tasks.iter().any(|t| t.state == "run") {
        return LIVE_PILL_PRIORITY;
    }
    let mut best = 0.0;
    for task in tasks {
        if let Some(ts) = task.completed_at.or(task.created_at).and_then(parse_iso_ms) {
            if ts > best {
                best = ts;
            }
        }
    }
    best
}

fn parse_iso_ms(value: &str) -> Option<f64> {
    if let Ok(number) = value.parse::<f64>() {
        return Some(number);
    }
    let date = &value.get(0..10)?;
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_since_epoch(year, month, day) as f64 * 86_400_000.0)
}

fn days_since_epoch(year: i32, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month as i32 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era as i64 * 146_097 + doe as i64 - 719_468
}

pub struct DockPillCollapseInput<'a> {
    pub pills: &'a [DockPillMeasure],
    pub available_width: f64,
    pub gap: f64,
    pub collapsed: &'a [DockPillKey],
    pub collapsed_at: &'a HashMap<DockPillKey, f64>,
    pub dock_width: f64,
    pub expand_margin: Option<f64>,
}

pub fn plan_dock_pill_collapse(input: DockPillCollapseInput<'_>) -> DockPillCollapsePlan {
    let margin = input.expand_margin.unwrap_or(DOCK_PILL_EXPAND_MARGIN_PX);
    let mut hold = std::collections::HashSet::new();
    for key in input.collapsed {
        let recorded = input.collapsed_at.get(key).copied().unwrap_or(0.0);
        if input.dock_width <= recorded + margin {
            hold.insert(*key);
        }
    }
    let mut collapsed: std::collections::HashSet<DockPillKey> =
        input.collapsed.iter().copied().filter(|k| hold.contains(k)).collect();
    let mut collapsed_at = input.collapsed_at.clone();

    let fits = |collapsed: &std::collections::HashSet<DockPillKey>| -> bool {
        if input.pills.is_empty() {
            return true;
        }
        let mut used = (input.pills.len() as f64 - 1.0) * input.gap;
        for p in input.pills {
            used += if collapsed.contains(&p.key) { p.collapsed_width } else { p.expanded_width };
        }
        used <= input.available_width
    };

    if !fits(&collapsed) {
        let mut by_importance: Vec<(usize, &DockPillMeasure)> = input.pills.iter().enumerate().map(|(i, p)| (i, p)).collect();
        by_importance.sort_by(|a, b| {
            a.1.priority
                .partial_cmp(&b.1.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.0.cmp(&a.0))
        });
        for (_, p) in by_importance {
            if collapsed.contains(&p.key) {
                continue;
            }
            collapsed.insert(p.key);
            collapsed_at.insert(p.key, input.dock_width);
            break;
        }
    }
    DockPillCollapsePlan {
        collapsed: input.pills.iter().filter(|p| collapsed.contains(&p.key)).map(|p| p.key).collect(),
        collapsed_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[core::prelude::v1::test]
    fn computes_task_priority_and_collapses_lowest_priority() {
        assert_eq!(
            dock_tasks_pill_priority(&[DockTaskInfo { state: "run", completed_at: None, created_at: None }]),
            LIVE_PILL_PRIORITY
        );
        let older = dock_tasks_pill_priority(&[DockTaskInfo {
            state: "done",
            completed_at: Some("2026-01-01T00:00:00Z"),
            created_at: None,
        }]);
        let newer = dock_tasks_pill_priority(&[DockTaskInfo {
            state: "done",
            completed_at: None,
            created_at: Some("2026-01-02T00:00:00Z"),
        }]);
        assert!(newer > older && older > 0.0);

        let pills = vec![
            DockPillMeasure { key: DockPillKey::Plan, priority: 2.0, expanded_width: 80.0, collapsed_width: 30.0 },
            DockPillMeasure { key: DockPillKey::Goal, priority: 1.0, expanded_width: 80.0, collapsed_width: 30.0 },
        ];
        let input = DockPillCollapseInput {
            pills: &pills,
            available_width: 120.0,
            gap: 10.0,
            collapsed: &[],
            collapsed_at: &HashMap::new(),
            dock_width: 150.0,
            expand_margin: None,
        };
        let plan = plan_dock_pill_collapse(input);
        assert_eq!(plan.collapsed, vec![DockPillKey::Goal]);
        assert_eq!(plan.collapsed_at.get(&DockPillKey::Goal), Some(&150.0));
    }
}