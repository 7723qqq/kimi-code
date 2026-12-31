//! Ported from apps/desktop/src/main/browser/browser-element-semantics.ts (48 lines).
//! The DOM reads are modelled as plain inputs so the role/name decision tables
//! stay testable without a renderer.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SENSITIVE_AUTOCOMPLETE_TOKENS: [&str; 5] =
    ["current-password", "new-password", "one-time-code", "cc-number", "cc-csc"];

/// browser-element-semantics.ts: isSensitive
pub fn is_sensitive(autocomplete: &str, tag_name: &str, input_type: &str, sensitive_tokens: &[&str]) -> bool {
    let autocomplete = autocomplete.trim().to_lowercase();
    if autocomplete
        .split_whitespace()
        .any(|token| sensitive_tokens.contains(&token))
    {
        return true;
    }
    tag_name.eq_ignore_ascii_case("input") && input_type.trim().eq_ignore_ascii_case("password")
}

/// browser-element-semantics.ts: roleOf
pub fn role_of(
    explicit_role: Option<&str>,
    tag_name: &str,
    input_type: &str,
    has_list: bool,
    is_content_editable: bool,
) -> String {
    if let Some(role) = explicit_role {
        if !role.is_empty() {
            return role.to_string();
        }
    }
    let tag = tag_name.to_lowercase();
    match tag.as_str() {
        "a" => return "link".into(),
        "button" => return "button".into(),
        "select" => return "combobox".into(),
        "textarea" => return "textbox".into(),
        _ => {}
    }
    if tag.len() == 2 && tag.starts_with('h') && tag.as_bytes()[1].is_ascii_digit() {
        return "heading".into();
    }
    if tag == "input" {
        return match input_type.to_lowercase().as_str() {
            "checkbox" => "checkbox".into(),
            "radio" => "radio".into(),
            "button" | "submit" | "reset" => "button".into(),
            "range" => "slider".into(),
            "search" => {
                if has_list {
                    "combobox".into()
                } else {
                    "searchbox".into()
                }
            }
            "number" => "spinbutton".into(),
            _ => "textbox".into(),
        };
    }
    if is_content_editable {
        "textbox".into()
    } else {
        "generic".into()
    }
}

/// browser-element-semantics.ts: nameOf — the precedence chain, with the
/// element texts already resolved by the caller.
pub fn name_of(
    labelled_by_text: Option<&str>,
    aria_label: Option<&str>,
    alt: Option<&str>,
    title: Option<&str>,
    label_text: Option<&str>,
    placeholder: Option<&str>,
    sensitive: bool,
    text_of: &str,
) -> String {
    if let Some(label) = labelled_by_text.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return label.to_string();
    }
    for direct in [aria_label, alt, title] {
        if let Some(value) = direct.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            return value.to_string();
        }
    }
    if let Some(label) = label_text.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return label.to_string();
    }
    let fallback = match placeholder {
        Some(value) => value,
        None if sensitive => "",
        None => text_of,
    };
    fallback.trim().to_string()
}

pub fn element_semantics_self_checks() -> Result<(), String> {
    if !is_sensitive("current-password", "input", "text", &SENSITIVE_AUTOCOMPLETE_TOKENS) {
        return Err("autocomplete token".into());
    }
    if !is_sensitive("", "INPUT", "password", &SENSITIVE_AUTOCOMPLETE_TOKENS) {
        return Err("password input".into());
    }
    if is_sensitive("off", "input", "text", &SENSITIVE_AUTOCOMPLETE_TOKENS) {
        return Err("non sensitive".into());
    }
    let cases: &[(&str, &str, &str, bool, &str)] = &[
        ("a", "text", "", false, "link"),
        ("button", "text", "", false, "button"),
        ("select", "text", "", false, "combobox"),
        ("textarea", "text", "", false, "textbox"),
        ("h2", "text", "", false, "heading"),
        ("input", "checkbox", "", false, "checkbox"),
        ("input", "radio", "", false, "radio"),
        ("input", "submit", "", false, "button"),
        ("input", "range", "", false, "slider"),
        ("input", "search", "", false, "searchbox"),
        ("input", "search", "", true, "combobox"),
        ("input", "number", "", false, "spinbutton"),
        ("input", "text", "", false, "textbox"),
        ("div", "text", "", true, "textbox"),
        ("div", "text", "", false, "generic"),
    ];
    for (tag, input_type, _, has_list, want) in cases {
        let got = role_of(None, tag, input_type, *has_list, *tag == "div" && *want == "textbox");
        if got != *want {
            return Err(format!("role_of({tag},{input_type}) = {got}, want {want}"));
        }
    }
    if role_of(Some("menuitem"), "div", "text", false, false) != "menuitem" {
        return Err("explicit role".into());
    }
    if name_of(Some("  "), Some(" aria "), None, None, None, Some("ph"), false, "text") != "aria" {
        return Err("aria label".into());
    }
    if name_of(None, None, None, None, Some(" label "), Some("ph"), false, "text") != "label" {
        return Err("label text".into());
    }
    if name_of(None, None, None, None, None, Some(" ph "), false, "text") != "ph" {
        return Err("placeholder".into());
    }
    if name_of(None, None, None, None, None, None, true, "text") != "" {
        return Err("sensitive hides text".into());
    }
    if name_of(None, None, None, None, None, None, false, " text ") != "text" {
        return Err("text fallback".into());
    }
    Ok(())
}

pub fn browser_element_semantics() -> &'static [&'static str] {
    &SENSITIVE_AUTOCOMPLETE_TOKENS
}
