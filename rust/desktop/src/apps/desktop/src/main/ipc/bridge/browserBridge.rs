//! Ported from apps/desktop/src/main/ipc/bridge/browserBridge.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub struct BridgeReq {
    pub input: Value,
    pub session_id: Option<String>,
    pub reply: Sender<Value>,
}

pub struct BridgePendingOp {
    pub seq: u64,
    pub reply: Sender<Value>,
    pub input: Value,
    pub tab_id: String,
    pub kind: String,
    pub deadline: std::time::Instant,
    pub started: std::time::Instant,
    pub eval_outstanding: Option<u64>,
    pub last_poll: std::time::Instant,
    pub script: String,
    pub not_before: std::time::Instant,
    pub session_id: Option<String>,
    pub extra: Value,
    pub stable_since_ms: Option<i64>,
    pub last_evidence: Value,
}
