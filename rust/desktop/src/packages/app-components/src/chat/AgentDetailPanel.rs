//! Port of `packages/app-components/src/chat/AgentDetailPanel.vue` (431 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;
use crate::packages::app_core::src::client::types::{AgentMember, ChatTurn, TurnAttachment};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/AgentDetailPanel.vue";
pub const TS_LINES: usize = 431;

pub const TS_FUNCTIONS: &[&str] = &[
    "measurePromptClamp",
    "togglePrompt",
    "jumpToBottom",
    "onTranscriptScroll",
    "cancelReadySchedule",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const PROMPT_CLAMP_LINES: f64 = 6.0;
pub const READY_FALLBACK_MS: f64 = 32.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub member: Value,
    pub turns: Vec<Value>,
    pub running: bool,
    pub loading: bool,
    pub loadError: bool,
    pub hasMore: bool,
    pub loadingMore: bool,
    pub loadMoreError: bool,
    pub cwd: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaLabels {
    pub image: String,
    pub video: String,
}

pub fn media_labels(locale: Locale) -> MediaLabels {
    MediaLabels {
        image: t(locale, "composer.attachmentImage").to_string(),
        video: t(locale, "composer.attachmentVideo").to_string(),
    }
}

pub fn is_bash(member: &AgentMember) -> bool {
    member.kind_str() == "bash"
}

pub fn prompt_text(member: &AgentMember) -> Option<String> {
    let raw = member.prompt.as_str();
    if raw.trim().is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

pub fn prompt_clampable(scroll_height: f64, line_height: f64) -> bool {
    if !line_height.is_finite() || line_height <= 0.0 {
        return false;
    }
    scroll_height > line_height * PROMPT_CLAMP_LINES + 1.0
}

pub fn is_prompt_clamped(clampable: bool, expanded: bool) -> bool {
    clampable && !expanded
}

pub fn transcript_turns(member: &AgentMember, turns: &[ChatTurn]) -> Vec<ChatTurn> {
    let Some(prompt) = prompt_text(member) else {
        return turns.to_vec();
    };
    let Some(index) = turns.iter().position(|turn| turn.role == "user") else {
        return turns.to_vec();
    };
    if turns[index].text != prompt {
        return turns.to_vec();
    }
    let has_legacy_attachments = !turns[index].attachments.is_empty();
    if !has_legacy_attachments {
        turns
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, turn)| turn.clone())
            .collect()
    } else {
        turns
            .iter()
            .enumerate()
            .map(|(i, turn)| {
                let mut clone = turn.clone();
                if i == index {
                    clone.text.clear();
                }
                clone
            })
            .collect()
    }
}

pub fn prompt_attachments(member: &AgentMember, turns: &[ChatTurn]) -> Vec<TurnAttachment> {
    let Some(prompt) = prompt_text(member) else {
        return Vec::new();
    };
    turns
        .iter()
        .find(|turn| turn.role == "user" && turn.text == prompt)
        .map(|turn| turn.inlineAttachments.clone())
        .unwrap_or_default()
}

pub fn working(member: &AgentMember, transcript_turn_count: usize, loading: bool) -> bool {
    member.status == "running"
        && member.phase != "queued"
        && member.phase != "suspended"
        && !(loading && transcript_turn_count == 0)
}

pub fn fallback_output(member: &AgentMember) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut output = Vec::new();
    let command = member.prompt.trim();
    let placeholder = (!command.is_empty()).then(|| format!("$ {command}"));
    let output_lines = member.outputLines.join("\n");
    for value in [member.suspendedReason.as_str(), member.text.as_str(), output_lines.as_str()] {
        let block = value.trim();
        if block.is_empty() || seen.contains(block) {
            continue;
        }
        if placeholder.as_deref() == Some(block) {
            continue;
        }
        seen.insert(block.to_string());
        output.push(block.to_string());
    }
    output
}

pub fn fallback_prose(member: &AgentMember) -> bool {
    member.kind_str() == "subagent"
}

pub fn fallback_working_label(locale: Locale, fallback_output_count: usize) -> String {
    t(
        locale,
        if fallback_output_count > 0 {
            "conversation.requesting"
        } else {
            "conversation.working"
        },
    )
    .to_string()
}

// The script uses `fallbackOutput.value.length > 0 ? 'conversation.working'
// : 'conversation.requesting'` — note the inverted branch relative to the
// label below in the component; keep the exact Vue condition.
pub fn fallback_working_label_for_locale(locale: Locale, has_fallback_output: bool) -> String {
    t(
        locale,
        if has_fallback_output {
            "conversation.working"
        } else {
            "conversation.requesting"
        },
    )
    .to_string()
}

pub fn output_loading(member: &AgentMember) -> bool {
    member.outputLoading
}

pub fn show_empty_output(
    member: &AgentMember,
    is_working: bool,
    fallback_output_count: usize,
) -> bool {
    !output_loading(member)
        && member.kind_str() == "tool"
        && !is_working
        && fallback_output_count == 0
}

pub fn show_output_state(
    member: &AgentMember,
    is_working: bool,
    fallback_output_count: usize,
) -> bool {
    output_loading(member) || show_empty_output(member, is_working, fallback_output_count)
}

pub fn type_label(member: &AgentMember) -> Option<String> {
    let subagent_type = member.subagentType.trim();
    if subagent_type.is_empty() {
        return None;
    }
    let mut chars = subagent_type.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_uppercase(), chars.as_str()))
}

pub fn model_label(
    member: &AgentMember,
    model_display: &dyn Fn(&str) -> Option<String>,
    subagent_effort: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let parts: Vec<String> = [
        model_display(&member.model),
        subagent_effort(&member.thinkingEffort),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub fn meta_label(
    member: &AgentMember,
    model_display: &dyn Fn(&str) -> Option<String>,
    subagent_effort: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let parts: Vec<String> = [
        type_label(member),
        model_label(member, model_display, subagent_effort),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentDetailPanelState {
    pub identity: String,
    pub prompt_clampable: bool,
    pub prompt_expanded: bool,
    pub prompt_observer_attached: bool,
    pub content_ready: bool,
    pub ready_frame_step: u8,
    pub ready_timer_pending: bool,
    pub next_tick_measure_pending: bool,
    pub transcript_scroll_handled: bool,
}

impl Default for AgentDetailPanelState {
    fn default() -> Self {
        Self {
            identity: String::new(),
            prompt_clampable: false,
            prompt_expanded: false,
            prompt_observer_attached: false,
            content_ready: false,
            ready_frame_step: 0,
            ready_timer_pending: false,
            next_tick_measure_pending: false,
            transcript_scroll_handled: false,
        }
    }
}

impl AgentDetailPanelState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn measure_prompt_clamp(&mut self, scroll_height: f64, line_height: f64) {
        if !line_height.is_finite() || line_height <= 0.0 {
            return;
        }
        self.prompt_clampable = prompt_clampable(scroll_height, line_height);
    }

    pub fn watch_prompt_text(&mut self) {
        self.prompt_expanded = false;
        self.next_tick_measure_pending = true;
    }

    pub fn finish_next_tick_measure(&mut self) -> bool {
        std::mem::take(&mut self.next_tick_measure_pending)
    }

    pub fn attach_prompt_observer(&mut self) {
        self.prompt_observer_attached = true;
    }

    pub fn detach_prompt_observer(&mut self) {
        self.prompt_observer_attached = false;
    }

    pub fn toggle_prompt(&mut self, hold: impl FnOnce(bool)) -> bool {
        hold(self.prompt_expanded);
        self.prompt_expanded = !self.prompt_expanded;
        self.prompt_expanded
    }

    pub fn is_prompt_clamped(&self) -> bool {
        is_prompt_clamped(self.prompt_clampable, self.prompt_expanded)
    }

    pub fn cancel_ready_schedule(&mut self) {
        self.ready_frame_step = 0;
        self.ready_timer_pending = false;
    }

    pub fn watch_identity(&mut self, identity: impl Into<String>, has_raf: bool) {
        let identity = identity.into();
        if self.identity != identity {
            self.prompt_expanded = false;
        }
        self.identity = identity;
        self.content_ready = false;
        self.cancel_ready_schedule();
        if has_raf {
            self.ready_frame_step = 1;
        } else {
            self.ready_timer_pending = true;
        }
    }

    pub fn on_ready_frame(&mut self) -> bool {
        match self.ready_frame_step {
            1 => {
                self.ready_frame_step = 2;
                false
            }
            2 => {
                self.ready_frame_step = 0;
                self.content_ready = true;
                true
            }
            _ => false,
        }
    }

    pub fn on_ready_timeout(&mut self) -> bool {
        if !self.ready_timer_pending {
            return false;
        }
        self.cancel_ready_schedule();
        self.content_ready = true;
        true
    }

    pub fn on_transcript_scroll(&mut self) {
        self.transcript_scroll_handled = true;
    }

    pub fn jump_to_bottom(&self) -> bool {
        true
    }

    pub fn on_before_unmount(&mut self) {
        self.cancel_ready_schedule();
        self.prompt_observer_attached = false;
    }
}

impl Props {
    pub fn agent_detail_panel_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .id("agent-detail-panel")
            .flex()
            .flex_col()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member() -> AgentMember {
        AgentMember {
            id: "a1".into(),
            toolCallId: "t1".into(),
            name: "Worker".into(),
            kind: Value::String("subagent".into()),
            subagentType: "reviewer".into(),
            model: "k2".into(),
            thinkingEffort: "high".into(),
            phase: "working".into(),
            status: "running".into(),
            prompt: "Do the thing".into(),
            outputLines: vec!["$ Do the thing".into(), "line".into()],
            outputLoading: false,
            outputUnavailable: false,
            text: "line".into(),
            suspendedReason: String::new(),
            swarmIndex: 0.0,
        }
    }

    fn turn(role: &str, text: &str) -> ChatTurn {
        ChatTurn {
            role: role.into(),
            text: text.into(),
            ..ChatTurn::default()
        }
    }

    #[core::prelude::v1::test]
    fn derives_labels_prompt_state_and_clamp() {
        assert_eq!(media_labels(Locale::En).image, "Image");
        assert_eq!(media_labels(Locale::Zh).video, "视频");
        let m = member();
        assert!(!is_bash(&m));
        assert_eq!(prompt_text(&m).as_deref(), Some("Do the thing"));
        let mut blank = m.clone();
        blank.prompt = "   ".into();
        assert_eq!(prompt_text(&blank), None);
        assert!(prompt_clampable(100.0, 15.0));
        assert!(!prompt_clampable(91.0, 15.0));
        assert!(!prompt_clampable(100.0, 0.0));
        assert!(is_prompt_clamped(true, false));
        assert!(!is_prompt_clamped(true, true));
        assert_eq!(type_label(&m).as_deref(), Some("Reviewer"));
        assert_eq!(
            model_label(&m, &|v| Some(v.to_uppercase()), &|v| Some(v.to_string())).as_deref(),
            Some("K2 · high")
        );
        assert_eq!(
            meta_label(&m, &|_| Some("K2".into()), &|_| Some("high".into())).as_deref(),
            Some("Reviewer · K2 · high")
        );
        let mut no_type = m.clone();
        no_type.subagentType = "  ".into();
        assert_eq!(type_label(&no_type), None);
        assert_eq!(
            model_label(&m, &|_| None, &|_| None),
            None
        );
    }

    #[core::prelude::v1::test]
    fn filters_transcript_turns_and_attachments() {
        let m = member();
        let turns = vec![turn("user", "Do the thing"), turn("assistant", "ok")];
        let filtered = transcript_turns(&m, &turns);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].role, "assistant");
        let mut with_attachment = turns.clone();
        with_attachment[0].attachments.push(TurnAttachment::default());
        with_attachment[0].inlineAttachments.push(TurnAttachment::default());
        let filtered = transcript_turns(&m, &with_attachment);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].text, "");
        assert_eq!(prompt_attachments(&m, &with_attachment).len(), 1);
        let mut other_prompt = m.clone();
        other_prompt.prompt = "Different".into();
        assert_eq!(transcript_turns(&other_prompt, &turns).len(), 2);
        let mut empty_prompt = m.clone();
        empty_prompt.prompt = String::new();
        assert_eq!(transcript_turns(&empty_prompt, &turns).len(), 2);
        let no_user = vec![turn("assistant", "hi")];
        assert_eq!(transcript_turns(&m, &no_user).len(), 1);
    }

    #[core::prelude::v1::test]
    fn computes_working_fallback_output_and_output_state() {
        let m = member();
        assert!(working(&m, 1, false));
        assert!(!working(&m, 0, true));
        let mut queued = m.clone();
        queued.phase = "queued".into();
        assert!(!working(&queued, 1, false));
        let mut suspended = m.clone();
        suspended.phase = "suspended".into();
        assert!(!working(&suspended, 1, false));
        assert_eq!(fallback_output(&m), vec!["line".to_string(), "$ Do the thing\nline".to_string()]);
        let mut only_placeholder = m.clone();
        only_placeholder.outputLines = vec!["$ Do the thing".into()];
        assert_eq!(fallback_output(&only_placeholder), vec!["line".to_string()]);
        let mut with_reason = m.clone();
        with_reason.suspendedReason = "paused".into();
        with_reason.text = "paused".into();
        with_reason.outputLines = vec!["paused".into(), "more".into()];
        let output = fallback_output(&with_reason);
        assert_eq!(output, vec!["paused".to_string(), "paused\nmore".to_string()]);
        let mut tool = m.clone();
        tool.kind = Value::String("tool".into());
        tool.text = String::new();
        tool.outputLines = vec![];
        tool.prompt = String::new();
        tool.suspendedReason = String::new();
        assert!(show_empty_output(&tool, false, 0));
        assert!(show_output_state(&tool, false, 0));
        tool.outputLoading = true;
        assert!(show_output_state(&tool, false, 0));
        assert!(!show_empty_output(&tool, false, 0));
        assert!(fallback_prose(&m));
        assert_eq!(fallback_working_label(Locale::En, 1), "Requesting…");
        assert_eq!(fallback_working_label_for_locale(Locale::En, true), "Working…");
        assert_eq!(fallback_working_label_for_locale(Locale::Zh, false), "请求中…");
    }

    #[core::prelude::v1::test]
    fn state_tracks_prompt_clamp_expansion_and_ready_schedule() {
        let mut state = AgentDetailPanelState::new();
        state.measure_prompt_clamp(100.0, 15.0);
        assert!(state.prompt_clampable);
        assert!(state.is_prompt_clamped());
        let mut held = None;
        assert!(state.toggle_prompt(|expanded| held = Some(expanded)));
        assert_eq!(held, Some(false));
        assert!(!state.is_prompt_clamped());
        state.watch_prompt_text();
        assert!(!state.prompt_expanded);
        assert!(state.finish_next_tick_measure());
        assert!(!state.finish_next_tick_measure());
        state.attach_prompt_observer();
        state.on_transcript_scroll();
        assert!(state.transcript_scroll_handled);
        assert!(state.jump_to_bottom());
        state.watch_identity("a1", true);
        assert!(!state.content_ready);
        assert!(!state.on_ready_frame());
        assert!(state.on_ready_frame());
        assert!(state.content_ready);
        state.watch_identity("a2", false);
        assert!(state.ready_timer_pending);
        assert!(state.on_ready_timeout());
        assert!(state.content_ready);
        assert!(!state.on_ready_timeout());
        state.on_before_unmount();
        assert!(!state.prompt_observer_attached);
        assert_eq!(state.ready_frame_step, 0);
        state.detach_prompt_observer();
        assert!(!state.prompt_observer_attached);
    }
}
