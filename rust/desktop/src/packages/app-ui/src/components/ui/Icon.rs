//! Port of `packages/app-ui/src/components/ui/Icon.vue` (29 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::icon_resolver::IconSize;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Icon.vue";
pub const TS_LINES: usize = 29;

pub const TS_FUNCTIONS: &[&str] = &["resolve"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const ICON_CLASS: &str = "kw-icon";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub name: String,
    pub size: Value,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconRenderSpec {
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub class: String,
    pub aria_label: Option<String>,
    pub aria_hidden: Option<bool>,
}

pub fn icon_size_px(size: &Value) -> f64 {
    match size.as_str().unwrap_or("md") {
        "sm" => 14.0,
        "md" => 16.0,
        "lg" => 20.0,
        _ => 16.0,
    }
}

pub fn icon_size_enum_px(size: IconSize) -> f64 {
    size.px()
}

pub fn resolve_icon_entry<T>(name: &str, resolver: &dyn Fn(&str) -> Option<T>) -> Option<T> {
    resolver(name)
}

impl Props {
    pub fn px(&self) -> f64 {
        icon_size_px(&self.size)
    }

    pub fn entry<T>(&self, resolver: &dyn Fn(&str) -> Option<T>) -> Option<T> {
        resolve_icon_entry(&self.name, resolver)
    }

    pub fn render_spec<T>(&self, resolver: &dyn Fn(&str) -> Option<T>) -> Option<IconRenderSpec> {
        self.entry(resolver)?;
        let px = self.px();
        Some(IconRenderSpec {
            name: self.name.clone(),
            width: px,
            height: px,
            class: ICON_CLASS.to_string(),
            aria_label: (!self.label.is_empty()).then(|| self.label.clone()),
            aria_hidden: self.label.is_empty().then_some(true),
        })
    }

    pub fn icon_el<T>(&self, resolver: &dyn Fn(&str) -> Option<T>, content: impl FnOnce(&T) -> AnyElement) -> Option<AnyElement> {
        let entry = self.entry(resolver)?;
        Some(
            div()
                .id("kw-icon")
                .child(content(&entry))
                .into_any_element(),
        )
    }
}

pub fn native_icon(name: &str, size: f32, color: Hsla) -> Option<AnyElement> {
    let data = crate::packages::app_ui::src::icons::icons::raw_icon_svg(name)?;
    Some(svg().data(data.as_bytes()).size(px(size)).flex_none().text_color(color).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn maps_known_sizes_to_pixels() {
        assert_eq!(icon_size_px(&json!("sm")), 14.0);
        assert_eq!(icon_size_px(&json!("md")), 16.0);
        assert_eq!(icon_size_px(&json!("lg")), 20.0);
        assert_eq!(icon_size_px(&Value::Null), 16.0);
        assert_eq!(icon_size_enum_px(IconSize::Lg), 20.0);
    }

    #[core::prelude::v1::test]
    fn resolution_controls_visibility_and_accessibility() {
        let props = Props { name: "check".into(), size: json!("lg"), label: "Done".into() };
        let resolver = |name: &str| (name == "check").then_some("entry");
        assert_eq!(props.entry(&resolver), Some("entry"));
        let spec = props.render_spec(&resolver).unwrap();
        assert_eq!(spec.width, 20.0);
        assert_eq!(spec.class, "kw-icon");
        assert_eq!(spec.aria_label.as_deref(), Some("Done"));
        assert_eq!(spec.aria_hidden, None);

        let unlabeled = Props { name: "check".into(), ..Props::default() };
        assert_eq!(unlabeled.render_spec(&resolver).unwrap().aria_hidden, Some(true));
        let missing = Props { name: "unknown".into(), ..Props::default() };
        assert!(missing.render_spec(&resolver).is_none());
    }
}
