//! Port of `packages/app-core/src/conversation/reducer.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "packages/app-core/src/conversation/reducer.ts";
pub const TS_LINES: usize = 182;

pub const TS_FUNCTIONS: &[&str] = &[
    "applyConversationFrame",
    "mergeLatestPage",
    "prependOlderPage",
    "openingItem",
    "undoableOpener",
    "turnResult",
    "findPromptMessage",
    "findPromptTurn",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConversationView", "interface"),
    ("TurnResult", "type"),
    ("applyConversationFrame", "function"),
    ("mergeLatestPage", "function"),
    ("prependOlderPage", "function"),
    ("openingItem", "function"),
    ("undoableOpener", "function"),
    ("turnResult", "function"),
    ("findPromptMessage", "function"),
    ("findPromptTurn", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationView {
    pub turns: Vec<Value>,
    pub hasMore: bool,
    pub modelContext: Option<Value>,
}

pub const EMPTY_CONVERSATION: ConversationView = ConversationView {
    turns: Vec::new(),
    hasMore: false,
    modelContext: None,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnResult {
    Running,
    Completed,
    Cancelled,
    Failed,
}

impl TurnResult {
    pub const VALUES: &'static [&'static str] = &["running", "completed", "cancelled", "failed"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

impl Default for TurnResult {
    fn default() -> Self {
        Self::Completed
    }
}

fn obj(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    obj(value).and_then(|record| record.get(key)).and_then(Value::as_str)
}

fn items_of(turn: &Value) -> Vec<Value> {
    obj(turn)
        .and_then(|record| record.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn steps_of(turn: &Value) -> Vec<Value> {
    obj(turn)
        .and_then(|record| record.get("steps"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn set_turn_items(turn: &mut Value, items: Vec<Value>) {
    if let Some(record) = turn.as_object_mut() {
        record.insert("items".into(), Value::Array(items));
    }
}

fn upsert_turn_header(view: &ConversationView, header: &Value) -> ConversationView {
    let header_id = str_field(header, "turn_id").unwrap_or("");
    if let Some(index) = view.turns.iter().position(|turn| str_field(turn, "turn_id") == Some(header_id)) {
        let mut turns = view.turns.clone();
        let old_items = obj(&view.turns[index])
            .and_then(|record| record.get("items"))
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let mut next = header.clone();
        if let Some(record) = next.as_object_mut() {
            record.insert("items".into(), old_items);
        }
        turns[index] = next;
        return ConversationView {
            turns,
            hasMore: view.hasMore,
            modelContext: view.modelContext.clone(),
        };
    }
    let mut turn = header.clone();
    if let Some(record) = turn.as_object_mut() {
        record.insert("items".into(), Value::Array(Vec::new()));
    }
    let header_ordinal = obj(header).and_then(|record| record.get("ordinal")).and_then(Value::as_f64);
    let insert_at = view.turns.iter().position(|candidate| {
        let candidate_ordinal = obj(candidate)
            .and_then(|record| record.get("ordinal"))
            .and_then(Value::as_f64);
        match (candidate_ordinal, header_ordinal) {
            (Some(left), Some(right)) => left > right,
            _ => false,
        }
    });
    let mut turns = Vec::with_capacity(view.turns.len() + 1);
    match insert_at {
        Some(index) => {
            turns.extend_from_slice(&view.turns[..index]);
            turns.push(turn);
            turns.extend_from_slice(&view.turns[index..]);
        }
        None => {
            turns.extend_from_slice(&view.turns);
            turns.push(turn);
        }
    }
    ConversationView {
        turns,
        hasMore: view.hasMore,
        modelContext: view.modelContext.clone(),
    }
}

fn update_turn<F>(view: &ConversationView, turn_id: &str, update: F) -> ConversationView
where
    F: FnOnce(&Value) -> Option<Value>,
{
    let Some(index) = view
        .turns
        .iter()
        .rposition(|turn| str_field(turn, "turn_id") == Some(turn_id))
    else {
        return view.clone();
    };
    let current = &view.turns[index];
    let Some(next) = update(current) else {
        return view.clone();
    };
    let mut turns = view.turns.clone();
    turns[index] = next;
    ConversationView {
        turns,
        hasMore: view.hasMore,
        modelContext: view.modelContext.clone(),
    }
}

fn update_item<F>(view: &ConversationView, turn_id: &str, item_id: &str, update: F) -> ConversationView
where
    F: FnOnce(&Value) -> Option<Value>,
{
    update_turn(view, turn_id, |turn| {
        let items = items_of(turn);
        let Some(index) = items.iter().position(|item| str_field(item, "item_id") == Some(item_id)) else {
            return None;
        };
        let Some(next) = update(&items[index]) else {
            return None;
        };
        let mut next_items = items.clone();
        next_items[index] = next;
        let mut next_turn = turn.clone();
        set_turn_items(&mut next_turn, next_items);
        Some(next_turn)
    })
}

fn upsert_item(mut items: Vec<Value>, item: Value) -> Vec<Value> {
    let item_id = str_field(&item, "item_id").unwrap_or("").to_string();
    if let Some(index) = items
        .iter()
        .position(|candidate| str_field(candidate, "item_id") == Some(item_id.as_str()))
    {
        items[index] = item;
    } else {
        items.push(item);
    }
    items
}

fn upsert_step(mut steps: Vec<Value>, step: Value) -> Vec<Value> {
    let step_index = obj(&step).and_then(|record| record.get("index")).cloned();
    if let Some(index) = steps
        .iter()
        .position(|candidate| obj(candidate).and_then(|record| record.get("index")) == step_index.as_ref())
    {
        steps[index] = step;
        return steps;
    }
    let step_num = step_index.as_ref().and_then(Value::as_f64);
    let insert_at = steps.iter().position(|candidate| {
        let candidate_num = obj(candidate).and_then(|record| record.get("index")).and_then(Value::as_f64);
        match (candidate_num, step_num) {
            (Some(left), Some(right)) => left > right,
            _ => false,
        }
    });
    match insert_at {
        Some(index) => steps.insert(index, step),
        None => steps.push(step),
    }
    steps
}

fn append_delta(item: &Value, field: &str, delta: &str) -> Option<Value> {
    let record = item.as_object()?;
    let current = record.get(field);
    match current {
        None => {}
        Some(Value::String(_)) => {}
        Some(_) => return None,
    }
    let mut next = record.clone();
    let existing = current.and_then(Value::as_str).unwrap_or("");
    next.insert(field.to_string(), json!(format!("{existing}{delta}")));
    Some(Value::Object(next))
}

pub fn apply_conversation_frame(view: &ConversationView, frame: &Value) -> ConversationView {
    let frame_type = str_field(frame, "type").unwrap_or("");
    match frame_type {
        "turn.started" | "turn.ended" => {
            let header = obj(frame).and_then(|record| record.get("turn")).cloned().unwrap_or(Value::Null);
            upsert_turn_header(view, &header)
        }
        "turn.updated" => {
            let turn_id = str_field(frame, "turn_id").unwrap_or("");
            let step = obj(frame).and_then(|record| record.get("step")).cloned();
            let retry_present = obj(frame).is_some_and(|record| record.contains_key("retry"));
            let retry = obj(frame).and_then(|record| record.get("retry")).cloned();
            update_turn(view, turn_id, |turn| {
                let mut next = turn.clone();
                let record = next.as_object_mut()?;
                if let Some(step) = step.clone() {
                    let steps = upsert_step(steps_of(turn), step);
                    record.insert("steps".into(), Value::Array(steps));
                }
                if retry_present {
                    match retry.clone() {
                        Some(value) => {
                            record.insert("retry".into(), value);
                        }
                        None => {
                            record.remove("retry");
                        }
                    }
                } else {
                    record.remove("retry");
                }
                Some(next)
            })
        }
        "item.started" | "item.ended" => {
            let turn_id = str_field(frame, "turn_id").unwrap_or("");
            let item = obj(frame).and_then(|record| record.get("item")).cloned().unwrap_or(Value::Null);
            update_turn(view, turn_id, |turn| {
                let mut next_turn = turn.clone();
                set_turn_items(&mut next_turn, upsert_item(items_of(turn), item.clone()));
                Some(next_turn)
            })
        }
        "item.updated" => {
            let turn_id = str_field(frame, "turn_id").unwrap_or("");
            let item_id = str_field(frame, "item_id").unwrap_or("");
            let set = obj(frame)
                .and_then(|record| record.get("set"))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            update_item(view, turn_id, item_id, |item| {
                let mut next = item.as_object().cloned().unwrap_or_default();
                for (key, value) in &set {
                    next.insert(key.clone(), value.clone());
                }
                Some(Value::Object(next))
            })
        }
        "item.delta" => {
            let turn_id = str_field(frame, "turn_id").unwrap_or("");
            let item_id = str_field(frame, "item_id").unwrap_or("");
            let field = str_field(frame, "field").unwrap_or("");
            let delta = str_field(frame, "delta").unwrap_or("");
            update_item(view, turn_id, item_id, |item| append_delta(item, field, delta))
        }
        "item.removed" => {
            let turn_id = str_field(frame, "turn_id").unwrap_or("");
            let item_id = str_field(frame, "item_id").unwrap_or("");
            update_turn(view, turn_id, |turn| {
                let items = items_of(turn);
                let kept: Vec<Value> = items
                    .iter()
                    .filter(|item| str_field(item, "item_id") != Some(item_id))
                    .cloned()
                    .collect();
                if kept.len() == items.len() {
                    return None;
                }
                let mut next_turn = turn.clone();
                set_turn_items(&mut next_turn, kept);
                Some(next_turn)
            })
        }
        "turns.removed" => {
            let removed: Vec<String> = obj(frame)
                .and_then(|record| record.get("turn_ids"))
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let turns: Vec<Value> = view
                .turns
                .iter()
                .filter(|turn| !str_field(turn, "turn_id").is_some_and(|id| removed.iter().any(|r| r == id)))
                .cloned()
                .collect();
            if turns.len() == view.turns.len() {
                return view.clone();
            }
            ConversationView {
                turns,
                hasMore: view.hasMore,
                modelContext: view.modelContext.clone(),
            }
        }
        "model_context.snapshot" => {
            let mut snapshot = Map::new();
            if let Some(system_prompt) = obj(frame).and_then(|record| record.get("system_prompt")).cloned() {
                snapshot.insert("system_prompt".into(), system_prompt);
            }
            if let Some(tools) = obj(frame).and_then(|record| record.get("tools")).cloned() {
                snapshot.insert("tools".into(), tools);
            }
            ConversationView {
                turns: view.turns.clone(),
                hasMore: view.hasMore,
                modelContext: Some(Value::Object(snapshot)),
            }
        }
        _ => view.clone(),
    }
}

pub fn merge_latest_page(view: &ConversationView, page: &Value) -> ConversationView {
    let page_turns: Vec<Value> = obj(page)
        .and_then(|record| record.get("turns"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_more = obj(page).and_then(|record| record.get("has_more")).and_then(Value::as_bool).unwrap_or(false);
    let anchor = match page_turns.first() {
        Some(first) => {
            let first_id = str_field(first, "turn_id").unwrap_or("");
            view.turns
                .iter()
                .position(|turn| str_field(turn, "turn_id") == Some(first_id))
                .map(|index| index as isize)
                .unwrap_or(-1)
        }
        None => -1,
    };
    if anchor < 0 {
        return ConversationView {
            turns: page_turns,
            hasMore: has_more,
            modelContext: view.modelContext.clone(),
        };
    }
    let anchor = anchor as usize;
    let mut turns = Vec::with_capacity(anchor + page_turns.len());
    turns.extend_from_slice(&view.turns[..anchor]);
    turns.extend(page_turns);
    ConversationView {
        turns,
        hasMore: view.hasMore,
        modelContext: view.modelContext.clone(),
    }
}

pub fn prepend_older_page(view: &ConversationView, page: &Value) -> ConversationView {
    let page_turns: Vec<Value> = obj(page)
        .and_then(|record| record.get("turns"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_more = obj(page).and_then(|record| record.get("has_more")).and_then(Value::as_bool).unwrap_or(false);
    let mut turns = page_turns;
    turns.extend(view.turns.iter().cloned());
    ConversationView {
        turns,
        hasMore: has_more,
        modelContext: view.modelContext.clone(),
    }
}

pub fn opening_item(turn: &Value) -> Option<Value> {
    items_of(turn)
        .into_iter()
        .find(|item| str_field(item, "type") != Some("model_context"))
}

pub fn undoable_opener(turn: &Value) -> Option<Value> {
    if str_field(turn, "kind") != Some("agent") {
        return None;
    }
    let items = items_of(turn);
    for item in items {
        if str_field(&item, "type") != Some("user_message") || str_field(&item, "placement") != Some("opener") {
            continue;
        }
        let origin_kind = obj(&item)
            .and_then(|record| record.get("origin"))
            .and_then(|origin| origin.as_object())
            .and_then(|origin| origin.get("kind"))
            .and_then(Value::as_str);
        return match origin_kind {
            Some("user") | Some("skill") | Some("plugin_command") => Some(item),
            _ => None,
        };
    }
    None
}

pub fn turn_result(turn: &Value) -> TurnResult {
    if str_field(turn, "status") == Some("running") {
        return TurnResult::Running;
    }
    match str_field(turn, "outcome") {
        Some("failed") => TurnResult::Failed,
        Some("interrupted") => TurnResult::Cancelled,
        _ => TurnResult::Completed,
    }
}

pub fn find_prompt_message(turns: &[Value], prompt_id: &str) -> Option<(Value, Value)> {
    for turn in turns.iter().rev() {
        for item in items_of(turn) {
            if str_field(&item, "type") != Some("user_message") {
                continue;
            }
            let contains = obj(&item)
                .and_then(|record| record.get("prompt_ids"))
                .and_then(Value::as_array)
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(prompt_id)));
            if contains {
                return Some((turn.clone(), item));
            }
        }
    }
    None
}

pub fn find_prompt_turn(turns: &[Value], prompt_id: &str) -> Option<Value> {
    for turn in turns.iter().rev() {
        let contains = obj(turn)
            .and_then(|record| record.get("prompt_ids"))
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(prompt_id)));
        if contains {
            return Some(turn.clone());
        }
    }
    find_prompt_message(turns, prompt_id).map(|(turn, _)| turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, ordinal: i64, items: Vec<Value>) -> Value {
        json!({"turn_id": id, "ordinal": ordinal, "kind": "agent", "status": "ended", "steps": [], "items": items})
    }

    #[test]
    fn turn_and_item_frames_match_ts() {
        let view = ConversationView::default();
        let view = apply_conversation_frame(&view, &json!({"type": "turn.started", "turn": {"turn_id": "t2", "ordinal": 2, "kind": "agent", "status": "running", "steps": []}}));
        let view = apply_conversation_frame(&view, &json!({"type": "turn.started", "turn": {"turn_id": "t1", "ordinal": 1, "kind": "agent", "status": "running", "steps": []}}));
        assert_eq!(view.turns.iter().map(|t| t["turn_id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["t1", "t2"]);
        let view = apply_conversation_frame(&view, &json!({"type": "item.started", "turn_id": "t1", "item": {"item_id": "i1", "type": "assistant_message", "status": "running", "text": "hi"}}));
        let view = apply_conversation_frame(&view, &json!({"type": "item.delta", "turn_id": "t1", "item_id": "i1", "field": "text", "delta": " there"}));
        assert_eq!(view.turns[0]["items"][0]["text"], "hi there");
        let view = apply_conversation_frame(&view, &json!({"type": "item.updated", "turn_id": "t1", "item_id": "i1", "set": {"status": "ended"}}));
        assert_eq!(view.turns[0]["items"][0]["status"], "ended");
        let view = apply_conversation_frame(&view, &json!({"type": "turn.updated", "turn_id": "t1", "step": {"index": 1, "outcome": "completed", "started_at": "s"}}));
        assert_eq!(view.turns[0]["steps"][0]["index"], 1);
        let view = apply_conversation_frame(&view, &json!({"type": "item.delta", "turn_id": "t1", "item_id": "i1", "field": "text", "delta": "!"}));
        assert_eq!(view.turns[0]["items"][0]["text"], "hi there!");
        let view = apply_conversation_frame(&view, &json!({"type": "item.removed", "turn_id": "t1", "item_id": "i1"}));
        assert_eq!(view.turns[0]["items"].as_array().unwrap().len(), 0);
        let view = apply_conversation_frame(&view, &json!({"type": "turns.removed", "turn_ids": ["t2"]}));
        assert_eq!(view.turns.len(), 1);
    }

    #[test]
    fn model_context_snapshot_and_helpers_match_ts() {
        let view = ConversationView::default();
        let snapshot_frame = json!({
            "type": "model_context.snapshot",
            "system_prompt": "sys",
            "tools": [{"name": "read", "description": "d", "parameters": {}}]
        });
        let view = apply_conversation_frame(&view, &snapshot_frame);
        assert_eq!(view.modelContext.as_ref().and_then(|m| m.get("system_prompt")).and_then(Value::as_str), Some("sys"));

        let view = apply_conversation_frame(&view, &json!({"type": "turn.started", "turn": {"turn_id": "t1", "ordinal": 1, "kind": "agent", "status": "running", "steps": [], "prompt_ids": ["hp1"]}}));
        assert_eq!(view.modelContext.as_ref().and_then(|m| m.get("system_prompt")).and_then(Value::as_str), Some("sys"));
        assert!(find_prompt_turn(&view.turns, "hp1").is_some());

        let merged = merge_latest_page(&view, &json!({"turns": [], "has_more": false}));
        assert_eq!(merged.modelContext, view.modelContext);
        let prepended = prepend_older_page(&view, &json!({"turns": [], "has_more": false}));
        assert_eq!(prepended.modelContext, view.modelContext);

        let mixed_turn = turn(
            "m1",
            1,
            vec![
                json!({"item_id": "c1", "type": "model_context"}),
                json!({"item_id": "u1", "type": "user_message"}),
            ],
        );
        let opening = opening_item(&mixed_turn);
        assert_eq!(opening.as_ref().and_then(|i| i.get("item_id")).and_then(Value::as_str), Some("u1"));
    }

    #[test]
    fn pages_undo_and_prompt_lookup() {
        let view = ConversationView {
            turns: vec![turn("a", 1, vec![]), turn("b", 2, vec![]), turn("c", 3, vec![])],
            hasMore: true,
            modelContext: None,
        };
        let merged = merge_latest_page(&view, &json!({"turns": [turn("b", 2, vec![]), turn("b2", 4, vec![])], "has_more": false}));
        assert_eq!(merged.turns.iter().map(|t| t["turn_id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["a", "b", "b2"]);
        assert!(merged.hasMore);
        let prepended = prepend_older_page(&view, &json!({"turns": [turn("z", 0, vec![])], "has_more": false}));
        assert_eq!(prepended.turns[0]["turn_id"], "z");
        assert!(!prepended.hasMore);
        let opener = json!({"type": "user_message", "placement": "opener", "origin": {"kind": "skill", "name": "x"}, "text": "hi", "prompt_ids": ["p1"], "item_id": "u1"});
        let agent_turn = turn("t", 1, vec![opener]);
        assert!(undoable_opener(&agent_turn).is_some());
        assert!(find_prompt_message(&[agent_turn.clone()], "p1").is_some());
        assert!(find_prompt_message(&[agent_turn], "nope").is_none());
        assert_eq!(turn_result(&json!({"status": "running"})), TurnResult::Running);
        assert_eq!(turn_result(&json!({"status": "ended", "outcome": "interrupted"})), TurnResult::Cancelled);
        assert_eq!(turn_result(&json!({"status": "ended", "outcome": "failed"})), TurnResult::Failed);
        assert_eq!(turn_result(&json!({"status": "ended"})), TurnResult::Completed);
    }
}
