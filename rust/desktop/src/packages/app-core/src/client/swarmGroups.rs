//! Port of packages/app-core/src/client/swarmGroups.ts.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppSubagentPhase {
    Queued,
    Working,
    Suspended,
    Completed,
    Failed,
    Cancelled,
}

impl AppSubagentPhase {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "working" => Some(Self::Working),
            "suspended" => Some(Self::Suspended),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub const ALL: [AppSubagentPhase; 6] = [
        Self::Queued,
        Self::Working,
        Self::Suspended,
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
    ];
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppTask {
    pub id: String,
    pub agent_id: Option<String>,
    pub session_id: String,
    pub kind: String,
    pub description: String,
    pub status: String,
    pub command: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub output_lines: Option<Vec<String>>,
    pub text: Option<String>,
    pub subagent_phase: Option<String>,
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
    pub parent_tool_call_id: Option<String>,
    pub suspended_reason: Option<String>,
    pub swarm_index: Option<i64>,
    pub run_in_background: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmMember {
    pub id: String,
    pub agent_id: Option<String>,
    pub name: String,
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
    pub phase: AppSubagentPhase,
    pub output_lines: Option<Vec<String>>,
    pub text: Option<String>,
    pub suspended_reason: Option<String>,
    pub swarm_index: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwarmPhaseCounts {
    pub queued: usize,
    pub working: usize,
    pub suspended: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
}

impl SwarmPhaseCounts {
    pub fn increment(&mut self, phase: AppSubagentPhase) {
        match phase {
            AppSubagentPhase::Queued => self.queued += 1,
            AppSubagentPhase::Working => self.working += 1,
            AppSubagentPhase::Suspended => self.suspended += 1,
            AppSubagentPhase::Completed => self.completed += 1,
            AppSubagentPhase::Failed => self.failed += 1,
            AppSubagentPhase::Cancelled => self.cancelled += 1,
        }
    }

    pub fn get(&self, phase: AppSubagentPhase) -> usize {
        match phase {
            AppSubagentPhase::Queued => self.queued,
            AppSubagentPhase::Working => self.working,
            AppSubagentPhase::Suspended => self.suspended,
            AppSubagentPhase::Completed => self.completed,
            AppSubagentPhase::Failed => self.failed,
            AppSubagentPhase::Cancelled => self.cancelled,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmGroup {
    pub id: String,
    pub members: Vec<SwarmMember>,
    pub counts: SwarmPhaseCounts,
}

pub fn phase_for_task(task: &AppTask) -> AppSubagentPhase {
    match task.status.as_str() {
        "completed" => return AppSubagentPhase::Completed,
        "failed" => return AppSubagentPhase::Failed,
        "cancelled" => return AppSubagentPhase::Cancelled,
        _ => {}
    }
    if let Some(phase) = task.subagent_phase.as_deref().and_then(AppSubagentPhase::parse) {
        return phase;
    }
    AppSubagentPhase::Working
}

fn member_from_task(task: &AppTask, swarm_index: i64) -> SwarmMember {
    SwarmMember {
        id: task.id.clone(),
        agent_id: task.agent_id.clone(),
        name: task.description.clone(),
        subagent_type: task.subagent_type.clone(),
        model: task.model.clone(),
        thinking_effort: task.thinking_effort.clone(),
        phase: phase_for_task(task),
        output_lines: task.output_lines.clone(),
        text: task.text.clone(),
        suspended_reason: task.suspended_reason.clone(),
        swarm_index,
    }
}

fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn sort_members(members: &mut [SwarmMember]) {
    members.sort_by(|a, b| {
        a.swarm_index
            .cmp(&b.swarm_index)
            .then_with(|| locale_compare(&a.id, &b.id))
    });
}

pub fn build_swarm_groups(tasks: &[AppTask]) -> Vec<SwarmGroup> {
    let mut buckets: Vec<(String, Vec<SwarmMember>)> = Vec::new();
    for task in tasks {
        if task.kind != "subagent" {
            continue;
        }
        let Some(swarm_index) = task.swarm_index else {
            continue;
        };
        let key = task.parent_tool_call_id.clone().unwrap_or_else(|| "swarm".to_string());
        let member = member_from_task(task, swarm_index);
        if let Some((_, list)) = buckets.iter_mut().find(|(bucket_key, _)| *bucket_key == key) {
            list.push(member);
        } else {
            buckets.push((key, vec![member]));
        }
    }
    let mut groups: Vec<SwarmGroup> = buckets
        .into_iter()
        .map(|(id, mut members)| {
            sort_members(&mut members);
            let mut counts = SwarmPhaseCounts::default();
            for member in &members {
                counts.increment(member.phase);
            }
            SwarmGroup { id, members, counts }
        })
        .filter(|group| group.members.len() > 1)
        .collect();
    groups.sort_by(|a, b| {
        let ai = a.members.first().map(|m| m.swarm_index).unwrap_or(0);
        let bi = b.members.first().map(|m| m.swarm_index).unwrap_or(0);
        if ai != bi {
            return ai.cmp(&bi);
        }
        locale_compare(&a.id, &b.id)
    });
    groups
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwarmMemberTotals {
    pub done: usize,
    pub total: usize,
}

pub fn count_swarm_members(groups: &[SwarmGroup]) -> SwarmMemberTotals {
    let mut totals = SwarmMemberTotals::default();
    for group in groups {
        totals.total += group.members.len();
        for phase in [
            AppSubagentPhase::Completed,
            AppSubagentPhase::Failed,
            AppSubagentPhase::Cancelled,
        ] {
            totals.done += group.counts.get(phase);
        }
    }
    totals
}

pub fn swarm_members_by_tool_call(tasks: &[AppTask]) -> HashMap<String, Vec<SwarmMember>> {
    let mut buckets: HashMap<String, Vec<SwarmMember>> = HashMap::new();
    for task in tasks {
        if task.kind != "subagent" {
            continue;
        }
        let Some(parent) = task.parent_tool_call_id.clone() else {
            continue;
        };
        if parent.is_empty() {
            continue;
        }
        let swarm_index = task.swarm_index.unwrap_or(9_007_199_254_740_991);
        buckets
            .entry(parent)
            .or_default()
            .push(member_from_task(task, swarm_index));
    }
    for members in buckets.values_mut() {
        sort_members(members);
    }
    buckets
}

fn empty_counts() -> HashMap<AppSubagentPhase, usize> {
    let mut counts = HashMap::new();
    for phase in AppSubagentPhase::ALL {
        counts.insert(phase, 0);
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, kind: &str, parent: Option<&str>, swarm_index: Option<i64>) -> AppTask {
        AppTask {
            id: id.to_string(),
            agent_id: Some(format!("agent-{id}")),
            kind: kind.to_string(),
            description: format!("Task {id}"),
            status: "running".to_string(),
            parent_tool_call_id: parent.map(str::to_string),
            swarm_index,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn maps_task_status_and_subagent_phase() {
        let mut t = task("a", "subagent", None, None);
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Working);
        t.subagent_phase = Some("queued".to_string());
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Queued);
        t.status = "failed".to_string();
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Failed);
        t.status = "completed".to_string();
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Completed);
        t.status = "cancelled".to_string();
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Cancelled);
        t.status = "running".to_string();
        t.subagent_phase = Some("suspended".to_string());
        assert_eq!(phase_for_task(&t), AppSubagentPhase::Suspended);
    }

    #[core::prelude::v1::test]
    fn groups_only_multi_member_swarms_sorted_by_swarm_index() {
        let tasks = vec![
            task("b", "subagent", Some("call-1"), Some(2)),
            task("a", "subagent", Some("call-1"), Some(1)),
            task("solo", "subagent", Some("call-2"), Some(0)),
            task("bash", "bash", Some("call-1"), Some(3)),
        ];
        let mut completed = task("c", "subagent", Some("call-1"), Some(4));
        completed.status = "completed".to_string();
        let mut all = tasks;
        all.push(completed);
        let groups = build_swarm_groups(&all);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].id, "call-1");
        let ids: Vec<&str> = groups[0].members.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);
        assert_eq!(groups[0].counts.working, 2);
        assert_eq!(groups[0].counts.completed, 1);
        assert_eq!(count_swarm_members(&groups), SwarmMemberTotals { done: 1, total: 3 });
    }

    #[core::prelude::v1::test]
    fn maps_members_by_tool_call_with_default_index_and_sorting() {
        let mut first = task("z", "subagent", Some("call-1"), None);
        first.status = "completed".to_string();
        let second = task("a", "subagent", Some("call-1"), None);
        let mut orphan = task("o", "subagent", None, Some(1));
        orphan.kind = "subagent".to_string();
        let tasks = vec![first, second, orphan];
        let map = swarm_members_by_tool_call(&tasks);
        assert_eq!(map.len(), 1);
        let members = map.get("call-1").unwrap();
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].id, "a");
        assert_eq!(members[1].id, "z");
        assert_eq!(members[0].swarm_index, 9_007_199_254_740_991);
    }
}