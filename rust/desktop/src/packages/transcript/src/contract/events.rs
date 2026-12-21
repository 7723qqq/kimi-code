//! Port of `packages/transcript/src/contract/events.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/contract/events.ts";
pub const TS_LINES: usize = 37;
pub const TRANSCRIPT_EVENT_TYPES: &[&str] = &["transcript.reset", "transcript.ops"];

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptResetEvent {
    pub agent_id: String,
    pub snapshot: Value,
    pub has_more_older: bool,
    pub seq: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptOpsEvent {
    pub agent_id: String,
    pub ops: Vec<Value>,
    pub seq: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptEvent {
    Reset(TranscriptResetEvent),
    Ops(TranscriptOpsEvent),
}

pub fn parse_transcript_reset_event(value: &Value) -> Option<TranscriptResetEvent> {
    let obj = value.as_object()?;
    if obj.get("type").and_then(Value::as_str) != Some("transcript.reset") {
        return None;
    }
    let agent_id = obj.get("agent_id").and_then(Value::as_str)?.to_string();
    let snapshot = obj.get("snapshot")?.clone();
    if !snapshot.is_object() {
        return None;
    }
    let has_more_older = obj.get("has_more_older").and_then(Value::as_bool)?;
    let seq = match obj.get("seq") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_i64()?),
    };
    Some(TranscriptResetEvent { agent_id, snapshot, has_more_older, seq })
}

pub fn parse_transcript_ops_event(value: &Value) -> Option<TranscriptOpsEvent> {
    let obj = value.as_object()?;
    if obj.get("type").and_then(Value::as_str) != Some("transcript.ops") {
        return None;
    }
    let agent_id = obj.get("agent_id").and_then(Value::as_str)?.to_string();
    let ops = obj.get("ops")?.as_array()?.clone();
    let seq = match obj.get("seq") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_i64()?),
    };
    Some(TranscriptOpsEvent { agent_id, ops, seq })
}

pub fn parse_transcript_event(value: &Value) -> Option<TranscriptEvent> {
    match value.get("type").and_then(Value::as_str) {
        Some("transcript.reset") => parse_transcript_reset_event(value).map(TranscriptEvent::Reset),
        Some("transcript.ops") => parse_transcript_ops_event(value).map(TranscriptEvent::Ops),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_discriminated_events() {
        assert_eq!(TRANSCRIPT_EVENT_TYPES, &["transcript.reset", "transcript.ops"]);
        let reset = parse_transcript_event(&json!({
            "type": "transcript.reset", "agent_id": "a1", "snapshot": {}, "has_more_older": false, "seq": 3
        }))
        .unwrap();
        match reset {
            TranscriptEvent::Reset(e) => {
                assert_eq!(e.agent_id, "a1");
                assert_eq!(e.seq, Some(3));
            }
            _ => panic!("wrong variant"),
        }
        let ops = parse_transcript_event(&json!({
            "type": "transcript.ops", "agent_id": "a1", "ops": [{"op": "x"}]
        }))
        .unwrap();
        match ops {
            TranscriptEvent::Ops(e) => assert_eq!(e.ops.len(), 1),
            _ => panic!("wrong variant"),
        }
        assert!(parse_transcript_event(&json!({"type": "other"})).is_none());
        assert!(parse_transcript_event(&json!({"type": "transcript.reset", "agent_id": "a"})).is_none());
    }
}