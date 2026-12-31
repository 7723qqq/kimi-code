//! Port of `packages/app-ui/src/components/ui/Pill.vue` (55 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Pill.vue";
pub const TS_LINES: usize = 55;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub clickable: bool,
    pub active: bool,
    pub disabled: bool,
    pub ariaPressed: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self { clickable: true, active: false, disabled: false, ariaPressed: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PillAttributes {
    pub class: String,
    pub element: &'static str,
    pub button_type: Option<&'static str>,
    pub disabled: bool,
    pub aria_pressed: bool,
}

impl Props {
    pub fn classes(&self) -> String {
        if self.active {
            "ui-pill is-active".to_string()
        } else {
            "ui-pill".to_string()
        }
    }

    pub fn attributes(&self) -> PillAttributes {
        PillAttributes {
            class: self.classes(),
            element: if self.clickable { "button" } else { "span" },
            button_type: self.clickable.then_some("button"),
            disabled: self.clickable && self.disabled,
            aria_pressed: self.ariaPressed,
        }
    }

    pub fn on_click(&self, emit: impl FnOnce()) -> bool {
        if !self.clickable || self.disabled {
            return false;
        }
        emit();
        true
    }

    pub fn pill_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clickable_pill_uses_button_attrs_and_guards_clicks() {
        let props = Props { active: true, disabled: false, ariaPressed: true, ..Props::default() };
        let attrs = props.attributes();
        assert_eq!(attrs.class, "ui-pill is-active");
        assert_eq!(attrs.element, "button");
        assert_eq!(attrs.button_type, Some("button"));
        assert!(attrs.aria_pressed);
        let mut clicked = false;
        assert!(props.on_click(|| clicked = true));
        assert!(clicked);
    }

    #[core::prelude::v1::test]
    fn static_or_disabled_pill_ignores_click() {
        let span = Props { clickable: false, ..Props::default() };
        let attrs = span.attributes();
        assert_eq!(attrs.element, "span");
        assert_eq!(attrs.button_type, None);
        assert!(!span.on_click(|| panic!("static pill cannot click")));
        let disabled = Props { disabled: true, ..Props::default() };
        assert!(!disabled.on_click(|| panic!("disabled pill cannot click")));
        assert_eq!(Props { clickable: false, active: true, ..Props::default() }.classes(), "ui-pill is-active");
    }
}
