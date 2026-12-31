//! Port of `packages/app-components/src/chat/tool-calls/OutputPanel.vue` (42 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/OutputPanel.vue";
pub const TS_LINES: usize = 42;

pub const TS_FUNCTIONS: &[&str] = &["outputLines", "showsEmpty"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub lines: Option<Vec<String>>,
    pub emptyText: String,
}

pub fn output_lines(props: &Props) -> &[String] {
    props.lines.as_deref().unwrap_or(&[])
}

pub fn shows_empty(props: &Props) -> bool {
    output_lines(props).is_empty() && !props.emptyText.is_empty()
}

pub fn output_panel_el(lines: &[String], empty_text: &str, th: Theme) -> Div {
    let mut panel = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(px(12.));
    if lines.is_empty() {
        if !empty_text.is_empty() {
            panel = panel.child(div().text_color(th.faint).child(empty_text.to_string()));
        }
    } else {
        panel = panel.child(div().text_color(th.text).child(lines.join("\n")));
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn shows_empty_text_only_when_no_lines_exist() {
        let empty = Props { lines: None, emptyText: "No output".into() };
        assert!(shows_empty(&empty));
        let filled = Props { lines: Some(vec!["ok".into()]), emptyText: "No output".into() };
        assert!(!shows_empty(&filled));
    }
}
