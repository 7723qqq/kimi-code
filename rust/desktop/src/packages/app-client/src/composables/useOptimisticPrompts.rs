//! Port of `packages/app-client/src/composables/useOptimisticPrompts.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useOptimisticPrompts.ts";
pub const TS_LINES: usize = 149;

pub const TS_FUNCTIONS: &[&str] = &["useOptimisticPrompts"];

pub fn prompt_id_of(message: &Value) -> Option<&str> {
    message
        .get("metadata")
        .and_then(|meta| meta.get("kimiWeb.promptId"))
        .and_then(Value::as_str)
}

pub fn is_awaiting_server_queue(message: &Value) -> bool {
    let meta = message.get("metadata");
    meta.and_then(|m| m.get("kimiWeb.queued")).and_then(Value::as_bool) == Some(true)
        && meta.and_then(|m| m.get("kimiWeb.dequeued")).and_then(Value::as_bool) != Some(true)
}

pub fn is_unlaunched_accepted_steer(message: &Value) -> bool {
    let meta = message.get("metadata");
    meta.and_then(|m| m.get("kimiWeb.steered")).and_then(Value::as_bool) == Some(true)
        && meta.and_then(|m| m.get("kimiWeb.steerPhase")).and_then(Value::as_str) == Some("accepted")
}

fn turn_has_prompt(turn: &Value, prompt_id: &str) -> bool {
    let Some(items) = turn.get("items").and_then(Value::as_array) else { return false };
    items.iter().any(|item| {
        item.get("type").and_then(Value::as_str) == Some("user_message")
            && item.get("placement").and_then(Value::as_str) == Some("opener")
            && item
                .get("prompt_ids")
                .and_then(Value::as_array)
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(prompt_id)))
    })
}

pub fn find_prompt_turn<'a>(turns: &'a [Value], prompt_id: &str) -> Option<&'a Value> {
    turns.iter().find(|turn| turn_has_prompt(turn, prompt_id))
}

pub fn unechoed_optimistic_messages(optimistic: &[Value], turns: &[Value]) -> Vec<Value> {
    optimistic
        .iter()
        .filter(|message| match prompt_id_of(message) {
            None => true,
            Some(prompt_id) => find_prompt_turn(turns, prompt_id).is_none(),
        })
        .cloned()
        .collect()
}

pub fn pending_transcript_optimistic_messages(
    optimistic: &[Value],
    turns: &[Value],
    queued_prompt_ids: &[String],
) -> Vec<Value> {
    let unechoed = unechoed_optimistic_messages(optimistic, turns);
    let mut latest_by_prompt: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (index, message) in unechoed.iter().enumerate() {
        if let Some(prompt_id) = prompt_id_of(message) {
            latest_by_prompt.insert(prompt_id.to_string(), index);
        }
    }
    unechoed
        .into_iter()
        .enumerate()
        .filter(|(index, message)| {
            let Some(prompt_id) = prompt_id_of(message) else { return true };
            if latest_by_prompt.get(prompt_id) != Some(index) {
                return false;
            }
            if queued_prompt_ids.iter().any(|id| id == prompt_id) || is_awaiting_server_queue(message) {
                return message
                    .get("metadata")
                    .and_then(|m| m.get("kimiWeb.steered"))
                    .and_then(Value::as_bool)
                    == Some(true);
            }
            true
        })
        .map(|(_, message)| message)
        .collect()
}

pub fn prune_settled_optimistic_prompts(
    optimistic: &[Value],
    turns: &[Value],
    queued_prompt_ids: &[String],
    in_flight: bool,
    main_turn_running: bool,
    main_compacting: bool,
    pending_compaction: bool,
) -> Vec<Value> {
    if in_flight || main_turn_running || main_compacting || pending_compaction {
        return optimistic.to_vec();
    }
    optimistic
        .iter()
        .filter(|message| {
            let Some(prompt_id) = prompt_id_of(message) else { return false };
            queued_prompt_ids.iter().any(|id| id == prompt_id)
                || is_awaiting_server_queue(message)
                || is_unlaunched_accepted_steer(message)
                || find_prompt_turn(turns, prompt_id).is_some()
        })
        .cloned()
        .collect()
}

pub fn keep_queued_optimistic_prompts(optimistic: &[Value], queued_prompt_ids: &[String]) -> Vec<Value> {
    optimistic
        .iter()
        .filter(|message| {
            let Some(prompt_id) = prompt_id_of(message) else { return false };
            queued_prompt_ids.iter().any(|id| id == prompt_id)
                || is_awaiting_server_queue(message)
                || is_unlaunched_accepted_steer(message)
        })
        .cloned()
        .collect()
}

pub fn main_prompt_id_to_abort(
    optimistic: &[Value],
    queued_prompt_ids: &[String],
    tail_status: Option<&str>,
    tail_opener_prompt_id: Option<&str>,
    is_compacting_or_starting: bool,
) -> Option<String> {
    if tail_status == Some("running") {
        return tail_opener_prompt_id.map(str::to_string);
    }
    if is_compacting_or_starting {
        return None;
    }
    optimistic
        .iter()
        .rev()
        .filter_map(|message| prompt_id_of(message))
        .find(|prompt_id| !queued_prompt_ids.iter().any(|id| id == *prompt_id))
        .map(str::to_string)
}

/// `isPendingSteer(message)`.
pub fn is_pending_steer(message: &Value) -> bool {
    message
        .get("metadata")
        .and_then(|m| m.get("kimiWeb.steered"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// `nextOptimisticMsgId(seq)`.
pub fn next_optimistic_msg_id(seq: &mut u64) -> String {
    *seq += 1;
    format!("opt_{}", *seq)
}

/// `pruneEchoedPrompts(optimistic, echoedPromptIds)`.
pub fn prune_echoed_prompts(
    optimistic: &mut Vec<Value>,
    echoed_prompt_ids: &std::collections::HashSet<String>,
) -> usize {
    let before = optimistic.len();
    optimistic.retain(|msg| {
        prompt_id_of(msg).is_none_or(|id| !echoed_prompt_ids.contains(id))
    });
    before.saturating_sub(optimistic.len())
}

pub fn use_optimistic_prompts() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(prompt_id: Option<&str>, metadata: Value) -> Value {
        let mut metadata = metadata;
        if let Some(id) = prompt_id {
            metadata["kimiWeb.promptId"] = json!(id);
        }
        json!({ "metadata": metadata })
    }

    fn echo_turn(prompt_id: &str) -> Value {
        json!({"items": [{"type": "user_message", "placement": "opener", "prompt_ids": [prompt_id]}]})
    }

    #[core::prelude::v1::test]
    fn filters_unechoed_and_pending_optimistic_messages() {
        let optimistic = vec![
            message(Some("p1"), json!({})),
            message(Some("p2"), json!({"kimiWeb.queued": true})),
            message(Some("p2"), json!({"kimiWeb.queued": true, "kimiWeb.steered": true})),
            message(None, json!({})),
        ];
        let turns = vec![echo_turn("p1"), echo_turn("p2")];
        let unechoed = unechoed_optimistic_messages(&optimistic, &turns);
        assert_eq!(unechoed.len(), 1);
        assert!(prompt_id_of(&unechoed[0]).is_none());

        let pending = pending_transcript_optimistic_messages(
            &[
                message(Some("p1"), json!({})),
                message(Some("p1"), json!({})),
                message(Some("p2"), json!({"kimiWeb.queued": true})),
                message(Some("p3"), json!({"kimiWeb.queued": true, "kimiWeb.steered": true})),
                message(None, json!({})),
            ],
            &[],
            &[],
        );
        let ids: Vec<Option<&str>> = pending.iter().map(prompt_id_of).collect();
        assert_eq!(ids, vec![Some("p1"), Some("p3"), None]);
    }

    #[core::prelude::v1::test]
    fn prunes_keeps_queued_and_finds_abortable_prompt() {
        let optimistic = vec![
            message(Some("settled"), json!({})),
            message(Some("queued"), json!({})),
            message(Some("accepted"), json!({"kimiWeb.queued": true, "kimiWeb.steered": true, "kimiWeb.steerPhase": "accepted"})),
            message(None, json!({})),
        ];
        let turns = vec![echo_turn("settled"), echo_turn("accepted")];
        let kept = prune_settled_optimistic_prompts(&optimistic, &turns, &["queued".into()], false, false, false, false);
        let ids: Vec<&str> = kept.iter().filter_map(prompt_id_of).collect();
        assert_eq!(ids, vec!["settled", "queued", "accepted"]);
        assert_eq!(
            prune_settled_optimistic_prompts(&optimistic, &turns, &[], true, false, false, false).len(),
            4
        );
        let queued_keep = keep_queued_optimistic_prompts(&optimistic, &["queued".into()]);
        let ids: Vec<&str> = queued_keep.iter().filter_map(prompt_id_of).collect();
        assert_eq!(ids, vec!["queued", "accepted"]);

        assert_eq!(
            main_prompt_id_to_abort(&optimistic, &["queued".into()], Some("running"), Some("opener"), false).as_deref(),
            Some("opener")
        );
        assert_eq!(main_prompt_id_to_abort(&optimistic, &["queued".into()], None, None, true), None);
        assert_eq!(
            main_prompt_id_to_abort(&optimistic, &["queued".into()], Some("ended"), None, false).as_deref(),
            Some("accepted")
        );
    }
}
