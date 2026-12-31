//! Port of `packages/app-components/src/chat/dock/WorkPanelHead.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/WorkPanelHead.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &["hasMeta"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub icon: String,
    pub title: String,
    pub meta: Option<String>,
}

pub fn has_meta(props: &Props) -> bool {
    props.meta.as_deref().is_some_and(|m| !m.is_empty())
}

pub fn work_panel_head_el(
    title: impl Into<SharedString>,
    meta: Option<&str>,
    th: Theme,
) -> Div {
    let mut head = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(title.into()),
        );
    if let Some(m) = meta.filter(|m| !m.is_empty()) {
        head = head.child(
            div()
                .text_size(px(11.))
                .text_color(th.muted)
                .child(m.to_string()),
        );
    }
    head.child(div().flex_1())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_optional_header_meta() {
        let props = Props { icon: "tasks".into(), title: "Tasks".into(), meta: Some("3".into()) };
        assert!(has_meta(&props));
        let empty = Props { meta: Some(String::new()), ..props };
        assert!(!has_meta(&empty));
    }
}
