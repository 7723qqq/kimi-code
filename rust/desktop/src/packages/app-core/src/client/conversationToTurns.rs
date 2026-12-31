//! Port of `packages/app-core/src/client/conversationToTurns.ts`.
//!
//! Projects daemon conversation turns into chat turns: segment caching,
//! pending prompts, turn errors/retries, plans, attachments, tool calls,
//! notifications, debug context cues, live thinking anchors and block merging.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::packages::app_core::src::client::mcp_auth_card::{
    mcp_auth_card_of, McpAuthCard, McpAuthPhase,
};
use crate::packages::app_core::src::client::toolCalls::{
    agent_id_from_output, normalize_tool_media, normalize_tool_output, parse_plan_saved_path,
    tool_result_text, with_read_media_details,
};
use crate::packages::app_core::src::client::types::ToolMedia;
use crate::packages::app_core::src::lib::media_mime::is_model_supported_image_mime;
use crate::packages::app_core::src::lib::normalize_tool_name::normalize_tool_name;
use crate::packages::app_core::src::lib::notify_user::is_notify_user_tool;

pub const TS_SOURCE: &str = "packages/app-core/src/client/conversationToTurns.ts";
pub const TS_LINES: usize = 771;

pub const TS_FUNCTIONS: &[&str] = &[
    "createConversationProjector",
    "conversationToTurns",
    "pendingPromptTurn",
    "conversationTurnError",
    "conversationTurnRetry",
    "sessionPlansOf",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConversationProjectionOptions", "interface"),
    ("ConversationProjector", "interface"),
    ("createConversationProjector", "function"),
    ("conversationToTurns", "function"),
    ("pendingPromptTurn", "function"),
    ("conversationTurnError", "function"),
    ("conversationTurnRetry", "function"),
    ("sessionPlansOf", "function"),
];

pub type FileUrlCallback = Arc<dyn Fn(&str) -> String + Send + Sync>;
pub type SessionMediaUrlCallback = Arc<dyn Fn(&str, &str) -> String + Send + Sync>;

#[derive(Clone, Default)]
pub struct ProjectionOptions {
    pub sessionId: String,
    pub getFileUrl: Option<FileUrlCallback>,
    pub getSessionMediaUrl: Option<SessionMediaUrlCallback>,
    pub swarmMode: Option<bool>,
    pub debugContext: Option<bool>,
}

impl fmt::Debug for ProjectionOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectionOptions")
            .field("sessionId", &self.sessionId)
            .field("getFileUrl", &self.getFileUrl.is_some())
            .field("getSessionMediaUrl", &self.getSessionMediaUrl.is_some())
            .field("swarmMode", &self.swarmMode)
            .field("debugContext", &self.debugContext)
            .finish()
    }
}

fn same_callback<F: ?Sized>(a: &Option<Arc<F>>, b: &Option<Arc<F>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl PartialEq for ProjectionOptions {
    fn eq(&self, other: &Self) -> bool {
        self.sessionId == other.sessionId
            && same_callback(&self.getFileUrl, &other.getFileUrl)
            && same_callback(&self.getSessionMediaUrl, &other.getSessionMediaUrl)
            && self.swarmMode == other.swarmMode
            && self.debugContext == other.debugContext
    }
}

impl ProjectionOptions {
    pub fn new(session_id: impl Into<String>) -> Self {
        Self {
            sessionId: session_id.into(),
            ..Self::default()
        }
    }

    pub fn with_file_url<F>(mut self, getter: F) -> Self
    where
        F: Fn(&str) -> String + Send + Sync + 'static,
    {
        self.getFileUrl = Some(Arc::new(getter));
        self
    }

    pub fn with_session_media_url<F>(mut self, getter: F) -> Self
    where
        F: Fn(&str, &str) -> String + Send + Sync + 'static,
    {
        self.getSessionMediaUrl = Some(Arc::new(getter));
        self
    }

    pub fn file_url(&self, file_id: &str) -> String {
        self.getFileUrl
            .as_ref()
            .map(|getter| getter(file_id))
            .unwrap_or_default()
    }

    pub fn session_media_url(&self, session_id: &str, file_id: &str) -> String {
        self.getSessionMediaUrl
            .as_ref()
            .map(|getter| getter(session_id, file_id))
            .unwrap_or_default()
    }

    fn session_media_url_opt(&self, session_id: &str, file_id: &str) -> Option<String> {
        self.getSessionMediaUrl
            .as_ref()
            .map(|getter| getter(session_id, file_id))
    }
}

/// `sameOptions`: identity of the five option fields.
pub fn same_options(a: &ProjectionOptions, b: &ProjectionOptions) -> bool {
    a == b
}

fn obj(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn defined<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|item| !item.is_null())
}

fn items_of(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn no_null(mut object: Map<String, Value>) -> Value {
    object.retain(|_, value| !value.is_null());
    Value::Object(object)
}

fn json_number(value: f64) -> Value {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= i64::MIN as f64
        && value <= i64::MAX as f64
    {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn has_defined_key(value: &Value, key: &str) -> bool {
    defined(value, key).is_some()
}

fn opening_item(turn: &Value) -> Option<Value> {
    items_of(turn, "items")
        .into_iter()
        .find(|item| str_of(item, "type") != Some("model_context"))
}

fn starts_with_opener(turn: &Value) -> bool {
    opening_item(turn).is_some_and(|first| {
        str_of(&first, "type") == Some("user_message")
            && str_of(&first, "placement") == Some("opener")
    })
}

/// `splitSegments`: a user opener starts a new segment, everything else
/// appends to the current one.
pub fn split_segments(turns: &[Value]) -> Vec<Vec<Value>> {
    let mut segments: Vec<Vec<Value>> = Vec::new();
    for turn in turns {
        match segments.last_mut() {
            Some(current) if !starts_with_opener(turn) => current.push(turn.clone()),
            _ => segments.push(vec![turn.clone()]),
        }
    }
    segments
}

/// `streaming`: running items carry `streaming: true`.
pub fn streaming(status: &str) -> Value {
    if status == "running" {
        json!({ "streaming": true })
    } else {
        json!({})
    }
}

/// `debugOf`: wrap a single debug entry in `{ debug: [entry] }`.
pub fn debug_of(debug: Option<Value>) -> Value {
    match debug.filter(|value| !value.is_null()) {
        Some(debug) => json!({ "debug": [debug] }),
        None => json!({}),
    }
}

fn debug_list(block: &Value) -> Vec<Value> {
    block
        .get("debug")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `mergedDebug`: concatenate both blocks' debug lists.
pub fn merged_debug(a: &Value, b: &Value) -> Value {
    let mut merged = debug_list(a);
    merged.extend(debug_list(b));
    if merged.is_empty() {
        json!({})
    } else {
        json!({ "debug": merged })
    }
}

fn block_kind(block: &Value) -> &str {
    block.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn block_flag(block: &Value, key: &str) -> bool {
    block.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn block_text(block: &Value, key: &str) -> String {
    block.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// `mergeBlocks`: adjacent same-kind text/thinking blocks merge when their
/// streaming state (and, for text, the final flag) match.
pub fn merge_blocks(blocks: &[Value]) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    for block in blocks {
        let (kind, last_kind) = (
            block_kind(block),
            merged.last().map(block_kind).unwrap_or(""),
        );
        if kind == "text"
            && last_kind == "text"
            && block_flag(block, "streaming") == block_flag(merged.last().unwrap(), "streaming")
            && block_flag(block, "final") == block_flag(merged.last().unwrap(), "final")
        {
            let last = merged.pop().unwrap();
            let mut next = last.clone();
            next["text"] = json!(format!(
                "{}\n{}",
                block_text(&last, "text"),
                block_text(block, "text")
            ));
            if let Value::Object(merged_debug_fields) = merged_debug(&last, block) {
                if let (Some(debug), Some(object)) =
                    (merged_debug_fields.get("debug"), next.as_object_mut())
                {
                    object.insert("debug".to_string(), debug.clone());
                }
            }
            merged.push(next);
        } else if kind == "thinking"
            && last_kind == "thinking"
            && block_flag(block, "streaming") == block_flag(merged.last().unwrap(), "streaming")
        {
            let last = merged.pop().unwrap();
            let mut next = merge_thinking(&last, block);
            if let Value::Object(merged_debug_fields) = merged_debug(&last, block) {
                if let Some(object) = next.as_object_mut() {
                    if let Some(debug) = merged_debug_fields.get("debug") {
                        object.insert("debug".to_string(), debug.clone());
                    }
                }
            }
            merged.push(next);
        } else {
            merged.push(block.clone());
        }
    }
    merged
}

/// `mergeThinking`: joined text, earliest start, and a duration only when no
/// side is still open.
pub fn merge_thinking(a: &Value, b: &Value) -> Value {
    let started = |block: &Value| {
        block
            .get("startedAt")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let starts: Vec<String> = [started(a), started(b)].into_iter().flatten().collect();
    let start = starts.iter().min().cloned();
    let open = [a, b]
        .iter()
        .any(|part| part.get("startedAt").is_some() && part.get("durationMs").is_none());
    let ends: Vec<f64> = [a, b]
        .iter()
        .filter_map(|part| {
            let at = part.get("startedAt").and_then(Value::as_str)?;
            let duration = part.get("durationMs").and_then(Value::as_f64)?;
            Some(parse_date_ms(at) + duration)
        })
        .collect();
    let mut next = a.clone();
    next["thinking"] = json!(format!(
        "{}\n{}",
        block_text(a, "thinking"),
        block_text(b, "thinking")
    ));
    if let Some(start) = &start {
        next["startedAt"] = json!(start);
    } else if let Some(object) = next.as_object_mut() {
        object.remove("startedAt");
    }
    if !open && start.is_some() && !ends.is_empty() {
        let max_end = ends.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        next["durationMs"] =
            json_number(max_end - parse_date_ms(start.as_ref().unwrap()));
    } else if let Some(object) = next.as_object_mut() {
        object.remove("durationMs");
    }
    next
}

fn parse_date_ms(value: &str) -> f64 {
    // Milliseconds since the epoch for an ISO-8601 UTC timestamp, matching
    // `Date.parse` for the shapes the daemon emits.
    let bytes = value.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return 0.0;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        value[0..4].parse::<i64>(),
        value[5..7].parse::<i64>(),
        value[8..10].parse::<i64>(),
    ) else {
        return 0.0;
    };
    let (Ok(hour), Ok(minute), Ok(second)) = (
        value[11..13].parse::<i64>(),
        value[14..16].parse::<i64>(),
        value[17..19].parse::<i64>(),
    ) else {
        return 0.0;
    };
    let mut millis = 0i64;
    if bytes.get(19) == Some(&b'.') {
        let digits: String = value[20..]
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        millis = format!("{digits:0<3}")[..3].parse().unwrap_or(0);
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (((days * 24 + hour) * 60 + minute) * 60 + second) as f64 * 1000.0 + millis as f64
}

fn format_iso_ms(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let hour = second_of_day / 3600;
    let minute = (second_of_day % 3600) / 60;
    let second = second_of_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    )
}

fn now_iso_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug)]
struct LiveThinkingAnchor {
    daemon_started_at: Option<String>,
    local_started_at: String,
}

#[derive(Clone)]
struct Segment {
    turns: Vec<Value>,
    start_no: f64,
    options: ProjectionOptions,
    out: Vec<Value>,
}

pub struct ConversationProjector {
    previous: HashMap<String, Segment>,
    previous_out: Vec<Value>,
    live_thinking_starts: HashMap<String, HashMap<String, LiveThinkingAnchor>>,
}

impl Default for ConversationProjector {
    fn default() -> Self {
        Self::new()
    }
}

impl ConversationProjector {
    pub fn new() -> Self {
        Self {
            previous: HashMap::new(),
            previous_out: Vec::new(),
            live_thinking_starts: HashMap::new(),
        }
    }

    pub fn forget(&mut self, session_id: &str) {
        self.live_thinking_starts.remove(session_id);
    }

    pub fn project(&mut self, turns: &[Value], options: &ProjectionOptions) -> Vec<Value> {
        self.project_at_ms(turns, options, now_iso_ms())
    }

    pub fn project_at_ms(
        &mut self,
        turns: &[Value],
        options: &ProjectionOptions,
        now_ms: i64,
    ) -> Vec<Value> {
        let previous_starts = self
            .live_thinking_starts
            .get(&options.sessionId)
            .cloned();
        let mut live_anchors: HashMap<String, LiveThinkingAnchor> = HashMap::new();
        let mut live_starts: HashMap<String, String> = HashMap::new();
        for turn in turns {
            for item in items_of(turn, "items") {
                if str_of(&item, "type") == Some("reasoning")
                    && str_of(&item, "status") == Some("running")
                    && !str_of(&item, "text").unwrap_or("").is_empty()
                {
                    let item_id = str_of(&item, "item_id").unwrap_or("").to_string();
                    let started_at = str_of(&item, "started_at").map(str::to_string);
                    let prior = previous_starts.as_ref().and_then(|starts| starts.get(&item_id));
                    let anchor = match prior {
                        Some(prior) if prior.daemon_started_at == started_at => prior.clone(),
                        _ => LiveThinkingAnchor {
                            daemon_started_at: started_at,
                            local_started_at: format_iso_ms(now_ms),
                        },
                    };
                    live_starts.insert(item_id.clone(), anchor.local_started_at.clone());
                    live_anchors.insert(item_id, anchor);
                }
            }
        }
        if live_anchors.is_empty() {
            self.live_thinking_starts.remove(&options.sessionId);
        } else {
            self.live_thinking_starts
                .insert(options.sessionId.clone(), live_anchors);
        }

        let mut next: HashMap<String, Segment> = HashMap::new();
        let mut out: Vec<Value> = Vec::new();
        let mut numbered = 0.0_f64;
        let mut reused = true;
        for segment_turns in split_segments(turns) {
            let start_no = numbered + 1.0;
            let key = segment_turns
                .first()
                .and_then(|turn| str_of(turn, "turn_id"))
                .unwrap_or("")
                .to_string();
            let cached = self.previous.get(&key).filter(|cached| {
                cached.start_no == start_no
                    && same_options(&cached.options, options)
                    && cached.turns.len() == segment_turns.len()
                    && cached
                        .turns
                        .iter()
                        .zip(segment_turns.iter())
                        .all(|(left, right)| left == right)
            });
            let segment = if let Some(cached) = cached {
                cached.clone()
            } else {
                Segment {
                    turns: segment_turns.clone(),
                    start_no,
                    options: options.clone(),
                    out: project_turns(&segment_turns, start_no, options, &live_starts),
                }
            };
            if !self.previous.get(&key).is_some_and(|old| {
                old.start_no == segment.start_no
                    && same_options(&old.options, options)
                    && old.turns.len() == segment.turns.len()
                    && old
                        .turns
                        .iter()
                        .zip(segment.turns.iter())
                        .all(|(left, right)| left == right)
            }) {
                reused = false;
            }
            next.insert(key, segment.clone());
            for chat in &segment.out {
                out.push(chat.clone());
                if str_of(chat, "role") != Some("compaction") {
                    numbered += 1.0;
                }
            }
        }
        if reused && next.len() == self.previous.len() {
            return self.previous_out.clone();
        }
        self.previous = next;
        self.previous_out = out.clone();
        out
    }
}

pub fn create_conversation_projector() -> ConversationProjector {
    ConversationProjector::new()
}

pub fn createConversationProjector() -> ConversationProjector {
    create_conversation_projector()
}

pub fn conversation_to_turns(turns: &[Value], options: &ProjectionOptions) -> Vec<Value> {
    create_conversation_projector().project(turns, options)
}

pub fn conversationToTurns(turns: &[Value], options: &ProjectionOptions) -> Vec<Value> {
    conversation_to_turns(turns, options)
}

pub fn conversation_turn_error(turn: Option<&Value>) -> Option<Value> {
    let turn = turn?;
    if str_of(turn, "status") != Some("ended") {
        return None;
    }
    if str_of(turn, "outcome") != Some("failed") {
        return None;
    }
    let error = defined(turn, "error")?;
    let mut result = Map::new();
    for (key, out_key) in [
        ("code", "code"),
        ("message", "message"),
        ("name", "name"),
        ("retryable", "retryable"),
        ("status_code", "statusCode"),
        ("request_id", "requestId"),
        ("provider_error_code", "providerErrorCode"),
    ] {
        if let Some(value) = defined(error, key) {
            result.insert(out_key.to_string(), value.clone());
        }
    }
    if let Some(value) = defined(turn, "end_reason") {
        result.insert("endReason".to_string(), value.clone());
    }
    Some(Value::Object(result))
}

pub fn conversationTurnError(turn: Option<&Value>) -> Option<Value> {
    conversation_turn_error(turn)
}

pub fn conversation_turn_retry(turn: Option<&Value>) -> Option<Value> {
    let turn = turn?;
    if str_of(turn, "status") != Some("running") {
        return None;
    }
    let retry = defined(turn, "retry")?;
    let mut result = Map::new();
    for (key, out_key) in [
        ("attempt", "failedAttempt"),
        ("next_attempt", "nextAttempt"),
        ("max_attempts", "maxAttempts"),
        ("delay_ms", "delayMs"),
    ] {
        if let Some(value) = defined(retry, key) {
            result.insert(out_key.to_string(), value.clone());
        }
    }
    if let Some(error) = defined(retry, "error") {
        for (key, out_key) in [
            ("name", "errorName"),
            ("message", "errorMessage"),
            ("status_code", "statusCode"),
        ] {
            if let Some(value) = defined(error, key) {
                result.insert(out_key.to_string(), value.clone());
            }
        }
    }
    Some(Value::Object(result))
}

pub fn conversationTurnRetry(turn: Option<&Value>) -> Option<Value> {
    conversation_turn_retry(turn)
}

pub fn session_plans_of(turns: &[Value]) -> Map<String, Value> {
    let mut plans = Map::new();
    for turn in turns {
        for item in items_of(turn, "items") {
            if str_of(&item, "type") != Some("tool_call") {
                continue;
            }
            if let Some(plan) = plan_of(&item) {
                let id = str_of(&item, "item_id").unwrap_or("").to_string();
                plans.insert(id, plan);
            }
        }
    }
    plans
}

pub fn sessionPlansOf(turns: &[Value]) -> Map<String, Value> {
    session_plans_of(turns)
}

fn undoable_opener(turn: &Value) -> Option<Value> {
    if str_of(turn, "kind") != Some("agent") {
        return None;
    }
    for item in items_of(turn, "items") {
        if str_of(&item, "type") == Some("user_message")
            && str_of(&item, "placement") == Some("opener")
        {
            let origin_kind = item
                .get("origin")
                .and_then(Value::as_object)
                .and_then(|origin| origin.get("kind"))
                .and_then(Value::as_str);
            return match origin_kind {
                Some("user") | Some("skill") | Some("plugin_command") => Some(item),
                _ => None,
            };
        }
    }
    None
}

fn turn_result_str(turn: &Value) -> &'static str {
    if str_of(turn, "status") == Some("running") {
        return "running";
    }
    match str_of(turn, "outcome") {
        Some("failed") => "failed",
        Some("interrupted") => "cancelled",
        _ => "completed",
    }
}

#[derive(Clone)]
struct AssistantGroup {
    uid: u64,
    chat: Value,
    prompt_id: Option<String>,
    turns: Vec<Value>,
    text_parts: Vec<String>,
    thinking_parts: Vec<String>,
    tools: Vec<Value>,
    blocks: Vec<Value>,
    candidate: Option<usize>,
}

#[derive(Clone)]
struct LastStep {
    uid: u64,
    step_index: Option<f64>,
    block_index: usize,
}

struct ProjectState<'a> {
    out: Vec<Value>,
    no: f64,
    group: Option<AssistantGroup>,
    next_id: u64,
    closed_out: HashMap<u64, usize>,
    options: &'a ProjectionOptions,
    live_starts: &'a HashMap<String, String>,
}

impl<'a> ProjectState<'a> {
    fn close(&mut self, keep_empty: bool) {
        let Some(mut group) = self.group.take() else {
            return;
        };
        if !keep_empty && group.blocks.is_empty() {
            return;
        }
        let numbered: Vec<Value> = group
            .turns
            .iter()
            .filter(|turn| has_defined_key(turn, "turn_number"))
            .cloned()
            .collect();
        let first_number = numbered
            .first()
            .and_then(|turn| defined(turn, "turn_number"))
            .cloned();
        let last_turn = numbered.last().cloned();
        let last_number = last_turn
            .as_ref()
            .and_then(|turn| defined(turn, "turn_number"))
            .cloned();
        let last_state = last_turn.as_ref().map(turn_result_str);
        let last_continuation = last_turn
            .as_ref()
            .and_then(|turn| defined(turn, "continuation"))
            .cloned();
        let text = group.text_parts.join("\n");
        let thinking = group.thinking_parts.join("\n");
        let blocks = merge_blocks(&group.blocks);
        let chat = group
            .chat
            .as_object_mut()
            .expect("assistant chat turn is an object");
        chat.insert("no".to_string(), json_number(self.no));
        self.no += 1.0;
        chat.insert("text".to_string(), json!(text));
        if !group.thinking_parts.is_empty() {
            chat.insert("thinking".to_string(), json!(thinking));
        }
        if !group.tools.is_empty() {
            chat.insert("tools".to_string(), Value::Array(group.tools.clone()));
        }
        if !group.blocks.is_empty() {
            chat.insert("blocks".to_string(), Value::Array(blocks));
        }
        if let Some(number) = first_number {
            chat.insert("daemonTurnId".to_string(), number);
        }
        if let Some(number) = last_number {
            chat.insert("forkTurnIndex".to_string(), number);
        }
        if let Some(state) = last_state {
            chat.insert("daemonTurnState".to_string(), json!(state));
        }
        if let Some(continuation) = last_continuation {
            chat.insert("daemonTurnContinuation".to_string(), continuation);
        }
        let index = self.out.len();
        self.out.push(group.chat);
        self.closed_out.insert(group.uid, index);
    }

    fn open(
        &mut self,
        id: &str,
        prompt_id: Option<String>,
        turn: &Value,
        created_at: &str,
        goal_continuation: bool,
    ) -> u64 {
        self.close(false);
        let mut chat = Map::new();
        chat.insert("id".to_string(), json!(id));
        chat.insert("sessionId".to_string(), json!(self.options.sessionId));
        chat.insert("role".to_string(), json!("assistant"));
        chat.insert("no".to_string(), json!(0));
        chat.insert("text".to_string(), json!(""));
        chat.insert("createdAt".to_string(), json!(created_at));
        if goal_continuation {
            chat.insert("goalContinuation".to_string(), json!(true));
        }
        let uid = self.next_id;
        self.next_id += 1;
        self.group = Some(AssistantGroup {
            uid,
            chat: Value::Object(chat),
            prompt_id,
            turns: vec![turn.clone()],
            text_parts: Vec::new(),
            thinking_parts: Vec::new(),
            tools: Vec::new(),
            blocks: Vec::new(),
            candidate: None,
        });
        uid
    }

    fn mark_final(&mut self) {
        let Some(group) = self.group.as_mut() else {
            return;
        };
        let Some(candidate) = group.candidate.take() else {
            return;
        };
        if let Some(block) = group.blocks.get_mut(candidate) {
            if let Some(object) = block.as_object_mut() {
                object.insert("final".to_string(), json!(true));
            }
        }
    }

    fn assistant_group(
        &mut self,
        turn: &Value,
        prompt_id: Option<&str>,
        id: &str,
        created_at: &str,
    ) -> u64 {
        let continues = self.group.as_ref().is_some_and(|group| {
            group.prompt_id.is_none()
                || prompt_id.is_none()
                || group.prompt_id.as_deref() == prompt_id
        });
        if !continues {
            return self.open(id, prompt_id.map(str::to_string), turn, created_at, false);
        }
        let group = self.group.as_mut().unwrap();
        let uid = group.uid;
        if group.prompt_id.is_none() {
            group.prompt_id = prompt_id.map(str::to_string);
        }
        if group.turns.last() != Some(turn) {
            group.turns.push(turn.clone());
        }
        uid
    }

    fn absorb_into(&mut self, uid: u64, turn: &Value) {
        if let Some(group) = self.group.as_mut() {
            if group.uid == uid && group.turns.last() != Some(turn) {
                group.turns.push(turn.clone());
            }
        }
    }

    fn push_block(&mut self, uid: u64, block: Value) -> Option<usize> {
        let group = self.group.as_mut().filter(|group| group.uid == uid)?;
        let index = group.blocks.len();
        group.blocks.push(block);
        Some(index)
    }

    fn set_chat_field(&mut self, uid: u64, key: &str, value: Value) {
        if let Some(group) = self.group.as_mut() {
            if group.uid == uid {
                if let Some(object) = group.chat.as_object_mut() {
                    object.insert(key.to_string(), value);
                }
                return;
            }
        }
        if let Some(index) = self.closed_out.get(&uid).copied() {
            if let Some(object) = self.out.get_mut(index).and_then(Value::as_object_mut) {
                object.insert(key.to_string(), value);
            }
        }
    }

    fn remove_chat_field(&mut self, uid: u64, key: &str) {
        if let Some(group) = self.group.as_mut() {
            if group.uid == uid {
                if let Some(object) = group.chat.as_object_mut() {
                    object.remove(key);
                }
                return;
            }
        }
        if let Some(index) = self.closed_out.get(&uid).copied() {
            if let Some(object) = self.out.get_mut(index).and_then(Value::as_object_mut) {
                object.remove(key);
            }
        }
    }

    fn set_or_remove_chat_field(&mut self, uid: u64, key: &str, value: Option<Value>) {
        match value {
            Some(value) => self.set_chat_field(uid, key, value),
            None => self.remove_chat_field(uid, key),
        }
    }

    fn context_block(
        &mut self,
        turn: &Value,
        prompt_id: Option<&str>,
        cue: Value,
        created_at: &str,
    ) {
        let cue_id = str_of(&cue, "id").unwrap_or("").to_string();
        let uid = self.assistant_group(turn, prompt_id, &cue_id, created_at);
        let _ = self.push_block(uid, json!({ "kind": "context", "cue": cue }));
    }

    fn user_message(
        &mut self,
        item: &Value,
        turn: &Value,
        prompt_id: Option<&str>,
    ) -> Option<usize> {
        let origin = item.get("origin").cloned().unwrap_or_else(|| json!({}));
        let origin_kind = str_of(&origin, "kind").unwrap_or("");
        let item_id = str_of(item, "item_id").unwrap_or("");
        let text = str_of(item, "text").unwrap_or("");
        let attachments = items_of(item, "attachments");
        let skills = items_of(item, "skills");
        let created_at = str_of(item, "created_at").unwrap_or("");
        let placement = str_of(item, "placement").unwrap_or("");
        let push_chat = |state: &mut Self, chat: Value| -> usize {
            let index = state.out.len();
            state.out.push(chat);
            index
        };
        match origin_kind {
            "cron" => {
                if text.is_empty() {
                    return None;
                }
                self.mark_final();
                self.close(false);
                let mut cron = Map::new();
                if let Some(value) = defined(&origin, "job_id") {
                    cron.insert("jobId".to_string(), value.clone());
                }
                if let Some(value) = defined(&origin, "schedule") {
                    cron.insert("cron".to_string(), value.clone());
                }
                if let Some(value) = defined(&origin, "recurring") {
                    cron.insert("recurring".to_string(), value.clone());
                }
                if let Some(value) = defined(&origin, "coalesced_count") {
                    cron.insert("coalescedCount".to_string(), value.clone());
                }
                if let Some(value) = defined(&origin, "stale") {
                    cron.insert("stale".to_string(), value.clone());
                }
                let mut chat = Map::new();
                chat.insert("id".to_string(), json!(item_id));
                chat.insert("role".to_string(), json!("cron"));
                chat.insert("no".to_string(), json_number(self.no));
                self.no += 1.0;
                chat.insert("text".to_string(), json!(text));
                chat.insert("createdAt".to_string(), json!(created_at));
                chat.insert("cron".to_string(), Value::Object(cron));
                return Some(push_chat(self, Value::Object(chat)));
            }
            "goal" => {
                self.mark_final();
                self.close(false);
                let mut chat = Map::new();
                chat.insert("id".to_string(), json!(format!("{item_id}-goal")));
                chat.insert("role".to_string(), json!("goal"));
                chat.insert("no".to_string(), json_number(self.no));
                self.no += 1.0;
                chat.insert("text".to_string(), json!(text));
                chat.insert("createdAt".to_string(), json!(created_at));
                let index = push_chat(self, Value::Object(chat));
                self.open(
                    item_id,
                    None,
                    turn,
                    created_at,
                    true,
                );
                return Some(index);
            }
            "user" => {
                if text.is_empty() && attachments.is_empty() && skills.is_empty() {
                    return None;
                }
            }
            "skill" | "plugin_command" => {}
            "system" => {
                if !text.is_empty() || !attachments.is_empty() {
                    // fall through to a normal user bubble
                } else {
                    if placement == "opener" {
                        self.mark_final();
                        self.close(false);
                    }
                    return None;
                }
            }
            _ => {
                if placement == "opener" {
                    self.mark_final();
                    self.close(false);
                }
                return None;
            }
        }
        self.mark_final();
        self.close(false);
        let undo_turn_id = undoable_opener(turn)
            .filter(|opener| opener == item)
            .and_then(|_| str_of(turn, "turn_id").map(str::to_string));
        let chat_no = self.no;
        self.no += 1.0;
        let chat = user_turn_with_options(
            item,
            prompt_id,
            chat_no,
            self.options,
            undo_turn_id.as_deref(),
        );
        Some(push_chat(self, chat))
    }
}

fn step_by_index<'a>(steps: &'a [Value], step_index: Option<f64>) -> Option<&'a Value> {
    let step_index = step_index?;
    steps
        .iter()
        .find(|step| step.get("index").and_then(Value::as_f64) == Some(step_index))
}

fn insert_streaming_debug(object: &mut Map<String, Value>, item: &Value) {
    if str_of(item, "status") == Some("running") {
        object.insert("streaming".to_string(), json!(true));
    }
    if let Some(debug) = defined(item, "debug") {
        object.insert("debug".to_string(), Value::Array(vec![debug.clone()]));
    }
}

fn project_turns(
    turns: &[Value],
    start_no: f64,
    options: &ProjectionOptions,
    live_starts: &HashMap<String, String>,
) -> Vec<Value> {
    let mut state = ProjectState {
        out: Vec::new(),
        no: start_no,
        group: None,
        next_id: 0,
        closed_out: HashMap::new(),
        options,
        live_starts,
    };
    for turn in turns {
        let turn_items = items_of(turn, "items");
        let opener_index = turn_items.iter().position(|item| {
            str_of(item, "type") == Some("user_message")
                && str_of(item, "placement") == Some("opener")
        });
        let prompt_id: Option<String> = opener_index.map(|index| {
            turn_items[index]
                .get("prompt_ids")
                .and_then(Value::as_array)
                .and_then(|ids| ids.first())
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| str_of(turn, "turn_id").unwrap_or("").to_string())
        });
        let steps = items_of(turn, "steps");
        let mut last_assistant: Option<u64> = None;
        let mut last_step: Option<LastStep> = None;
        let mut leading_cues: Vec<Value> = Vec::new();
        let mut last_user: Option<usize> = None;

        for (position, item) in turn_items.iter().enumerate() {
            let item_type = str_of(item, "type").unwrap_or("");
            let item_id = str_of(item, "item_id").unwrap_or("");
            let created_at = str_of(item, "created_at").unwrap_or("");
            let item_step_index = item.get("step_index").and_then(Value::as_f64);
            match item_type {
                "user_message" => {
                    let chat_index = state.user_message(item, turn, prompt_id.as_deref());
                    last_user = chat_index.filter(|index| {
                        str_of(&state.out[*index], "role") == Some("user")
                    });
                    if options.debugContext != Some(true) {
                        continue;
                    }
                    let own = user_message_cue_of(item);
                    if let Some(index) = chat_index {
                        if !leading_cues.is_empty() {
                            if let Some(object) =
                                state.out[index].as_object_mut()
                            {
                                object.insert(
                                    "contextBefore".to_string(),
                                    Value::Array(leading_cues.clone()),
                                );
                            }
                        }
                        if let Some(cue) = own {
                            if let Some(object) =
                                state.out[index].as_object_mut()
                            {
                                object.insert(
                                    "contextAfter".to_string(),
                                    Value::Array(vec![cue]),
                                );
                            }
                        }
                    } else {
                        let mut cues = leading_cues.clone();
                        if let Some(cue) = own {
                            cues.push(cue);
                        }
                        for cue in cues {
                            state.context_block(
                                turn,
                                prompt_id.as_deref(),
                                cue,
                                created_at,
                            );
                        }
                    }
                    leading_cues.clear();
                }
                "model_context" => {
                    if options.debugContext != Some(true) {
                        continue;
                    }
                    let cue = model_context_cue_of(item);
                    if opener_index.is_some_and(|opener| position < opener) {
                        leading_cues.push(cue);
                        continue;
                    }
                    if let Some(user_index) = last_user {
                        if state.group.is_none() {
                            let entry = &mut state.out[user_index];
                            append_array_field(entry, "contextAfter", cue);
                            continue;
                        }
                    }
                    state.context_block(
                        turn,
                        prompt_id.as_deref(),
                        cue,
                        created_at,
                    );
                }
                "notification" => {
                    let opened = state.group.is_none();
                    let uid = if let Some(group) = &state.group {
                        let uid = group.uid;
                        state.absorb_into(uid, turn);
                        uid
                    } else {
                        state.open(
                            item_id,
                            None,
                            turn,
                            created_at,
                            false,
                        )
                    };
                    if !opened && starts_round(&turn_items, position) {
                        state.mark_final();
                    }
                    let mut notification = notification_of(item);
                    if let Some(object) = notification.as_object_mut() {
                        if let Some(value) = defined(item, "created_at") {
                            object.insert("createdAt".to_string(), value.clone());
                        }
                    }
                    let _ = state.push_block(
                        uid,
                        json!({
                            "kind": "notification",
                            "notification": notification,
                        }),
                    );
                }
                "assistant_message" => {
                    let text = str_of(item, "text").unwrap_or("");
                    if text.is_empty() {
                        keep_debug_of_hidden_item(
                            item,
                            &last_step,
                            &mut state,
                        );
                        continue;
                    }
                    let uid = state.assistant_group(
                        turn,
                        prompt_id.as_deref(),
                        item_id,
                        created_at,
                    );
                    let mut block = Map::new();
                    block.insert("kind".to_string(), json!("text"));
                    block.insert("text".to_string(), json!(text));
                    insert_streaming_debug(&mut block, item);
                    if let Some(group) =
                        state.group.as_mut().filter(|group| group.uid == uid)
                    {
                        group.text_parts.push(text.to_string());
                    }
                    let block_index = state
                        .push_block(uid, Value::Object(block))
                        .expect("assistant group exists");
                    last_step = Some(LastStep {
                        uid,
                        step_index: item_step_index,
                        block_index,
                    });
                    if !text.trim().is_empty() {
                        if let Some(group) =
                            state.group.as_mut().filter(|group| group.uid == uid)
                        {
                            group.candidate = Some(block_index);
                            if let Some(chat) = group.chat.as_object_mut() {
                                chat.insert(
                                    "sourceTurnId".to_string(),
                                    json!(str_of(turn, "turn_id").unwrap_or("")),
                                );
                                chat.insert(
                                    "sourceReplyId".to_string(),
                                    json!(item_id),
                                );
                            }
                        }
                    }
                    let chat_id = state
                        .group
                        .as_ref()
                        .filter(|group| group.uid == uid)
                        .and_then(|group| str_of(&group.chat, "id"))
                        .unwrap_or("");
                    if chat_id != item_id {
                        state.set_chat_field(
                            uid,
                            "endedAt",
                            json!(created_at),
                        );
                    }
                    last_assistant = Some(uid);
                }
                "reasoning" => {
                    let text = str_of(item, "text").unwrap_or("");
                    if text.is_empty() {
                        keep_debug_of_hidden_item(
                            item,
                            &last_step,
                            &mut state,
                        );
                        continue;
                    }
                    let uid = state.assistant_group(
                        turn,
                        prompt_id.as_deref(),
                        item_id,
                        created_at,
                    );
                    let started_at = state
                        .live_starts
                        .get(item_id)
                        .cloned()
                        .or_else(|| str_of(item, "started_at").map(str::to_string));
                    if let Some(group) =
                        state.group.as_mut().filter(|group| group.uid == uid)
                    {
                        group.thinking_parts.push(text.to_string());
                    }
                    let mut block = Map::new();
                    block.insert("kind".to_string(), json!("thinking"));
                    block.insert("thinking".to_string(), json!(text));
                    if let Some(started_at) = started_at {
                        block.insert("startedAt".to_string(), json!(started_at));
                    }
                    if let Some(duration) = defined(item, "duration_ms") {
                        block.insert("durationMs".to_string(), duration.clone());
                    }
                    insert_streaming_debug(&mut block, item);
                    let block_index = state
                        .push_block(uid, Value::Object(block))
                        .expect("assistant group exists");
                    last_step = Some(LastStep {
                        uid,
                        step_index: item_step_index,
                        block_index,
                    });
                    let chat_id = state
                        .group
                        .as_ref()
                        .filter(|group| group.uid == uid)
                        .and_then(|group| str_of(&group.chat, "id"))
                        .unwrap_or("");
                    if chat_id != item_id {
                        state.set_chat_field(
                            uid,
                            "endedAt",
                            json!(created_at),
                        );
                    }
                    last_assistant = Some(uid);
                }
                "tool_call" => {
                    if hides_rejected_swarm_call(item, options.swarmMode) {
                        continue;
                    }
                    let started_at = str_of(item, "started_at").unwrap_or("");
                    let uid = state.assistant_group(
                        turn,
                        prompt_id.as_deref(),
                        item_id,
                        started_at,
                    );
                    let tool = tool_call_of(item, options);
                    if let Some(group) =
                        state.group.as_mut().filter(|group| group.uid == uid)
                    {
                        group.candidate = None;
                        group.tools.push(tool.clone());
                    }
                    let mut block = Map::new();
                    block.insert("kind".to_string(), json!("tool"));
                    block.insert("tool".to_string(), tool);
                    insert_streaming_debug(&mut block, item);
                    let block_index = state
                        .push_block(uid, Value::Object(block))
                        .expect("assistant group exists");
                    last_step = Some(LastStep {
                        uid,
                        step_index: item_step_index,
                        block_index,
                    });
                    let ended_at = if str_of(item, "status") == Some("ended") {
                        defined(item, "ended_at")
                            .cloned()
                            .or_else(|| {
                                step_by_index(&steps, item_step_index)
                                    .and_then(|step| defined(step, "ended_at"))
                                    .cloned()
                            })
                            .or_else(|| defined(item, "started_at").cloned())
                    } else {
                        defined(item, "started_at").cloned()
                    };
                    state.set_or_remove_chat_field(
                        uid,
                        "endedAt",
                        ended_at,
                    );
                    last_assistant = Some(uid);
                }
                "system" => {
                    if str_of(item, "kind") == Some("compaction") {
                        state.close(false);
                        last_user = None;
                        let chat = compaction_turn(item, state.no);
                        state.out.push(chat);
                    }
                }
                _ => {}
            }
        }
        if let Some(uid) = last_assistant {
            if let Some(value) = defined(turn, "duration_ms") {
                state.set_chat_field(uid, "durationMs", value.clone());
            }
            if let Some(value) = defined(turn, "ended_at") {
                state.set_chat_field(uid, "endedAt", value.clone());
            }
        }
    }
    state.close(true);
    state.out
}

fn append_array_field(entry: &mut Value, key: &str, value: Value) {
    if let Some(object) = entry.as_object_mut() {
        let next = match object.get_mut(key) {
            Some(Value::Array(items)) => {
                items.push(value);
                return;
            }
            Some(_) => Value::Array(vec![value]),
            None => Value::Array(vec![value]),
        };
        object.insert(key.to_string(), next);
    }
}

fn keep_debug_of_hidden_item(
    item: &Value,
    last_step: &Option<LastStep>,
    state: &mut ProjectState<'_>,
) {
    let Some(debug) = defined(item, "debug") else {
        return;
    };
    let Some(step_index) = item.get("step_index").and_then(Value::as_f64) else {
        return;
    };
    let Some(last) = last_step else {
        return;
    };
    if last.step_index != Some(step_index) {
        return;
    }
    if let Some(group) = state
        .group
        .as_mut()
        .filter(|group| group.uid == last.uid)
    {
        if let Some(block) = group.blocks.get_mut(last.block_index) {
            if let Some(object) = block.as_object_mut() {
                let mut debug_list = object
                    .get("debug")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                debug_list.push(debug.clone());
                object.insert(
                    "debug".to_string(),
                    Value::Array(debug_list),
                );
            }
        }
    }
}

fn model_context_cue_of(item: &Value) -> Value {
    let mut cue = Map::new();
    cue.insert(
        "id".to_string(),
        json!(str_of(item, "item_id").unwrap_or("")),
    );
    if let Some(source) = defined(item, "source") {
        cue.insert("kind".to_string(), source.clone());
    } else {
        cue.insert("kind".to_string(), json!(""));
    }
    if let Some(value) = defined(item, "name") {
        cue.insert("name".to_string(), value.clone());
    }
    if let Some(value) = defined(item, "path") {
        cue.insert("path".to_string(), value.clone());
    }
    if let Some(value) = defined(item, "text") {
        cue.insert("text".to_string(), value.clone());
    } else {
        cue.insert("text".to_string(), json!(""));
    }
    if let Some(value) = defined(item, "tools") {
        cue.insert("tools".to_string(), value.clone());
    }
    Value::Object(cue)
}

fn user_message_cue_of(item: &Value) -> Option<Value> {
    let text = str_of(item, "text").unwrap_or("");
    if text.is_empty() {
        return None;
    }
    let item_id = str_of(item, "item_id").unwrap_or("");
    let id = format!("{item_id}:context");
    let origin = item.get("origin").cloned().unwrap_or_else(|| json!({}));
    let origin_kind = str_of(&origin, "kind").unwrap_or("");
    let mut cue = Map::new();
    cue.insert("id".to_string(), json!(id));
    match origin_kind {
        "skill" => {
            cue.insert("kind".to_string(), json!("skill"));
            if let Some(value) = defined(&origin, "name") {
                cue.insert("name".to_string(), value.clone());
            }
            if let Some(value) = defined(&origin, "path") {
                cue.insert("path".to_string(), value.clone());
            }
        }
        "plugin_command" => {
            cue.insert("kind".to_string(), json!("command"));
            cue.insert(
                "name".to_string(),
                json!(format!(
                    "{}:{}",
                    str_of(&origin, "plugin_id").unwrap_or(""),
                    str_of(&origin, "command").unwrap_or("")
                )),
            );
        }
        "hook" => {
            cue.insert("kind".to_string(), json!("hook"));
            if let Some(value) = defined(&origin, "hook_event") {
                cue.insert("name".to_string(), value.clone());
            }
        }
        "user" | "cron" | "goal" | "retry" | "system" => return None,
        _ => return None,
    }
    cue.insert("text".to_string(), json!(text));
    Some(Value::Object(cue))
}

/// `hidesRejectedSwarmCall`: an AgentSwarm call without agent refs is hidden
/// while swarm mode is off, or when it ended as a failed rejection.
pub fn hides_rejected_swarm_call(item: &Value, swarm_mode: Option<bool>) -> bool {
    let name = str_of(item, "name").unwrap_or("");
    let normalized = normalize_tool_name(name);
    if normalized != "agentswarm" || !items_of(item, "agent_refs").is_empty() {
        return false;
    }
    if str_of(item, "status") != Some("ended") {
        return swarm_mode == Some(false);
    }
    str_of(item, "outcome") == Some("failed")
        && swarm_rejection_of(
            item.get("error")
                .or_else(|| item.get("output"))
                .unwrap_or(&Value::Null),
        )
}

fn swarm_rejection_of(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(Some(
                &[text.clone()],
            ))
        }
        Value::Array(items) => {
            let lines: Vec<String> = items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect();
            crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(Some(
                &lines,
            ))
        }
        _ => crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(None),
    }
}

/// `compactionErrorOf`: keep only optional fields that are defined.
pub fn compaction_error_of(error: &Value) -> Value {
    let mut result = Map::new();
    if let Some(value) = defined(error, "code") {
        result.insert("code".to_string(), value.clone());
    }
    if let Some(value) = defined(error, "message") {
        result.insert("message".to_string(), value.clone());
    }
    if let Some(value) = defined(error, "status_code") {
        result.insert("statusCode".to_string(), value.clone());
    }
    if let Some(value) = defined(error, "request_id") {
        result.insert("requestId".to_string(), value.clone());
    }
    Value::Object(result)
}

/// `compactionTurn`: a `compaction` chat turn carrying trigger and token counts.
pub fn compaction_turn(item: &Value, no: f64) -> Value {
    let mut compaction = Map::new();
    if let Some(value) = defined(item, "trigger") {
        compaction.insert("trigger".to_string(), value.clone());
    }
    if let Some(value) = defined(item, "tokens_before") {
        compaction.insert("tokensBefore".to_string(), value.clone());
    }
    if let Some(value) = defined(item, "tokens_after") {
        compaction.insert("tokensAfter".to_string(), value.clone());
    }
    if let Some(error) = defined(item, "error") {
        compaction.insert(
            "error".to_string(),
            compaction_error_of(error),
        );
    }
    let mut chat = Map::new();
    chat.insert(
        "id".to_string(),
        json!(str_of(item, "item_id").unwrap_or("")),
    );
    chat.insert("role".to_string(), json!("compaction"));
    chat.insert("no".to_string(), json_number(no));
    chat.insert(
        "text".to_string(),
        json!(str_of(item, "summary").unwrap_or("")),
    );
    chat.insert("compaction".to_string(), Value::Object(compaction));
    Value::Object(chat)
}

fn user_turn_with_options(
    item: &Value,
    prompt_id: Option<&str>,
    no: f64,
    options: &ProjectionOptions,
    undo_turn_id: Option<&str>,
) -> Value {
    let origin = item.get("origin").cloned().unwrap_or_else(|| json!({}));
    let origin_kind = str_of(&origin, "kind").unwrap_or("");
    let steered = str_of(item, "placement") == Some("steer");
    let prompt_ids: Vec<Value> = item
        .get("prompt_ids")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text = if origin_kind == "skill" || origin_kind == "plugin_command" {
        str_of(&origin, "args").unwrap_or("")
    } else {
        str_of(item, "text").unwrap_or("")
    };
    let steer_phase = if steered {
        Some(if prompt_ids.is_empty() {
            "sending"
        } else {
            "injected"
        })
    } else {
        None
    };
    let effective_prompt_ids: Option<Vec<Value>> =
        if steered && !prompt_ids.is_empty() {
            Some(prompt_ids.clone())
        } else {
            prompt_id.map(|id| vec![json!(id)])
        };
    let skill_activation = if origin_kind == "skill" {
        let mut map = Map::new();
        if let Some(value) = defined(&origin, "name") {
            map.insert("name".to_string(), value.clone());
        } else {
            map.insert("name".to_string(), json!(""));
        }
        if let Some(value) = defined(&origin, "path") {
            map.insert("path".to_string(), value.clone());
        }
        if let Some(value) = defined(&origin, "args") {
            map.insert("args".to_string(), value.clone());
        }
        Some(Value::Object(map))
    } else {
        None
    };
    let skills: Vec<Value> = items_of(item, "skills")
        .iter()
        .map(|skill| {
            let mut map = Map::new();
            if let Some(value) = defined(skill, "name") {
                map.insert("name".to_string(), value.clone());
            }
            if let Some(value) = defined(skill, "path") {
                map.insert("path".to_string(), value.clone());
            }
            if let Some(value) = defined(skill, "args") {
                map.insert("args".to_string(), value.clone());
            }
            Value::Object(map)
        })
        .collect();
    let plugin_command = if origin_kind == "plugin_command" {
        let mut map = Map::new();
        if let Some(value) = defined(&origin, "plugin_id") {
            map.insert("pluginId".to_string(), value.clone());
        }
        if let Some(value) = defined(&origin, "command") {
            map.insert("commandName".to_string(), value.clone());
        }
        if let Some(value) = defined(&origin, "args") {
            map.insert("args".to_string(), value.clone());
        }
        Some(Value::Object(map))
    } else {
        None
    };
    let mut turn = Map::new();
    turn.insert(
        "id".to_string(),
        json!(str_of(item, "item_id").unwrap_or("")),
    );
    if let Some(metadata) = defined(item, "metadata") {
        turn.insert(
            "clientMetadata".to_string(),
            Value::Array(vec![metadata.clone()]),
        );
    }
    turn.insert("role".to_string(), json!("user"));
    turn.insert("no".to_string(), json_number(no));
    turn.insert("text".to_string(), json!(text));
    if let Some(id) = undo_turn_id {
        turn.insert("undoTurnId".to_string(), json!(id));
    }
    if steered {
        turn.insert("steered".to_string(), json!(true));
    }
    if let Some(phase) = steer_phase {
        turn.insert("steerPhase".to_string(), json!(phase));
    }
    if let Some(ids) = effective_prompt_ids {
        turn.insert("promptIds".to_string(), Value::Array(ids));
    }
    if let Some(activation) = skill_activation {
        turn.insert("skillActivation".to_string(), activation);
    }
    if !skills.is_empty() {
        turn.insert(
            "skillActivations".to_string(),
            Value::Array(skills),
        );
    }
    if let Some(command) = plugin_command {
        turn.insert("pluginCommand".to_string(), command);
    }
    if let Some(created_at) = defined(item, "created_at") {
        turn.insert("createdAt".to_string(), created_at.clone());
    }
    let attachments: Vec<Value> = items_of(item, "attachments")
        .iter()
        .flat_map(|attachment| turn_attachment_of(attachment, options))
        .collect();
    with_attachments(&Value::Object(turn), &attachments)
}

/// `userTurn`: the chat turn for a user message, including steer phase, prompt
/// ids, skill/plugin activation fields and the attachment merge.
pub fn user_turn(
    item: &Value,
    prompt_id: Option<&str>,
    no: f64,
    undo_turn_id: Option<&str>,
) -> Value {
    user_turn_with_options(
        item,
        prompt_id,
        no,
        &ProjectionOptions::default(),
        undo_turn_id,
    )
}

pub fn pending_prompt_turn(
    message: &Value,
    no: f64,
    options: &ProjectionOptions,
) -> Value {
    let metadata = message
        .get("metadata")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let origin = metadata.get("origin").and_then(Value::as_object);
    let skill = origin.and_then(|origin| {
        if origin.get("kind").and_then(Value::as_str) != Some("skill_activation") {
            return None;
        }
        let name = origin.get("skillName").filter(|value| !value.is_null())?;
        let mut map = Map::new();
        map.insert("name".to_string(), name.clone());
        if let Some(path) = origin.get("skillPath").filter(|value| !value.is_null()) {
            map.insert("path".to_string(), path.clone());
        }
        if let Some(args) = origin.get("skillArgs").filter(|value| !value.is_null()) {
            map.insert("args".to_string(), args.clone());
        }
        Some(Value::Object(map))
    });
    let bundled: Vec<Value> = origin
        .filter(|origin| {
            origin.get("kind").and_then(Value::as_str) == Some("user")
        })
        .and_then(|origin| origin.get("skillActivations"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|activation| {
            let mut map = Map::new();
            if let Some(name) = defined(activation, "skillName") {
                map.insert("name".to_string(), name.clone());
            }
            if let Some(path) = defined(activation, "skillPath") {
                map.insert("path".to_string(), path.clone());
            }
            if let Some(args) = defined(activation, "skillArgs") {
                map.insert("args".to_string(), args.clone());
            }
            Value::Object(map)
        })
        .collect();
    let steered = metadata.get("kimiWeb.steered") == Some(&json!(true));
    let prompt_id = message
        .get("promptId")
        .filter(|value| !value.is_null())
        .or_else(|| metadata.get("kimiWeb.promptId").filter(|value| !value.is_null()))
        .and_then(Value::as_str);
    let snapshot = metadata.get("kimiWeb.composerSnapshot");
    let content = items_of(message, "content");
    let text = if let Some(skill) = &skill {
        skill
            .get("args")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    } else {
        content
            .iter()
            .filter_map(|part| {
                if str_of(part, "type") == Some("text") {
                    Some(str_of(part, "text").unwrap_or("").to_string())
                } else {
                    None
                }
            })
            .collect::<Vec<String>>()
            .join("\n")
    };
    let session_id = str_of(message, "sessionId").unwrap_or("");
    let attachments: Vec<Value> = content
        .iter()
        .flat_map(|part| pending_attachment_of(part, session_id, options))
        .collect();
    let mut turn = Map::new();
    turn.insert(
        "id".to_string(),
        json!(str_of(message, "id").unwrap_or("")),
    );
    if let Some(snapshot) = snapshot {
        turn.insert(
            "clientMetadata".to_string(),
            Value::Array(vec![json!({ "kimi_code_composer": snapshot })]),
        );
    }
    turn.insert("role".to_string(), json!("user"));
    turn.insert("no".to_string(), json_number(no));
    turn.insert("text".to_string(), json!(text));
    if steered {
        turn.insert("steered".to_string(), json!(true));
        let phase = metadata
            .get("kimiWeb.steerPhase")
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or_else(|| json!("sending"));
        turn.insert("steerPhase".to_string(), phase);
    }
    if let Some(prompt_id) = prompt_id {
        turn.insert(
            "promptIds".to_string(),
            Value::Array(vec![json!(prompt_id)]),
        );
    }
    if let Some(activation) = skill {
        turn.insert("skillActivation".to_string(), activation);
    }
    if !bundled.is_empty() {
        turn.insert(
            "skillActivations".to_string(),
            Value::Array(bundled),
        );
    }
    if let Some(created_at) = defined(message, "createdAt") {
        turn.insert("createdAt".to_string(), created_at.clone());
    }
    with_attachments(&Value::Object(turn), &attachments)
}

pub fn pendingPromptTurn(
    message: &Value,
    no: f64,
    options: &ProjectionOptions,
) -> Value {
    pending_prompt_turn(message, no, options)
}

fn turn_attachment_of(
    attachment: &Value,
    options: &ProjectionOptions,
) -> Vec<Value> {
    let kind = str_of(attachment, "kind").unwrap_or("");
    let file_id_value = defined(attachment, "file_id");
    let file_id = file_id_value.and_then(Value::as_str);
    if kind == "file" {
        let url = match file_id {
            Some(id) => options.file_url(id),
            None => String::new(),
        };
        let mut map = Map::new();
        map.insert("kind".to_string(), json!("file"));
        map.insert("url".to_string(), json!(url));
        if let Some(value) = file_id_value {
            map.insert("fileId".to_string(), value.clone());
        }
        if let Some(value) = defined(attachment, "name") {
            map.insert("name".to_string(), value.clone());
        }
        if let Some(value) = defined(attachment, "media_type") {
            map.insert("mediaType".to_string(), value.clone());
        }
        if let Some(value) = defined(attachment, "size") {
            map.insert("size".to_string(), value.clone());
        }
        return vec![Value::Object(map)];
    }
    if kind == "audio" {
        return Vec::new();
    }
    let url = defined(attachment, "url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            let file_id = file_id?;
            Some(options.session_media_url(&options.sessionId, file_id))
        });
    let Some(url) = url else {
        return Vec::new();
    };
    let mut map = Map::new();
    map.insert("kind".to_string(), json!(kind));
    map.insert("url".to_string(), json!(url));
    if let Some(value) = file_id_value {
        map.insert("fileId".to_string(), value.clone());
    }
    if file_id_value.is_some() {
        map.insert(
            "sessionId".to_string(),
            json!(options.sessionId),
        );
    }
    if let Some(value) = defined(attachment, "name") {
        map.insert("name".to_string(), value.clone());
    }
    if let Some(value) = defined(attachment, "media_type") {
        map.insert("mediaType".to_string(), value.clone());
    }
    vec![Value::Object(map)]
}

fn pending_attachment_of(
    part: &Value,
    session_id: &str,
    options: &ProjectionOptions,
) -> Vec<Value> {
    let part_type = str_of(part, "type").unwrap_or("");
    if part_type == "image" || part_type == "video" {
        let Some(source) = part.get("source").and_then(Value::as_object) else {
            return Vec::new();
        };
        let source_kind = source.get("kind").and_then(Value::as_str).unwrap_or("");
        let mut map = Map::new();
        map.insert("kind".to_string(), json!(part_type));
        match source_kind {
            "url" => {
                map.insert(
                    "url".to_string(),
                    source
                        .get("url")
                        .filter(|value| !value.is_null())
                        .cloned()
                        .unwrap_or_else(|| json!("")),
                );
            }
            "base64" => {
                let media_type = source
                    .get("mediaType")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let data = source.get("data").and_then(Value::as_str).unwrap_or("");
                map.insert(
                    "url".to_string(),
                    json!(format!("data:{media_type};base64,{data}")),
                );
            }
            "file" => {
                let file_id = source.get("fileId").and_then(Value::as_str).unwrap_or("");
                map.insert(
                    "url".to_string(),
                    json!(options.file_url(file_id)),
                );
                if let Some(value) = source.get("fileId").filter(|value| !value.is_null()) {
                    map.insert("fileId".to_string(), value.clone());
                }
            }
            "sessionMedia" => {
                let file_id = source.get("fileId").and_then(Value::as_str).unwrap_or("");
                map.insert(
                    "url".to_string(),
                    json!(options.session_media_url(session_id, file_id)),
                );
                if let Some(value) = source.get("fileId").filter(|value| !value.is_null()) {
                    map.insert("fileId".to_string(), value.clone());
                }
                map.insert("sessionId".to_string(), json!(session_id));
            }
            _ => return Vec::new(),
        }
        if let Some(value) = defined(part, "name") {
            map.insert("name".to_string(), value.clone());
        }
        return vec![Value::Object(map)];
    }
    if part_type != "file" {
        return Vec::new();
    }
    let file_id = str_of(part, "fileId").unwrap_or("");
    let file_id_value = defined(part, "fileId");
    let url = options.file_url(file_id);
    let media_type = str_of(part, "mediaType").unwrap_or("");
    if is_model_supported_image_mime(media_type) {
        let mut map = Map::new();
        map.insert("kind".to_string(), json!("image"));
        map.insert("url".to_string(), json!(url));
        if let Some(value) = file_id_value {
            map.insert("fileId".to_string(), value.clone());
        }
        if let Some(value) = defined(part, "name") {
            map.insert("name".to_string(), value.clone());
        }
        return vec![Value::Object(map)];
    }
    if media_type.starts_with("video/") {
        let mut map = Map::new();
        map.insert("kind".to_string(), json!("video"));
        map.insert("url".to_string(), json!(url));
        if let Some(value) = file_id_value {
            map.insert("fileId".to_string(), value.clone());
        }
        if let Some(value) = defined(part, "name") {
            map.insert("name".to_string(), value.clone());
        }
        return vec![Value::Object(map)];
    }
    let mut map = Map::new();
    map.insert("kind".to_string(), json!("file"));
    map.insert("url".to_string(), json!(url));
    if let Some(value) = file_id_value {
        map.insert("fileId".to_string(), value.clone());
    }
    if let Some(value) = defined(part, "name") {
        map.insert("name".to_string(), value.clone());
    }
    if !media_type.is_empty() {
        map.insert("mediaType".to_string(), json!(media_type));
    }
    if let Some(value) = defined(part, "size") {
        map.insert("size".to_string(), value.clone());
    }
    vec![Value::Object(map)]
}

/// `withAttachments`: media attachments get sequential ordinals; file
/// attachments already shown as inline pills are dropped from the chip list.
pub fn with_attachments(turn: &Value, attachments: &[Value]) -> Value {
    let mut media_count = 0;
    let ordered: Vec<Value> = attachments
        .iter()
        .map(|attachment| {
            if str_of(attachment, "kind") == Some("file") {
                return attachment.clone();
            }
            media_count += 1;
            let mut next = attachment.clone();
            if let Some(object) = next.as_object_mut() {
                object.insert("mediaOrdinal".to_string(), json!(media_count));
            }
            next
        })
        .collect();
    let text = str_of(turn, "text").unwrap_or("");
    let (inline_files, inline_media) = inline_referenced_indexes(text);
    let file_count = ordered.len().saturating_sub(media_count);
    let file_pills = inline_files.iter().any(|index| *index <= file_count);
    let media_pills = inline_media
        .iter()
        .any(|index| *index <= media_count);
    let mut file_position = 0;
    let kept: Vec<Value> = ordered
        .iter()
        .filter(|attachment| {
            if str_of(attachment, "kind") != Some("file") {
                return true;
            }
            file_position += 1;
            !(file_pills && inline_files.contains(&file_position))
        })
        .cloned()
        .collect();
    let mut next = turn.clone();
    if let Some(object) = next.as_object_mut() {
        if kept.is_empty() {
            object.remove("attachments");
        } else {
            object.insert("attachments".to_string(), Value::Array(kept));
        }
        if file_pills || media_pills {
            object.insert(
                "inlineAttachments".to_string(),
                Value::Array(ordered),
            );
        } else {
            object.remove("inlineAttachments");
        }
    }
    next
}

fn inline_referenced_indexes(
    text: &str,
) -> (std::collections::HashSet<usize>, std::collections::HashSet<usize>) {
    const DESTINATION: &str = "](kimi-code-composer://attachments/";
    let mut files = std::collections::HashSet::new();
    let mut media = std::collections::HashSet::new();
    let masked = mask_image_spans(text);
    let units: Vec<char> = masked.chars().collect();
    if !masked.contains(DESTINATION) {
        return (files, media);
    }
    let dest_chars: Vec<char> = DESTINATION.chars().collect();
    let mut label_start: i64 = -1;
    let mut i = 0usize;
    while i < units.len() {
        let ch = units[i];
        if ch == '\n' {
            label_start = -1;
        } else if ch == '['
            && label_start == -1
            && i.checked_sub(1)
                .map(|prev| units[prev] != '!' && units[prev] != '\\')
                .unwrap_or(true)
        {
            label_start = i as i64;
        } else if ch == ']' {
            let label_ok = label_start != -1 && i as i64 > label_start + 1;
            let starts_here = units[i..].starts_with(&dest_chars);
            if label_ok && starts_here {
                let mut start = i + dest_chars.len();
                let is_media = units.get(start) == Some(&'m');
                if is_media {
                    start += 1;
                }
                let mut end = start;
                if units
                    .get(end)
                    .map(|c| c.is_ascii_digit() && *c != '0')
                    .unwrap_or(false)
                {
                    end += 1;
                    while units
                        .get(end)
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                    {
                        end += 1;
                    }
                    if units.get(end) == Some(&')') {
                        let number: usize = units[start..end]
                            .iter()
                            .collect::<String>()
                            .parse()
                            .unwrap_or(0);
                        if is_media {
                            media.insert(number);
                        } else {
                            files.insert(number);
                        }
                        i = end;
                    }
                }
            }
            label_start = -1;
        } else if ch == '\\' && units.get(i + 1) != Some(&'\n') {
            i += 1;
        }
        i += 1;
    }
    (files, media)
}

fn mask_image_spans(text: &str) -> String {
    if !text.contains("![") {
        return text.to_string();
    }
    let units: Vec<char> = text.chars().collect();
    let mut brackets: Vec<usize> = Vec::new();
    let mut parentheses: Vec<usize> = Vec::new();
    let mut closes: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut i = 0usize;
    while i < units.len() {
        let ch = units[i];
        if ch == '\\' {
            i += 2;
            continue;
        }
        match ch {
            '[' => brackets.push(i),
            '(' => parentheses.push(i),
            ']' => {
                if let Some(start) = brackets.pop() {
                    closes.insert(start, i);
                }
            }
            ')' => {
                if let Some(start) = parentheses.pop() {
                    closes.insert(start, i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < units.len() {
        if units[i] == '\\' {
            i += 2;
            continue;
        }
        if units[i] != '!' || units.get(i + 1) != Some(&'[') {
            i += 1;
            continue;
        }
        let Some(alt_close) = closes.get(&(i + 1)).copied() else {
            i += 1;
            continue;
        };
        if units.get(alt_close + 1) != Some(&'(') {
            i += 1;
            continue;
        }
        let Some(dest_close) = closes.get(&(alt_close + 1)).copied() else {
            i += 1;
            continue;
        };
        parts.push(units[cursor..i].iter().collect());
        parts.push(" ".repeat(dest_close + 1 - i));
        cursor = dest_close + 1;
        i = dest_close + 1;
    }
    if cursor == 0 {
        return text.to_string();
    }
    format!(
        "{}{}",
        parts.join(""),
        units[cursor..].iter().collect::<String>()
    )
}

fn plan_of(item: &Value) -> Option<Value> {
    let display = item.get("display")?.as_object()?;
    if display.get("kind").and_then(Value::as_str) != Some("plan_review") {
        return None;
    }
    let review = display.get("review")?.as_object()?;
    let mut review_map = Map::new();
    if let Some(value) = review.get("state").filter(|value| !value.is_null()) {
        review_map.insert("state".to_string(), value.clone());
    }
    if let Some(value) = review
        .get("selected_option")
        .filter(|value| !value.is_null())
    {
        review_map.insert("selectedOption".to_string(), value.clone());
    }
    if let Some(value) = review.get("feedback").filter(|value| !value.is_null()) {
        review_map.insert("feedback".to_string(), value.clone());
    }
    let mut plan = Map::new();
    plan.insert(
        "toolCallId".to_string(),
        json!(str_of(item, "item_id").unwrap_or("")),
    );
    if let Some(value) = display.get("plan").filter(|value| !value.is_null()) {
        plan.insert("plan".to_string(), value.clone());
    }
    if let Some(value) = display.get("path").filter(|value| !value.is_null()) {
        plan.insert("path".to_string(), value.clone());
    }
    plan.insert("review".to_string(), Value::Object(review_map));
    Some(Value::Object(plan))
}

fn mcp_auth_phase_str(phase: &McpAuthPhase) -> &'static str {
    match phase {
        McpAuthPhase::Connected => "connected",
        McpAuthPhase::Cancelled => "cancelled",
        McpAuthPhase::ReconnectFailed => "reconnectFailed",
        McpAuthPhase::Expired => "expired",
        McpAuthPhase::Failed => "failed",
        McpAuthPhase::Approval => "approval",
        McpAuthPhase::Reconnecting => "reconnecting",
        McpAuthPhase::Preparing => "preparing",
        McpAuthPhase::Unavailable => "unavailable",
        McpAuthPhase::Waiting => "waiting",
    }
}

fn mcp_auth_card_to_value(card: &McpAuthCard) -> Value {
    let mut map = Map::new();
    map.insert("serverName".to_string(), json!(card.server_name));
    map.insert(
        "phase".to_string(),
        json!(mcp_auth_phase_str(&card.phase)),
    );
    if matches!(card.phase, McpAuthPhase::Waiting) {
        if let Some(request) = &card.request {
            let mut request_map = Map::new();
            request_map.insert(
                "serverName".to_string(),
                json!(request
                    .server_name
                    .as_deref()
                    .unwrap_or(&card.server_name)),
            );
            request_map.insert("waitId".to_string(), json!(request.wait_id));
            request_map.insert(
                "authorizationUrl".to_string(),
                json!(request.authorization_url),
            );
            request_map.insert("expiresAt".to_string(), json!(request.expires_at));
            map.insert("request".to_string(), Value::Object(request_map));
        }
    }
    Value::Object(map)
}

fn tool_media_to_value(media: &ToolMedia) -> Value {
    let mut map = Map::new();
    map.insert("kind".to_string(), json!(media.kind));
    map.insert("url".to_string(), json!(media.url));
    if !media.path.is_empty() {
        map.insert("path".to_string(), json!(media.path));
    }
    if !media.name.is_empty() {
        map.insert("name".to_string(), json!(media.name));
    }
    if !media.mimeType.is_empty() {
        map.insert("mimeType".to_string(), json!(media.mimeType));
    }
    if media.bytes != 0.0 {
        map.insert("bytes".to_string(), json_number(media.bytes));
    }
    if !media.dimensions.is_empty() {
        map.insert("dimensions".to_string(), json!(media.dimensions));
    }
    if !media.fileId.is_empty() {
        map.insert("fileId".to_string(), json!(media.fileId));
    }
    if !media.sessionId.is_empty() {
        map.insert("sessionId".to_string(), json!(media.sessionId));
    }
    Value::Object(map)
}

fn tool_media_of(media: Option<&Value>, options: &ProjectionOptions) -> Option<ToolMedia> {
    let media = media?;
    let url = defined(media, "url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            let file_id = defined(media, "file_id").and_then(Value::as_str)?;
            options.session_media_url_opt(&options.sessionId, file_id)
        })?;
    let mut result = ToolMedia {
        kind: str_of(media, "kind").unwrap_or("").to_string(),
        url,
        path: String::new(),
        name: String::new(),
        mimeType: str_of(media, "media_type").unwrap_or("").to_string(),
        bytes: 0.0,
        dimensions: String::new(),
        fileId: String::new(),
        sessionId: String::new(),
    };
    if let Some(file_id) = defined(media, "file_id").and_then(Value::as_str) {
        result.fileId = file_id.to_string();
        result.sessionId = options.sessionId.clone();
    }
    Some(result)
}

fn notification_of(item: &Value) -> Value {
    let mut map = Map::new();
    map.insert(
        "id".to_string(),
        json!(str_of(item, "notification_id").unwrap_or("")),
    );
    map.insert(
        "type".to_string(),
        json!(str_of(item, "notification_type").unwrap_or("")),
    );
    let source = item.get("source").cloned().unwrap_or_else(|| json!({}));
    map.insert(
        "sourceKind".to_string(),
        json!(str_of(&source, "kind").unwrap_or("")),
    );
    map.insert(
        "sourceId".to_string(),
        json!(str_of(&source, "id").unwrap_or("")),
    );
    if let Some(value) = defined(item, "agent_id") {
        map.insert("agentId".to_string(), value.clone());
    }
    map.insert(
        "title".to_string(),
        json!(str_of(item, "title").unwrap_or("")),
    );
    map.insert(
        "severity".to_string(),
        json!(str_of(item, "severity").unwrap_or("")),
    );
    map.insert(
        "body".to_string(),
        json!(str_of(item, "body").unwrap_or("")),
    );
    if let Some(output) = defined(item, "output") {
        if let Some(file) = defined(output, "file") {
            let mut output_file = Map::new();
            output_file.insert("path".to_string(), file.clone());
            if let Some(bytes) = defined(output, "bytes") {
                output_file.insert("bytes".to_string(), bytes.clone());
            }
            map.insert(
                "outputFile".to_string(),
                Value::Object(output_file),
            );
        }
        if let Some(preview) = defined(output, "preview") {
            let mut output_preview = Map::new();
            output_preview.insert("text".to_string(), preview.clone());
            if let Some(bytes) = defined(output, "bytes") {
                output_preview.insert("bytes".to_string(), bytes.clone());
            }
            if let Some(truncated) = defined(output, "truncated") {
                output_preview.insert("truncated".to_string(), truncated.clone());
            }
            map.insert(
                "outputPreview".to_string(),
                Value::Object(output_preview),
            );
        }
    }
    if let Some(answer) = defined(item, "answer") {
        let mut answer_map = Map::new();
        let answers = answer
            .get("answers")
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        answer_map.insert("answers".to_string(), answers);
        answer_map.insert(
            "note".to_string(),
            defined(answer, "note").cloned().unwrap_or_else(|| json!("")),
        );
        map.insert(
            "questionAnswer".to_string(),
            Value::Object(answer_map),
        );
    }
    map.insert(
        "raw".to_string(),
        json!(serde_json::to_string_pretty(item).unwrap_or_default()),
    );
    Value::Object(map)
}

fn starts_round(items: &[Value], position: usize) -> bool {
    let before = nearest_step_index(items, position, -1);
    let after = nearest_step_index(items, position, 1);
    match (before, after) {
        (Some(left), Some(right)) => left != right,
        _ => true,
    }
}

fn nearest_step_index(
    items: &[Value],
    position: usize,
    direction: isize,
) -> Option<f64> {
    let mut index = position as isize + direction;
    while index >= 0 && (index as usize) < items.len() {
        if let Some(step_index) = items[index as usize]
            .get("step_index")
            .and_then(Value::as_f64)
        {
            return Some(step_index);
        }
        index += direction;
    }
    None
}

fn tool_call_of(item: &Value, options: &ProjectionOptions) -> Value {
    let name = str_of(item, "name").unwrap_or("");
    let normalized = normalize_tool_name(name);
    let ended = str_of(item, "status") == Some("ended");
    let outcome = str_of(item, "outcome");
    let completed = outcome == Some("completed");
    let result: Option<Value> = if ended {
        if completed {
            Some(
                defined(item, "output")
                    .cloned()
                    .unwrap_or_else(|| json!("")),
            )
        } else {
            Some(
                defined(item, "error")
                    .or_else(|| defined(item, "output"))
                    .cloned()
                    .unwrap_or_else(|| json!("")),
            )
        }
    } else {
        None
    };
    let output = normalize_tool_output(if ended {
        result.as_ref().unwrap()
    } else {
        item.get("output").unwrap_or(&Value::Null)
    });
    let refs = items_of(item, "agent_refs");
    let input = defined(item, "input")
        .cloned()
        .or_else(|| {
            if str_of(item, "stage") == Some("input") {
                defined(item, "input_text").cloned()
            } else {
                None
            }
        })
        .or_else(|| defined(item, "display").cloned())
        .unwrap_or_else(|| json!({}));
    let arg = match &input {
        Value::String(text) => text.clone(),
        _ => serde_json::to_string(&input).unwrap_or_else(|_| "null".to_string()),
    };
    let plan = if name == "ExitPlanMode" {
        plan_of(item)
    } else {
        None
    };
    let mut tool = Map::new();
    tool.insert("id".to_string(), json!(str_of(item, "item_id").unwrap_or("")));
    tool.insert("name".to_string(), json!(name));
    tool.insert("arg".to_string(), json!(arg));
    if let Some(card) = mcp_auth_card_of(item) {
        tool.insert("mcpAuth".to_string(), mcp_auth_card_to_value(&card));
    }
    let status = if !ended {
        "running"
    } else if outcome == Some("failed") {
        "error"
    } else if outcome == Some("interrupted") {
        "cancelled"
    } else {
        "ok"
    };
    tool.insert("status".to_string(), json!(status));
    let agent_id: Option<Value> = if normalized == "task" {
        let chosen = refs
            .iter()
            .find(|reference| str_of(reference, "role") != Some("member"))
            .or_else(|| refs.first());
        chosen
            .and_then(|reference| defined(reference, "agent_id"))
            .cloned()
    } else {
        None
    };
    let agent_id = agent_id.or_else(|| {
        agent_id_from_output(name, output.as_deref())
            .map(Value::String)
    });
    if let Some(agent_id) = agent_id {
        tool.insert("agentId".to_string(), agent_id);
    }
    if is_notify_user_tool(name) || normalized == "advisor" {
        if let Some(started_at) = defined(item, "started_at") {
            tool.insert("startedAt".to_string(), started_at.clone());
        }
    }
    if let Some(output) = &output {
        tool.insert("output".to_string(), json!(output));
    }
    if ended {
        if let Some(result_text) = tool_result_text(result.as_ref().unwrap()) {
            tool.insert("resultText".to_string(), json!(result_text));
        }
    }
    if let Some(note) = defined(item, "note") {
        tool.insert("note".to_string(), note.clone());
    }
    if ended && completed {
        let result_value = result.as_ref().unwrap();
        let media_result = if let Some(callback) = options.getSessionMediaUrl.clone() {
            let getter = move |session_id: &str, file_id: &str| callback(session_id, file_id);
            normalize_tool_media(
                name,
                result_value,
                Some(options.sessionId.as_str()),
                Some(&getter),
            )
        } else {
            normalize_tool_media(
                name,
                result_value,
                Some(options.sessionId.as_str()),
                None,
            )
        };
        let media = media_result.or_else(|| {
            let output_text = str_of(item, "output").unwrap_or("");
            let note = str_of(item, "note");
            let base = tool_media_of(
                item.get("media")
                    .and_then(Value::as_array)
                    .and_then(|media| media.first()),
                options,
            );
            with_read_media_details(name, base, output_text, note)
        });
        if let Some(media) = media {
            tool.insert("media".to_string(), tool_media_to_value(&media));
        }
    }
    let plan_path: Option<Value> = plan
        .as_ref()
        .and_then(|plan| defined(plan, "path"))
        .cloned()
        .or_else(|| {
            if name == "ExitPlanMode" && ended {
                parse_plan_saved_path(output.as_deref()).map(Value::String)
            } else {
                None
            }
        });
    if let Some(plan) = plan {
        tool.insert("plan".to_string(), plan);
    }
    if let Some(plan_path) = plan_path {
        tool.insert("planPath".to_string(), plan_path);
    }
    Value::Object(tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(first_is_opener: bool, id: &str) -> Value {
        let first = if first_is_opener {
            json!({ "type": "user_message", "placement": "opener" })
        } else {
            json!({ "type": "assistant_message" })
        };
        json!({ "turn_id": id, "items": [first] })
    }

    #[core::prelude::v1::test]
    fn compares_options_and_splits_segments() {
        let a = ProjectionOptions {
            sessionId: "s1".into(),
            swarmMode: Some(true),
            ..Default::default()
        };
        assert!(same_options(&a, &a.clone()));
        assert!(!same_options(
            &a,
            &ProjectionOptions {
                swarmMode: None,
                ..a.clone()
            }
        ));
        assert!(!same_options(
            &a,
            &ProjectionOptions {
                debugContext: Some(true),
                ..a.clone()
            }
        ));
        let segments = split_segments(&[
            turn(true, "t1"),
            turn(false, "t2"),
            turn(true, "t3"),
            turn(false, "t4"),
        ]);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].len(), 2);
        assert_eq!(segments[1].len(), 2);
        assert_eq!(segments[1][0]["turn_id"], json!("t3"));
        assert!(split_segments(&[]).is_empty());
    }

    #[core::prelude::v1::test]
    fn splits_segments_on_first_non_context_item() {
        let turn = json!({
            "turn_id": "t1",
            "items": [
                { "type": "model_context", "item_id": "c1" },
                { "type": "user_message", "item_id": "u1", "placement": "opener" }
            ]
        });
        let segments = split_segments(&[turn]);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0][0]["turn_id"], json!("t1"));
    }

    #[core::prelude::v1::test]
    fn builds_streaming_and_debug_metadata() {
        assert_eq!(streaming("running"), json!({ "streaming": true }));
        assert_eq!(streaming("completed"), json!({}));
        assert_eq!(
            debug_of(Some(json!({ "a": 1 }))),
            json!({ "debug": [{ "a": 1 }] })
        );
        assert_eq!(debug_of(None), json!({}));
        let a = json!({ "debug": [{ "x": 1 }] });
        let b = json!({ "debug": [{ "y": 2 }] });
        assert_eq!(
            merged_debug(&a, &b),
            json!({ "debug": [{ "x": 1 }, { "y": 2 }] })
        );
        assert_eq!(merged_debug(&json!({}), &json!({})), json!({}));
    }

    #[core::prelude::v1::test]
    fn merges_text_blocks_by_streaming_and_final() {
        let first = json!({ "kind": "text", "text": "a", "streaming": true });
        let second = json!({ "kind": "text", "text": "b", "streaming": true });
        let merged = merge_blocks(&[first.clone(), second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["text"], json!("a\nb"));
        let settled = json!({ "kind": "text", "text": "c", "streaming": false });
        assert_eq!(merge_blocks(&[first, settled]).len(), 2);
        let open = json!({ "kind": "text", "text": "a" });
        let fin = json!({ "kind": "text", "text": "b", "final": true });
        assert_eq!(merge_blocks(&[open, fin]).len(), 2);
    }

    #[core::prelude::v1::test]
    fn merges_thinking_blocks_and_their_timings() {
        let open = json!({ "kind": "thinking", "thinking": "a", "startedAt": "2026-01-01T00:00:00.000Z", "streaming": true });
        let continued = json!({ "kind": "thinking", "thinking": "b", "startedAt": "2026-01-01T00:00:02.000Z", "durationMs": 1000.0, "streaming": true });
        let merged = merge_blocks(&[open.clone(), continued]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["thinking"], json!("a\nb"));
        assert_eq!(merged[0]["startedAt"], json!("2026-01-01T00:00:00.000Z"));
        assert!(merged[0].get("durationMs").is_none());

        let a = json!({ "kind": "thinking", "thinking": "a", "startedAt": "2026-01-01T00:00:00.000Z", "durationMs": 1000.0 });
        let b = json!({ "kind": "thinking", "thinking": "b", "startedAt": "2026-01-01T00:00:01.000Z", "durationMs": 2000.0 });
        let merged = merge_thinking(&a, &b);
        assert_eq!(merged["startedAt"], json!("2026-01-01T00:00:00.000Z"));
        assert_eq!(merged["durationMs"], json!(3000));
        let plain = merge_thinking(
            &json!({ "kind": "thinking", "thinking": "a" }),
            &json!({ "kind": "thinking", "thinking": "b" }),
        );
        assert!(plain.get("startedAt").is_none());
        assert!(plain.get("durationMs").is_none());
    }

    const AT: &str = "2026-01-01T00:00:00.000Z";

    fn header(ordinal: i64, extra: Value) -> Value {
        let mut map = Map::new();
        map.insert("turn_id".into(), json!(format!("t{ordinal}")));
        map.insert("ordinal".into(), json!(ordinal));
        map.insert("turn_number".into(), json!(ordinal + 1));
        map.insert("kind".into(), json!("agent"));
        map.insert("status".into(), json!("ended"));
        map.insert("outcome".into(), json!("completed"));
        map.insert("started_at".into(), json!(AT));
        map.insert("steps".into(), json!([]));
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        Value::Object(map)
    }

    fn make_turn(ordinal: i64, items: Vec<Value>, extra: Value) -> Value {
        let mut turn = header(ordinal, extra);
        if let Some(object) = turn.as_object_mut() {
            object.insert("items".into(), Value::Array(items));
        }
        turn
    }

    fn opener(id: &str, text: &str, extra: Value) -> Value {
        let mut item = json!({
            "type": "user_message",
            "item_id": id,
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "prompt_ids": [id],
            "placement": "opener",
            "origin": { "kind": "user" },
            "text": text,
            "attachments": [],
            "skills": []
        });
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                item.as_object_mut().unwrap().insert(key.clone(), value.clone());
            }
        }
        item
    }

    fn answer(id: &str, text: &str, status: &str) -> Value {
        json!({
            "type": "assistant_message",
            "item_id": id,
            "status": status,
            "outcome": if status == "ended" { json!("completed") } else { Value::Null },
            "step_index": 1,
            "created_at": AT,
            "text": text
        })
    }

    fn reasoning(id: &str, text: &str, status: &str, extra: Value) -> Value {
        let mut item = json!({
            "type": "reasoning",
            "item_id": id,
            "status": status,
            "outcome": if status == "ended" { json!("completed") } else { Value::Null },
            "step_index": 1,
            "created_at": AT,
            "started_at": AT,
            "text": text
        });
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                item.as_object_mut().unwrap().insert(key.clone(), value.clone());
            }
        }
        item
    }

    fn tool(id: &str, extra: Value) -> Value {
        let mut item = json!({
            "type": "tool_call",
            "item_id": id,
            "status": "ended",
            "outcome": "completed",
            "step_index": 1,
            "created_at": AT,
            "started_at": AT,
            "name": "Bash",
            "input": { "command": "pnpm build" },
            "output": "ok"
        });
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                item.as_object_mut().unwrap().insert(key.clone(), value.clone());
            }
        }
        item
    }

    fn opts() -> ProjectionOptions {
        ProjectionOptions::new("session-1")
            .with_file_url(|id| format!("/files/{id}"))
            .with_session_media_url(|sid, id| format!("/sessions/{sid}/media/{id}"))
    }

    fn project(turns: &[Value]) -> Vec<Value> {
        conversation_to_turns(turns, &opts())
    }

    fn tools_of(turns: &[Value]) -> Vec<Value> {
        turns
            .iter()
            .flat_map(|turn| {
                turn.get("tools")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    }

    #[core::prelude::v1::test]
    fn projects_openers_reasoning_tools_and_answers() {
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "Check the build", json!({})),
                reasoning("r0", "thinking", "ended", json!({})),
                tool(
                    "call-1",
                    json!({ "agent_refs": [{ "agent_id": "sub-1", "role": "member", "swarm_index": 0 }] }),
                ),
                answer("a0", "Build passed", "ended"),
            ],
            json!({ "turn_number": 7 }),
        )]);
        assert_eq!(
            turns.iter().map(|t| t["role"].as_str().unwrap()).collect::<Vec<_>>(),
            vec!["user", "assistant"]
        );
        assert_eq!(turns[0]["text"], json!("Check the build"));
        assert_eq!(turns[0]["promptIds"], json!(["p0"]));
        assert_eq!(turns[1]["daemonTurnId"], json!(7));
        assert_eq!(turns[1]["forkTurnIndex"], json!(7));
        assert_eq!(turns[1]["daemonTurnState"], json!("completed"));
        assert_eq!(turns[1]["thinking"], json!("thinking"));
        assert_eq!(turns[1]["sourceTurnId"], json!("t0"));
        let tools = tools_of(&turns);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], json!("Bash"));
        assert_eq!(tools[0]["status"], json!("ok"));
        assert_eq!(tools[0]["output"], json!(["ok"]));
    }

    #[core::prelude::v1::test]
    fn projects_tool_states_and_swarm_rejection() {
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "run them", json!({})),
                tool("ok-1", json!({})),
                tool(
                    "failed-1",
                    json!({ "outcome": "failed", "output": Value::Null, "error": "exit code 2" }),
                ),
                tool(
                    "stopped-1",
                    json!({ "outcome": "interrupted", "output": Value::Null, "error": "partial line\nInterrupted by user" }),
                ),
                tool(
                    "swarm-rejected",
                    json!({
                        "name": "AgentSwarm",
                        "outcome": "failed",
                        "output": Value::Null,
                        "error": "Swarm mode is off, so AgentSwarm did not run and no subagents were started."
                    }),
                ),
            ],
            json!({ "outcome": "interrupted", "end_reason": "user_cancelled" }),
        )]);
        let tools = tools_of(&turns);
        let listed: Vec<(String, String, Value, Value)> = tools
            .iter()
            .map(|t| {
                (
                    t["id"].as_str().unwrap().to_string(),
                    t["status"].as_str().unwrap().to_string(),
                    t["output"].clone(),
                    t["resultText"].clone(),
                )
            })
            .collect();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].0, "ok-1");
        assert_eq!(listed[0].1, "ok");
        assert_eq!(listed[1].1, "error");
        assert_eq!(listed[1].2, json!(["exit code 2"]));
        assert_eq!(listed[2].1, "cancelled");
        assert_eq!(
            listed[2].3,
            json!("partial line\nInterrupted by user")
        );
    }

    #[core::prelude::v1::test]
    fn projects_user_attachments_skills_and_metadata() {
        let composer = json!({ "kimi_code_composer": { "version": 1 } });
        let turns = project(&[make_turn(
            0,
            vec![opener(
                "p0",
                "compare [notes](kimi-code-composer://attachments/1) with this",
                json!({
                    "attachments": [
                        { "kind": "file", "file_id": "f_doc", "name": "notes.md", "media_type": "text/markdown", "ordinal": 1 },
                        { "kind": "image", "file_id": "f_img", "name": "shot.png", "media_type": "image/png", "ordinal": 2 },
                        { "kind": "image", "url": "data:image/png;base64,AAAA", "ordinal": 3 },
                        { "kind": "video", "file_id": "f_vid", "name": "clip.mp4", "ordinal": 4 }
                    ],
                    "skills": [{ "name": "review", "path": "/work/B/review/SKILL.md", "args": "src" }],
                    "metadata": composer
                }),
            )],
            json!({}),
        )]);
        let user = &turns[0];
        assert_eq!(user["clientMetadata"], json!([composer]));
        assert_eq!(
            user["skillActivations"],
            json!([{ "name": "review", "path": "/work/B/review/SKILL.md", "args": "src" }])
        );
        let attachments: Vec<(String, String)> = user["attachments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                (
                    a["kind"].as_str().unwrap().to_string(),
                    a["url"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(
            attachments,
            vec![
                ("image".into(), "/sessions/session-1/media/f_img".into()),
                ("image".into(), "data:image/png;base64,AAAA".into()),
                ("video".into(), "/sessions/session-1/media/f_vid".into())
            ]
        );
        let inline_file = user["inlineAttachments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == json!("file"))
            .unwrap();
        assert_eq!(inline_file["url"], json!("/files/f_doc"));
        assert_eq!(inline_file["name"], json!("notes.md"));
    }

    #[core::prelude::v1::test]
    fn projects_origins_hidden_inputs_and_numbers() {
        let turns = project(&[
            make_turn(
                0,
                vec![
                    opener(
                        "p0",
                        "",
                        json!({ "origin": { "kind": "skill", "name": "review", "path": "/work/B/review/SKILL.md", "args": "src/api" } }),
                    ),
                    opener(
                        "p1",
                        "expanded command",
                        json!({ "origin": { "kind": "plugin_command", "plugin_id": "gh", "command": "pr", "args": "42" } }),
                    ),
                    opener(
                        "p2",
                        "run the nightly report",
                        json!({
                            "prompt_ids": [],
                            "origin": { "kind": "cron", "job_id": "job-1", "schedule": "0 9 * * *", "recurring": true, "coalesced_count": 2, "stale": false }
                        }),
                    ),
                    opener(
                        "p3",
                        "",
                        json!({ "prompt_ids": [], "origin": { "kind": "goal" } }),
                    ),
                    answer("a3", "continuing the goal", "ended"),
                ],
                json!({ "turn_number": 1 }),
            ),
            make_turn(
                1,
                vec![
                    opener("h1", "", json!({ "prompt_ids": [], "origin": { "kind": "hook", "hook_event": "SessionStart" } })),
                    answer("a1", "after hook", "ended"),
                ],
                json!({ "turn_number": 2 }),
            ),
            make_turn(
                2,
                vec![
                    opener("s4", "Investigate the bug", json!({ "prompt_ids": [], "origin": { "kind": "system" } })),
                ],
                json!({ "turn_number": 3 }),
            ),
        ]);
        let roles: Vec<&str> = turns
            .iter()
            .map(|t| t["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            vec![
                "user",
                "user",
                "cron",
                "goal",
                "assistant",
                "assistant",
                "user"
            ]
        );
        assert_eq!(turns[0]["text"], json!("src/api"));
        assert_eq!(turns[0]["skillActivation"]["name"], json!("review"));
        assert_eq!(turns[1]["pluginCommand"]["pluginId"], json!("gh"));
        assert_eq!(turns[1]["pluginCommand"]["commandName"], json!("pr"));
        assert_eq!(turns[2]["cron"]["jobId"], json!("job-1"));
        assert_eq!(turns[2]["cron"]["coalescedCount"], json!(2));
        assert_eq!(turns[3]["role"], json!("goal"));
        assert_eq!(turns[3]["text"], json!(""));
        assert_eq!(turns[4]["goalContinuation"], json!(true));
        assert_eq!(turns[4]["text"], json!("continuing the goal"));
        assert_eq!(turns[5]["text"], json!("after hook"));
        assert_eq!(turns[6]["text"], json!("Investigate the bug"));
        assert!(turns[6].get("undoTurnId").is_none());
    }

    #[core::prelude::v1::test]
    fn projects_pending_prompts() {
        let bubble = pending_prompt_turn(
            &json!({
                "id": "msg_opt_1",
                "sessionId": "session-1",
                "role": "user",
                "createdAt": AT,
                "content": [
                    { "type": "text", "text": "see [notes](kimi-code-composer://attachments/1)" },
                    { "type": "file", "fileId": "f_doc", "name": "notes.md", "mediaType": "text/markdown", "size": 4 },
                    { "type": "image", "source": { "kind": "sessionMedia", "fileId": "f_img" } }
                ],
                "metadata": { "kimiWeb.promptId": "p_new", "kimiWeb.steered": true, "kimiWeb.steerPhase": "accepted" }
            }),
            3.0,
            &opts(),
        );
        assert_eq!(bubble["no"], json!(3));
        assert_eq!(bubble["steered"], json!(true));
        assert_eq!(bubble["steerPhase"], json!("accepted"));
        assert_eq!(bubble["promptIds"], json!(["p_new"]));
        let attachments = bubble["attachments"].as_array().unwrap();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0]["kind"], json!("image"));
        assert_eq!(attachments[0]["url"], json!("/sessions/session-1/media/f_img"));
        assert_eq!(attachments[0]["mediaOrdinal"], json!(1));
        let inline = &bubble["inlineAttachments"].as_array().unwrap()[0];
        assert_eq!(inline["kind"], json!("file"));
        assert_eq!(inline["url"], json!("/files/f_doc"));
        assert_eq!(inline["size"], json!(4));
    }

    #[core::prelude::v1::test]
    fn projects_turn_error_retry_and_plans() {
        let failed = make_turn(
            0,
            vec![],
            json!({
                "outcome": "failed",
                "end_reason": "user_cancelled",
                "error": { "code": "provider.api_error", "message": "boom", "name": "APIError", "retryable": true, "status_code": 500, "request_id": "req-1", "provider_error_code": "E1" }
            }),
        );
        let error = conversation_turn_error(Some(&failed)).unwrap();
        assert_eq!(error["code"], json!("provider.api_error"));
        assert_eq!(error["statusCode"], json!(500));
        assert_eq!(error["requestId"], json!("req-1"));
        assert_eq!(error["endReason"], json!("user_cancelled"));

        let retrying = json!({
            "turn_id": "t0",
            "status": "running",
            "ordinal": 0,
            "kind": "agent",
            "started_at": AT,
            "steps": [],
            "items": [],
            "retry": {
                "attempt": 1,
                "next_attempt": 2,
                "max_attempts": 3,
                "delay_ms": 4000,
                "error": { "name": "APIError", "message": "boom", "status_code": 500 }
            }
        });
        let retry = conversation_turn_retry(Some(&retrying)).unwrap();
        assert_eq!(retry["failedAttempt"], json!(1));
        assert_eq!(retry["nextAttempt"], json!(2));
        assert_eq!(retry["delayMs"], json!(4000));
        assert_eq!(retry["errorName"], json!("APIError"));
        assert!(conversation_turn_retry(Some(&failed)).is_none());
        assert!(conversation_turn_error(None).is_none());
    }

    #[core::prelude::v1::test]
    fn caches_segments_and_renumbers_when_older_pages_arrive() {
        let mut projector = create_conversation_projector();
        let options = ProjectionOptions::new("s");
        let first = make_turn(
            0,
            vec![opener("p0", "one", json!({})), answer("a0", "first", "ended")],
            json!({}),
        );
        let second = make_turn(
            1,
            vec![opener("p1", "two", json!({})), answer("a1", "x", "running")],
            json!({ "status": "running", "outcome": Value::Null, "turn_number": Value::Null }),
        );
        let before = projector.project(&[first.clone(), second.clone()], &options);
        let after = projector.project(&[first.clone(), second.clone()], &options);
        assert_eq!(before, after);
        let changed = projector.project(
            &[
                first.clone(),
                make_turn(
                    1,
                    vec![opener("p1", "two", json!({})), answer("a1", "xy", "running")],
                    json!({ "status": "running", "outcome": Value::Null, "turn_number": Value::Null }),
                ),
            ],
            &options,
        );
        assert_eq!(changed.len(), 4);
        assert_eq!(changed[1]["text"], json!("first"));
        assert_eq!(changed[3]["text"], json!("xy"));
        assert_eq!(
            projector
                .project(&[second.clone()], &options)
                .iter()
                .map(|t| t["no"].clone())
                .collect::<Vec<_>>(),
            vec![json!(1), json!(2)]
        );
        assert_eq!(
            projector
                .project(&[first, second], &options)
                .iter()
                .map(|t| t["no"].clone())
                .collect::<Vec<_>>(),
            vec![json!(1), json!(2), json!(3), json!(4)]
        );
    }

    #[core::prelude::v1::test]
    fn projects_debug_context_cues() {
        let turns = project(&[
            make_turn(
                0,
                vec![
                    json!({ "type": "model_context", "item_id": "ctx_0", "status": "ended", "created_at": AT, "source": "reminder", "text": "session start", "name": "session_start" }),
                    opener("p0", "hello", json!({})),
                    json!({ "type": "model_context", "item_id": "ctx_1", "status": "ended", "created_at": AT, "source": "skill", "name": "review", "path": "/home/example/skills/review", "text": "skill body" }),
                    answer("a0", "loading", "ended"),
                    json!({ "type": "model_context", "item_id": "ctx_2", "status": "ended", "created_at": AT, "source": "tool_schema", "text": "<tools_added>Lookup</tools_added>", "tools": [{ "name": "Lookup", "description": "Look up a value.", "parameters": {} }] }),
                    answer("a1", "done", "ended"),
                ],
                json!({}),
            ),
        ]);
        // debugContext is off by default: model context is not projected.
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1]["blocks"].as_array().unwrap().len(), 1);
        assert_eq!(turns[1]["blocks"][0]["text"], json!("loading\ndone"));

        let debug_turns = conversation_to_turns(
            &[make_turn(
                0,
                vec![
                    json!({ "type": "model_context", "item_id": "ctx_0", "status": "ended", "created_at": AT, "source": "reminder", "text": "session start", "name": "session_start" }),
                    opener("p0", "hello", json!({})),
                    json!({ "type": "model_context", "item_id": "ctx_1", "status": "ended", "created_at": AT, "source": "skill", "name": "review", "path": "/home/example/skills/review", "text": "skill body" }),
                    answer("a0", "loading", "ended"),
                    json!({ "type": "model_context", "item_id": "ctx_2", "status": "ended", "created_at": AT, "source": "tool_schema", "text": "<tools_added>Lookup</tools_added>", "tools": [{ "name": "Lookup", "description": "Look up a value.", "parameters": {} }] }),
                    answer("a1", "done", "ended"),
                ],
                json!({}),
            )],
            &ProjectionOptions {
                sessionId: "session-1".into(),
                debugContext: Some(true),
                ..Default::default()
            },
        );
        assert_eq!(debug_turns[0]["contextBefore"][0]["id"], json!("ctx_0"));
        assert_eq!(debug_turns[0]["contextAfter"][0]["id"], json!("ctx_1"));
        let blocks = debug_turns[1]["blocks"].as_array().unwrap();
        assert_eq!(
            blocks.iter().map(|b| b["kind"].as_str().unwrap()).collect::<Vec<_>>(),
            vec!["text", "context", "text"]
        );
        assert_eq!(blocks[1]["cue"]["id"], json!("ctx_2"));
    }

    #[core::prelude::v1::test]
    fn projects_notifications_and_compactions() {
        let notice = json!({
            "type": "notification",
            "item_id": "n1",
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "notification_id": "task:bash-1:failed",
            "title": "pnpm build",
            "body": "Background process failed with exit code 1.",
            "severity": "error",
            "notification_type": "task.failed",
            "source": { "kind": "background_task", "id": "bash-1" },
            "task_id": "bash-1",
            "output": { "preview": "error TS2304", "bytes": 4096, "truncated": true }
        });
        let compaction = json!({
            "type": "system",
            "kind": "compaction",
            "item_id": "c1",
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "trigger": "manual",
            "summary": "Summary",
            "tokens_before": 100,
            "tokens_after": 10
        });
        let turns = project(&[
            make_turn(
                0,
                vec![notice, compaction],
                json!({ "turn_number": 1 }),
            ),
        ]);
        let blocks = turns[0]["blocks"].as_array().unwrap();
        let notification = &blocks[0]["notification"];
        assert_eq!(notification["id"], json!("task:bash-1:failed"));
        assert_eq!(notification["sourceKind"], json!("background_task"));
        assert_eq!(notification["outputPreview"]["text"], json!("error TS2304"));
        assert_eq!(notification["createdAt"], json!(AT));
        assert!(notification["raw"].as_str().unwrap().contains("\"task_id\": \"bash-1\""));
        let divider = turns.last().unwrap();
        assert_eq!(divider["role"], json!("compaction"));
        assert_eq!(divider["text"], json!("Summary"));
        assert_eq!(divider["compaction"]["tokensBefore"], json!(100));
        assert_eq!(divider["no"], json!(2));
    }

    #[core::prelude::v1::test]
    fn projects_nested_plan_review_and_plan_paths() {
        let plan_display = |review: Value| {
            json!({
                "kind": "plan_review",
                "plan": "# Plan",
                "path": "/tmp/plan.md",
                "options": [{ "label": "A", "description": "Small change" }],
                "review": review
            })
        };
        let turns = [
            make_turn(
                0,
                vec![
                    opener("p0", "plan it", json!({})),
                    tool("plan-1", json!({ "name": "ExitPlanMode", "display": plan_display(json!({ "state": "rejected", "feedback": "Too broad" })) })),
                    tool("plan-2", json!({ "name": "ExitPlanMode", "display": plan_display(json!({ "state": "cancelled" })) })),
                    tool("plan-3", json!({ "name": "ExitPlanMode", "display": plan_display(json!({ "state": "approved", "selected_option": "A", "feedback": "Go" })) })),
                    tool("plan-4", json!({ "name": "ExitPlanMode", "status": "running", "outcome": Value::Null, "stage": "awaiting_approval", "interaction_id": "i-4", "display": plan_display(json!({ "state": "pending" })) })),
                    tool("plan-5", json!({ "name": "ExitPlanMode", "output": "Plan saved to: /tmp/fallback.md" })),
                ],
                json!({ "status": "running", "outcome": Value::Null }),
            ),
        ];
        let projected = project(&turns);
        let tools = tools_of(&projected);
        assert_eq!(tools[0]["planPath"], json!("/tmp/plan.md"));
        assert_eq!(tools[0]["plan"]["review"]["state"], json!("rejected"));
        assert_eq!(tools[0]["plan"]["review"]["feedback"], json!("Too broad"));
        assert_eq!(tools[3]["planPath"], json!("/tmp/plan.md"));
        assert_eq!(tools[4]["planPath"], json!("/tmp/fallback.md"));
        let plans = session_plans_of(&turns);
        assert_eq!(plans.len(), 4);
        assert_eq!(plans.get("plan-1").unwrap()["toolCallId"], json!("plan-1"));
        assert_eq!(
            plans.get("plan-1").unwrap()["review"]["feedback"],
            json!("Too broad")
        );
    }

    #[core::prelude::v1::test]
    fn reuses_goal_continuation_and_settles_final_texts() {
        let goal = opener("g0", "Continue", json!({ "prompt_ids": [], "origin": { "kind": "goal" } }));
        let waiting = project(&[make_turn(
            0,
            vec![goal.clone()],
            json!({ "status": "running", "outcome": Value::Null }),
        )]);
        assert_eq!(
            waiting.iter().map(|t| t["role"].as_str().unwrap()).collect::<Vec<_>>(),
            vec!["goal", "assistant"]
        );
        assert_eq!(waiting[1]["text"], json!(""));
        assert_eq!(waiting[1]["daemonTurnState"], json!("running"));
        assert!(waiting[1].get("blocks").is_none());

        let with_steer = project(&[make_turn(
            0,
            vec![goal, opener("p1", "stop", json!({ "placement": "steer" }))],
            json!({ "status": "running", "outcome": Value::Null }),
        )]);
        assert_eq!(
            with_steer.iter().map(|t| t["role"].as_str().unwrap()).collect::<Vec<_>>(),
            vec!["goal", "user"]
        );

        let between = project(&[make_turn(
            0,
            vec![
                opener("p0", "go", json!({})),
                answer("a0", "Waiting for the build.", "ended"),
                json!({ "type": "notification", "item_id": "n0", "status": "ended", "outcome": "completed", "created_at": AT, "notification_id": "n0", "notification_type": "task.completed", "source": { "kind": "background_task", "id": "b1" }, "title": "Done", "body": "done", "severity": "info" }),
                tool("c0", json!({ "step_index": 2 })),
                {
                    let mut item = answer("a1", "The build passed.", "ended");
                    item.as_object_mut().unwrap().insert("step_index".into(), json!(2));
                    item
                },
            ],
            json!({}),
        )]);
        let blocks = between[1]["blocks"].as_array().unwrap();
        let final_texts: Vec<&str> = blocks
            .iter()
            .filter(|b| b["kind"] == json!("text") && b["final"] == json!(true))
            .map(|b| b["text"].as_str().unwrap())
            .collect();
        assert_eq!(final_texts, vec!["Waiting for the build."]);
    }

    #[core::prelude::v1::test]
    fn projects_mcp_auth_cards_and_advisor_start_times() {
        let started = "2026-01-01T00:00:42.000Z";
        let display = json!({
            "kind": "generic",
            "summary": "Authenticate example",
            "detail": { "kind": "mcp_oauth", "serverName": "example" }
        });
        let waiting = tool(
            "auth-1",
            json!({
                "name": "mcp__example__authenticate",
                "status": "running",
                "outcome": Value::Null,
                "input": {},
                "stage": "executing",
                "display": display,
                "fields": {
                    "mcp.oauth.authorization_url": {
                        "serverName": "example",
                        "waitId": "wait-1",
                        "authorizationUrl": "https://example.test/authorize?state=test",
                        "expiresAt": 2_000_000_000_000i64
                    }
                }
            }),
        );
        let ended = tool(
            "auth-2",
            json!({
                "name": "mcp__example__authenticate",
                "status": "ended",
                "outcome": "completed",
                "input": {},
                "display": display,
                "output": "ok"
            }),
        );
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "look", json!({})),
                tool(
                    "advisor-1",
                    json!({ "name": "advisor", "input": {}, "started_at": started }),
                ),
                tool("bash-1", json!({ "started_at": started })),
                waiting,
                ended,
            ],
            json!({ "turn_number": 1 }),
        )]);
        let tools = tools_of(&turns);
        assert_eq!(tools[0]["startedAt"], json!(started));
        assert!(tools[1].get("startedAt").is_none());
        assert_eq!(tools[2]["mcpAuth"]["phase"], json!("waiting"));
        assert_eq!(tools[2]["mcpAuth"]["serverName"], json!("example"));
        assert_eq!(
            tools[2]["mcpAuth"]["request"],
            json!({
                "serverName": "example",
                "waitId": "wait-1",
                "authorizationUrl": "https://example.test/authorize?state=test",
                "expiresAt": 2_000_000_000_000i64
            })
        );
        assert_eq!(tools[3]["mcpAuth"]["phase"], json!("connected"));
        assert!(tools[3]["mcpAuth"].get("request").is_none());
    }

    #[core::prelude::v1::test]
    fn projects_read_and_mcp_tool_media_and_arguments() {
        let media = json!({ "kind": "image", "file_id": "f_1", "media_type": "image/png" });
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "Look at the screenshot", json!({})),
                tool(
                    "read-1",
                    json!({
                        "name": "ReadMediaFile",
                        "input": { "path": "/tmp/shot.png" },
                        "output": "<image path=\"/tmp/shot.png\"></image>",
                        "note": "Read image file. Mime type: image/png. Size: 123456 bytes. Original dimensions: 1920x1080 pixels.",
                        "media": [media]
                    }),
                ),
                tool(
                    "mcp-1",
                    json!({
                        "name": "mcp__screenshots__take",
                        "output": "Size: 99 bytes",
                        "media": [media]
                    }),
                ),
            ],
            json!({ "turn_number": 1 }),
        )]);
        let tools = tools_of(&turns);
        assert_eq!(tools[0]["resultText"], json!(""));
        assert_eq!(tools[0]["media"]["kind"], json!("image"));
        assert_eq!(
            tools[0]["media"]["url"],
            json!("/sessions/session-1/media/f_1")
        );
        assert_eq!(tools[0]["media"]["path"], json!("/tmp/shot.png"));
        assert_eq!(tools[0]["media"]["bytes"], json!(123456));
        assert_eq!(tools[0]["media"]["dimensions"], json!("1920x1080"));
        assert_eq!(
            tools[1]["media"],
            json!({
                "kind": "image",
                "url": "/sessions/session-1/media/f_1",
                "mimeType": "image/png",
                "fileId": "f_1",
                "sessionId": "session-1"
            })
        );

        let typing = json!({
            "status": "running",
            "outcome": Value::Null,
            "input": Value::Null,
            "output": Value::Null,
            "stage": "input",
            "input_text": "{\"command\":\"pn"
        });
        let streaming = json!({
            "status": "running",
            "outcome": Value::Null,
            "input": Value::Null,
            "output": Value::Null,
            "stage": "executing",
            "input_text": "{\"command\":\"pn",
            "display": { "kind": "command" }
        });
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "go", json!({})),
                tool("c0", typing),
                tool("c1", streaming),
                tool("c2", json!({ "input": { "command": "ls" } })),
                tool("c3", json!({ "input": "plain text" })),
                tool("c4", json!({ "input": Value::Null })),
            ],
            json!({ "status": "running", "outcome": Value::Null }),
        )]);
        let tools = tools_of(&turns);
        assert_eq!(tools[0]["arg"], json!("{\"command\":\"pn"));
        assert_eq!(tools[1]["arg"], json!("{\"kind\":\"command\"}"));
        assert_eq!(tools[2]["arg"], json!("{\"command\":\"ls\"}"));
        assert_eq!(tools[3]["arg"], json!("plain text"));
        assert_eq!(tools[4]["arg"], json!("{}"));
    }

    #[core::prelude::v1::test]
    fn projects_pending_prompt_skill_and_image_sources() {
        let base = json!({ "sessionId": "s", "role": "user", "createdAt": AT, "content": [] });
        let mut single = base.clone();
        single.as_object_mut().unwrap().insert("id".into(), json!("single"));
        single.as_object_mut().unwrap().insert(
            "metadata".into(),
            json!({
                "origin": {
                    "kind": "skill_activation",
                    "skillName": "review",
                    "skillPath": "/work/B/review/SKILL.md",
                    "skillArgs": "src"
                }
            }),
        );
        let bubble = pending_prompt_turn(&single, 1.0, &ProjectionOptions::new("s"));
        assert_eq!(
            bubble["skillActivation"],
            json!({
                "name": "review",
                "path": "/work/B/review/SKILL.md",
                "args": "src"
            })
        );
        assert_eq!(bubble["text"], json!("src"));

        let mut bundled = base;
        bundled.as_object_mut().unwrap().insert("id".into(), json!("bundled"));
        bundled.as_object_mut().unwrap().insert(
            "metadata".into(),
            json!({
                "origin": {
                    "kind": "user",
                    "skillActivations": [
                        { "skillName": "review", "skillPath": "/work/A/review/SKILL.md" },
                        { "skillName": "review", "skillPath": "/work/B/review/SKILL.md" }
                    ]
                }
            }),
        );
        let bubble = pending_prompt_turn(&bundled, 2.0, &ProjectionOptions::new("s"));
        assert_eq!(
            bubble["skillActivations"],
            json!([
                { "name": "review", "path": "/work/A/review/SKILL.md" },
                { "name": "review", "path": "/work/B/review/SKILL.md" }
            ])
        );

        let bubble = pending_prompt_turn(
            &json!({
                "id": "m2",
                "sessionId": "session-1",
                "role": "user",
                "createdAt": AT,
                "content": [
                    { "type": "image", "source": { "kind": "url", "url": "https://example.test/a.png" }, "name": "a.png" },
                    { "type": "image", "source": { "kind": "base64", "mediaType": "image/png", "data": "AAAA" }, "name": "b.png" },
                    { "type": "video", "source": { "kind": "file", "fileId": "f_clip" }, "name": "c.mp4" },
                    { "type": "file", "fileId": "f_img", "name": "d.png", "mediaType": "image/png", "size": 1 },
                    { "type": "file", "fileId": "f_vid", "name": "e.mp4", "mediaType": "video/mp4", "size": 2 },
                    { "type": "file", "fileId": "f_doc", "name": "f.txt", "mediaType": "text/plain", "size": 3 },
                    { "type": "file", "fileId": "f_raw", "name": "g", "mediaType": "", "size": 4 }
                ],
                "metadata": {}
            }),
            1.0,
            &opts(),
        );
        let attachments = bubble["attachments"].as_array().unwrap();
        assert_eq!(attachments.len(), 7);
        assert_eq!(
            attachments[0],
            json!({ "kind": "image", "url": "https://example.test/a.png", "name": "a.png", "mediaOrdinal": 1 })
        );
        assert_eq!(
            attachments[1],
            json!({ "kind": "image", "url": "data:image/png;base64,AAAA", "name": "b.png", "mediaOrdinal": 2 })
        );
        assert_eq!(attachments[2]["url"], json!("/files/f_clip"));
        assert_eq!(attachments[2]["mediaOrdinal"], json!(3));
        assert_eq!(attachments[3]["kind"], json!("image"));
        assert_eq!(attachments[3]["url"], json!("/files/f_img"));
        assert_eq!(attachments[3]["mediaOrdinal"], json!(4));
        assert_eq!(attachments[4]["kind"], json!("video"));
        assert_eq!(attachments[4]["mediaOrdinal"], json!(5));
        assert_eq!(attachments[5]["kind"], json!("file"));
        assert!(attachments[5].get("mediaOrdinal").is_none());
        assert_eq!(attachments[5]["mediaType"], json!("text/plain"));
        assert_eq!(attachments[6]["kind"], json!("file"));
        assert!(attachments[6].get("mediaType").is_none());
        assert_eq!(attachments[6]["size"], json!(4));
    }

    #[core::prelude::v1::test]
    fn projects_reply_timing_and_compaction_errors_and_forks() {
        let live = |extra: Value| {
            project(&[make_turn(
                0,
                vec![opener("p0", "go", json!({})), extra],
                json!({ "status": "running", "outcome": Value::Null }),
            )])
            .remove(1)
        };
        let live_tool = live(tool(
            "c0",
            json!({ "started_at": "2026-01-01T00:00:02.000Z", "status": "running", "outcome": Value::Null, "output": Value::Null }),
        ));
        assert_eq!(live_tool["endedAt"], json!("2026-01-01T00:00:02.000Z"));

        let turn = make_turn(
            0,
            vec![
                opener("p0", "go", json!({})),
                answer("a0", "first", "ended"),
                json!({
                    "type": "assistant_message",
                    "item_id": "a1",
                    "status": "ended",
                    "outcome": "completed",
                    "step_index": 1,
                    "created_at": "2026-01-01T00:00:04.000Z",
                    "text": "second"
                }),
            ],
            json!({ "duration_ms": 9000 }),
        );
        let projected = project(&[turn]);
        assert_eq!(projected[1]["durationMs"], json!(9000));
        assert_eq!(projected[1]["endedAt"], json!("2026-01-01T00:00:04.000Z"));

        let compaction = json!({
            "type": "system",
            "kind": "compaction",
            "item_id": "c0",
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "trigger": "auto",
            "error": { "code": "provider.api_error", "message": "boom", "status_code": 500, "request_id": "req-1" }
        });
        let divider = project(&[make_turn(0, vec![compaction], json!({ "turn_number": Value::Null }))]);
        assert_eq!(
            divider[0]["compaction"]["error"],
            json!({
                "code": "provider.api_error",
                "message": "boom",
                "statusCode": 500,
                "requestId": "req-1"
            })
        );

        let boundary = make_turn(
            0,
            vec![json!({
                "type": "system",
                "kind": "fork_boundary",
                "item_id": "fork-0",
                "status": "ended",
                "outcome": "completed",
                "created_at": AT,
                "source": "btw",
                "forked_from": { "agent_id": "main" }
            })],
            json!({ "turn_number": Value::Null, "kind": "system" }),
        );
        let own = [
            make_turn(
                1,
                vec![opener("p1", "side question", json!({})), answer("a1", "side answer", "ended")],
                json!({}),
            ),
            make_turn(
                2,
                vec![opener("p2", "follow-up", json!({})), answer("a2", "more", "ended")],
                json!({}),
            ),
        ];
        let mut forked_input = vec![boundary];
        forked_input.extend(own.iter().cloned());
        assert_eq!(project(&forked_input), project(&own));

        assert!(!hides_rejected_swarm_call(
            &tool(
                "swarm-invalid",
                json!({
                    "name": "AgentSwarm",
                    "outcome": "failed",
                    "output": Value::Null,
                    "error": "AgentSwarm requires at least 2 items unless resume_agent_ids is provided."
                }),
            ),
            None,
        ));
        assert!(!hides_rejected_swarm_call(
            &tool(
                "swarm-cancelled",
                json!({ "name": "AgentSwarm", "outcome": "interrupted", "output": Value::Null, "error": "Interrupted by user" }),
            ),
            None,
        ));
    }

    #[core::prelude::v1::test]
    fn projects_mixed_blocks_debug_on_hidden_parts_and_notification_rounds() {
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "go", json!({})),
                tool("c0", json!({ "debug": { "finish_reason": "tool_use" } })),
                reasoning("r1", "plan", "ended", json!({ "step_index": 2 })),
                json!({
                    "type": "assistant_message",
                    "item_id": "a1",
                    "status": "ended",
                    "outcome": "completed",
                    "step_index": 2,
                    "created_at": AT,
                    "text": "the answer"
                }),
                json!({
                    "type": "assistant_message",
                    "item_id": "a2",
                    "status": "ended",
                    "outcome": "completed",
                    "step_index": 2,
                    "created_at": AT,
                    "text": "",
                    "debug": { "finish_reason": "end_turn", "timing": { "first_token_ms": 300 } }
                }),
                json!({
                    "type": "assistant_message",
                    "item_id": "a3",
                    "status": "ended",
                    "outcome": "completed",
                    "step_index": 3,
                    "created_at": AT,
                    "text": "",
                    "debug": { "finish_reason": "error" }
                }),
            ],
            json!({ "turn_number": 1 }),
        )]);
        let blocks = turns[1]["blocks"].as_array().unwrap();
        assert_eq!(
            blocks
                .iter()
                .map(|block| block["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["tool", "thinking", "text"]
        );
        assert_eq!(
            blocks[0]["debug"],
            json!([{ "finish_reason": "tool_use" }])
        );
        assert!(blocks[1].get("debug").is_none());
        assert_eq!(
            blocks[2]["debug"],
            json!([{ "finish_reason": "end_turn", "timing": { "first_token_ms": 300 } }])
        );

        let notification = json!({
            "type": "notification",
            "item_id": "n0",
            "status": "ended",
            "outcome": "completed",
            "created_at": AT,
            "notification_id": "task:b1:completed",
            "notification_type": "task.completed",
            "source": { "kind": "background_task", "id": "b1" },
            "title": "Done",
            "body": "done",
            "severity": "info"
        });
        let turns = project(&[make_turn(
            0,
            vec![
                opener("p0", "go", json!({})),
                answer("a0", "Let me look.", "ended"),
                notification.clone(),
                notification,
                tool("c0", json!({})),
            ],
            json!({}),
        )]);
        let blocks = turns[1]["blocks"].as_array().unwrap();
        assert_eq!(
            blocks
                .iter()
                .map(|block| block["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["text", "notification", "notification", "tool"]
        );
        assert!(blocks[0].get("final").is_none());
    }

    #[core::prelude::v1::test]
    fn supports_live_thinking_anchors_and_forget() {
        let mut projector = create_conversation_projector();
        let options = ProjectionOptions::new("s");
        let turns = [make_turn(
            0,
            vec![
                opener("p0", "hi", json!({})),
                reasoning(
                    "r0",
                    "thinking",
                    "running",
                    json!({ "started_at": "2020-01-01T00:00:00.000Z" }),
                ),
            ],
            json!({ "status": "running", "outcome": Value::Null }),
        )];
        let first = projector.project_at_ms(&turns, &options, 1_767_225_600_000);
        let started = first[1]["blocks"][0]["startedAt"].as_str().unwrap().to_string();
        assert_eq!(started, "2026-01-01T00:00:00.000Z");
        let second = projector.project_at_ms(&turns, &options, 1_767_225_630_000);
        assert_eq!(second[1]["blocks"][0]["startedAt"], json!(started));
        projector.forget("s");
        let changed = [make_turn(
            0,
            vec![
                opener("p0", "hi", json!({})),
                reasoning(
                    "r0",
                    "thinking again",
                    "running",
                    json!({ "started_at": "2020-01-01T00:00:00.000Z" }),
                ),
            ],
            json!({ "status": "running", "outcome": Value::Null }),
        )];
        let third = projector.project_at_ms(&changed, &options, 1_767_225_645_000);
        assert_eq!(
            third[1]["blocks"][0]["startedAt"],
            json!("2026-01-01T00:00:45.000Z")
        );
    }
}
