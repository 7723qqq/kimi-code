//! Port of `apps/desktop/src/renderer/lib/browserTabClone.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserTabClone.ts";
pub const TS_LINES: usize = 15;

pub const TS_FUNCTIONS: &[&str] = &["clonedBrowserTabPayload"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabPayload {
    pub browser_id: String,
    pub title: String,
    pub custom_title: Option<String>,
    pub favicon: Option<String>,
}

pub fn cloned_browser_tab_payload(
    source: &BrowserTabPayload,
    browser_id: &str,
    state_title: Option<&str>,
    state_favicon: Option<&str>,
) -> BrowserTabPayload {
    let title = match state_title {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => source.title.clone(),
    };
    BrowserTabPayload {
        browser_id: browser_id.to_string(),
        title,
        custom_title: source.custom_title.clone(),
        favicon: state_favicon.map(str::to_string).or_else(|| source.favicon.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::{cloned_browser_tab_payload, BrowserTabPayload};

    #[test]
    fn prefers_live_state_and_falls_back_to_source() {
        let source = BrowserTabPayload {
            browser_id: "old".into(),
            title: "Old".into(),
            custom_title: Some("Custom".into()),
            favicon: Some("old.ico".into()),
        };
        let cloned = cloned_browser_tab_payload(&source, "cap2", Some(""), Some("new.ico"));
        assert_eq!(cloned.browser_id, "cap2");
        assert_eq!(cloned.title, "Old");
        assert_eq!(cloned.favicon.as_deref(), Some("new.ico"));
        assert_eq!(cloned.custom_title.as_deref(), Some("Custom"));
    }
}