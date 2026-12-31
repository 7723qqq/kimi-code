//! Port of `packages/app-components/src/chat/tool-calls/GrepTool.vue` (130 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/GrepTool.vue";
pub const TS_LINES: usize = 130;

pub const TS_FUNCTIONS: &[&str] = &["isContentSearch", "pattern", "scope", "parseMatches"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrepMatch {
    pub path: Option<String>,
    pub line: Option<usize>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn is_content_search(tool_name: &str) -> bool {
    normalizeToolName(tool_name) == "grep"
}

pub fn pattern(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("pattern")
        .and_then(str_value)
        .or_else(|| d.get("query").and_then(str_value))
        .or_else(|| d.get("regex").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn scope(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("path")
        .and_then(str_value)
        .or_else(|| d.get("glob").and_then(str_value))
        .or_else(|| d.get("include").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn parse_grep_line(raw: &str) -> GrepMatch {
    let bytes = raw.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' && idx > 0 {
            let rest = &raw[idx + 1..];
            let digit_len = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
            if digit_len > 0 {
                let after = &rest[digit_len..];
                if after.starts_with(':') || after.starts_with('-') {
                    if let Ok(line) = rest[..digit_len].parse::<usize>() {
                        return GrepMatch {
                            path: Some(raw[..idx].to_string()),
                            line: Some(line),
                            text: after[1..].trim().to_string(),
                        };
                    }
                }
            }
        }
    }
    GrepMatch { path: None, line: None, text: raw.to_string() }
}

pub fn parse_matches(output: &[String]) -> Vec<GrepMatch> {
    output
        .iter()
        .filter(|raw| !raw.trim().is_empty())
        .map(|raw| parse_grep_line(raw))
        .collect()
}

pub fn grep_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let pat = pattern(&tool.arg);
    let sc = scope(&tool.arg);
    let matches = parse_matches(&tool.output);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(if is_content_search(&tool.name) { "Grep" } else { "Search" }))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(if pat.is_empty() { sc } else { pat }));
    if !matches.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(format!("{}", matches.len())));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !matches.is_empty() {
        let mut body = div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sunken)
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.));
        for m in matches {
            let mut row = div().flex().flex_row().gap(px(6.)).text_size(px(11.)).min_w_0();
            if let Some(p) = m.path {
                let loc = match m.line {
                    Some(l) => format!("{p}:{l}"),
                    None => p,
                };
                row = row.child(div().flex_none().text_color(th.accent).child(loc));
            }
            row = row.child(div().flex_1().min_w_0().truncate().text_color(th.text).child(m.text));
            body = body.child(row);
        }
        root = root.child(body);
    }
    root
}

fn open_match(path: &str, line: Option<usize>, open_file: &mut dyn FnMut(&str, Option<usize>)) {
    if !path.is_empty() {
        open_file(path, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_grep_matches_and_preserves_plain_lines() {
        let lines = vec!["src/main.rs:42:  fn main() {}".into(), "  ".into(), "plain".into()];
        let matches = parse_matches(&lines);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].path.as_deref(), Some("src/main.rs"));
        assert_eq!(matches[0].line, Some(42));
        assert_eq!(matches[0].text, "fn main() {}");
        assert_eq!(matches[1].path, None);
        assert_eq!(matches[1].text, "plain");
    }
}
