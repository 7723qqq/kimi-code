//! Port of `packages/app-ui/src/components/ui/Banner.vue` (42 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Banner.vue";
pub const TS_LINES: usize = 42;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub variant: String,
}

impl Default for Props {
    fn default() -> Self {
        Self { variant: "info".to_string() }
    }
}

impl Props {
    pub fn classes(&self) -> String {
        format!("ui-banner ui-banner--{}", self.variant)
    }

    pub fn role(&self) -> &'static str {
        "status"
    }

    pub fn default_icon_name(&self) -> &'static str {
        if self.variant == "info" {
            "info"
        } else {
            "alert-triangle"
        }
    }

    pub fn default_icon_size(&self) -> &'static str {
        "md"
    }

    pub fn banner_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn selects_default_icon_by_variant() {
        assert_eq!(Props::default().default_icon_name(), "info");
        assert_eq!(Props { variant: "warning".into() }.default_icon_name(), "alert-triangle");
        assert_eq!(Props { variant: "danger".into() }.default_icon_name(), "alert-triangle");
    }

    #[core::prelude::v1::test]
    fn exposes_banner_attributes() {
        let props = Props { variant: "warning".into() };
        assert_eq!(props.classes(), "ui-banner ui-banner--warning");
        assert_eq!(props.role(), "status");
        assert_eq!(props.default_icon_size(), "md");
    }
}
