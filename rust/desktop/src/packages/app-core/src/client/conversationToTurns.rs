//! Port of `packages/app-core/src/client/conversationToTurns.ts`.
//!
//! The projector maps daemon conversation turns to chat turns. This port keeps
//! the pure building blocks: segment splitting, option equality, streaming and
//! debug decoration, and block merging (text and thinking).
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "packages/app-core/src/client/conversationToTurns.ts";
pub const TS_LINES: usize = 750;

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectionOptions {
    pub sessionId: String,
    pub getFileUrl: Option<String>,
    pub getSessionMediaUrl: Option<String>,
    pub swarmMode: Option<bool>,
    pub debugContext: Option<bool>,
}

/// `sameOptions`: identity of the five option fields.
pub fn same_options(a: &ProjectionOptions, b: &ProjectionOptions) -> bool {
    a.sessionId == b.sessionId
        && a.getFileUrl == b.getFileUrl
        && a.getSessionMediaUrl == b.getSessionMediaUrl
        && a.swarmMode == b.swarmMode
        && a.debugContext == b.debugContext
}

fn first_item_is_opener(turn: &Value) -> bool {
    turn.get("items")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| {
            item.get("type").and_then(Value::as_str) == Some("user_message")
                && item.get("placement").and_then(Value::as_str) == Some("opener")
        })
        .unwrap_or(false)
}

/// `splitSegments`: a user opener starts a new segment, everything else
/// appends to the current one.
pub fn split_segments(turns: &[Value]) -> Vec<Vec<Value>> {
    let mut segments: Vec<Vec<Value>> = Vec::new();
    for turn in turns {
        match segments.last_mut() {
            Some(current) if !first_item_is_opener(turn) => current.push(turn.clone()),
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
    match debug {
        Some(debug) => json!({ "debug": [debug] }),
        None => json!({}),
    }
}

fn debug_list(block: &Value) -> Vec<Value> {
    block.get("debug").and_then(Value::as_array).cloned().unwrap_or_default()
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
        let (kind, last_kind) = (block_kind(block), merged.last().map(block_kind).unwrap_or(""));
        if kind == "text"
            && last_kind == "text"
            && block_flag(block, "streaming") == block_flag(merged.last().unwrap(), "streaming")
            && block_flag(block, "final") == block_flag(merged.last().unwrap(), "final")
        {
            let last = merged.pop().unwrap();
            let mut next = last.clone();
            next["text"] = json!(format!("{}\n{}", block_text(&last, "text"), block_text(block, "text")));
            if let (Some(object), Value::Object(debug)) = (next.as_object_mut(), merged_debug(&last, block)) {
                object.extend(debug);
            }
            merged.push(next);
        } else if kind == "thinking" && last_kind == "thinking" && block_flag(block, "streaming") == block_flag(merged.last().unwrap(), "streaming") {
            let last = merged.pop().unwrap();
            let mut next = merge_thinking(&last, block);
            if let (Some(object), Value::Object(debug)) = (next.as_object_mut(), merged_debug(&last, block)) {
                object.extend(debug);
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
    let started = |block: &Value| block.get("startedAt").and_then(Value::as_str).map(str::to_string);
    let starts: Vec<String> = [started(a), started(b)].into_iter().flatten().collect();
    let start = starts.iter().min().cloned();
    let open = [a, b].iter().any(|part| part.get("startedAt").is_some() && part.get("durationMs").is_none());
    let ends: Vec<f64> = [a, b]
        .iter()
        .filter_map(|part| {
            let at = part.get("startedAt").and_then(Value::as_str)?;
            let duration = part.get("durationMs").and_then(Value::as_f64)?;
            Some(parse_date_ms(at) + duration)
        })
        .collect();
    let mut next = a.clone();
    next["thinking"] = json!(format!("{}\n{}", block_text(a, "thinking"), block_text(b, "thinking")));
    if let Some(start) = &start {
        next["startedAt"] = json!(start);
    } else if let Some(object) = next.as_object_mut() {
        object.remove("startedAt");
    }
    if !open && start.is_some() && !ends.is_empty() {
        let max_end = ends.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        next["durationMs"] = json!(max_end - parse_date_ms(start.as_ref().unwrap()) as f64);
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
    let (Ok(year), Ok(month), Ok(day)) = (value[0..4].parse::<i64>(), value[5..7].parse::<i64>(), value[8..10].parse::<i64>()) else {
        return 0.0;
    };
    let (Ok(hour), Ok(minute), Ok(second)) = (value[11..13].parse::<i64>(), value[14..16].parse::<i64>(), value[17..19].parse::<i64>()) else {
        return 0.0;
    };
    let mut millis = 0i64;
    if bytes.get(19) == Some(&b'.') {
        let digits: String = value[20..].chars().take_while(|ch| ch.is_ascii_digit()).collect();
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
        let a = ProjectionOptions { sessionId: "s1".into(), swarmMode: Some(true), ..Default::default() };
        assert!(same_options(&a, &a.clone()));
        assert!(!same_options(&a, &ProjectionOptions { swarmMode: None, ..a.clone() }));
        assert!(!same_options(&a, &ProjectionOptions { debugContext: Some(true), ..a.clone() }));
        let segments = split_segments(&[turn(true, "t1"), turn(false, "t2"), turn(true, "t3"), turn(false, "t4")]);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].len(), 2);
        assert_eq!(segments[1].len(), 2);
        assert_eq!(segments[1][0]["turn_id"], json!("t3"));
        assert!(split_segments(&[]).is_empty());
    }

    #[core::prelude::v1::test]
    fn builds_streaming_and_debug_metadata() {
        assert_eq!(streaming("running"), json!({ "streaming": true }));
        assert_eq!(streaming("completed"), json!({}));
        assert_eq!(debug_of(Some(json!({ "a": 1 }))), json!({ "debug": [{ "a": 1 }] }));
        assert_eq!(debug_of(None), json!({}));
        let a = json!({ "debug": [{ "x": 1 }] });
        let b = json!({ "debug": [{ "y": 2 }] });
        assert_eq!(merged_debug(&a, &b), json!({ "debug": [{ "x": 1 }, { "y": 2 }] }));
        assert_eq!(merged_debug(&json!({}), &json!({})), json!({}));
    }

    #[core::prelude::v1::test]
    fn merges_text_blocks_by_streaming_and_final() {
        let first = json!({ "kind": "text", "text": "a", "streaming": true });
        let second = json!({ "kind": "text", "text": "b", "streaming": true });
        let merged = merge_blocks(&[first.clone(), second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["text"], json!("a\nb"));
        // Different streaming state does not merge.
        let settled = json!({ "kind": "text", "text": "c", "streaming": false });
        assert_eq!(merge_blocks(&[first, settled]).len(), 2);
        // The final flag also separates text blocks.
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
        // One side still open: no duration.
        assert!(merged[0].get("durationMs").is_none());

        let a = json!({ "kind": "thinking", "thinking": "a", "startedAt": "2026-01-01T00:00:00.000Z", "durationMs": 1000.0 });
        let b = json!({ "kind": "thinking", "thinking": "b", "startedAt": "2026-01-01T00:00:01.000Z", "durationMs": 2000.0 });
        let merged = merge_thinking(&a, &b);
        assert_eq!(merged["startedAt"], json!("2026-01-01T00:00:00.000Z"));
        assert_eq!(merged["durationMs"], json!(3000.0));
        // No timing at all: fields are dropped.
        let plain = merge_thinking(&json!({ "kind": "thinking", "thinking": "a" }), &json!({ "kind": "thinking", "thinking": "b" }));
        assert!(plain.get("startedAt").is_none());
        assert!(plain.get("durationMs").is_none());
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn items_of(value: &Value, key: &str) -> Vec<Value> {
    value.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn no_null(mut object: Map<String, Value>) -> Value {
    object.retain(|_, value| !value.is_null());
    Value::Object(object)
}

/// `hidesRejectedSwarmCall`: an AgentSwarm call without agent refs is hidden
/// while swarm mode is off, or when it ended as a failed rejection.
pub fn hides_rejected_swarm_call(item: &Value, swarm_mode: Option<bool>) -> bool {
    let name = str_of(item, "name").unwrap_or("");
    let normalized = crate::packages::app_core::src::lib::normalize_tool_name::normalize_tool_name(name);
    if normalized != "agentswarm" || items_of(item, "agent_refs").len() > 0 {
        return false;
    }
    if str_of(item, "status") != Some("ended") {
        return swarm_mode == Some(false);
    }
    str_of(item, "outcome") == Some("failed") && swarm_rejection_of(item.get("error").or_else(|| item.get("output")).unwrap_or(&Value::Null))
}

/// Adapts a JSON error/output to `isSwarmRejection` (TS accepts a string or a
/// string array): arrays join with newlines, strings pass through, anything
/// else is treated as absent.
fn swarm_rejection_of(value: &Value) -> bool {
    match value {
        Value::String(text) => crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(Some(&[text.clone()])),
        Value::Array(items) => {
            let lines: Vec<String> = items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect();
            crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(Some(&lines))
        }
        _ => crate::packages::app_core::src::lib::parse_swarm_result::isSwarmRejection(None),
    }
}

/// `compactionErrorOf`: keep only optional fields that are defined.
pub fn compaction_error_of(error: &Value) -> Value {
    no_null(Map::from_iter([
        ("code".to_string(), error.get("code").cloned().unwrap_or(Value::Null)),
        ("message".to_string(), str_of(error, "message").map(|text| json!(text)).unwrap_or(Value::Null)),
        ("statusCode".to_string(), error.get("status_code").cloned().unwrap_or(Value::Null)),
        ("requestId".to_string(), error.get("request_id").cloned().unwrap_or(Value::Null)),
    ]))
}

/// `compactionTurn`: a `compaction` chat turn carrying trigger and token counts.
pub fn compaction_turn(item: &Value, no: f64) -> Value {
    let mut compaction = Map::new();
    compaction.insert("trigger".into(), item.get("trigger").cloned().unwrap_or(Value::Null));
    compaction.insert("tokensBefore".into(), item.get("tokens_before").cloned().unwrap_or(Value::Null));
    compaction.insert("tokensAfter".into(), item.get("tokens_after").cloned().unwrap_or(Value::Null));
    if let Some(error) = item.get("error").filter(|error| !error.is_null()) {
        compaction.insert("error".into(), compaction_error_of(error));
    }
    no_null(Map::from_iter([
        ("id".to_string(), item.get("item_id").cloned().unwrap_or(Value::Null)),
        ("role".to_string(), json!("compaction")),
        ("no".to_string(), json!(no)),
        ("text".to_string(), json!(str_of(item, "summary").unwrap_or(""))),
        ("compaction".to_string(), Value::Object(compaction)),
    ]))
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
                object.insert("mediaOrdinal".into(), json!(media_count));
            }
            next
        })
        .collect();
    let text = str_of(turn, "text").unwrap_or("");
    let (inline_files, inline_media) = inline_referenced_indexes(text);
    let file_count = ordered.len().saturating_sub(media_count);
    let file_pills = inline_files.iter().any(|index| *index <= file_count);
    let media_pills = inline_media.iter().any(|index| *index <= media_count);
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
            object.insert("attachments".into(), Value::Array(kept));
        }
        if file_pills || media_pills {
            object.insert("inlineAttachments".into(), Value::Array(ordered));
        } else {
            object.remove("inlineAttachments");
        }
    }
    next
}

/// Attachment link indexes referenced inline in the text: `(file, media)`
/// 1-based positions of `[name](kimi-code-composer://attachments/...)` links.
/// Image spans (`![alt](...)`) are masked first, exactly like TS
/// `maskImageSpans` + `inlineReferencedIndexes`.
fn inline_referenced_indexes(text: &str) -> (std::collections::HashSet<usize>, std::collections::HashSet<usize>) {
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
        } else if ch == '[' && label_start == -1 && i.checked_sub(1).map(|prev| units[prev] != '!' && units[prev] != '\\').unwrap_or(true) {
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
                if units.get(end).map(|c| c.is_ascii_digit() && *c != '0').unwrap_or(false) {
                    end += 1;
                    while units.get(end).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                        end += 1;
                    }
                    if units.get(end) == Some(&')') {
                        let number: usize = units[start..end].iter().collect::<String>().parse().unwrap_or(0);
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

/// TS `maskImageSpans`: replaces every `![alt](dest)` span with spaces.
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
    format!("{}{}", parts.join(""), units[cursor..].iter().collect::<String>())
}

/// `userTurn`: the chat turn for a user message, including steer phase, prompt
/// ids, skill/plugin activation fields and the attachment merge.
pub fn user_turn(item: &Value, prompt_id: Option<&str>, no: f64, undo_turn_id: Option<&str>) -> Value {
    let origin = item.get("origin").cloned().unwrap_or(Value::Null);
    let origin_kind = str_of(&origin, "kind").unwrap_or("");
    let steered = str_of(item, "placement") == Some("steer");
    let prompt_ids = items_of(item, "prompt_ids");
    let text = if origin_kind == "skill" || origin_kind == "plugin_command" {
        str_of(&origin, "args").unwrap_or("")
    } else {
        str_of(item, "text").unwrap_or("")
    };
    let steer_phase = if steered {
        Some(if prompt_ids.is_empty() { "sending" } else { "injected" })
    } else {
        None
    };
    let effective_prompt_ids: Option<Vec<Value>> = if steered && !prompt_ids.is_empty() {
        Some(prompt_ids.clone())
    } else {
        prompt_id.map(|id| vec![json!(id)])
    };
    let skill_activation = if origin_kind == "skill" {
        Some(no_null(Map::from_iter([
            ("name".to_string(), origin.get("name").cloned().unwrap_or(Value::Null)),
            ("path".to_string(), origin.get("path").cloned().unwrap_or(Value::Null)),
            ("args".to_string(), origin.get("args").cloned().unwrap_or(Value::Null)),
        ])))
    } else {
        None
    };
    let skills: Vec<Value> = items_of(item, "skills")
        .iter()
        .map(|skill| no_null(Map::from_iter([
            ("name".to_string(), skill.get("name").cloned().unwrap_or(Value::Null)),
            ("path".to_string(), skill.get("path").cloned().unwrap_or(Value::Null)),
            ("args".to_string(), skill.get("args").cloned().unwrap_or(Value::Null)),
        ])))
        .collect();
    let plugin_command = if origin_kind == "plugin_command" {
        Some(no_null(Map::from_iter([
            ("pluginId".to_string(), origin.get("plugin_id").cloned().unwrap_or(Value::Null)),
            ("commandName".to_string(), origin.get("command").cloned().unwrap_or(Value::Null)),
            ("args".to_string(), origin.get("args").cloned().unwrap_or(Value::Null)),
        ])))
    } else {
        None
    };
    let metadata = item.get("metadata").filter(|metadata| !metadata.is_null()).map(|metadata| vec![metadata.clone()]);
    let turn = no_null(Map::from_iter([
        ("id".to_string(), item.get("item_id").cloned().unwrap_or(Value::Null)),
        ("clientMetadata".to_string(), metadata.map(Value::Array).unwrap_or(Value::Null)),
        ("role".to_string(), json!("user")),
        ("no".to_string(), json!(no)),
        ("text".to_string(), json!(text)),
        ("undoTurnId".to_string(), undo_turn_id.map(|id| json!(id)).unwrap_or(Value::Null)),
        ("steered".to_string(), if steered { json!(true) } else { Value::Null }),
        ("steerPhase".to_string(), steer_phase.map(|phase| json!(phase)).unwrap_or(Value::Null)),
        ("promptIds".to_string(), effective_prompt_ids.map(Value::Array).unwrap_or(Value::Null)),
        ("skillActivation".to_string(), skill_activation.unwrap_or(Value::Null)),
        ("skillActivations".to_string(), if skills.is_empty() { Value::Null } else { Value::Array(skills) }),
        ("pluginCommand".to_string(), plugin_command.unwrap_or(Value::Null)),
        ("createdAt".to_string(), item.get("created_at").cloned().unwrap_or(Value::Null)),
    ]));
    with_attachments(&turn, &[])
}
