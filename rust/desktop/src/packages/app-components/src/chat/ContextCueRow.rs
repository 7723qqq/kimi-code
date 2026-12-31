//! Port of `packages/app-components/src/chat/ContextCueRow.vue` (60 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::formatTokens::format_tokens;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ContextCueRow.vue";
pub const TS_LINES: usize = 60;

pub const TS_FUNCTIONS: &[&str] = &["cueIcon", "cueBody", "cuePreview", "cueSize", "cuePanelTitle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextCueData {
    pub id: String,
    pub kind: String,
    pub name: Option<String>,
    pub text: String,
    pub path: Option<String>,
    pub tools: Option<Value>,
}

pub fn cue_icon(kind: &str) -> &'static str {
    match kind {
        "reminder" => "bell",
        "skill" | "command" => "bolt",
        "hook" => "plugin",
        "trigger" => "refresh",
        "tool_schema" => "mcp",
        "note" => "message",
        _ => "message",
    }
}

pub fn cue_body(cue: &ContextCueData) -> String {
    match &cue.tools {
        None => cue.text.clone(),
        Some(tools) => {
            let tools_json = serde_json::to_string_pretty(tools).unwrap_or_default();
            [cue.text.as_str(), tools_json.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        }
    }
}

pub fn cue_preview(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => {
                in_tag = true;
                stripped.push(' ');
            }
            '>' if in_tag => {
                in_tag = false;
                stripped.push(' ');
            }
            _ if !in_tag => stripped.push(ch),
            _ => {}
        }
    }
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn cue_size(body_len: usize) -> String {
    tr_en("inspector.debug.chars").replace("{n}", &format_tokens(body_len as u64))
}

pub fn cue_panel_title(cue: &ContextCueData) -> String {
    let label = tr_en(&format!("inspector.debug.cue.{}", cue.kind));
    match cue.name.as_deref().filter(|s| !s.is_empty()) {
        Some(name) => format!("{label} · {name}"),
        None => label,
    }
}

pub fn cue_panel_title_locale(cue: &ContextCueData, locale: i18n::Locale) -> String {
    let label = i18n::t(locale, &format!("inspector.debug.cue.{}", cue.kind)).to_string();
    match cue.name.as_deref().filter(|s| !s.is_empty()) {
        Some(name) => format!("{label} · {name}"),
        None => label,
    }
}

pub fn context_cue_row_el(cue: &ContextCueData, locale: i18n::Locale, th: Theme) -> Div {
    let body = cue_body(cue);
    let preview = cue_preview(&cue.text);
    let size = i18n::t(locale, "inspector.debug.chars")
        .replace("{n}", &format_tokens(body.len() as u64));
    let mut row = div()
        .w_full()
        .max_w(px(READ_COL_W))
        .mt(px(4.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .text_size(px(12.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted)
                .child(cue_panel_title_locale(cue, locale)),
        );
    if !preview.is_empty() {
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(th.faint)
                .child(preview),
        );
    } else {
        row = row.child(div().flex_1());
    }
    row.child(div().flex_none().text_color(th.faint).child(size))
}

fn toggle(open: &mut bool) {
    *open = !*open;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_icons_formats_body_and_strips_tags_for_preview() {
        assert_eq!(cue_icon("reminder"), "bell");
        assert_eq!(cue_icon("skill"), "bolt");
        assert_eq!(cue_icon("tool_schema"), "mcp");
        assert_eq!(cue_preview("<tag>hello\n  world</tag>"), "hello world");

        let cue = ContextCueData {
            id: "c1".into(),
            kind: "note".into(),
            name: Some("ctx".into()),
            text: "body".into(),
            path: None,
            tools: Some(json!([{"name": "read"}])),
        };
        let body = cue_body(&cue);
        assert!(body.starts_with("body\n\n"));
        assert!(body.contains("\"read\""));
        assert_eq!(cue_size(42), "42 chars");
        assert_eq!(cue_panel_title(&cue), "Tool note · ctx");
        assert_eq!(
            i18n::t(i18n::Locale::Zh, "inspector.debug.chars"),
            "{n} 字符"
        );
        assert_eq!(
            i18n::t(i18n::Locale::Zh, "inspector.debug.cue.note"),
            "工具附注"
        );
    }
}
