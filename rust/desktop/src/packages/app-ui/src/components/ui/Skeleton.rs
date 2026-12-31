//! Port of `packages/app-ui/src/components/ui/Skeleton.vue` (31 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Skeleton.vue";
pub const TS_LINES: usize = 31;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub width: String,
    pub height: String,
    pub circle: bool,
}

impl Props {
    pub fn classes(&self) -> String {
        if self.circle {
            "ui-skeleton is-circle".to_string()
        } else {
            "ui-skeleton".to_string()
        }
    }

    pub fn width_style(&self) -> String {
        if self.width.is_empty() { "100%".to_string() } else { self.width.clone() }
    }

    pub fn height_style(&self) -> String {
        if self.height.is_empty() { "12px".to_string() } else { self.height.clone() }
    }

    pub fn skeleton_el(&self) -> AnyElement {
        div()
            .child(self.width_style())
            .child(self.height_style())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_fill_width_and_use_twelve_pixel_height() {
        let props = Props::default();
        assert_eq!(props.classes(), "ui-skeleton");
        assert_eq!(props.width_style(), "100%");
        assert_eq!(props.height_style(), "12px");
    }

    #[core::prelude::v1::test]
    fn honours_explicit_size_and_circle_class() {
        let props = Props { width: "40px".into(), height: "40px".into(), circle: true };
        assert_eq!(props.classes(), "ui-skeleton is-circle");
        assert_eq!(props.width_style(), "40px");
        assert_eq!(props.height_style(), "40px");
    }
}
