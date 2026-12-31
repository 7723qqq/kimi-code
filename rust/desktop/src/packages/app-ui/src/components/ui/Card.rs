//! Port of `packages/app-ui/src/components/ui/Card.vue` (51 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Card.vue";
pub const TS_LINES: usize = 51;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub elevated: bool,
    pub size: String,
}

impl Default for Props {
    fn default() -> Self {
        Self { elevated: false, size: "md".to_string() }
    }
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["ui-card".to_string(), format!("ui-card--{}", self.size)];
        if self.elevated {
            classes.push("is-elevated".to_string());
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn card_el(
        &self,
        head: Option<AnyElement>,
        body: impl IntoElement,
        foot: Option<AnyElement>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .when(self.elevated, |el| el.shadow_md())
            .children(head.map(|child| div().child(child)))
            .child(div().child(body))
            .children(foot.map(|child| div().child(child)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_card_classes() {
        assert_eq!(Props::default().class_attr(), "ui-card ui-card--md");
        let elevated = Props { elevated: true, size: "sm".into() };
        assert_eq!(elevated.classes(), vec!["ui-card", "ui-card--sm", "is-elevated"]);
    }
}
