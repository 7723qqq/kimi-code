//! Port of `packages/app-components/src/panel/InspectorJson.vue` (25 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/InspectorJson.vue";
pub const TS_LINES: usize = 25;

pub const TS_FUNCTIONS: &[&str] = &["shouldHighlight"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MAX_HIGHLIGHT_CHARS: usize = 100_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub json: String,
}

pub fn should_highlight(json: &str) -> bool {
    json.encode_utf16().count() <= MAX_HIGHLIGHT_CHARS
}

pub fn inspector_json_el(json: &str, th: Theme) -> Div {
    div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .p(px(8.))
        .text_size(px(11.))
        .text_color(if should_highlight(json) { th.text } else { th.muted })
        .child(json.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn skips_highlighting_past_char_threshold() {
        assert!(should_highlight("{\"ok\":true}"));
        let huge = "x".repeat(MAX_HIGHLIGHT_CHARS + 1);
        assert!(!should_highlight(&huge));
    }
}
