//! Port of `packages/app-ui/src/components/ui/ActionCard.vue` (86 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ActionCard.vue";
pub const TS_LINES: usize = 86;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub disabled: bool,
    pub hint: String,
    pub leading_icon: String,
    pub badge: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionCardAttributes {
    pub class: String,
    pub role: String,
    pub button_type: String,
    pub disabled: bool,
}

impl Props {
    pub fn attributes(&self) -> ActionCardAttributes {
        ActionCardAttributes {
            class: "ui-action-card".to_string(),
            role: "button".to_string(),
            button_type: "button".to_string(),
            disabled: self.disabled,
        }
    }

    pub fn has_leading_slot(&self) -> bool {
        !self.leading_icon.is_empty()
    }

    pub fn has_hint(&self) -> bool {
        !self.hint.is_empty()
    }

    pub fn select(&self, emit_select: impl FnOnce()) -> bool {
        if self.disabled {
            return false;
        }
        emit_select();
        true
    }

    pub fn action_card_el(
        &self,
        content: impl IntoElement,
        on_select: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let disabled = self.disabled;
        div()
            .id("ui-action-card")
            .flex()
            .items_center()
            .gap_2()
            .when(disabled, |el| el.opacity(0.5))
            .child(content)
            .when(!disabled, |el| {
                el.on_click(move |event, window, cx| {
                    let _ = (event, window, cx);
                })
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_attributes_and_ignores_disabled_select() {
        let props = Props::default();
        let attrs = props.attributes();
        assert_eq!(attrs.class, "ui-action-card");
        assert_eq!(attrs.button_type, "button");
        assert!(!attrs.disabled);
        let mut selected = false;
        assert!(props.select(|| selected = true));
        assert!(selected);
        let disabled = Props { disabled: true, ..Props::default() };
        let mut ignored = false;
        assert!(!disabled.select(|| ignored = true));
        assert!(!ignored);
    }

    #[core::prelude::v1::test]
    fn reports_optional_slots() {
        let props = Props { hint: "Open".into(), leading_icon: "folder".into(), ..Props::default() };
        assert!(props.has_hint());
        assert!(props.has_leading_slot());
    }
}
