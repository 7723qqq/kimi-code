//! Port of `packages/app-core/src/lib/modelThinking.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn thinking_availability(caps: &[String], adaptive: bool, has_model: bool) -> &'static str {
    if !has_model {
        return "toggle";
    }
    if caps.iter().any(|c| c == "always_thinking") {
        return "always-on";
    }
    if caps.iter().any(|c| c == "thinking") || adaptive {
        return "toggle";
    }
    "unsupported"
}


pub fn thinking_segments(efforts: &[String], availability: &str) -> Vec<String> {
    if !efforts.is_empty() {
        if availability == "always-on" {
            return efforts.to_vec();
        }
        let mut out = vec!["off".to_string()];
        out.extend(efforts.iter().cloned());
        return out;
    }
    match availability {
        "always-on" => vec!["on".to_string()],
        "unsupported" => vec!["off".to_string()],
        _ => vec!["on".to_string(), "off".to_string()],
    }
}

pub fn thinking_default_level(
    efforts: &[String],
    default_effort: Option<&str>,
    availability: &str,
) -> String {
    if availability == "unsupported" {
        return "off".to_string();
    }
    if !efforts.is_empty() {
        if let Some(d) = default_effort {
            // The declared effort only wins when the model actually supports it.
            if efforts.iter().any(|effort| effort == d) {
                return d.to_string();
            }
        }
        return efforts[efforts.len() / 2].clone();
    }
    "on".to_string()
}

/// `levelDeclaredBy`: the level is one of the model's segments.
pub fn level_declared_by(segments: &[String], level: &str) -> bool {
    segments.iter().any(|segment| segment == level)
}

/// `isThinkingOn`: anything but `off`.
pub fn is_thinking_on(level: &str) -> bool {
    level != "off"
}

/// `effectiveThinkingLevel`: the explicit level, else the model default.
pub fn effective_thinking_level(level: Option<&str>, default_level: &str) -> String {
    level.map(str::to_string).unwrap_or_else(|| default_level.to_string())
}

/// `thinkingLevelToConfig`: the `{ enabled, effort? }` wire object.
pub fn thinking_level_to_config(level: &str) -> serde_json::Value {
    match level {
        "off" => serde_json::json!({ "enabled": false }),
        "on" => serde_json::json!({ "enabled": true }),
        other => serde_json::json!({ "enabled": true, "effort": other }),
    }
}

/// `thinkingLevelToPersist`: managed Kimi picks above the model's ceiling are
/// capped at it (the declared effort or the middle effort).
pub fn thinking_level_to_persist(
    is_managed_provider: bool,
    efforts: &[String],
    default_effort: Option<&str>,
    level: &str,
) -> String {
    if !is_managed_provider {
        return level.to_string();
    }
    let Some(picked) = efforts.iter().position(|effort| effort == level) else {
        return level.to_string();
    };
    let declared = default_effort.and_then(|default| efforts.iter().position(|effort| effort == default));
    let ceiling = match declared {
        Some(index) => index,
        None => efforts.len() / 2,
    };
    match efforts.get(ceiling) {
        Some(ceiling_level) if picked >= ceiling => ceiling_level.clone(),
        _ => level.to_string(),
    }
}

/// `thinkingLevelFromConfig`: reads `{ enabled, effort }` from the stored config.
pub fn thinking_level_from_config(thinking: Option<&serde_json::Value>, segments: &[String]) -> Option<String> {
    let thinking = thinking?.as_object()?;
    if thinking.get("enabled").and_then(serde_json::Value::as_bool) == Some(false) {
        return if level_declared_by(segments, "off") { Some("off".to_string()) } else { None };
    }
    if let Some(effort) = thinking.get("effort").and_then(serde_json::Value::as_str) {
        if level_declared_by(segments, effort) {
            return Some(effort.to_string());
        }
    }
    None
}

/// `thinkingLevelForModelSwitch`: on a switch, the new model's default (or its
/// first segment) replaces the current level.
pub fn thinking_level_for_model_switch(
    current_level: Option<&str>,
    is_switch: bool,
    has_model: bool,
    default_level: &str,
    segments: &[String],
) -> Option<String> {
    if !is_switch || !has_model {
        return current_level.map(str::to_string);
    }
    if level_declared_by(segments, default_level) {
        return Some(default_level.to_string());
    }
    Some(segments.first().cloned().unwrap_or_else(|| "off".to_string()))
}

/// Per-session pending-thinking tokens (`pendingThinkingBySession`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingThinking {
    seq: u64,
    by_session: std::collections::BTreeMap<String, u64>,
}

impl PendingThinking {
    /// `markThinkingPending`: stores a fresh token for the session.
    pub fn mark(&mut self, session_id: &str) -> u64 {
        self.seq += 1;
        self.by_session.insert(session_id.to_string(), self.seq);
        self.seq
    }

    /// `ackThinkingPending`: clears only when the token is still current.
    pub fn ack(&mut self, session_id: &str, token: Option<u64>) -> bool {
        let Some(token) = token else {
            return false;
        };
        if self.by_session.get(session_id) != Some(&token) {
            return false;
        }
        self.by_session.remove(session_id);
        true
    }

    pub fn token(&self, session_id: &str) -> Option<u64> {
        self.by_session.get(session_id).copied()
    }
}

/// `foldDaemonThinkingLevel`: ignores daemon updates while a write is pending.
pub fn fold_daemon_thinking_level(
    thinking_by_session: &mut std::collections::BTreeMap<String, String>,
    pending: &PendingThinking,
    session_id: &str,
    daemon_level: &str,
) {
    if pending.token(session_id).is_some() {
        return;
    }
    thinking_by_session.insert(session_id.to_string(), daemon_level.to_string());
}

pub fn effort_label(effort: &str) -> String {
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => effort.to_string(),
    }
}

pub fn commit_thinking_level(draft: &str, default_level: &str) -> String {
    if draft == "off" {
        "off".to_string()
    } else if draft == "on" {
        default_level.to_string()
    } else {
        draft.to_string()
    }
}


pub fn strip_attachment_link_labels(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close) = text[i..].find("](") {
                let label_start = i + 1;
                let label_end = i + close;
                if let Some(paren) = text[label_end..].find(')') {
                    out.push_str(&text[label_start..label_end]);
                    i = label_end + paren + 1;
                    continue;
                }
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelThinkingInfo {
    pub capabilities: Vec<String>,
    pub supportEfforts: Vec<String>,
    pub defaultEffort: String,
    pub adaptiveThinking: bool,
}

pub fn model_thinking_availability(model: Option<&ModelThinkingInfo>) -> &'static str {
    match model {
        None => "toggle",
        Some(model) => {
            let adaptive = model.adaptiveThinking;
            thinking_availability(&model.capabilities, adaptive, true)
        }
    }
}

pub fn default_thinking_level_for(model: Option<&ModelThinkingInfo>) -> String {
    let availability = model_thinking_availability(model);
    if availability == "unsupported" {
        return "off".to_string();
    }
    let Some(model) = model else {
        return "on".to_string();
    };
    if model.supportEfforts.is_empty() {
        return "on".to_string();
    }
    thinking_default_level(
        &model.supportEfforts,
        (!model.defaultEffort.is_empty()).then_some(model.defaultEffort.as_str()),
        availability,
    )
}

pub fn segments_for(model: Option<&ModelThinkingInfo>) -> Vec<String> {
    let availability = model_thinking_availability(model);
    let efforts = model.map(|model| model.supportEfforts.as_slice()).unwrap_or(&[]);
    thinking_segments(efforts, availability)
}

pub fn level_declared_by_model(model: Option<&ModelThinkingInfo>, level: &str) -> bool {
    level_declared_by(&segments_for(model), level)
}

pub fn efforts_of(model: Option<&ModelThinkingInfo>) -> &[String] {
    model.map(|m| m.supportEfforts.as_slice()).unwrap_or(&[])
}

pub fn middle_of(efforts: &[String]) -> Option<&str> {
    efforts.get(efforts.len() / 2).map(String::as_str)
}

pub fn commit_level(model: Option<&ModelThinkingInfo>, draft: &str) -> String {
    let default = default_thinking_level_for(model);
    commit_thinking_level(draft, &default)
}

pub fn mark_thinking_pending(pending: &mut PendingThinking, session_id: &str) -> u64 {
    pending.mark(session_id)
}

pub fn ack_thinking_pending(
    pending: &mut PendingThinking,
    session_id: &str,
    token: Option<u64>,
) -> bool {
    pending.ack(session_id, token)
}
