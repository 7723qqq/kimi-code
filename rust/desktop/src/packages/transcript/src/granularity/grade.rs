//! Port of packages/transcript/src/granularity/grade.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/transcript/src/granularity/grade.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TranscriptGrade {
    #[default]
    Off,
    Turn,
    Block,
    Delta,
}

impl TranscriptGrade {
    pub fn rank(&self) -> u8 {
        match self {
            TranscriptGrade::Off => 0,
            TranscriptGrade::Turn => 1,
            TranscriptGrade::Block => 2,
            TranscriptGrade::Delta => 3,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "turn" => Some(Self::Turn),
            "block" => Some(Self::Block),
            "delta" => Some(Self::Delta),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Turn => "turn",
            Self::Block => "block",
            Self::Delta => "delta",
        }
    }
}

/// `Record<string, TranscriptGrade | undefined>`; entries with `None` are kept
/// to mirror an explicit `undefined` assignment.
pub type TranscriptGradeSpec = BTreeMap<String, Option<TranscriptGrade>>;

pub fn grade_for(spec: Option<&TranscriptGradeSpec>, agent_id: &str) -> TranscriptGrade {
    let Some(spec) = spec else {
        return TranscriptGrade::Off;
    };
    if let Some(Some(grade)) = spec.get(agent_id) {
        return *grade;
    }
    if let Some(Some(grade)) = spec.get("*") {
        return *grade;
    }
    TranscriptGrade::Off
}

pub fn needs_reset_on_transition(prev: TranscriptGrade, next: TranscriptGrade) -> bool {
    next.rank() > prev.rank()
}

pub fn detach_grades(
    spec: Option<&TranscriptGradeSpec>,
    agent_ids: &[String],
) -> Option<TranscriptGradeSpec> {
    let spec = spec?;
    let mut next = spec.clone();
    for agent_id in agent_ids {
        if agent_id == "*" {
            next.remove("*");
        } else {
            next.insert(agent_id.clone(), Some(TranscriptGrade::Off));
        }
    }
    let any_on = next
        .values()
        .any(|grade| matches!(grade, Some(g) if *g != TranscriptGrade::Off));
    if any_on {
        Some(next)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{detach_grades, grade_for, needs_reset_on_transition, TranscriptGrade, TranscriptGradeSpec};

    #[core::prelude::v1::test]
    fn grade_lookup_prefers_agent_then_star() {
        let mut spec = TranscriptGradeSpec::new();
        spec.insert("*".into(), Some(TranscriptGrade::Block));
        spec.insert("agent-a".into(), Some(TranscriptGrade::Delta));
        assert_eq!(grade_for(Some(&spec), "agent-a"), TranscriptGrade::Delta);
        assert_eq!(grade_for(Some(&spec), "agent-b"), TranscriptGrade::Block);
        assert_eq!(grade_for(None, "agent-a"), TranscriptGrade::Off);
    }

    #[core::prelude::v1::test]
    fn transitions_and_detach() {
        assert!(needs_reset_on_transition(TranscriptGrade::Turn, TranscriptGrade::Block));
        assert!(!needs_reset_on_transition(TranscriptGrade::Delta, TranscriptGrade::Block));
        let mut spec = TranscriptGradeSpec::new();
        spec.insert("*".into(), Some(TranscriptGrade::Delta));
        assert!(detach_grades(Some(&spec), &["*".to_string()]).is_none());
        let mut only = TranscriptGradeSpec::new();
        only.insert("a".into(), Some(TranscriptGrade::Block));
        assert!(detach_grades(Some(&only), &["a".to_string()]).is_none());
        assert!(detach_grades(None, &[]).is_none());
    }
}