//! Port of `packages/app-ui/src/components/ui/PanelHeader.vue` (94 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/PanelHeader.vue";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub title: String,
    pub titleTooltip: String,
    pub subtitle: String,
    pub closable: bool,
    pub closeLabel: String,
    pub closeIcon: String,
    pub wrap: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            title: String::new(),
            titleTooltip: String::new(),
            subtitle: String::new(),
            closable: true,
            closeLabel: String::new(),
            closeIcon: "close".to_string(),
            wrap: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelHeaderLabels {
    pub close_label: String,
    pub close_icon: String,
    pub title_tooltip: Option<String>,
    pub tooltip_for_title: bool,
    pub classes: String,
}

impl Props {
    pub fn classes(&self) -> String {
        if self.wrap {
            "ui-panel-header wrap".to_string()
        } else {
            "ui-panel-header".to_string()
        }
    }

    pub fn has_title(&self) -> bool {
        !self.title.is_empty()
    }

    pub fn has_subtitle(&self) -> bool {
        !self.subtitle.is_empty()
    }

    pub fn title_tooltip(&self) -> Option<&str> {
        if !self.has_title() {
            return None;
        }
        Some(if self.titleTooltip.is_empty() { &self.title } else { &self.titleTooltip })
    }

    pub fn close_label(&self, locale: Locale) -> String {
        if self.closeLabel.is_empty() {
            t(locale, "common.close").to_string()
        } else {
            self.closeLabel.clone()
        }
    }

    pub fn labels(&self, locale: Locale) -> PanelHeaderLabels {
        PanelHeaderLabels {
            close_label: self.close_label(locale),
            close_icon: if self.closeIcon.is_empty() { "close".to_string() } else { self.closeIcon.clone() },
            title_tooltip: self.title_tooltip().map(str::to_string),
            tooltip_for_title: self.has_title(),
            classes: self.classes(),
        }
    }

    pub fn on_close(&self, emit: impl FnOnce()) -> bool {
        if !self.closable {
            return false;
        }
        emit();
        true
    }

    pub fn panel_header_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .child(self.title.clone())
            .child(self.subtitle.clone())
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_and_tooltip_resolution() {
        let props = Props::default();
        assert_eq!(props.classes(), "ui-panel-header");
        assert!(!props.has_title());
        assert_eq!(props.title_tooltip(), None);
        assert_eq!(props.close_label(Locale::En), t(Locale::En, "common.close"));
        assert_eq!(props.close_label(Locale::Zh), t(Locale::Zh, "common.close"));
        let titled = Props { title: "Files".into(), wrap: true, ..Props::default() };
        assert_eq!(titled.classes(), "ui-panel-header wrap");
        assert_eq!(titled.title_tooltip(), Some("Files"));
        let custom = Props { title: "Files".into(), titleTooltip: "Project files".into(), closeLabel: "Dismiss".into(), ..Props::default() };
        assert_eq!(custom.title_tooltip(), Some("Project files"));
        assert_eq!(custom.close_label(Locale::En), "Dismiss");
    }

    #[core::prelude::v1::test]
    fn close_emits_only_when_closable() {
        let props = Props { closable: true, ..Props::default() };
        let mut closed = false;
        assert!(props.on_close(|| closed = true));
        assert!(closed);
        let not_closable = Props { closable: false, ..Props::default() };
        assert!(!not_closable.on_close(|| panic!("must not close")));
        let labels = Props { subtitle: "Sub".into(), closeIcon: String::new(), ..Props::default() }.labels(Locale::En);
        assert_eq!(labels.close_icon, "close");
        assert!(!labels.tooltip_for_title);
    }
}
