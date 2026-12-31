//! Port of `packages/app-components/src/chat/dock/WorkPill.vue` (19 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/WorkPill.vue";
pub const TS_LINES: usize = 102;

pub const TS_FUNCTIONS: &[&str] = &["ariaPressed"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub icon: String,
    pub active: bool,
    pub label: String,
}

pub fn aria_pressed(props: &Props) -> bool {
    props.active
}

pub fn work_pill_el(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    th: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .aria_toggled(if active { Toggled::True } else { Toggled::False })
        .flex_none()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(if active { th.accent_soft } else { th.hover })
        .px(px(8.))
        .py(px(2.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(th.text)
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reflects_active_state_in_aria_pressed() {
        let props = Props { icon: "tasks".into(), active: true, label: "Tasks".into() };
        assert!(aria_pressed(&props));
    }
}
