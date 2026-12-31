//! Port of `packages/app-client/src/composables/useDocumentBaseTitle.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useDocumentTitle::format_document_title;
use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::lib::storage::BrowserTabTitleSegment;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useDocumentBaseTitle.ts";
pub const TS_LINES: usize = 40;

pub const TS_FUNCTIONS: &[&str] = &["useDocumentBaseTitle"];

pub fn active_session_title_for_tab(
    active_session_id: Option<&str>,
    sessions: &[AppSession],
    done_sessions: &[AppSession],
) -> String {
    let Some(id) = active_session_id.filter(|id| !id.is_empty()) else { return String::new() };
    sessions
        .iter()
        .find(|session| session.id == id)
        .or_else(|| done_sessions.iter().find(|session| session.id == id))
        .map(|session| session.title.clone())
        .unwrap_or_default()
}

pub struct DocumentBaseTitleInput<'a> {
    pub web_title: &'a str,
    pub active_workspace_root: Option<&'a str>,
    pub active_workspace_name: Option<&'a str>,
    pub active_session_title: &'a str,
    pub segments: Option<&'a [BrowserTabTitleSegment]>,
}

pub fn document_base_title(input: &DocumentBaseTitleInput<'_>) -> String {
    format_document_title(
        input.web_title,
        input.active_workspace_root,
        input.active_session_title,
        input.segments,
        input.active_workspace_name,
    )
}

pub fn create_document_base_title(input: &DocumentBaseTitleInput<'_>) -> String {
    document_base_title(input)
}

pub fn use_document_base_title(input: &DocumentBaseTitleInput<'_>) -> String {
    create_document_base_title(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_session_title_from_live_then_done_sessions() {
        let live = AppSession { id: "s1".into(), title: "Live".into(), ..Default::default() };
        let done = AppSession { id: "s2".into(), title: "Done".into(), ..Default::default() };
        assert_eq!(active_session_title_for_tab(None, &[live.clone()], &[done.clone()]), "");
        assert_eq!(active_session_title_for_tab(Some("s1"), &[live.clone()], &[done.clone()]), "Live");
        assert_eq!(active_session_title_for_tab(Some("s2"), &[live], &[done]), "Done");
        assert_eq!(active_session_title_for_tab(Some("missing"), &[], &[]), "");
    }

    #[core::prelude::v1::test]
    fn formats_base_title_from_workspace_and_session() {
        let title = document_base_title(&DocumentBaseTitleInput {
            web_title: "",
            active_workspace_root: Some("/home/me/kimi-code"),
            active_workspace_name: Some("Kimi Code"),
            active_session_title: "Fix login",
            segments: None,
        });
        assert_eq!(title, "Kimi Code · Fix login");
        let custom = document_base_title(&DocumentBaseTitleInput {
            web_title: "Web Title",
            active_workspace_root: Some("/repo"),
            active_workspace_name: None,
            active_session_title: "Chat",
            segments: None,
        });
        assert!(custom.contains("Web Title"));
        assert!(custom.contains("Chat"));
    }
}
