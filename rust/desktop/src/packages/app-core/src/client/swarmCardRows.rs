//! Port of packages/app-core/src/client/swarmCardRows.ts.

use super::swarm_groups::{AppSubagentPhase, SwarmMember};
use crate::packages::app_core::src::lib::parse_swarm_result::{SwarmResult, SwarmResultSubagent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmCardRow {
    pub id: String,
    pub agent_id: Option<String>,
    pub task_id: Option<String>,
    pub name: String,
    pub activity: String,
    pub detail: String,
    pub phase: AppSubagentPhase,
    pub suspended_reason: Option<String>,
}

fn truthy(value: Option<&String>) -> Option<&str> {
    value.filter(|text| !text.is_empty()).map(String::as_str)
}

fn last_non_empty_line(text: Option<&str>) -> String {
    let Some(text) = text else {
        return String::new();
    };
    if text.is_empty() {
        return String::new();
    }
    text.split('\n')
        .map(|line| line.trim_end())
        .filter(|line| !line.is_empty())
        .last()
        .unwrap_or("")
        .to_string()
}

pub fn swarm_member_activity(member: &SwarmMember) -> String {
    let output_joined = member.output_lines.as_ref().map(|lines| lines.join("\n"));
    if let Some(reason) = truthy(member.suspended_reason.as_ref()) {
        return reason.to_string();
    }
    let last_text = last_non_empty_line(member.text.as_deref());
    if let Some(text) = truthy(member.text.as_ref()) {
        let last = last_non_empty_line(Some(text));
        if !last.is_empty() {
            return last;
        }
    }
    let last_output = last_non_empty_line(output_joined.as_deref());
    if !last_output.is_empty() {
        return last_output;
    }
    let _ = last_text;
    String::new()
}

pub fn swarm_member_detail(member: &SwarmMember) -> String {
    let output_joined = member.output_lines.as_ref().map(|lines| lines.join("\n"));
    let raw = if truthy(member.text.as_ref()).is_some() {
        member.text.as_deref().unwrap_or("")
    } else if truthy(output_joined.as_ref()).is_some() {
        output_joined.as_deref().unwrap_or("")
    } else {
        ""
    };
    raw.trim().to_string()
}

fn strip_agent_type(name: &str, subagent_type: Option<&str>) -> String {
    let Some(subagent_type) = subagent_type else {
        return name.to_string();
    };
    let suffix = format!(" ({})", subagent_type);
    if name.ends_with(&suffix) {
        name[..name.len() - suffix.len()].to_string()
    } else {
        name.to_string()
    }
}

fn outcome_to_phase(outcome: &str) -> AppSubagentPhase {
    match outcome {
        "completed" => AppSubagentPhase::Completed,
        "failed" => AppSubagentPhase::Failed,
        "aborted" => AppSubagentPhase::Cancelled,
        "queued" => AppSubagentPhase::Queued,
        "suspended" => AppSubagentPhase::Suspended,
        _ => AppSubagentPhase::Working,
    }
}

fn result_row(sub: &SwarmResultSubagent, index: usize) -> SwarmCardRow {
    let id = sub
        .agent_id
        .clone()
        .or_else(|| sub.item.clone())
        .unwrap_or_else(|| format!("result-{}", index));
    let name = sub.item.clone().unwrap_or_else(|| format!("subagent {}", index + 1));
    let activity = sub.body.split('\n').next().unwrap_or("").to_string();
    SwarmCardRow {
        id,
        agent_id: sub.agent_id.clone(),
        task_id: None,
        name,
        activity,
        detail: sub.body.clone(),
        phase: outcome_to_phase(&sub.outcome),
        suspended_reason: None,
    }
}

fn member_covers_result(member: &SwarmMember, sub: &SwarmResultSubagent) -> bool {
    if let Some(agent_id) = sub.agent_id.as_deref() {
        if !agent_id.is_empty() && member.agent_id.as_deref() == Some(agent_id) {
            return true;
        }
    }
    if let Some(item) = sub.item.as_deref() {
        if !item.is_empty() && member.name.contains(item) {
            return true;
        }
    }
    false
}

pub fn build_swarm_card_rows(members: Vec<SwarmMember>, result: Option<&SwarmResult>) -> Vec<SwarmCardRow> {
    let shared_type: Option<String> = if !members.is_empty() {
        members[0].subagent_type.clone().filter(|first| {
            members
                .iter()
                .all(|member| member.subagent_type.as_deref() == Some(first.as_str()))
        })
    } else {
        None
    };
    let member_rows: Vec<SwarmCardRow> = members
        .iter()
        .map(|member| SwarmCardRow {
            id: member.id.clone(),
            agent_id: member.agent_id.clone(),
            task_id: Some(member.id.clone()),
            name: if shared_type.is_some() {
                strip_agent_type(&member.name, shared_type.as_deref())
            } else {
                member.name.clone()
            },
            activity: swarm_member_activity(member),
            detail: swarm_member_detail(member),
            phase: member.phase,
            suspended_reason: member.suspended_reason.clone(),
        })
        .collect();
    let Some(result) = result else {
        return member_rows;
    };
    let result_only: Vec<SwarmCardRow> = result
        .subagents
        .iter()
        .filter(|sub| {
            (sub.outcome == "aborted" || sub.state.as_deref() == Some("not_started"))
                && !members.iter().any(|member| member_covers_result(member, sub))
        })
        .enumerate()
        .map(|(index, sub)| result_row(sub, index))
        .collect();
    if member_rows.is_empty() {
        result
            .subagents
            .iter()
            .enumerate()
            .map(|(index, sub)| result_row(sub, index))
            .collect()
    } else {
        member_rows.into_iter().chain(result_only).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::parse_swarm_result::{
        SwarmResult, SwarmResultSubagent,
    };

    fn member(id: &str, name: &str) -> SwarmMember {
        SwarmMember {
            id: id.to_string(),
            agent_id: Some(format!("agent-{id}")),
            name: name.to_string(),
            text: Some("line1\n  line2  ".to_string()),
            output_lines: None,
            phase: AppSubagentPhase::Working,
            suspended_reason: None,
            subagent_type: Some("explore".to_string()),
            model: None,
            thinking_effort: None,
            swarm_index: 0,
        }
    }

    #[core::prelude::v1::test]
    fn derives_member_activity_and_detail() {
        let mut m = member("m1", "Worker (explore)");
        assert_eq!(swarm_member_activity(&m), "  line2");
        assert_eq!(swarm_member_detail(&m), "line1\n  line2");
        m.suspended_reason = Some("paused".to_string());
        assert_eq!(swarm_member_activity(&m), "paused");
        m.suspended_reason = None;
        m.text = None;
        m.output_lines = Some(vec!["a".to_string(), "b".to_string()]);
        assert_eq!(swarm_member_activity(&m), "b");
        assert_eq!(swarm_member_detail(&m), "a\nb");
    }

    #[core::prelude::v1::test]
    fn appends_only_uncovered_aborted_or_not_started_results() {
        let members = vec![member("m1", "Worker (explore)"), member("m2", "Other (explore)")];
        let result = SwarmResult {
            summary: String::new(),
            completed: 0,
            failed: 0,
            aborted: 1,
            total: 2,
            subagents: vec![
                SwarmResultSubagent {
                    outcome: "aborted".to_string(),
                    item: Some("Worker".to_string()),
                    agent_id: Some("agent-m1".to_string()),
                    mode: None,
                    state: None,
                    body: "covered".to_string(),
                },
                SwarmResultSubagent {
                    outcome: "aborted".to_string(),
                    item: None,
                    agent_id: Some("agent-x".to_string()),
                    mode: None,
                    state: None,
                    body: "first\nsecond".to_string(),
                },
                SwarmResultSubagent {
                    outcome: "completed".to_string(),
                    item: None,
                    agent_id: None,
                    mode: None,
                    state: None,
                    body: "done".to_string(),
                },
            ],
            resume_hint: None,
        };
        let rows = build_swarm_card_rows(members, Some(&result));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].name, "Worker");
        assert_eq!(rows[1].name, "Other");
        assert_eq!(rows[2].id, "agent-x");
        assert_eq!(rows[2].activity, "first");
        assert_eq!(rows[2].phase, AppSubagentPhase::Cancelled);

        let fallback = build_swarm_card_rows(Vec::new(), Some(&result));
        assert_eq!(fallback.len(), 3);
        assert_eq!(fallback[0].id, "agent-m1");
        assert_eq!(fallback[2].name, "subagent 3");
    }
}