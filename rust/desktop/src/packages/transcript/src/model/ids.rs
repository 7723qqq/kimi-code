//! Port of packages/transcript/src/model/ids.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/transcript/src/model/ids.ts";

pub type TurnId = String;
pub type StepId = String;
pub type FrameId = String;
pub type MarkerId = String;
pub type TaskRefId = String;
pub type TaskId = String;
pub type AgentId = String;
pub type InteractionId = String;
pub type AttachmentId = String;
pub type PromptId = String;
pub type ItemId = String;

pub fn turn_id(ordinal: f64) -> TurnId {
    format!("t{ordinal}")
}

pub fn step_id(turn: &str, ordinal: f64) -> StepId {
    format!("{turn}.{ordinal}")
}

pub fn frame_id(step: &str, ordinal: f64) -> FrameId {
    format!("{step}.f{ordinal}")
}

pub fn turn_ordinal(id: &str) -> f64 {
    let rest = id.get(1..).unwrap_or("");
    match rest.parse::<f64>() {
        Ok(n) if n.is_finite() => n,
        _ => 0.0,
    }
}

pub fn compare_turn_ids(a: &str, b: &str) -> i32 {
    let diff = turn_ordinal(a) - turn_ordinal(b);
    if diff < 0.0 {
        -1
    } else if diff > 0.0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, TurnId, StepId, FrameId, MarkerId, TaskRefId, TaskId, AgentId, InteractionId, AttachmentId, PromptId, ItemId, turn_id, step_id, frame_id, turn_ordinal, compare_turn_ids};

    #[core::prelude::v1::test]
    fn id_helpers_match_ts() {
        assert_eq!(turn_id(3.0), "t3");
        assert_eq!(step_id("t3", 2.0), "t3.2");
        assert_eq!(frame_id("t3.2", 1.0), "t3.2.f1");
        assert_eq!(turn_ordinal("t42"), 42.0);
        assert_eq!(turn_ordinal("x"), 0.0);
        assert_eq!(compare_turn_ids("t2", "t10"), -1);
        assert_eq!(compare_turn_ids("t2", "t2"), 0);
    }
}