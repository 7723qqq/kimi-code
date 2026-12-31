//! Port of `packages/app-ui/src/components/ui/Field.vue` (28 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Field.vue";
pub const TS_LINES: usize = 28;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub label: String,
    pub hint: String,
    pub error: String,
}

impl Props {
    pub fn has_error(&self) -> bool {
        !self.error.is_empty()
    }

    pub fn classes(&self) -> String {
        if self.has_error() {
            "ui-field has-error".to_string()
        } else {
            "ui-field".to_string()
        }
    }

    pub fn has_label(&self) -> bool {
        !self.label.is_empty()
    }

    pub fn message(&self) -> Option<(&'static str, &str)> {
        if self.has_error() {
            Some(("ui-field__error", self.error.as_str()))
        } else if !self.hint.is_empty() {
            Some(("ui-field__hint", self.hint.as_str()))
        } else {
            None
        }
    }

    pub fn field_el(&self, control: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(self.has_label().then(|| div().child(self.label.clone())))
            .child(control)
            .children(
                self.message()
                    .map(|(class, text)| div().id(class).child(text.to_string())),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn error_takes_precedence_over_hint() {
        let props = Props { label: "Name".into(), hint: "Helpful".into(), error: "Required".into() };
        assert!(props.has_error());
        assert_eq!(props.classes(), "ui-field has-error");
        assert_eq!(props.message(), Some(("ui-field__error", "Required")));
        assert!(props.has_label());
    }

    #[core::prelude::v1::test]
    fn hint_shows_only_without_error() {
        let props = Props { label: String::new(), hint: "Helpful".into(), error: String::new() };
        assert_eq!(props.classes(), "ui-field");
        assert_eq!(props.message(), Some(("ui-field__hint", "Helpful")));
        assert!(!props.has_label());
        assert_eq!(Props::default().message(), None);
    }
}
