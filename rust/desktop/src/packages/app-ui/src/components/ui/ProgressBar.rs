//! Port of `packages/app-ui/src/components/ui/ProgressBar.vue` (56 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ProgressBar.vue";
pub const TS_LINES: usize = 56;

pub const TS_FUNCTIONS: &[&str] = &["percent"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub label: Value,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgressBarAttributes {
    pub class: String,
    pub role: &'static str,
    pub aria_label: String,
    pub aria_valuemin: Option<i32>,
    pub aria_valuemax: Option<i32>,
    pub aria_valuenow: Option<i32>,
    pub indicator_class: String,
    pub indicator_width: Option<String>,
}

pub fn progress_percent(value: Option<f64>) -> Option<i32> {
    match value {
        Some(number) if number.is_finite() => {
            Some((number.clamp(0.0, 1.0) * 100.0).round() as i32)
        }
        _ => None,
    }
}

impl Props {
    pub fn percent(&self) -> Option<i32> {
        progress_percent(self.value)
    }

    pub fn aria_label(&self, locale: Locale) -> String {
        self.label
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| t(locale, "common.loading").to_string())
    }

    pub fn attributes(&self, locale: Locale) -> ProgressBarAttributes {
        let percent = self.percent();
        ProgressBarAttributes {
            class: "ui-progress-bar".to_string(),
            role: "progressbar",
            aria_label: self.aria_label(locale),
            aria_valuemin: percent.map(|_| 0),
            aria_valuemax: percent.map(|_| 100),
            aria_valuenow: percent,
            indicator_class: if percent.is_some() {
                "ui-progress-bar__indicator is-determinate".to_string()
            } else {
                "ui-progress-bar__indicator".to_string()
            },
            indicator_width: percent.map(|value| format!("{value}%")),
        }
    }

    pub fn progress_bar_el(&self, locale: Locale) -> AnyElement {
        let attrs = self.attributes(locale);
        div()
            .child(attrs.indicator_width.unwrap_or_default())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn clamps_and_rounds_finite_values() {
        assert_eq!(progress_percent(Some(0.555)), Some(56));
        assert_eq!(progress_percent(Some(-1.0)), Some(0));
        assert_eq!(progress_percent(Some(2.0)), Some(100));
        assert_eq!(progress_percent(Some(f64::NAN)), None);
        assert_eq!(progress_percent(None), None);
    }

    #[core::prelude::v1::test]
    fn builds_determinate_and_indeterminate_attributes() {
        let props = Props { label: json!("Loading files"), value: Some(0.5) };
        let attrs = props.attributes(Locale::En);
        assert_eq!(attrs.aria_label, "Loading files");
        assert_eq!(attrs.aria_valuemin, Some(0));
        assert_eq!(attrs.aria_valuenow, Some(50));
        assert_eq!(attrs.indicator_width.as_deref(), Some("50%"));
        assert_eq!(attrs.indicator_class, "ui-progress-bar__indicator is-determinate");
        let indeterminate = Props::default();
        let attrs = indeterminate.attributes(Locale::En);
        assert_eq!(attrs.aria_label, t(Locale::En, "common.loading"));
        assert_eq!(attrs.aria_valuemin, None);
        assert_eq!(attrs.aria_valuenow, None);
        assert_eq!(attrs.indicator_width, None);
        assert_eq!(attrs.indicator_class, "ui-progress-bar__indicator");
    }
}
