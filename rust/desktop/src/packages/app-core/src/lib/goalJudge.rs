//! Port of the former `packages/app-core/src/lib/goalJudge.ts` (no longer present in the TS tree).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn norm_goal_judge(judge: &Value) -> Option<Value> {
    if !judge.is_object() {
        return None;
    }
    let phase = judge.get("phase").and_then(Value::as_str).unwrap_or("");
    let mode = judge.get("mode").and_then(Value::as_str).unwrap_or("");
    if (phase != "started" && phase != "completed")
        || (mode != "checkin" && mode != "completion")
    {
        return None;
    }
    let mut out = json!({ "phase": phase, "mode": mode });
    if let Some(path) = judge.get("path").and_then(Value::as_str) {
        if path == "subagent" || path == "transcript" {
            out["path"] = Value::String(path.to_string());
        }
    }
    if let Some(ok) = judge.get("ok").and_then(Value::as_bool) {
        out["ok"] = Value::Bool(ok);
    }
    if let Some(impossible) = judge.get("impossible").and_then(Value::as_bool) {
        out["impossible"] = Value::Bool(impossible);
    }
    if let Some(reason) = judge.get("reason").and_then(Value::as_str) {
        out["reason"] = Value::String(reason.to_string());
    }
    let agent_id = judge
        .get("agent_id")
        .and_then(Value::as_str)
        .or_else(|| judge.get("agentId").and_then(Value::as_str));
    if let Some(agent_id) = agent_id {
        out["agent_id"] = Value::String(agent_id.to_string());
    }
    Some(out)
}
