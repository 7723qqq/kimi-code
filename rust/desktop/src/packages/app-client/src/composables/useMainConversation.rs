//! Port of `packages/app-client/src/composables/useMainConversation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMainConversation.ts";
pub const TS_LINES: usize = 209;

pub const TS_FUNCTIONS: &[&str] = &["useMainConversation"];

pub const MAIN_AGENT_ID: &str = "main";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainExecutionState {
    pub turn_id: Option<String>,
    pub status: &'static str,
    pub resolving: bool,
}

pub fn awaited_interaction_ids(turn: Option<&Value>) -> Vec<String> {
    let Some(items) = turn.and_then(|turn| turn.get("items")).and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("tool_call"))
        .filter(|item| item.get("stage").and_then(Value::as_str) == Some("awaiting_approval"))
        .filter_map(|item| item.get("interaction_id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

pub fn opener_prompt_id(turn: Option<&Value>) -> Option<String> {
    let items = turn?.get("items")?.as_array()?;
    let opener = items
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("user_message"))
        .filter(|item| item.get("placement").and_then(Value::as_str) == Some("opener"))
        .or_else(|| {
            items.iter().find(|item| {
                item.get("type").and_then(Value::as_str) == Some("user_message")
                    && item.get("placement").and_then(Value::as_str) == Some("opener")
            })
        })?;
    opener.get("prompt_ids")?.as_array()?.first().and_then(Value::as_str).map(str::to_string)
}

pub fn is_blocking_task_output(input: Option<&Value>) -> bool {
    input
        .and_then(|value| value.get("timeout"))
        .and_then(Value::as_f64)
        .is_some_and(|timeout| timeout > 0.0)
}

pub fn main_agent_running(state_status: Option<&str>, session_main_turn_active: bool) -> bool {
    match state_status {
        Some(status) => status == "running",
        None => session_main_turn_active,
    }
}

pub fn latest_main_agent_turn_running(loaded: bool, has_load_error: bool, turns: &[Value]) -> bool {
    if !loaded || has_load_error {
        return false;
    }
    turns
        .iter()
        .rev()
        .find(|turn| turn.get("kind").and_then(Value::as_str) == Some("agent"))
        .and_then(|turn| turn.get("status").and_then(Value::as_str))
        == Some("running")
}

pub fn main_turn_running(
    state_status: Option<&str>,
    session_main_turn_active: bool,
    loaded: bool,
    has_load_error: bool,
    turns: &[Value],
) -> bool {
    main_agent_running(state_status, session_main_turn_active)
        || latest_main_agent_turn_running(loaded, has_load_error, turns)
}

pub fn is_main_compacting_or_starting(agent_compacting: bool, compact_starting: bool) -> bool {
    agent_compacting || compact_starting
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionExecutionInput {
    pub connected: bool,
    pub loaded: bool,
    pub turns: Vec<Value>,
    pub expected_turn_number: Option<u64>,
    pub main_turn_running: bool,
    pub awaited_interaction_ids: Vec<String>,
    pub approvals_answered: Vec<bool>,
}

pub fn session_execution_state(input: &SessionExecutionInput) -> MainExecutionState {
    if !input.connected || !input.loaded {
        return MainExecutionState { turn_id: None, status: "unknown", resolving: false };
    }
    let last = input.turns.last();
    let turn_id = last.and_then(|turn| turn.get("turn_id")).and_then(Value::as_str).map(str::to_string);
    let turn_number = last.and_then(|turn| turn.get("turn_number")).and_then(Value::as_f64);
    if let Some(expected) = input.expected_turn_number {
        let Some(number) = turn_number else {
            return MainExecutionState { turn_id: None, status: "unknown", resolving: false };
        };
        if (number as u64) < expected {
            return MainExecutionState { turn_id: None, status: "unknown", resolving: false };
        }
        let kind = last.and_then(|turn| turn.get("kind")).and_then(Value::as_str);
        let status = last.and_then(|turn| turn.get("status")).and_then(Value::as_str);
        if number as u64 != expected || kind != Some("agent") || status != Some("running") {
            return MainExecutionState { turn_id: None, status: "idle", resolving: false };
        }
    }
    if !input.main_turn_running {
        return MainExecutionState { turn_id, status: "idle", resolving: false };
    }
    if !input.awaited_interaction_ids.is_empty() {
        let resolving = input
            .awaited_interaction_ids
            .iter()
            .enumerate()
            .all(|(index, _)| input.approvals_answered.get(index).copied().unwrap_or(false));
        return MainExecutionState { turn_id, status: "paused", resolving };
    }
    MainExecutionState { turn_id, status: "running", resolving: false }
}

pub fn main_wait_for_call_id(turns: &[Value]) -> Option<String> {
    let tail = turns.last()?;
    if tail.get("status").and_then(Value::as_str) != Some("running") {
        return None;
    }
    let items = tail.get("items")?.as_array()?;
    items
        .iter()
        .rev()
        .find(|item| {
            if item.get("type").and_then(Value::as_str) != Some("tool_call")
                || item.get("status").and_then(Value::as_str) != Some("running")
            {
                return false;
            }
            let name = item.get("name").and_then(Value::as_str);
            match name {
                Some("WaitFor") => true,
                Some("TaskOutput") => is_blocking_task_output(item.get("input")),
                _ => false,
            }
        })
        .and_then(|item| item.get("item_id").and_then(Value::as_str).map(str::to_string))
}

pub fn main_wait_for_waiting(turns: &[Value]) -> bool {
    main_wait_for_call_id(turns).is_some()
}

pub fn main_conversation_status(
    input: &crate::packages::app_client::src::composables::useConversationStatus::ConversationStatusInput<'_>,
) -> crate::packages::app_core::src::client::types::ConversationStatus {
    crate::packages::app_client::src::composables::useConversationStatus::conversation_status(input)
}

pub fn assemble_transcript(
    base_turns: Vec<Value>,
    held_first_prompt: Option<Value>,
    unechoed_optimistic_messages: Vec<Value>,
    build_pending_turn: impl FnMut(Value, usize) -> Value,
) -> Vec<Value> {
    crate::packages::app_client::src::composables::useMainTranscript::assemble_main_transcript(
        base_turns,
        held_first_prompt,
        unechoed_optimistic_messages,
        build_pending_turn,
    )
}

/// Entry descriptor returned by `main_conversation_of` / `active_main_conversation`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MainConversationEntry {
    pub session_id: String,
    pub loaded: bool,
    pub has_load_error: bool,
    pub turns: Vec<Value>,
}

/// Controller mirroring `useMainConversation()`.
#[derive(Clone, Debug, Default)]
pub struct MainConversationController {
    pub entries: std::collections::HashMap<String, MainConversationEntry>,
    pub active_session_id: Option<String>,
}

impl MainConversationController {
    pub fn main_conversation_of(&self, session_id: &str) -> Option<&MainConversationEntry> {
        self.entries.get(session_id)
    }

    pub fn main_turns_of(&self, session_id: &str) -> &[Value] {
        self.main_conversation_of(session_id)
            .map(|e| e.turns.as_slice())
            .unwrap_or(&[])
    }

    pub fn active_main_conversation(&self) -> Option<&MainConversationEntry> {
        let sid = self.active_session_id.as_deref()?;
        let entry = self.main_conversation_of(sid)?;
        entry.loaded.then_some(entry)
    }

    pub fn has_loaded_messages(&self, session_id: &str) -> bool {
        self.main_conversation_of(session_id).is_some_and(|e| e.loaded)
    }

    pub fn when_main_conversation_loaded(
        &self,
        session_id: &str,
        wait_loaded: &mut dyn FnMut(&str),
    ) -> bool {
        if let Some(entry) = self.main_conversation_of(session_id) {
            if !entry.loaded {
                wait_loaded(session_id);
            }
            return true;
        }
        false
    }

    pub fn await_session_execution_state(
        &self,
        input: &SessionExecutionInput,
    ) -> MainExecutionState {
        session_execution_state(input)
    }

    pub fn observe_active_main_conversation(
        &mut self,
        next_sid: Option<String>,
        activate: &mut dyn FnMut(&str),
        deactivate: &mut dyn FnMut(&str),
    ) {
        let prev = self.active_session_id.take();
        if let Some(prev_sid) = prev.as_deref() {
            if next_sid.as_deref() != Some(prev_sid) {
                deactivate(prev_sid);
            }
        }
        if let Some(sid) = next_sid.as_deref() {
            activate(sid);
        }
        self.active_session_id = next_sid;
    }

    pub fn observe_debug_context(
        &self,
        enabled: bool,
        replace_main: &mut dyn FnMut(),
        replace_aux: &mut dyn FnMut(),
        set_debug_context: &mut dyn FnMut(bool),
    ) {
        replace_main();
        replace_aux();
        set_debug_context(enabled);
    }
}

pub fn use_main_conversation() -> MainConversationController {
    MainConversationController::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn extracts_awaited_interactions_and_opener_prompt() {
        let turn = json!({
            "turn_id": "t1",
            "turn_number": 1,
            "kind": "agent",
            "status": "running",
            "items": [
                {"type":"user_message","placement":"opener","prompt_ids":["p1"]},
                {"type":"tool_call","stage":"awaiting_approval","interaction_id":"i1"},
                {"type":"tool_call","stage":"awaiting_approval","interaction_id":"i2"},
                {"type":"tool_call","stage":"done","interaction_id":"i3"}
            ]
        });
        assert_eq!(awaited_interaction_ids(Some(&turn)), vec!["i1", "i2"]);
        assert_eq!(awaited_interaction_ids(None), Vec::<String>::new());
        assert_eq!(opener_prompt_id(Some(&turn)).as_deref(), Some("p1"));
        assert_eq!(opener_prompt_id(Some(&json!({"items": []}))), None);
        assert_eq!(opener_prompt_id(None), None);
        assert!(is_blocking_task_output(Some(&json!({"timeout": 5}))));
        assert!(!is_blocking_task_output(Some(&json!({"timeout": 0}))));
        assert!(!is_blocking_task_output(Some(&json!({"timeout": "5"}))));
        assert!(!is_blocking_task_output(None));
    }

    #[core::prelude::v1::test]
    fn computes_running_compaction_and_execution_state() {
        assert!(main_agent_running(Some("running"), false));
        assert!(!main_agent_running(Some("idle"), true));
        assert!(main_agent_running(None, true));
        let running_turn = json!({"turn_id": "t1", "turn_number": 2, "kind": "agent", "status": "running", "items": []});
        let turns = vec![running_turn];
        assert!(latest_main_agent_turn_running(true, false, &turns));
        assert!(!latest_main_agent_turn_running(false, false, &turns));
        assert!(!latest_main_agent_turn_running(true, true, &turns));
        assert!(main_turn_running(None, false, true, false, &turns));
        assert!(is_main_compacting_or_starting(true, false));
        assert!(is_main_compacting_or_starting(false, true));

        let input = SessionExecutionInput {
            connected: true,
            loaded: true,
            turns: turns.clone(),
            expected_turn_number: Some(2),
            main_turn_running: true,
            awaited_interaction_ids: vec!["i1".into(), "i2".into()],
            approvals_answered: vec![true, false],
        };
        let state = session_execution_state(&input);
        assert_eq!(state.status, "paused");
        assert!(!state.resolving);
        assert_eq!(state.turn_id.as_deref(), Some("t1"));

        let answered = SessionExecutionInput { approvals_answered: vec![true, true], ..input.clone() };
        assert!(session_execution_state(&answered).resolving);
        let idle_expected = SessionExecutionInput { expected_turn_number: Some(1), ..input.clone() };
        assert_eq!(session_execution_state(&idle_expected).status, "idle");
        assert_eq!(session_execution_state(&idle_expected).turn_id, None);
        let unknown_expected = SessionExecutionInput { expected_turn_number: Some(3), turns: vec![json!({"turn_id":"t0"})], ..input.clone() };
        assert_eq!(session_execution_state(&unknown_expected).status, "unknown");
        let disconnected = SessionExecutionInput { connected: false, ..input };
        assert_eq!(session_execution_state(&disconnected).status, "unknown");
    }

    #[core::prelude::v1::test]
    fn finds_blocking_wait_for_or_task_output() {
        let waiting = json!({"status":"running","items":[
            {"type":"tool_call","status":"running","name":"Read","item_id":"x"},
            {"type":"tool_call","status":"running","name":"TaskOutput","item_id":"y","input":{"timeout":5}}
        ]});
        assert_eq!(main_wait_for_call_id(&[waiting.clone()]).as_deref(), Some("y"));
        assert!(main_wait_for_waiting(&[waiting]));
        let wait_for = json!({"status":"running","items":[{"type":"tool_call","status":"running","name":"WaitFor","item_id":"w"}]});
        assert_eq!(main_wait_for_call_id(&[wait_for]).as_deref(), Some("w"));
        let ended = json!({"status":"ended","items":[]});
        assert_eq!(main_wait_for_call_id(&[ended]), None);
        assert!(!main_wait_for_waiting(&[]));
    }
}
