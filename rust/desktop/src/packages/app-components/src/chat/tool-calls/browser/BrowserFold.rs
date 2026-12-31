//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserFold.vue` (77 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserFold.vue";
pub const TS_LINES: usize = 77;

pub const TS_FUNCTIONS: &[&str] = &["toggle", "syncInitiallyOpen"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub stateKey: String,
    pub label: String,
    pub meta: String,
    pub initiallyOpen: bool,
}

pub fn toggle(open: bool) -> bool {
    !open
}

pub fn sync_initially_open(current: bool, initially_open: bool) -> bool {
    if initially_open {
        true
    } else {
        current
    }
}

pub fn browser_fold_el(
    label: &str,
    meta: &str,
    open: bool,
    th: Theme,
    body: Option<AnyElement>,
) -> Div {
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.))
        .child(div().flex_none().text_color(th.faint).child(if open { "▾" } else { "▸" }))
        .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(th.text).child(label.to_string()));
    if !meta.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_color(th.faint).child(meta.to_string()));
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open {
        if let Some(b) = body {
            root = root.child(b);
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn opens_when_initially_open_turns_true_without_forcing_close() {
        assert!(toggle(false));
        assert!(sync_initially_open(false, true));
        assert!(sync_initially_open(true, false));
        assert!(!sync_initially_open(false, false));
    }
}
