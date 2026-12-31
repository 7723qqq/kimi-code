//! Port of `apps/desktop/src/renderer/components/browser-overlay/AnnotationSection.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser-overlay/AnnotationSection.vue";
pub const TS_LINES: usize = 26;

pub const TS_FUNCTIONS: &[&str] = &["toggle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationSectionState {
    pub open: bool,
}

impl AnnotationSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn expanded(&self) -> bool {
        self.open
    }
}

pub fn annotation_section_header_el(
    th: Theme,
    title: &str,
    detail: Option<&str>,
    open: bool,
) -> Stateful<Div> {
    div()
        .id(format!("annotation-section-{title}"))
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .w_full()
        .min_h(px(36.))
        .cursor_pointer()
        .border_t(px(1.))
        .border_color(th.line)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.muted)
        .hover(|h| h.text_color(th.text))
        .child(div().w(px(12.)).child(if open { "▾" } else { "▸" }))
        .child(div().flex_1().min_w_0().child(title.to_string()))
        .when(detail.is_some(), |row| {
            row.child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::NORMAL)
                    .child(detail.unwrap_or("").to_string()),
            )
        })
}

pub fn annotation_section_content_el(
    open: bool,
    content: impl IntoElement,
) -> AnyElement {
    div()
        .id("annotation-section-expansion")
        .when(open, |wrapper| wrapper.py(px(8.)).child(content))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn toggles_expansion_state() {
        let mut state = AnnotationSectionState::new();
        assert!(!state.expanded());
        state.toggle();
        assert!(state.expanded());
        state.toggle();
        assert!(!state.expanded());
    }
}
