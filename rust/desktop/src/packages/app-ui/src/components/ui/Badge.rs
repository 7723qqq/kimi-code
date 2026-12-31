//! Port of `packages/app-ui/src/components/ui/Badge.vue` (62 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Badge.vue";
pub const TS_LINES: usize = 62;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const BADGE_CLASS: &str = "ui-badge";

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub variant: String,
    pub size: String,
    pub dot: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self { variant: "neutral".to_string(), size: "md".to_string(), dot: false }
    }
}

impl Props {
    pub fn classes(&self) -> Vec<String> {
        vec![BADGE_CLASS.to_string(), format!("ui-badge--{}", self.variant), format!("ui-badge--{}", self.size)]
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn has_dot(&self) -> bool {
        self.dot
    }

    pub fn badge_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(self.dot, |el| el.child(div().into_any_element()))
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_to_neutral_medium() {
        let props = Props::default();
        assert_eq!(props.class_attr(), "ui-badge ui-badge--neutral ui-badge--md");
        assert!(!props.has_dot());
    }

    #[core::prelude::v1::test]
    fn composes_variant_size_and_dot() {
        let props = Props { variant: "success".into(), size: "sm".into(), dot: true };
        assert_eq!(props.classes(), vec!["ui-badge", "ui-badge--success", "ui-badge--sm"]);
        assert!(props.has_dot());
    }
}
