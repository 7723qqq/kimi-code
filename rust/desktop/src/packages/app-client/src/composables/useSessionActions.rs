//! Port of `packages/app-client/src/composables/useSessionActions.ts`.
//!
//! Pure wiring helper on top of `client::sessionActions`: resolves main undo
//! targets from conversation turns and detects compaction running state.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionActions.ts";
pub const TS_LINES: usize = 48;

pub const TS_FUNCTIONS: &[&str] = &["useSessionActions"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainUndoTarget {
    pub turn_id: String,
    pub text: String,
}

fn turn_id(turn: &Value) -> Option<String> {
    turn.get("turn_id").and_then(Value::as_str).map(str::to_string)
}

fn undoable_text(turn: &Value) -> Option<String> {
    let opener = crate::packages::app_core::src::conversation::reducer::undoable_opener(turn)?;
    opener.get("text").and_then(Value::as_str).map(str::to_string)
}

pub fn main_undo_target_for(turns: &[Value], target_turn_id: Option<&str>) -> Option<MainUndoTarget> {
    match target_turn_id {
        Some(id) => {
            let turn = turns.iter().find(|turn| turn_id(turn).as_deref() == Some(id))?;
            let text = undoable_text(turn)?;
            Some(MainUndoTarget { turn_id: id.to_string(), text })
        }
        None => turns.iter().rev().find_map(|turn| {
            let text = undoable_text(turn)?;
            Some(MainUndoTarget { turn_id: turn_id(turn)?, text })
        }),
    }
}

pub fn is_compaction_running(compact_flush_held: bool, main_compacting_or_starting: bool) -> bool {
    compact_flush_held || main_compacting_or_starting
}

pub fn create_shared_session_actions(turns: &[Value], target_turn_id: Option<&str>) -> Option<MainUndoTarget> {
    main_undo_target_for(turns, target_turn_id)
}

pub fn use_session_actions(turns: &[Value], target_turn_id: Option<&str>) -> Option<MainUndoTarget> {
    create_shared_session_actions(turns, target_turn_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn turn(id: &str, undo_text: Option<&str>) -> Value {
        let mut value = json!({
            "turn_id": id,
            "kind": "agent",
            "status": "ended",
            "items": [
                { "type": "user_message", "placement": "opener", "prompt_ids": ["p1"], "text": "hi" }
            ]
        });
        if let Some(_text) = undo_text {
            value["items"][0]["placement"] = json!("opener");
            value["items"][0]["text"] = json!(undo_text);
            value["items"][0]["origin"] = json!({"kind": "user"});
        } else {
            value["items"][0]["placement"] = json!("followup");
        }
        value
    }

    #[core::prelude::v1::test]
    fn resolves_latest_or_specific_undo_target() {
        let turns = vec![turn("t1", Some("first")), turn("t2", None), turn("t3", Some("third"))];
        assert_eq!(
            main_undo_target_for(&turns, None),
            Some(MainUndoTarget { turn_id: "t3".into(), text: "third".into() })
        );
        assert_eq!(
            main_undo_target_for(&turns, Some("t1")),
            Some(MainUndoTarget { turn_id: "t1".into(), text: "first".into() })
        );
        assert_eq!(main_undo_target_for(&turns, Some("t2")), None);
        assert_eq!(main_undo_target_for(&turns, Some("missing")), None);
        assert_eq!(main_undo_target_for(&[], None), None);
        assert!(is_compaction_running(true, false));
        assert!(is_compaction_running(false, true));
        assert!(!is_compaction_running(false, false));
    }
}
