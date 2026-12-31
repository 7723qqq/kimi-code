//! Port of `packages/app-components/src/chatTurnRendering.ts` (454 lines).
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use serde_json::{json, Map, Value};

use crate::packages::app_composer::src::features::mention::skillActivation::{
    skill_activations_bubble_text, SkillActivationRef,
};
use crate::packages::app_composer::src::model::inlineLinks::strip_attachment_links;
use crate::packages::app_core::src::api::types::TurnFileHistoryChange;
use crate::packages::app_core::src::client::types::{
    ChatTurn, ToolCall, TurnFileChange,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalize_tool_name;
use crate::packages::app_core::src::lib::notify_user::is_notify_user_tool;

pub const TS_SOURCE: &str = "packages/app-components/src/chatTurnRendering.ts";
pub const TS_LINES: usize = 454;

pub const TS_FUNCTIONS: &[&str] = &[
    "userTurnDisplayText",
    "canCopyUserTurn",
    "estimateUserTurnHeight",
    "turnBlocks",
    "streamingTailIndex",
    "turnInteractionParked",
    "activityRunTailIndex",
    "turnHasOutput",
    "continuationChains",
    "latestSettledDaemonTurnIds",
    "mergeChainFileChanges",
    "rendersProgressRow",
    "latestNotifyToolCallId",
    "assistantRenderBlocks",
    "splitAssistantFold",
    "flattenAssistantFold",
    "turnActivitySeedMs",
    "isoMs",
    "turnWorkMs",
    "turnFinalText",
    "turnVisibleFinalText",
    "turnToMarkdown",
    "turnTocTitle",
    "toolStackKey",
    "renderBlockKey",
    "normalizePathKey",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AssistantFold", "interface"),
    ("ToolStackItem", "type"),
    ("RequestDebugs", "type"),
    ("ActivityItem", "type"),
    ("AssistantRenderBlock", "type"),
    ("TurnWorkState", "type"),
    ("userTurnDisplayText", "function"),
    ("canCopyUserTurn", "function"),
    ("estimateUserTurnHeight", "function"),
    ("turnBlocks", "function"),
    ("streamingTailIndex", "function"),
    ("turnInteractionParked", "function"),
    ("activityRunTailIndex", "function"),
    ("turnHasOutput", "function"),
    ("continuationChains", "function"),
    ("latestSettledDaemonTurnIds", "function"),
    ("mergeChainFileChanges", "function"),
    ("rendersProgressRow", "function"),
    ("latestNotifyToolCallId", "function"),
    ("assistantRenderBlocks", "function"),
    ("splitAssistantFold", "function"),
    ("flattenAssistantFold", "function"),
    ("turnActivitySeedMs", "function"),
    ("isoMs", "function"),
    ("turnWorkMs", "function"),
    ("turnFinalText", "function"),
    ("turnVisibleFinalText", "function"),
    ("turnToMarkdown", "function"),
    ("turnTocTitle", "function"),
    ("toolStackKey", "function"),
    ("renderBlockKey", "function"),
    ("normalizePathKey", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssistantFold {
    pub folded: Vec<AssistantRenderBlock>,
    pub visible: Vec<AssistantRenderBlock>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolStackItem {
    pub tool: ToolCall,
    pub source_index: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestDebugs {
    pub debug: Option<Vec<Value>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActivityItem {
    Thinking {
        thinking: String,
        started_at: Option<String>,
        duration_ms: Option<f64>,
        source_index: i64,
        debug: Option<Vec<Value>>,
    },
    Tool {
        tool: ToolCall,
        source_index: i64,
        debug: Option<Vec<Value>>,
    },
}

impl Default for ActivityItem {
    fn default() -> Self {
        ActivityItem::Tool {
            tool: Default::default(),
            source_index: 0,
            debug: None,
        }
    }
}

impl ActivityItem {
    pub fn kind(&self) -> &'static str {
        match self {
            ActivityItem::Thinking { .. } => "thinking",
            ActivityItem::Tool { .. } => "tool",
        }
    }

    pub fn source_index(&self) -> i64 {
        match self {
            ActivityItem::Thinking { source_index, .. } => *source_index,
            ActivityItem::Tool { source_index, .. } => *source_index,
        }
    }
}

pub type AssistantRenderBlock = Value;

#[derive(Clone, Debug, PartialEq)]
pub enum TurnWorkState {
    Live { now_ms: f64 },
    Settled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnWorkInput {
    pub start_ms: Option<f64>,
    pub ended_ms: Option<f64>,
    pub duration_ms: Option<f64>,
    pub state: TurnWorkState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnFileHistorySegment {
    pub turn_id: f64,
    pub changes: Vec<TurnFileHistoryChange>,
}

fn js_space_matches(ch: char) -> bool {
    ch.is_whitespace()
}

fn collapse_whitespace(text: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for ch in text.trim().chars() {
        if js_space_matches(ch) {
            pending = true;
        } else {
            if pending && !out.is_empty() {
                out.push(' ');
            }
            pending = false;
            out.push(ch);
        }
    }
    out
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn defined<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|item| !item.is_null())
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn parse_date_ms(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let bytes = value.as_bytes();
    let (date_part, time_part) = match value.find(['T', ' ']) {
        Some(index) => (&value[..index], Some(&value[index + 1..])),
        None => (value, None),
    };
    let date_bits: Vec<&str> = date_part.split('-').collect();
    if date_bits.len() != 3 {
        return None;
    }
    let year: i64 = date_bits[0].parse().ok()?;
    let month: i64 = date_bits[1].parse().ok()?;
    let day: i64 = date_bits[2].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut millis = 0i64;
    let mut offset_minutes = 0i64;
    if let Some(time_part) = time_part {
        let mut rest = time_part;
        let mut suffix = "Z";
        if let Some(index) = rest.find(['Z', '+']) {
            suffix = &rest[index..];
            rest = &rest[..index];
        } else if let Some(index) = rest.rfind('-') {
            if index > 0 {
                suffix = &rest[index..];
                rest = &rest[..index];
            }
        }
        let bits: Vec<&str> = rest.split(':').collect();
        if bits.len() < 2 || bits.len() > 3 {
            return None;
        }
        hour = bits[0].parse().ok()?;
        minute = bits[1].parse().ok()?;
        if hour > 24 || minute > 59 {
            return None;
        }
        if bits.len() == 3 {
            let sec = bits[2];
            if let Some(dot) = sec.find('.') {
                second = sec[..dot].parse().ok()?;
                let digits: String = sec[dot + 1..]
                    .chars()
                    .take_while(|ch| ch.is_ascii_digit())
                    .collect();
                if digits.is_empty() {
                    return None;
                }
                let padded = format!("{digits:0<3}");
                millis = padded[..3].parse().ok()?;
            } else {
                second = sec.parse().ok()?;
            }
        }
        if second > 60 {
            return None;
        }
        if suffix != "Z" && suffix != "z" {
            let sign = if suffix.starts_with('-') { -1 } else { 1 };
            let off = &suffix[1..];
            let off = off.replace(':', "");
            if off.len() != 4 || !off.chars().all(|ch| ch.is_ascii_digit()) {
                return None;
            }
            let off_h: i64 = off[..2].parse().ok()?;
            let off_m: i64 = off[2..].parse().ok()?;
            offset_minutes = sign * (off_h * 60 + off_m);
        } else if bytes.len() == 0 {
            return None;
        }
    }
    let year_adj = if month <= 2 { year - 1 } else { year };
    let era = if year_adj >= 0 { year_adj } else { year_adj - 399 } / 400;
    let yoe = year_adj - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let ms = (((days * 24 + hour) * 60 + minute) * 60 + second) * 1000
        + millis
        - offset_minutes * 60_000;
    Some(ms as f64)
}

pub fn iso_ms(value: Option<&str>) -> Option<f64> {
    parse_date_ms(value?)
}

pub fn turn_work_ms(input: &TurnWorkInput) -> Option<f64> {
    match input.state {
        TurnWorkState::Settled => {
            if let Some(duration) = input.duration_ms {
                return Some(duration.max(0.0));
            }
            match (input.start_ms, input.ended_ms) {
                (Some(start), Some(ended)) => Some((ended - start).max(0.0)),
                _ => None,
            }
        }
        TurnWorkState::Live { now_ms } => {
            input.start_ms.map(|start| (now_ms - start).max(0.0))
        }
    }
}

fn skill_activations_from_value(value: &Value) -> Vec<SkillActivationRef> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| SkillActivationRef {
            name: str_field(item, "name").unwrap_or("").to_string(),
            path: str_field(item, "path").unwrap_or("").to_string(),
            args: str_field(item, "args").unwrap_or("").to_string(),
        })
        .collect()
}

pub fn user_turn_display_text(turn: &ChatTurn) -> String {
    let activations = skill_activations_from_value(&turn.skillActivations);
    if !activations.is_empty() {
        return skill_activations_bubble_text(&activations, &turn.text);
    }
    turn.text.clone()
}

pub fn can_copy_user_turn(turn: &ChatTurn) -> bool {
    !user_turn_display_text(turn).trim().is_empty()
}

pub fn estimate_user_turn_height(
    text: Option<&str>,
    attachment_count: f64,
    expanded: bool,
    clamp_lines: f64,
) -> f64 {
    let length = text.map(utf16_len).unwrap_or(0) as f64;
    let lines = 1.0_f64.max((length / 50.0).ceil());
    let visible_lines = if expanded {
        lines
    } else {
        lines.min(clamp_lines)
    };
    60.0 + visible_lines * 24.0 + attachment_count * 32.0
}

fn tool_call_to_value(tool: &ToolCall) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), json!(tool.id));
    map.insert("name".to_string(), json!(tool.name));
    map.insert("arg".to_string(), json!(tool.arg));
    map.insert("status".to_string(), json!(tool.status));
    if !tool.agentId.is_empty() {
        map.insert("agentId".to_string(), json!(tool.agentId));
    }
    if !tool.startedAt.is_empty() {
        map.insert("startedAt".to_string(), json!(tool.startedAt));
    }
    if !tool.timing.is_empty() {
        map.insert("timing".to_string(), json!(tool.timing));
    }
    if !tool.output.is_empty() {
        map.insert("output".to_string(), json!(tool.output));
    }
    if !tool.resultText.is_empty() {
        map.insert("resultText".to_string(), json!(tool.resultText));
    }
    if !tool.note.is_empty() {
        map.insert("note".to_string(), json!(tool.note));
    }
    if !tool.defaultExpanded {
        // omitted when false
    } else {
        map.insert("defaultExpanded".to_string(), json!(true));
    }
    if !tool.planPath.is_empty() {
        map.insert("planPath".to_string(), json!(tool.planPath));
    }
    Value::Object(map)
}

pub fn turn_blocks(turn: &ChatTurn) -> Vec<Value> {
    if !turn.blocks.is_empty() {
        return turn.blocks.clone();
    }
    let mut blocks = Vec::new();
    if !turn.thinking.is_empty() {
        blocks.push(json!({ "kind": "thinking", "thinking": turn.thinking }));
    }
    let user_text = if turn.role == "user" {
        user_turn_display_text(turn)
    } else {
        turn.text.clone()
    };
    if !user_text.is_empty() {
        blocks.push(json!({ "kind": "text", "text": user_text }));
    }
    for tool in &turn.tools {
        blocks.push(json!({ "kind": "tool", "tool": tool_call_to_value(tool) }));
    }
    blocks
}

fn interaction_matches(interactions: &[Value], id: &str) -> bool {
    interactions.iter().any(|item| {
        str_field(item, "toolCallId").is_some_and(|candidate| candidate == id)
    })
}

fn block_kind(block: &Value) -> &str {
    str_field(block, "kind").unwrap_or("")
}

fn block_is_streaming(block: &Value) -> bool {
    block.get("streaming").and_then(Value::as_bool) == Some(true)
}

fn block_tool(block: &Value) -> Option<&Value> {
    block.get("tool").filter(|tool| tool.is_object())
}

fn block_tool_id(block: &Value) -> Option<&str> {
    block_tool(block).and_then(|tool| str_field(tool, "id"))
}

fn block_tool_status(block: &Value) -> Option<&str> {
    block_tool(block).and_then(|tool| str_field(tool, "status"))
}

fn block_tool_name(block: &Value) -> Option<&str> {
    block_tool(block).and_then(|tool| str_field(tool, "name"))
}

pub fn streaming_tail_index(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> Option<usize> {
    if Some(turn.id.as_str()) != live_turn_id {
        return None;
    }
    let blocks = turn_blocks(turn);
    let last = blocks.last()?;
    if !block_is_streaming(last) {
        return None;
    }
    if block_kind(last) == "thinking" && defined(last, "durationMs").is_some() {
        return None;
    }
    if block_kind(last) == "tool" && block_tool_status(last) == Some("running") {
        let Some(id) = block_tool_id(last) else {
            return Some(blocks.len() - 1);
        };
        if interaction_matches(approvals, id) || interaction_matches(questions, id) {
            return None;
        }
    }
    Some(blocks.len() - 1)
}

pub fn turn_interaction_parked(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> bool {
    if Some(turn.id.as_str()) != live_turn_id {
        return false;
    }
    let blocks = turn_blocks(turn);
    let Some(last) = blocks.last() else {
        return false;
    };
    if block_kind(last) == "thinking" {
        return defined(last, "durationMs").is_some()
            && (!approvals.is_empty() || !questions.is_empty());
    }
    if block_kind(last) != "tool" || block_tool_status(last) != Some("running") {
        return false;
    }
    let Some(id) = block_tool_id(last) else {
        return false;
    };
    interaction_matches(approvals, id) || interaction_matches(questions, id)
}

pub fn activity_run_tail_index(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> Option<usize> {
    if Some(turn.id.as_str()) != live_turn_id
        || turn_interaction_parked(turn, live_turn_id, approvals, questions)
    {
        return None;
    }
    let blocks = turn_blocks(turn);
    let last = blocks.last()?;
    let kind = block_kind(last);
    if kind != "thinking" && kind != "tool" {
        return None;
    }
    Some(blocks.len() - 1)
}

pub fn turn_has_output(turn: &ChatTurn) -> bool {
    turn_blocks(turn).iter().any(|block| match block_kind(block) {
        "thinking" => !str_field(block, "thinking").unwrap_or("").trim().is_empty(),
        "text" => !str_field(block, "text").unwrap_or("").trim().is_empty(),
        "tool" | "notification" | "context" => true,
        _ => false,
    })
}

pub fn continuation_chains(groups: &[Vec<ChatTurn>]) -> Vec<Vec<Vec<ChatTurn>>> {
    let mut chains: Vec<Vec<Vec<ChatTurn>>> = Vec::new();
    for group in groups {
        let continue_previous = chains
            .last()
            .and_then(|chain| chain.last())
            .and_then(|last_group| last_group.last())
            .and_then(|turn| turn.daemonTurnContinuation.as_deref())
            == Some("turn");
        if continue_previous {
            if let Some(chain) = chains.last_mut() {
                chain.push(group.clone());
            }
        } else {
            chains.push(vec![group.clone()]);
        }
    }
    chains
}

pub fn latest_settled_daemon_turn_ids(
    chains: &[Vec<Vec<ChatTurn>>],
    is_settled: &dyn Fn(&[ChatTurn]) -> bool,
    limit: usize,
) -> Vec<f64> {
    let mut ids = Vec::new();
    let mut settled_chains = 0usize;
    let mut index = chains.len();
    while index > 0 && settled_chains < limit {
        index -= 1;
        let chain = &chains[index];
        let Some(tail) = chain.last() else {
            continue;
        };
        let tail_end = tail.last().and_then(|turn| {
            turn.daemonTurnContinuation.as_deref()
        });
        if tail_end == Some("turn") || !is_settled(tail) {
            continue;
        }
        let mut chain_ids: Vec<f64> = Vec::new();
        for group in chain {
            if let Some(turn_id) = group.first().and_then(|turn| {
                (turn.daemonTurnId != 0.0).then_some(turn.daemonTurnId)
            }) {
                chain_ids.push(turn_id);
            }
        }
        if chain_ids.is_empty() {
            continue;
        }
        settled_chains += 1;
        for id in chain_ids.into_iter().rev() {
            ids.push(id);
        }
    }
    ids
}

pub fn merge_chain_file_changes(segments: &[TurnFileHistorySegment]) -> Vec<TurnFileChange> {
    let mut order: Vec<String> = Vec::new();
    let mut values: std::collections::HashMap<String, TurnFileChange> =
        std::collections::HashMap::new();
    for segment in segments {
        for change in &segment.changes {
            let key = normalizePathKey(&change.path);
            let value = TurnFileChange {
                path: change.path.clone(),
                added: change.additions,
                removed: change.deletions,
                binary: change.binary,
                oversize: change.oversize,
                status: change.status.clone(),
                daemonTurnId: segment.turn_id,
            };
            if !values.contains_key(&key) {
                order.push(key.clone());
            }
            values.insert(key, value);
        }
    }
    order
        .into_iter()
        .filter_map(|key| values.remove(&key))
        .collect()
}

pub fn renders_progress_row(block: &Value, notify_user_enabled: bool) -> bool {
    if !notify_user_enabled {
        return false;
    }
    let tool = block_tool(block);
    let Some(tool) = tool else {
        return false;
    };
    let status = str_field(tool, "status").unwrap_or("");
    let name = str_field(tool, "name").unwrap_or("");
    status != "error" && is_notify_user_tool(name)
}

pub fn latest_notify_tool_call_id(turns: &[ChatTurn]) -> Option<String> {
    for turn in turns.iter().rev() {
        let blocks = turn_blocks(turn);
        for block in blocks.iter().rev() {
            if block_kind(block) == "tool" && renders_progress_row(block, true) {
                return block_tool_id(block).map(str::to_string);
            }
        }
    }
    None
}

fn debug_into(object: &mut Map<String, Value>, block: &Value) {
    if let Some(debug) = defined(block, "debug") {
        object.insert("debug".to_string(), debug.clone());
    }
}

fn block_source_index(block: &Value) -> i64 {
    block
        .get("sourceIndex")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

pub fn assistant_render_blocks(
    turn: &ChatTurn,
    notify_user_enabled: Option<bool>,
) -> Vec<AssistantRenderBlock> {
    let blocks = turn_blocks(turn);
    let enabled = notify_user_enabled.unwrap_or(true);
    let mut rendered: Vec<Value> = Vec::new();
    let mut run: Vec<Value> = Vec::new();
    let mut pending: Option<(Vec<Value>, usize)> = None;

    let flush_run = |run: &mut Vec<Value>, rendered: &mut Vec<Value>| {
        if run.len() == 1 {
            rendered.push(run[0].clone());
        } else if run.len() > 1 {
            let items = std::mem::take(run);
            rendered.push(json!({ "kind": "activity-run", "items": items }));
        }
        run.clear();
    };
    let flush_notifications =
        |pending: &mut Option<(Vec<Value>, usize)>, rendered: &mut Vec<Value>| {
            if let Some((items, source_index)) = pending.take() {
                rendered.push(json!({
                    "kind": "notification",
                    "items": items,
                    "sourceIndex": source_index,
                }));
            }
        };

    for (source_index, block) in blocks.iter().enumerate() {
        let kind = block_kind(block);
        if kind == "notification" {
            flush_run(&mut run, &mut rendered);
            let notification = block.get("notification").cloned().unwrap_or(Value::Null);
            match pending.as_mut() {
                Some((items, _)) => items.push(notification),
                None => pending = Some((vec![notification], source_index)),
            }
            continue;
        }
        if run.is_empty() {
            flush_notifications(&mut pending, &mut rendered);
        }
        if kind == "thinking" {
            let mut item = Map::new();
            item.insert("kind".to_string(), json!("thinking"));
            item.insert(
                "thinking".to_string(),
                json!(str_field(block, "thinking").unwrap_or("")),
            );
            if let Some(value) = defined(block, "startedAt") {
                item.insert("startedAt".to_string(), value.clone());
            }
            if let Some(value) = defined(block, "durationMs") {
                item.insert("durationMs".to_string(), value.clone());
            }
            item.insert("sourceIndex".to_string(), json!(source_index));
            debug_into(&mut item, block);
            run.push(Value::Object(item));
            continue;
        }
        let has_mcp_auth = block_tool(block)
            .and_then(|tool| defined(tool, "mcpAuth"))
            .is_some();
        let tool_name = block_tool_name(block).unwrap_or("");
        if kind == "tool"
            && !has_mcp_auth
            && !renders_progress_row(block, enabled)
            && normalize_tool_name(tool_name) != "task"
        {
            let mut item = Map::new();
            item.insert("kind".to_string(), json!("tool"));
            item.insert(
                "tool".to_string(),
                block_tool(block).cloned().unwrap_or(Value::Null),
            );
            item.insert("sourceIndex".to_string(), json!(source_index));
            debug_into(&mut item, block);
            run.push(Value::Object(item));
            continue;
        }
        flush_run(&mut run, &mut rendered);
        flush_notifications(&mut pending, &mut rendered);
        match kind {
            "text" => {
                let mut item = Map::new();
                item.insert("kind".to_string(), json!("text"));
                item.insert(
                    "text".to_string(),
                    json!(str_field(block, "text").unwrap_or("")),
                );
                if block.get("final").and_then(Value::as_bool) == Some(true) {
                    item.insert("final".to_string(), json!(true));
                }
                item.insert("sourceIndex".to_string(), json!(source_index));
                debug_into(&mut item, block);
                rendered.push(Value::Object(item));
            }
            "tool" => {
                let mut item = Map::new();
                item.insert("kind".to_string(), json!("tool"));
                item.insert(
                    "tool".to_string(),
                    block_tool(block).cloned().unwrap_or(Value::Null),
                );
                item.insert("sourceIndex".to_string(), json!(source_index));
                debug_into(&mut item, block);
                rendered.push(Value::Object(item));
            }
            "context" => {
                rendered.push(json!({
                    "kind": "context",
                    "cue": block.get("cue").cloned().unwrap_or(Value::Null),
                    "sourceIndex": source_index,
                }));
            }
            _ => {}
        }
    }
    flush_run(&mut run, &mut rendered);
    flush_notifications(&mut pending, &mut rendered);
    rendered
}

pub fn tool_note_cue(tool: &Value) -> Option<String> {
    str_field(tool, "note").filter(|s| !s.is_empty()).map(str::to_string)
}

fn compute_assistant_fold(
    turn: &ChatTurn,
    notify_user_enabled: Option<bool>,
) -> AssistantFold {
    split_assistant_fold(turn, notify_user_enabled)
}

pub fn split_assistant_fold(
    turn: &ChatTurn,
    notify_user_enabled: Option<bool>,
) -> AssistantFold {
    let enabled = notify_user_enabled != Some(false);
    let rendered = assistant_render_blocks(turn, Some(enabled));
    let nonempty_text = |block: &Value| {
        block_kind(block) == "text"
            && !str_field(block, "text").unwrap_or("").trim().is_empty()
    };
    let mut split_at = rendered.iter().position(|block| {
        nonempty_text(block) && block.get("final").and_then(Value::as_bool) == Some(true)
    });
    if split_at.is_none() {
        split_at = rendered.iter().rposition(|block| nonempty_text(block));
    }
    if split_at.is_none() {
        split_at = rendered
            .iter()
            .position(|block| block_kind(block) == "notification");
    }
    let Some(split_at) = split_at else {
        return AssistantFold {
            folded: rendered,
            visible: Vec::new(),
        };
    };
    AssistantFold {
        folded: rendered[..split_at].to_vec(),
        visible: rendered[split_at..].to_vec(),
    }
}

pub fn flatten_assistant_fold(fold: &AssistantFold) -> Vec<AssistantRenderBlock> {
    let index_of = |block: &Value| -> i64 {
        if block_kind(block) == "activity-run" {
            block
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .map(block_source_index)
                .unwrap_or(-1)
        } else {
            block_source_index(block)
        }
    };
    let mut flattened: Vec<Value> = fold.folded.clone();
    flattened.extend(fold.visible.iter().cloned());
    flattened.sort_by_key(|block| index_of(block));
    flattened
}

pub fn turn_activity_seed_ms(blocks: &[Value]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for block in blocks {
        if block_kind(block) != "thinking" {
            continue;
        }
        let Some(started_at) = str_field(block, "startedAt") else {
            continue;
        };
        let Some(ms) = parse_date_ms(started_at) else {
            continue;
        };
        if best.is_none_or(|current| ms < current) {
            best = Some(ms);
        }
    }
    best
}

pub fn turn_final_text(turn: &ChatTurn) -> String {
    turn_blocks(turn)
        .iter()
        .filter_map(|block| {
            if block_kind(block) == "text" {
                let text = str_field(block, "text").unwrap_or("");
                (!text.is_empty()).then_some(text.to_string())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn turn_visible_final_text(turn: &ChatTurn) -> String {
    let fold = split_assistant_fold(turn, None);
    fold.visible
        .iter()
        .filter_map(|block| {
            if block_kind(block) == "text" {
                let text = str_field(block, "text").unwrap_or("");
                (!text.is_empty()).then_some(text.to_string())
            } else {
                None
            }
        })
        .last()
        .unwrap_or_default()
}

fn escape_markdown_text(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        if matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '!' | '#') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    if escaped.starts_with(['-', '+', '>']) {
        escaped = format!("\\{escaped}");
    }
    let digits: String = escaped.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let rest = &escaped[digits.len()..];
        if rest.starts_with('.') || rest.starts_with(')') {
            let mut next = String::new();
            next.push_str(&digits);
            next.push('\\');
            next.push_str(rest);
            return next;
        }
    }
    escaped
}

fn join_lines_with_prefix(text: &str, prefix: &str) -> String {
    text.split('\n')
        .map(|line| format!("{prefix}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn turn_to_markdown(turn: &ChatTurn) -> String {
    let mut parts: Vec<String> = Vec::new();
    for block in turn_blocks(turn) {
        match block_kind(&block) {
            "thinking" => {
                let thinking = str_field(&block, "thinking").unwrap_or("");
                if !thinking.is_empty() {
                    let body = thinking
                        .split('\n')
                        .map(|line| format!("> {line}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    parts.push(format!("> **Thinking**\n{body}"));
                }
            }
            "text" => {
                let text = str_field(&block, "text").unwrap_or("");
                if !text.is_empty() {
                    let escape = |value: &str| escape_markdown_text(value);
                    parts.push(strip_attachment_links(
                        text,
                        Some(&escape as &dyn Fn(&str) -> String),
                    ));
                }
            }
            "tool" => {
                let tool = block_tool(&block);
                let output: Vec<String> = tool
                    .and_then(|tool| tool.get("output"))
                    .and_then(Value::as_array)
                    .map(|lines| {
                        lines
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if !output.is_empty() {
                    let name = tool
                        .and_then(|tool| str_field(tool, "name"))
                        .unwrap_or("");
                    parts.push(format!(
                        "```\n[{name}]\n{}\n```",
                        output.join("\n")
                    ));
                }
            }
            "notification" => {
                let notification = block.get("notification").cloned().unwrap_or(Value::Null);
                let title = str_field(&notification, "title").unwrap_or("");
                let notification_type = str_field(&notification, "type").unwrap_or("");
                let body = str_field(&notification, "body").unwrap_or("");
                let mut lines: Vec<String> = Vec::new();
                if !title.is_empty() {
                    lines.push(title.to_string());
                }
                if !notification_type.is_empty() {
                    lines.push(notification_type.to_string());
                }
                for line in body.split('\n') {
                    if !line.is_empty() {
                        lines.push(line.to_string());
                    }
                }
                let quoted = if lines.is_empty() {
                    String::new()
                } else {
                    format!(
                        "> **Notification**\n{}",
                        lines
                            .iter()
                            .map(|line| format!("> {line}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    )
                };
                let preview = notification
                    .get("outputPreview")
                    .and_then(|preview| str_field(preview, "text"))
                    .unwrap_or("");
                let fenced = if preview.is_empty() {
                    String::new()
                } else {
                    format!("```\n[output-preview]\n{preview}\n```")
                };
                let md = [quoted, fenced]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if !md.is_empty() {
                    parts.push(md);
                }
            }
            _ => {}
        }
    }
    parts.join("\n\n")
}

pub fn turn_toc_title(turn: &ChatTurn, t: &dyn Fn(&str) -> String) -> String {
    if turn.role == "compaction" {
        let failed = turn
            .compaction
            .as_ref()
            .is_some_and(|compaction| compaction.error.is_some());
        return t(if failed {
            "conversation.compactionFailed"
        } else {
            "conversation.compactedPlain"
        });
    }
    if turn.role == "user" {
        if let Some(activation) = turn.skillActivation.as_object() {
            if let Some(name) = str_field(&Value::Object(activation.clone()), "name") {
                return format!("/{name}");
            }
        }
        let activations = skill_activations_from_value(&turn.skillActivations);
        if !activations.is_empty() {
            return activations
                .iter()
                .map(|activation| format!("/{}", activation.name))
                .collect::<Vec<_>>()
                .join(" ");
        }
        if let Some(command) = turn.pluginCommand.as_object() {
            if !command.is_empty() {
                let plugin_id = command
                    .get("pluginId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let command_name = command
                    .get("commandName")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                return format!("/{plugin_id}:{command_name}");
            }
        }
        let text = collapse_whitespace(&strip_attachment_links(&turn.text, None));
        return if !text.is_empty() {
            text
        } else {
            "user".to_string()
        };
    }
    let source = if !turn.text.is_empty() {
        &turn.text
    } else {
        &turn.thinking
    };
    let text = collapse_whitespace(source);
    if !text.is_empty() {
        return text;
    }
    if !turn.tools.is_empty() {
        return format!("{} tools", turn.tools.len());
    }
    "kimi".to_string()
}

pub fn tool_stack_key(item: &ToolStackItem) -> String {
    if !item.tool.id.is_empty() {
        item.tool.id.clone()
    } else {
        format!("tool-{}", item.source_index)
    }
}

fn js_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn source_index_string(block: &Value) -> String {
    if let Some(index) = block.get("sourceIndex").and_then(Value::as_i64) {
        index.to_string()
    } else if let Some(index) = block.get("sourceIndex").and_then(Value::as_f64) {
        js_number(index)
    } else {
        "undefined".to_string()
    }
}

pub fn render_block_key(block: &AssistantRenderBlock, index: usize) -> String {
    match block_kind(block) {
        "activity-run" => {
            let source_index = block
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(|item| item.get("sourceIndex"))
                .and_then(Value::as_f64)
                .map(js_number)
                .unwrap_or_else(|| index.to_string());
            format!("activity-run-{source_index}")
        }
        "tool" => {
            let tool = block_tool(block);
            let id = tool.and_then(|tool| str_field(tool, "id")).unwrap_or("");
            if !id.is_empty() {
                id.to_string()
            } else {
                format!(
                    "tool-{}",
                    block
                        .get("sourceIndex")
                        .and_then(Value::as_f64)
                        .map(js_number)
                        .unwrap_or_else(|| "undefined".to_string())
                )
            }
        }
        "context" => block
            .get("cue")
            .and_then(|cue| str_field(cue, "id"))
            .unwrap_or("undefined")
            .to_string(),
        kind => format!("{kind}-{}", source_index_string(block)),
    }
}

pub fn normalizePathKey(path: &str) -> String {
    let posix_absolute = path.starts_with('/') && !path.starts_with("//");
    let norm = if posix_absolute {
        path.to_string()
    } else {
        path.replace('\\', "/")
    };
    let mut root = String::new();
    let mut rest = norm.clone();
    let mut windows = false;
    if norm.starts_with("//") {
        let after = &norm[2..];
        if let Some(first_slash) = after.find('/') {
            let host = &after[..first_slash];
            let tail = &after[first_slash + 1..];
            if !host.is_empty() {
                let share_end = tail.find('/').unwrap_or(tail.len());
                let share = &tail[..share_end];
                if !share.is_empty() {
                    root = format!("//{}/{}/", host.to_lowercase(), share.to_lowercase());
                    let consumed_in_tail = share_end;
                    let consumed = 2 + first_slash + 1 + consumed_in_tail;
                    rest = norm[consumed..].to_string();
                    windows = true;
                }
            }
        }
    }
    if root.is_empty() {
        let b = norm.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/' {
            root = format!("{}:/", (b[0] as char).to_ascii_lowercase());
            rest = norm[3..].to_string();
            windows = true;
        } else if norm.starts_with('/') {
            root = "/".to_string();
            rest = norm[1..].to_string();
        }
    }
    let is_abs = !root.is_empty();
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if let Some(last) = out.last() {
                if *last != ".." {
                    out.pop();
                    continue;
                }
            }
            if !is_abs {
                out.push(part);
            }
            continue;
        }
        out.push(part);
    }
    let key = format!("{}{}", root, out.join("/"));
    if windows {
        key.to_lowercase()
    } else {
        key
    }
}

pub fn normalize_path_key(path: &str) -> String {
    normalizePathKey(path)
}

pub fn userTurnDisplayText(turn: &ChatTurn) -> String {
    user_turn_display_text(turn)
}
pub fn canCopyUserTurn(turn: &ChatTurn) -> bool {
    can_copy_user_turn(turn)
}
pub fn estimateUserTurnHeight(
    text: Option<&str>,
    attachment_count: f64,
    expanded: bool,
    clamp_lines: f64,
) -> f64 {
    estimate_user_turn_height(text, attachment_count, expanded, clamp_lines)
}
pub fn turnBlocks(turn: &ChatTurn) -> Vec<Value> {
    turn_blocks(turn)
}
pub fn streamingTailIndex(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> Option<usize> {
    streaming_tail_index(turn, live_turn_id, approvals, questions)
}
pub fn turnInteractionParked(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> bool {
    turn_interaction_parked(turn, live_turn_id, approvals, questions)
}
pub fn activityRunTailIndex(
    turn: &ChatTurn,
    live_turn_id: Option<&str>,
    approvals: &[Value],
    questions: &[Value],
) -> Option<usize> {
    activity_run_tail_index(turn, live_turn_id, approvals, questions)
}
pub fn turnHasOutput(turn: &ChatTurn) -> bool {
    turn_has_output(turn)
}
pub fn continuationChains(groups: &[Vec<ChatTurn>]) -> Vec<Vec<Vec<ChatTurn>>> {
    continuation_chains(groups)
}
pub fn latestSettledDaemonTurnIds(
    chains: &[Vec<Vec<ChatTurn>>],
    is_settled: &dyn Fn(&[ChatTurn]) -> bool,
    limit: usize,
) -> Vec<f64> {
    latest_settled_daemon_turn_ids(chains, is_settled, limit)
}
pub fn mergeChainFileChanges(segments: &[TurnFileHistorySegment]) -> Vec<TurnFileChange> {
    merge_chain_file_changes(segments)
}
pub fn rendersProgressRow(block: &Value, notify_user_enabled: Option<bool>) -> bool {
    renders_progress_row(block, notify_user_enabled.unwrap_or(true))
}
pub fn latestNotifyToolCallId(turns: &[ChatTurn]) -> Option<String> {
    latest_notify_tool_call_id(turns)
}
pub fn assistantRenderBlocks(
    turn: &ChatTurn,
    notify_user_enabled: Option<bool>,
) -> Vec<AssistantRenderBlock> {
    assistant_render_blocks(turn, notify_user_enabled)
}
pub fn splitAssistantFold(
    turn: &ChatTurn,
    notify_user_enabled: Option<bool>,
) -> AssistantFold {
    split_assistant_fold(turn, notify_user_enabled)
}
pub fn flattenAssistantFold(fold: &AssistantFold) -> Vec<AssistantRenderBlock> {
    flatten_assistant_fold(fold)
}
pub fn turnActivitySeedMs(blocks: &[Value]) -> Option<f64> {
    turn_activity_seed_ms(blocks)
}
pub fn isoMs(value: Option<&str>) -> Option<f64> {
    iso_ms(value)
}
pub fn turnWorkMs(input: &TurnWorkInput) -> Option<f64> {
    turn_work_ms(input)
}
pub fn turnFinalText(turn: &ChatTurn) -> String {
    turn_final_text(turn)
}
pub fn turnVisibleFinalText(turn: &ChatTurn) -> String {
    turn_visible_final_text(turn)
}
pub fn turnToMarkdown(turn: &ChatTurn) -> String {
    turn_to_markdown(turn)
}
pub fn turnTocTitle(turn: &ChatTurn, t: &dyn Fn(&str) -> String) -> String {
    turn_toc_title(turn, t)
}
pub fn toolStackKey(item: &ToolStackItem) -> String {
    tool_stack_key(item)
}
pub fn renderBlockKey(block: &AssistantRenderBlock, index: usize) -> String {
    render_block_key(block, index)
}

#[cfg(test)]
mod normalize_path_key_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_posix_windows_unc_and_relative_paths() {
        assert_eq!(normalizePathKey("/a/b/../c/./d/"), "/a/c/d");
        assert_eq!(
            normalizePathKey("C:\\Users\\Me\\..\\Other\\File.TS"),
            "c:/users/other/file.ts"
        );
        assert_eq!(
            normalizePathKey("//Server/Share/Dir/File"),
            "//server/share/dir/file"
        );
        assert_eq!(normalizePathKey("//Server/Share"), "//server/share/");
        assert_eq!(normalizePathKey("a/./b/../c"), "a/c");
        assert_eq!(normalizePathKey("../../a/b"), "../../a/b");
        assert_eq!(normalizePathKey("a/../../../b"), "../../b");
        assert_eq!(
            normalizePathKey("//Server/Share/Dir/../File"),
            "//server/share/file"
        );
    }
}

#[cfg(test)]
mod chat_turn_rendering_tests {
    use super::*;
    use crate::packages::app_core::src::api::types::TurnFileHistoryChange;

    fn turn(over: Value) -> ChatTurn {
        let mut turn = ChatTurn {
            id: "u1".into(),
            role: "user".into(),
            no: 1.0,
            text: String::new(),
            ..Default::default()
        };
        if let Some(object) = over.as_object() {
            for (key, value) in object {
                match key.as_str() {
                    "id" => turn.id = value.as_str().unwrap_or("").to_string(),
                    "role" => turn.role = value.as_str().unwrap_or("").to_string(),
                    "text" => turn.text = value.as_str().unwrap_or("").to_string(),
                    "thinking" => turn.thinking = value.as_str().unwrap_or("").to_string(),
                    "blocks" => {
                        turn.blocks = value.as_array().cloned().unwrap_or_default();
                    }
                    "tools" => {
                        turn.tools = value
                            .as_array()
                            .map(|items| {
                                items
                                    .iter()
                                    .map(parse_tool)
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                    }
                    "skillActivation" => turn.skillActivation = value.clone(),
                    "skillActivations" => turn.skillActivations = value.clone(),
                    "pluginCommand" => turn.pluginCommand = value.clone(),
                    "compaction" => {
                        if let Some(compaction) = value.as_object() {
                            turn.compaction = Some(crate::packages::app_core::src::client::types::TurnCompaction {
                                trigger: compaction
                                    .get("trigger")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                tokensBefore: 0.0,
                                tokensAfter: 0.0,
                                error: if compaction.get("error").is_some_and(|error| !error.is_null()) {
                                    Some(Default::default())
                                } else {
                                    None
                                },
                            });
                        }
                    }
                    "daemonTurnId" => {
                        turn.daemonTurnId = value.as_f64().unwrap_or(0.0);
                    }
                    "daemonTurnContinuation" => {
                        turn.daemonTurnContinuation =
                            value.as_str().map(str::to_string);
                    }
                    _ => {}
                }
            }
        }
        turn
    }

    fn parse_tool(value: &Value) -> ToolCall {
        ToolCall {
            id: value.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            name: value.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            arg: value.get("arg").and_then(Value::as_str).unwrap_or("").to_string(),
            status: value.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            output: value
                .get("output")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
            note: value.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
            ..Default::default()
        }
    }

    fn tool_block(id: &str, name: &str, status: &str) -> Value {
        json!({
            "kind": "tool",
            "tool": { "id": id, "name": name, "arg": "{}", "status": status }
        })
    }

    #[core::prelude::v1::test]
    fn displays_user_turn_skill_pills_and_copy_state() {
        let t = turn(json!({
            "skillActivations": [{ "name": "deploy", "args": "to prod" }]
        }));
        assert_eq!(
            userTurnDisplayText(&t),
            "[deploy](kimi-code://skill/deploy) to prod"
        );
        assert!(canCopyUserTurn(&t));
        assert!(!canCopyUserTurn(&turn(json!({}))));
        assert!(!canCopyUserTurn(&turn(json!({ "text": "  " }))));
        assert_eq!(
            userTurnDisplayText(&turn(json!({ "text": "plain" }))),
            "plain"
        );
        assert_eq!(
            userTurnDisplayText(&turn(json!({
                "text": "to prod",
                "skillActivation": { "name": "deploy", "args": "to prod" }
            }))),
            "to prod"
        );
        assert_eq!(
            userTurnDisplayText(&turn(json!({
                "text": "ship [deploy](kimi-code://skill/deploy) carefully",
                "skillActivations": [{ "name": "deploy" }]
            }))),
            "ship [deploy](kimi-code://skill/deploy) carefully"
        );
    }

    #[core::prelude::v1::test]
    fn builds_blocks_markdown_and_estimates() {
        let t = turn(json!({
            "skillActivations": [{ "name": "deploy" }, { "name": "review" }]
        }));
        assert_eq!(
            turnBlocks(&t),
            vec![json!({
                "kind": "text",
                "text": "[deploy](kimi-code://skill/deploy) [review](kimi-code://skill/review)"
            })]
        );
        assert_eq!(
            turnToMarkdown(&t),
            "[deploy](kimi-code://skill/deploy) [review](kimi-code://skill/review)"
        );
        assert_eq!(
            turnToMarkdown(&turn(json!({
                "text": "ship it [deploy](kimi-code://skill/deploy)",
                "skillActivations": [{ "name": "deploy", "args": "to prod" }]
            }))),
            "ship it [deploy](kimi-code://skill/deploy) to prod"
        );
        assert_eq!(turnToMarkdown(&turn(json!({ "text": "hello there" }))), "hello there");
        for text in [None, Some(""), Some("short")] {
            assert_eq!(estimateUserTurnHeight(text, 0.0, false, 10.0), 84.0);
        }
        assert_eq!(
            estimateUserTurnHeight(Some(&"x".repeat(100_000)), 0.0, false, 10.0),
            300.0
        );
        assert_eq!(estimateUserTurnHeight(Some(&"x".repeat(51)), 0.0, false, 10.0), 108.0);
        assert_eq!(
            estimateUserTurnHeight(Some(&"x".repeat(100_000)), 0.0, true, 10.0),
            48060.0
        );
        assert_eq!(
            estimateUserTurnHeight(Some(&"x".repeat(100_000)), 2.0, false, 10.0),
            364.0
        );
        assert_eq!(
            estimateUserTurnHeight(Some(&"x".repeat(100_000)), 2.0, true, 10.0),
            48124.0
        );
    }

    #[core::prelude::v1::test]
    fn chains_turns_and_merges_file_changes() {
        let group = |id: &str, daemon: f64, continuation: Option<&str>| {
            let mut value = json!({
                "id": id,
                "role": "assistant",
                "daemonTurnId": daemon,
            });
            if let Some(continuation) = continuation {
                value
                    .as_object_mut()
                    .unwrap()
                    .insert("daemonTurnContinuation".into(), json!(continuation));
            }
            vec![turn(value)]
        };
        let chains = vec![
            vec![group("1", 1.0, None)],
            vec![group("2", 2.0, None)],
            vec![group("3", 3.0, None)],
            vec![group("4", 4.0, None)],
            vec![group("5", 5.0, None)],
        ];
        assert_eq!(
            latestSettledDaemonTurnIds(&chains, &|_| true, 3),
            vec![5.0, 4.0, 3.0]
        );
        let chains = vec![
            vec![group("1", 1.0, None)],
            vec![group("skip", 0.0, None)],
            vec![group("3", 3.0, None)],
            vec![group("4", 4.0, None)],
        ];
        assert_eq!(
            latestSettledDaemonTurnIds(&chains, &|group| group[0].daemonTurnId != 3.0, 3),
            vec![4.0, 1.0]
        );
        let chains = vec![
            vec![group("1", 1.0, Some("none"))],
            vec![
                group("2", 2.0, Some("turn")),
                group("3", 3.0, Some("turn")),
                group("4", 4.0, Some("none")),
            ],
            vec![group("5", 5.0, Some("turn")), group("6", 6.0, Some("turn"))],
            vec![group("7", 7.0, Some("background"))],
        ];
        assert_eq!(
            latestSettledDaemonTurnIds(&chains, &|_| true, 2),
            vec![7.0, 4.0, 3.0, 2.0]
        );

        let a = vec![turn(json!({"id":"a1","role":"assistant","daemonTurnId":1.0,"daemonTurnContinuation":"turn"}))];
        let b = vec![turn(json!({"id":"a2","role":"assistant","daemonTurnId":2.0,"daemonTurnContinuation":"background"}))];
        let c = vec![turn(json!({"id":"a3","role":"assistant","daemonTurnId":3.0,"daemonTurnContinuation":"turn"}))];
        let d = vec![turn(json!({"id":"a4","role":"assistant","daemonTurnId":4.0}))];
        let chains = continuationChains(&[a, b, c, d]);
        let ids: Vec<Vec<&str>> = chains
            .iter()
            .map(|chain| {
                chain
                    .iter()
                    .map(|group| group[0].id.as_str())
                    .collect()
            })
            .collect();
        assert_eq!(ids, vec![vec!["a1", "a2"], vec!["a3", "a4"]]);

        let change = |path: &str, status: &str, additions: f64, deletions: f64| {
            TurnFileHistoryChange {
                path: path.to_string(),
                status: status.to_string(),
                additions,
                deletions,
                binary: false,
                oversize: false,
            }
        };
        let merged = merge_chain_file_changes(&[
            TurnFileHistorySegment {
                turn_id: 7.0,
                changes: vec![
                    change("/work/a.ts", "modified", 2.0, 1.0),
                    change("/work/shared.ts", "added", 5.0, 0.0),
                ],
            },
            TurnFileHistorySegment {
                turn_id: 8.0,
                changes: vec![
                    change("/work/shared.ts", "modified", 3.0, 2.0),
                    change("/work/b.ts", "deleted", 0.0, 9.0),
                ],
            },
        ]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].path, "/work/a.ts");
        assert_eq!(merged[0].daemonTurnId, 7.0);
        assert_eq!(merged[1].path, "/work/shared.ts");
        assert_eq!(merged[1].added, 3.0);
        assert_eq!(merged[1].daemonTurnId, 8.0);
        assert_eq!(merged[2].path, "/work/b.ts");
    }

    #[core::prelude::v1::test]
    fn renders_progress_rows_and_keeps_task_cards_standalone() {
        let rendered = assistant_render_blocks(
            &turn(json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    tool_block("read-1", "Read", "ok"),
                    tool_block("read-2", "Read", "ok"),
                    tool_block("notify-1", "NotifyUser", "ok"),
                    tool_block("edit-1", "Edit", "ok"),
                    tool_block("edit-2", "Edit", "ok")
                ]
            })),
            None,
        );
        let kinds: Vec<&str> = rendered.iter().map(block_kind).collect();
        assert_eq!(kinds, vec!["activity-run", "tool", "activity-run"]);
        assert_eq!(rendered[1]["tool"]["id"], json!("notify-1"));

        let rendered = assistant_render_blocks(
            &turn(json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    tool_block("read-1", "Read", "ok"),
                    tool_block("notify-1", "NotifyUser", "running")
                ]
            })),
            None,
        );
        assert_eq!(
            rendered.iter().map(block_kind).collect::<Vec<_>>(),
            vec!["tool", "tool"]
        );
        let rendered = assistant_render_blocks(
            &turn(json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    tool_block("read-1", "Read", "ok"),
                    tool_block("notify-1", "NotifyUser", "error"),
                    tool_block("read-2", "Read", "ok")
                ]
            })),
            None,
        );
        assert_eq!(rendered.len(), 1);
        assert_eq!(block_kind(&rendered[0]), "activity-run");
        let rendered = assistant_render_blocks(
            &turn(json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    tool_block("read-1", "Read", "ok"),
                    tool_block("notify-1", "NotifyUser", "ok"),
                    tool_block("read-2", "Read", "ok")
                ]
            })),
            Some(false),
        );
        assert_eq!(
            rendered.iter().map(block_kind).collect::<Vec<_>>(),
            vec!["activity-run"]
        );

        let rendered = assistant_render_blocks(
            &turn(json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    tool_block("read-1", "Read", "ok"),
                    tool_block("bash-1", "shell", "ok"),
                    tool_block("read-2", "Read", "ok"),
                    tool_block("agent-1", "Agent", "ok"),
                    tool_block("read-3", "Read", "ok"),
                    tool_block("bash-2", "Bash", "ok"),
                    tool_block("read-4", "Read", "ok"),
                    tool_block("agent-2", "Subagent", "ok")
                ]
            })),
            None,
        );
        assert_eq!(
            rendered.iter().map(block_kind).collect::<Vec<_>>(),
            vec!["activity-run", "tool", "activity-run", "tool"]
        );
        let folded_ids: Vec<String> = rendered
            .iter()
            .flat_map(|block| {
                if block_kind(block) == "activity-run" {
                    block["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|item| {
                            if block_kind(item) == "tool" {
                                item["tool"]["id"].as_str().map(str::to_string)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                }
            })
            .collect();
        assert_eq!(
            folded_ids,
            vec!["read-1", "bash-1", "read-2", "read-3", "bash-2", "read-4"]
        );
        let standalone: Vec<&str> = rendered
            .iter()
            .filter(|block| block_kind(block) == "tool")
            .map(|block| block["tool"]["id"].as_str().unwrap())
            .collect();
        assert_eq!(standalone, vec!["agent-1", "agent-2"]);
    }

    #[core::prelude::v1::test]
    fn folds_replies_caches_flags_and_collects_notify_id() {
        let blocks = json!([
            tool_block("read-1", "Read", "ok"),
            tool_block("notify-1", "NotifyUser", "ok"),
            tool_block("read-2", "Read", "ok")
        ]);
        let t = turn(json!({ "id": "a1", "role": "assistant", "blocks": blocks }));
        let off = splitAssistantFold(&t, Some(false));
        assert_eq!(
            off.folded.iter().map(block_kind).collect::<Vec<_>>(),
            vec!["activity-run"]
        );
        let on = splitAssistantFold(&t, Some(true));
        assert_eq!(
            on.folded.iter().map(block_kind).collect::<Vec<_>>(),
            vec!["tool", "tool", "tool"]
        );
        assert_eq!(on.folded.len(), 3);
        assert_eq!(splitAssistantFold(&t, None), on);
        let flattened = flattenAssistantFold(&AssistantFold {
            folded: vec![json!({"kind":"text","text":"a","sourceIndex":2})],
            visible: vec![json!({"kind":"tool","tool":{"id":"x"},"sourceIndex":0})],
        });
        assert_eq!(flattened[0]["sourceIndex"], json!(0));
        assert_eq!(flattened[1]["sourceIndex"], json!(2));

        let first = turn(json!({
            "id": "a1",
            "role": "assistant",
            "blocks": [tool_block("n1", "NotifyUser", "ok")]
        }));
        let second = turn(json!({
            "id": "a2",
            "role": "assistant",
            "blocks": [tool_block("n2", "NotifyUser", "error")]
        }));
        assert_eq!(
            latestNotifyToolCallId(&[first.clone(), second.clone()]),
            Some("n1".to_string())
        );
        assert_eq!(latestNotifyToolCallId(&[second]), None);
    }

    #[core::prelude::v1::test]
    fn projects_streaming_activity_and_timing() {
        let tail = turn(json!({
            "id": "a1",
            "role": "assistant",
            "blocks": [{ "kind": "thinking", "thinking": "Current step", "streaming": true }]
        }));
        assert_eq!(streamingTailIndex(&tail, Some("a1"), &[], &[]), Some(0));
        assert_eq!(streamingTailIndex(&tail, Some("other"), &[], &[]), None);
        let settled = turn(json!({
            "id": "a1",
            "role": "assistant",
            "blocks": [
                { "kind": "text", "text": "Current step", "streaming": true },
                { "kind": "text", "text": "Next step" }
            ]
        }));
        assert_eq!(streamingTailIndex(&settled, Some("a1"), &[], &[]), None);
        let thinking = turn(json!({
            "id": "a1",
            "role": "assistant",
            "blocks": [{ "kind": "thinking", "thinking": "Done", "durationMs": 1, "streaming": true }]
        }));
        assert_eq!(streamingTailIndex(&thinking, Some("a1"), &[], &[]), None);
        assert_eq!(activityRunTailIndex(&thinking, Some("a1"), &[], &[]), Some(0));
        let tool = turn(json!({
            "id": "a1",
            "role": "assistant",
            "blocks": [{
                "kind": "tool",
                "tool": { "id": "call-1", "name": "Read", "arg": "{}", "status": "running" },
                "streaming": true
            }]
        }));
        assert_eq!(streamingTailIndex(&tool, Some("a1"), &[], &[]), Some(0));
        assert_eq!(
            streamingTailIndex(
                &tool,
                Some("a1"),
                &[json!({"toolCallId":"call-1"})],
                &[]
            ),
            None
        );
        assert_eq!(
            streamingTailIndex(
                &tool,
                Some("a1"),
                &[],
                &[json!({"toolCallId":"call-1"})]
            ),
            None
        );
        assert_eq!(activityRunTailIndex(&tool, Some("a1"), &[], &[]), Some(0));
        assert_eq!(
            activityRunTailIndex(
                &tool,
                Some("a1"),
                &[json!({"toolCallId":"call-1"})],
                &[]
            ),
            None
        );
        assert_eq!(
            turnHasOutput(&turn(json!({"blocks":[{"kind":"text","text":"  "}]}))),
            false
        );
        assert_eq!(
            turnHasOutput(&turn(json!({"blocks":[{"kind":"tool","tool":{"id":"1"}}]}))),
            true
        );
        assert_eq!(
            turnActivitySeedMs(&blocks_with_thinking()),
            Some(1_767_225_600_000.0)
        );
        assert_eq!(isoMs(Some("2026-01-01T00:00:00.000Z")), Some(1_767_225_600_000.0));
        assert_eq!(isoMs(Some("bad")), None);
        assert_eq!(isoMs(None), None);
        assert_eq!(
            turnWorkMs(&TurnWorkInput {
                start_ms: Some(100.0),
                ended_ms: Some(250.0),
                duration_ms: Some(90.0),
                state: TurnWorkState::Settled,
            }),
            Some(90.0)
        );
        assert_eq!(
            turnWorkMs(&TurnWorkInput {
                start_ms: Some(100.0),
                ended_ms: Some(250.0),
                duration_ms: None,
                state: TurnWorkState::Settled,
            }),
            Some(150.0)
        );
        assert_eq!(
            turnWorkMs(&TurnWorkInput {
                start_ms: Some(100.0),
                ended_ms: None,
                duration_ms: None,
                state: TurnWorkState::Live { now_ms: 260.0 },
            }),
            Some(160.0)
        );
        assert_eq!(
            turnWorkMs(&TurnWorkInput {
                start_ms: None,
                ended_ms: None,
                duration_ms: None,
                state: TurnWorkState::Live { now_ms: 260.0 },
            }),
            None
        );
    }

    fn blocks_with_thinking() -> Vec<Value> {
        vec![json!({
            "kind": "thinking",
            "thinking": "x",
            "startedAt": "2026-01-01T00:00:00.000Z"
        })]
    }

    #[core::prelude::v1::test]
    fn renders_markdown_and_toc_titles_and_keys() {
        let t = turn(json!({
            "blocks": [
                { "kind": "thinking", "thinking": "line1\nline2" },
                { "kind": "text", "text": "text [file](kimi-code-composer://attachments/1)" },
                { "kind": "tool", "tool": { "id": "t1", "name": "Bash", "output": ["out"] } },
                { "kind": "notification", "notification": {
                    "title": "Done", "type": "task.completed", "body": "a\nb",
                    "outputPreview": { "text": "preview" }
                } }
            ]
        }));
        let markdown = turnToMarkdown(&t);
        assert!(markdown.starts_with("> **Thinking**\n> line1\n> line2"));
        assert!(markdown.contains("```\n[Bash]\nout\n```"));
        assert!(markdown.contains("> **Notification**\n> Done\n> task.completed\n> a\n> b"));
        assert!(markdown.contains("```\n[output-preview]\npreview\n```"));

        let t = turn(json!({"role":"user","text":"hello   world"}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "hello world");
        let t = turn(json!({"role":"user","text":""}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "user");
        let t = turn(json!({"role":"user","skillActivation":{"name":"deploy"}}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "/deploy");
        let t = turn(json!({"role":"user","skillActivations":[{"name":"a"},{"name":"b"}]}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "/a /b");
        let t = turn(json!({"role":"user","pluginCommand":{"pluginId":"gh","commandName":"pr"}}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "/gh:pr");
        let t = turn(json!({"role":"assistant","thinking":"think"}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "think");
        let t = turn(json!({"role":"assistant","text":"","tools":[{"id":"1"}]}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "1 tools");
        let t = turn(json!({"role":"assistant"}));
        assert_eq!(turnTocTitle(&t, &|key| key.to_string()), "kimi");
        let t = turn(json!({"role":"compaction"}));
        assert_eq!(
            turnTocTitle(&t, &|key| key.to_string()),
            "conversation.compactedPlain"
        );
        let t = turn(json!({"role":"compaction","compaction":{"error":{"code":"x"}}}));
        assert_eq!(
            turnTocTitle(&t, &|key| key.to_string()),
            "conversation.compactionFailed"
        );

        let mut tool = ToolCall::default();
        tool.id = "id1".into();
        assert_eq!(
            toolStackKey(&ToolStackItem { tool: tool.clone(), source_index: 1 }),
            "id1"
        );
        tool.id.clear();
        assert_eq!(
            toolStackKey(&ToolStackItem { tool, source_index: 2 }),
            "tool-2"
        );
        assert_eq!(
            renderBlockKey(
                &json!({"kind":"activity-run","items":[{"kind":"tool","sourceIndex":4}]}),
                0
            ),
            "activity-run-4"
        );
        assert_eq!(
            renderBlockKey(
                &json!({"kind":"tool","tool":{"id":"t"},"sourceIndex":1}),
                0
            ),
            "t"
        );
        assert_eq!(
            renderBlockKey(
                &json!({"kind":"context","cue":{"id":"ctx"},"sourceIndex":1}),
                0
            ),
            "ctx"
        );
        assert_eq!(
            renderBlockKey(&json!({"kind":"text","text":"x","sourceIndex":3}), 0),
            "text-3"
        );
        assert_eq!(escape_markdown_text("- a"), "\\- a");
        assert_eq!(escape_markdown_text("1. a"), "1\\. a");
        assert_eq!(escape_markdown_text("# hi"), "\\# hi");
    }
}
