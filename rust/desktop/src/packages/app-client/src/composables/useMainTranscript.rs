//! Port of `packages/app-client/src/composables/useMainTranscript.ts`.
//!
//! Transcript assembly: append uncovered optimistic prompts (held first prompt
//! plus unechoed optimistic messages) after projected base turns with turn
//! numbers continuing after non-compaction turns.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useMainTranscript.ts";
pub const TS_LINES: usize = 61;

pub const TS_FUNCTIONS: &[&str] = &["useMainTranscript"];

pub fn pending_turn_start_number(base_turns: &[Value]) -> usize {
    base_turns
        .iter()
        .filter(|turn| turn.get("role").and_then(Value::as_str) != Some("compaction"))
        .count()
        + 1
}

pub fn assemble_main_transcript(
    mut base_turns: Vec<Value>,
    held_first_prompt: Option<Value>,
    unechoed_optimistic_messages: Vec<Value>,
    mut build_pending_turn: impl FnMut(Value, usize) -> Value,
) -> Vec<Value> {
    let mut uncovered: Vec<Value> = Vec::new();
    if let Some(held) = held_first_prompt {
        uncovered.push(held);
    }
    uncovered.extend(unechoed_optimistic_messages);
    if uncovered.is_empty() {
        return base_turns;
    }
    let start_no = pending_turn_start_number(&base_turns);
    for (index, message) in uncovered.into_iter().enumerate() {
        base_turns.push(build_pending_turn(message, start_no + index));
    }
    base_turns
}

/// Queued prompt view item mirroring `QueuedPromptView` built by `useMainTranscript.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueuedPromptEntry {
    pub id: String,
    pub source: &'static str,
    pub text: String,
    pub edit_text: Option<String>,
    pub attachment_count: usize,
}

/// Builder mirroring `createMainTranscript()` (`getFileUrl`, `getSessionMediaUrl`, `queued` `append`).
#[derive(Clone, Debug, Default)]
pub struct MainTranscriptBuilder {
    pub seen_ids: std::collections::HashSet<String>,
    pub queued: Vec<QueuedPromptEntry>,
}

impl MainTranscriptBuilder {
    pub fn get_file_url(file_id: &str, resolver: &dyn Fn(&str) -> String) -> String {
        resolver(file_id)
    }

    pub fn get_session_media_url(
        session_id: &str,
        file_id: &str,
        resolver: &dyn Fn(&str, &str) -> String,
    ) -> String {
        resolver(session_id, file_id)
    }

    /// `append(id, source, message, metadata, skills)` inside `useMainTranscript.ts`.
    pub fn append(
        &mut self,
        id: &str,
        source: &'static str,
        steered: bool,
        text: &str,
        edit_text: Option<&str>,
        display_text: Option<&str>,
        skills: &[(String, Option<String>)],
        attachment_count: usize,
    ) -> bool {
        if steered || !self.seen_ids.insert(id.to_string()) {
            return false;
        }
        let resolved_text = if let Some(display) = display_text.filter(|s| !s.is_empty()) {
            display.to_string()
        } else if !text.is_empty() {
            text.to_string()
        } else {
            skills
                .iter()
                .map(|(name, args)| match args.as_deref() {
                    Some(a) if !a.is_empty() => format!("/{name} {a}"),
                    _ => format!("/{name}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        self.queued.push(QueuedPromptEntry {
            id: id.to_string(),
            source,
            text: resolved_text,
            edit_text: edit_text.map(str::to_string),
            attachment_count,
        });
        true
    }
}

pub fn create_main_transcript() -> MainTranscriptBuilder {
    MainTranscriptBuilder::default()
}

pub fn use_main_transcript() -> MainTranscriptBuilder {
    create_main_transcript()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn numbers_pending_turns_skipping_compaction_rows() {
        let base = vec![
            json!({"role": "user", "text": "hi"}),
            json!({"role": "compaction"}),
            json!({"role": "assistant", "text": "hello"}),
        ];
        assert_eq!(pending_turn_start_number(&base), 3);
        assert_eq!(pending_turn_start_number(&[]), 1);
        let built = assemble_main_transcript(
            base,
            Some(json!({"id": "held"})),
            vec![json!({"id": "opt1"}), json!({"id": "opt2"})],
            |message, number| json!({"number": number, "message": message}),
        );
        assert_eq!(built.len(), 6);
        assert_eq!(built[3], json!({"number": 3, "message": {"id": "held"}}));
        assert_eq!(built[4], json!({"number": 4, "message": {"id": "opt1"}}));
        assert_eq!(built[5], json!({"number": 5, "message": {"id": "opt2"}}));

        let untouched = assemble_main_transcript(vec![json!({"role": "user"})], None, vec![], |_, _| unreachable!());
        assert_eq!(untouched.len(), 1);
    }
}
