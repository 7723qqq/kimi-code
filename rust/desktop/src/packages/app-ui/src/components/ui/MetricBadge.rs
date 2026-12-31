//! Port of `packages/app-ui/src/components/ui/MetricBadge.vue` (15 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/MetricBadge.vue";
pub const TS_LINES: usize = 15;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub label: Value,
    pub muted: bool,
}

impl Props {
    pub fn classes(&self) -> String {
        if self.muted {
            "ui-metric-badge is-muted".to_string()
        } else {
            "ui-metric-badge".to_string()
        }
    }

    pub fn label_text(&self) -> String {
        match &self.label {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(value) => value.to_string(),
            _ => String::new(),
        }
    }

    pub fn metric_badge_el(&self, value: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(self.label_text())
            .child(value)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn renders_label_and_muted_class() {
        let props = Props { label: json!("Tokens"), muted: true };
        assert_eq!(props.label_text(), "Tokens");
        assert_eq!(props.classes(), "ui-metric-badge is-muted");
        assert_eq!(Props::default().classes(), "ui-metric-badge");
        assert_eq!(Props { label: json!(42), muted: false }.label_text(), "42");
    }
}
