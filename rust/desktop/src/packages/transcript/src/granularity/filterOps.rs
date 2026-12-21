//! Port of `packages/transcript/src/granularity/filterOps.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::transcript::src::granularity::grade::TranscriptGrade;
use serde_json::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/granularity/filterOps.ts";
pub const TS_LINES: usize = 39;

fn op_name(op: &Value) -> &str {
    op.get("op").and_then(Value::as_str).unwrap_or("")
}

fn admits(grade: TranscriptGrade, op: &Value) -> bool {
    match op_name(op) {
        "append" => grade.rank() >= TranscriptGrade::Delta.rank(),
        "step.upsert" | "frame.upsert" => grade.rank() >= TranscriptGrade::Block.rank(),
        _ => true,
    }
}

pub fn filter_ops_for_grade(grade: TranscriptGrade, ops: &[Value]) -> Vec<Value> {
    if grade.rank() == 0 {
        return Vec::new();
    }
    ops.iter().filter(|op| admits(grade, op)).cloned().collect()
}

pub fn is_append_only(ops: &[Value]) -> bool {
    !ops.is_empty() && ops.iter().all(|op| op_name(op) == "append")
}

pub fn redact_snapshot_for_grade(grade: TranscriptGrade, snapshot: &Value) -> Value {
    if grade.rank() >= TranscriptGrade::Block.rank() {
        return snapshot.clone();
    }
    let mut out = snapshot.clone();
    if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            if item.get("kind").and_then(Value::as_str) == Some("turn") {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("steps".to_string(), Value::Array(Vec::new()));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn filters_ops_and_redacts_snapshot() {
        let ops = vec![
            json!({"op": "append"}),
            json!({"op": "step.upsert"}),
            json!({"op": "meta"}),
        ];
        assert!(filter_ops_for_grade(TranscriptGrade::Off, &ops).is_empty());
        assert_eq!(filter_ops_for_grade(TranscriptGrade::Turn, &ops).len(), 1);
        assert_eq!(filter_ops_for_grade(TranscriptGrade::Block, &ops).len(), 2);
        assert_eq!(filter_ops_for_grade(TranscriptGrade::Delta, &ops).len(), 3);
        assert!(is_append_only(&ops[..1]));
        assert!(!is_append_only(&ops));
        assert!(!is_append_only(&[]));
        let snap = json!({"items": [{"kind": "turn", "steps": [1]}, {"kind": "message"}]});
        let redacted = redact_snapshot_for_grade(TranscriptGrade::Turn, &snap);
        assert_eq!(redacted["items"][0]["steps"], json!([]));
        assert_eq!(redact_snapshot_for_grade(TranscriptGrade::Block, &snap), snap);
    }
}