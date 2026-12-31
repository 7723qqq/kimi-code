//! Port of `packages/app-components/src/HtmlOpenActions.vue` (59 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/HtmlOpenActions.vue";
pub const TS_LINES: usize = 59;

pub const TS_FUNCTIONS: &[&str] = &["isHtmlPath", "canOpenInPanelBrowser"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_html_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

pub fn can_open_in_panel_browser(path: &str, local_workspace: bool) -> bool {
    is_html_path(path) && local_workspace
}

pub fn html_open_actions_el(path: &str, local_workspace: bool, th: Theme) -> Div {
    let mut row = div().flex().flex_row().items_center().gap(px(6.));
    if can_open_in_panel_browser(path, local_workspace) {
        row = row.child(
            div()
                .rounded(px(6.))
                .bg(th.hover)
                .px(px(8.))
                .py(px(3.))
                .text_size(px(11.))
                .text_color(th.text)
                .child("Preview"),
        );
    }
    row.child(
        div()
            .rounded(px(6.))
            .bg(th.hover)
            .px(px(8.))
            .py(px(3.))
            .text_size(px(11.))
            .text_color(th.text)
            .child("Open"),
    )
}


use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlOpenActionsEvent {
    OpenInSystemBrowser(String),
    OpenInPanelBrowser(String),
    Warning(String),
}

#[derive(Clone, Debug)]
pub struct HtmlOpenActionsState {
    pub path: String,
    pub locale: Locale,
    pub local_workspace: bool,
    pub has_open_with_default_app: bool,
    pub has_panel_opener: bool,
    pub events: Vec<HtmlOpenActionsEvent>,
}

impl Default for HtmlOpenActionsState {
    fn default() -> Self {
        Self {
            path: String::new(),
            locale: Locale::En,
            local_workspace: true,
            has_open_with_default_app: false,
            has_panel_opener: false,
            events: Vec::new(),
        }
    }
}

impl HtmlOpenActionsState {
    pub fn is_html_path(&self) -> bool {
        is_html_path(&self.path)
    }

    pub fn can_open_in_panel_browser(&self) -> bool {
        can_open_in_panel_browser(&self.path, self.local_workspace)
            && self.has_panel_opener
    }

    pub fn open_in_system_browser(&mut self, result: Result<bool, ()>) -> bool {
        if self.path.is_empty() || !self.has_open_with_default_app {
            return false;
        }
        let path = self.path.clone();
        match result {
            Ok(true) => {
                self.events.push(HtmlOpenActionsEvent::OpenInSystemBrowser(path));
                true
            }
            Ok(false) | Err(()) => {
                self.events.push(HtmlOpenActionsEvent::Warning(
                    t(self.locale, "filePreview.openFailed").to_string(),
                ));
                false
            }
        }
    }

    pub fn open_in_panel_browser(&mut self) -> bool {
        if !self.can_open_in_panel_browser() || self.path.is_empty() {
            return false;
        }
        self.events
            .push(HtmlOpenActionsEvent::OpenInPanelBrowser(self.path.clone()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn matches_html_extensions_and_local_workspace_gate() {
        assert!(is_html_path("index.HTML"));
        assert!(is_html_path("page.htm"));
        assert!(!is_html_path("app.ts"));
        assert!(can_open_in_panel_browser("index.html", true));
        assert!(!can_open_in_panel_browser("index.html", false));
    }
}
