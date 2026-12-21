//! Port of `packages/app-client/src/stores/prompt.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct QueuedRow {
    pub id: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Clone)]
pub struct PendingCompact {
    pub instruction: String,
    pub enqueued_at: std::time::Instant,
    pub retries: u8,
    pub retry_at: Option<std::time::Instant>,
}

/// Client-side queue entry (TS prompt.ts enqueueForSession / types.ts
/// QueuedPrompt). Phase 1 holds normal prompts only; compact entries keep
/// the existing PendingCompact/CompactQueued pathway and are not stored here.
#[derive(Clone)]
pub struct LocalQueuedPrompt {
    pub id: String,
    pub text: String,
    pub attachments: Vec<UploadedFile>,
    pub skills: Vec<(String, String, String)>,
    pub pills: Vec<InlinePillEntry>,
    pub swarm: bool,
    pub tower: bool,
    pub enqueued_at: std::time::Instant,
    pub optimistic_line: Option<(usize, String)>,
    pub flush_failures: u8,
}

pub const MAX_LOCAL_QUEUE_FLUSH_FAILURES: u8 = 3;
