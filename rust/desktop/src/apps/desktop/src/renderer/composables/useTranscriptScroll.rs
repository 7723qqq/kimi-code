//! Port of `apps/desktop/src/renderer/composables/useTranscriptScroll.ts`.
//!
//! The TS binding wraps a Vue ref-based scroll controller. This port keeps the
//! pure derivations the binding computes: turn→question mapping, the active TOC
//! turn, the two style strings, the load-older guard and the transcript keydown
//! gate. DOM event plumbing stays with the GPUI renderer.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useTranscriptScroll.ts";
pub const TS_LINES: usize = 126;

pub const TS_FUNCTIONS: &[&str] = &["toHtmlEl", "useTranscriptScrollBinding"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("TranscriptScrollBindingOptions", "interface"),
    ("toHtmlEl", "function"),
    ("useTranscriptScrollBinding", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptTurn {
    pub id: String,
    pub role: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptScrollBindingOptions {
    pub sessionId: Option<String>,
    pub mobile: Option<bool>,
    pub turns: Vec<TranscriptTurn>,
    pub hasMoreMessages: bool,
    pub loadingMore: bool,
    pub conversationTocItems: Vec<String>,
    pub keyScrollBlocked: bool,
}

pub fn to_html_el(is_html_element: bool, component_el_is_html: bool) -> bool {
    is_html_element || component_el_is_html
}

pub fn content_wrap_style(dock_height: f64, dock_fade_px: f64) -> String {
    format!("padding-bottom: {}px", dock_height + dock_fade_px)
}

pub fn chat_dock_style(scrollbar_width: f64) -> String {
    format!("--panes-scrollbar-width: {scrollbar_width}px")
}

/// Each turn maps to the id of the latest user turn at or before it.
pub fn turn_question_ids(turns: &[TranscriptTurn]) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let mut question_id: Option<&str> = None;
    for turn in turns {
        if turn.role == "user" {
            question_id = Some(&turn.id);
        }
        if let Some(id) = question_id {
            result.insert(turn.id.clone(), id.to_string());
        }
    }
    result
}

pub fn active_turn_id(
    toc_items: &[String],
    following: bool,
    active_row_key: Option<&str>,
    question_ids: &HashMap<String, String>,
) -> Option<String> {
    if toc_items.is_empty() {
        return None;
    }
    if following {
        return toc_items.last().cloned();
    }
    active_row_key
        .and_then(|key| question_ids.get(key))
        .cloned()
        .or_else(|| toc_items.first().cloned())
}

/// The load-older guard: one in-flight load per session, only when more exist.
pub fn can_load_older(
    session_id: Option<&str>,
    loading_more: bool,
    loading_older: &HashSet<String>,
    has_more_messages: bool,
) -> Option<String> {
    let sid = session_id?;
    if loading_more || loading_older.contains(sid) || !has_more_messages {
        return None;
    }
    Some(sid.to_string())
}

pub fn is_editable_target(content_editable: bool, closest_input_or_textarea: bool) -> bool {
    content_editable || closest_input_or_textarea
}

pub struct TranscriptKeyEvent<'a> {
    pub key: &'a str,
    pub shift_key: bool,
    pub default_prevented: bool,
    pub key_scroll_blocked: bool,
    pub editable_target: bool,
    pub target_in_scroller: bool,
    pub target_is_body: bool,
    pub space_on_interactive: bool,
}

/// TS `onTranscriptKeyDown`: arrow/page keys scroll only for non-editable targets
/// inside the scroller (or the body), and Space is skipped over interactive rows.
pub fn should_scroll_on_key(event: &TranscriptKeyEvent<'_>) -> bool {
    let direction = crate::packages::app_core::src::lib::follow_scroll::scroll_key_direction(event.key, event.shift_key);
    if direction == 0 || event.default_prevented || event.key_scroll_blocked || event.editable_target {
        return false;
    }
    if !(event.target_in_scroller || event.target_is_body) {
        return false;
    }
    if event.key == " " && event.space_on_interactive {
        return false;
    }
    true
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptScrollBinding {
    pub options: TranscriptScrollBindingOptions,
    pub scroller_id: Option<String>,
    pub loading_older: HashSet<String>,
}

pub fn use_transcript_scroll_binding(options: TranscriptScrollBindingOptions) -> TranscriptScrollBinding {
    TranscriptScrollBinding {
        options,
        scroller_id: None,
        loading_older: HashSet::new(),
    }
}

pub fn bind_chat_pane(current: &mut Option<String>, next: Option<String>) -> bool {
    if *current == next {
        return false;
    }
    *current = next;
    true
}

pub fn on_transcript_key_down(event: &TranscriptKeyEvent<'_>) -> bool {
    should_scroll_on_key(event)
}

pub fn reveal_transcript_range(in_clamped_wrap: bool) -> (bool, bool) {
    if in_clamped_wrap {
        (true, true)
    } else {
        (false, false)
    }
}

pub fn follow_after_user_action() -> bool {
    true
}

pub fn handle_load_older_messages(
    session_id: Option<&str>,
    loading_more: bool,
    loading_older: &mut HashSet<String>,
    has_more_messages: bool,
) -> Option<String> {
    let sid = can_load_older(session_id, loading_more, loading_older, has_more_messages)?;
    loading_older.insert(sid.clone());
    Some(sid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, role: &str) -> TranscriptTurn {
        TranscriptTurn { id: id.to_string(), role: role.to_string() }
    }

    #[core::prelude::v1::test]
    fn maps_turns_to_latest_question() {
        let turns = vec![turn("u1", "user"), turn("a1", "assistant"), turn("u2", "user"), turn("a2", "assistant")];
        let ids = turn_question_ids(&turns);
        assert_eq!(ids.get("a1").map(String::as_str), Some("u1"));
        assert_eq!(ids.get("u2").map(String::as_str), Some("u2"));
        assert_eq!(ids.get("a2").map(String::as_str), Some("u2"));
        assert_eq!(turn_question_ids(&[turn("a0", "assistant")]).len(), 0);

        let toc = vec!["u1".to_string(), "u2".to_string()];
        assert_eq!(active_turn_id(&toc, true, None, &ids).as_deref(), Some("u2"));
        assert_eq!(active_turn_id(&toc, false, Some("a1"), &ids).as_deref(), Some("u1"));
        assert_eq!(active_turn_id(&toc, false, Some("unknown"), &ids).as_deref(), Some("u1"));
        assert_eq!(active_turn_id(&[], false, None, &ids), None);
    }

    #[core::prelude::v1::test]
    fn formats_styles_and_gates_loading() {
        assert_eq!(content_wrap_style(20.0, 48.0), "padding-bottom: 68px");
        assert_eq!(chat_dock_style(7.5), "--panes-scrollbar-width: 7.5px");
        let mut loading = HashSet::new();
        assert_eq!(can_load_older(Some("s1"), false, &loading, true).as_deref(), Some("s1"));
        assert_eq!(can_load_older(Some("s1"), true, &loading, true), None);
        assert_eq!(can_load_older(Some("s1"), false, &loading, false), None);
        loading.insert("s1".to_string());
        assert_eq!(can_load_older(Some("s1"), false, &loading, true), None);
        assert_eq!(can_load_older(None, false, &loading, true), None);
    }

    #[core::prelude::v1::test]
    fn gates_key_scrolling() {
        fn base(key: &str) -> TranscriptKeyEvent<'_> {
            TranscriptKeyEvent {
            key,
            shift_key: false,
            default_prevented: false,
            key_scroll_blocked: false,
            editable_target: false,
            target_in_scroller: true,
            target_is_body: false,
            space_on_interactive: false,
            }
        }
        assert!(should_scroll_on_key(&base("ArrowDown")));
        assert!(should_scroll_on_key(&base("PageUp")));
        assert!(!should_scroll_on_key(&base("a")));
        assert!(!should_scroll_on_key(&TranscriptKeyEvent { editable_target: true, ..base("ArrowDown") }));
        assert!(!should_scroll_on_key(&TranscriptKeyEvent { key_scroll_blocked: true, ..base("ArrowDown") }));
        assert!(!should_scroll_on_key(&TranscriptKeyEvent { default_prevented: true, ..base("ArrowDown") }));
        assert!(!should_scroll_on_key(&TranscriptKeyEvent { target_in_scroller: false, ..base("ArrowDown") }));
        assert!(should_scroll_on_key(&TranscriptKeyEvent { target_in_scroller: false, target_is_body: true, ..base("ArrowDown") }));
        assert!(!should_scroll_on_key(&TranscriptKeyEvent { space_on_interactive: true, ..base(" ") }));
        assert!(should_scroll_on_key(&base(" ")));
        assert!(is_editable_target(false, true));
        assert!(is_editable_target(true, false));
        assert!(!is_editable_target(false, false));
        assert!(to_html_el(true, false));
        assert!(!to_html_el(false, false));
    }
}
