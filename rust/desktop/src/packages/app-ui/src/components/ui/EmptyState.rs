//! Port of `packages/app-ui/src/components/ui/EmptyState.vue` (30 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/EmptyState.vue";
pub const TS_LINES: usize = 30;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub title: Value,
    pub hint: String,
    pub size: String,
}

impl Default for Props {
    fn default() -> Self {
        Self { title: Value::Null, hint: String::new(), size: "md".to_string() }
    }
}

impl Props {
    pub fn classes(&self) -> String {
        format!("ui-empty ui-empty--{}", self.size)
    }

    pub fn title_text(&self) -> Option<&str> {
        self.title.as_str().filter(|text| !text.is_empty())
    }

    pub fn hint_text(&self) -> Option<&str> {
        (!self.hint.is_empty()).then_some(self.hint.as_str())
    }

    pub fn has_title(&self) -> bool {
        self.title_text().is_some()
    }

    pub fn has_hint(&self) -> bool {
        self.hint_text().is_some()
    }

    pub fn empty_state_el(&self, icon: Option<AnyElement>, default_content: Option<AnyElement>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .children(icon.map(|child| div().child(child)))
            .children(self.title_text().map(|title| div().child(title.to_string())))
            .children(self.hint_text().map(|hint| div().child(hint.to_string())))
            .children(default_content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_and_optional_text_visibility() {
        let props = Props::default();
        assert_eq!(props.classes(), "ui-empty ui-empty--md");
        assert!(!props.has_title());
        assert!(!props.has_hint());
        let filled = Props { title: Value::String("Nothing here".into()), hint: "Try again".into(), size: "lg".into() };
        assert_eq!(filled.classes(), "ui-empty ui-empty--lg");
        assert_eq!(filled.title_text(), Some("Nothing here"));
        assert_eq!(filled.hint_text(), Some("Try again"));
    }
}
