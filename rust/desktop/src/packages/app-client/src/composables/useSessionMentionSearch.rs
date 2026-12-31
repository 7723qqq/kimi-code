//! Port of `packages/app-client/src/composables/useSessionMentionSearch.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::session_references::SessionMentionCandidate;
use crate::packages::app_core::src::api::types::AppSession;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionMentionSearch.ts";
pub const TS_LINES: usize = 78;

pub const TS_FUNCTIONS: &[&str] = &["useSessionMentionSearch"];

pub const SESSION_MENTION_SEARCH_PAGE_SIZE: usize = 50;

fn mention_title(session: &AppSession) -> String {
    let title = session.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    let last_prompt = session.lastPrompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if !last_prompt.is_empty() {
        last_prompt
    } else {
        session.id.clone()
    }
}

pub fn session_mentions_available(session_mentions_enabled: bool, visible_host_id: Option<&str>) -> bool {
    session_mentions_enabled && visible_host_id.is_none()
}

pub fn mention_candidates_from(
    sessions: &[AppSession],
    active_session_id: Option<&str>,
    workspace_name: impl Fn(&str) -> Option<String>,
    format_time: impl Fn(&str) -> String,
) -> Vec<SessionMentionCandidate> {
    sessions
        .iter()
        .filter(|session| session.parentSessionId.is_empty())
        .filter(|session| Some(session.id.as_str()) != active_session_id)
        .map(|session| SessionMentionCandidate {
            id: session.id.clone(),
            workspaceId: session.workspaceId.clone(),
            title: mention_title(session),
            lastPrompt: (!session.lastPrompt.is_empty()).then(|| session.lastPrompt.clone()),
            workspaceName: (!session.workspaceId.is_empty())
                .then(|| workspace_name(&session.workspaceId))
                .flatten(),
            time: format_time(&session.updatedAt),
        })
        .collect()
}

pub fn search_session_mentions(
    available: bool,
    query: &str,
    active_session_id: Option<&str>,
    api: &mut dyn FnMut(&str, usize) -> Result<Vec<AppSession>, String>,
    workspace_name: impl Fn(&str) -> Option<String>,
    format_time: impl Fn(&str) -> String,
) -> Result<Vec<SessionMentionCandidate>, String> {
    if !available {
        return Ok(Vec::new());
    }
    let sessions = api(query, SESSION_MENTION_SEARCH_PAGE_SIZE)?;
    Ok(mention_candidates_from(&sessions, active_session_id, workspace_name, format_time))
}

pub fn session_link_title(session_id: &str, sessions: &[AppSession]) -> Option<String> {
    sessions
        .iter()
        .find(|session| session.id == session_id)
        .map(mention_title)
}

/// `loadSessionLinkTitle(sessionId, fetchSession)`.
pub fn load_session_link_title(
    session_id: &str,
    fetch_session: &mut dyn FnMut(&str) -> Result<AppSession, String>,
) -> Option<String> {
    fetch_session(session_id).ok().map(|s| mention_title(&s))
}

pub struct SessionMentionSearchController;

pub fn create_session_mention_search() -> SessionMentionSearchController {
    SessionMentionSearchController
}

pub fn use_session_mention_search() -> SessionMentionSearchController {
    create_session_mention_search()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, title: &str, prompt: &str, updated: &str) -> AppSession {
        AppSession {
            id: id.into(),
            title: title.into(),
            lastPrompt: prompt.into(),
            workspaceId: "w1".into(),
            updatedAt: updated.into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn availability_and_candidates_filter_active_and_use_host_profile() {
        assert!(!session_mentions_available(false, None));
        assert!(!session_mentions_available(true, Some("host-1")));
        assert!(session_mentions_available(true, None));

        let sessions = vec![
            session("active", "Active", "hi", "2026-01-01T00:00:00Z"),
            session("titled", " Titled ", "ignored", "2026-01-01T00:00:00Z"),
            session("prompt", "", "Fix   the\nbug", "2026-01-01T00:00:00Z"),
            AppSession { id: "child".into(), parentSessionId: "p".into(), ..Default::default() },
        ];
        let candidates = mention_candidates_from(&sessions, Some("active"), |_| Some("Repo".into()), |iso| iso.to_string());
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].title, "Titled");
        assert_eq!(candidates[0].workspaceName.as_deref(), Some("Repo"));
        assert_eq!(candidates[1].title, "Fix the bug");
        assert_eq!(candidates[1].lastPrompt.as_deref(), Some("Fix   the\nbug"));
        assert_eq!(session_link_title("active", &sessions).as_deref(), Some("Active"));
        assert_eq!(session_link_title("missing", &sessions), None);
    }

    #[core::prelude::v1::test]
    fn search_passes_query_and_page_size_when_available() {
        let sessions = vec![session("s1", "Title", "p", "t")];
        let mut seen: Vec<(String, usize)> = Vec::new();
        let found = search_session_mentions(
            true,
            "tit",
            None,
            &mut |query, page_size| {
                seen.push((query.to_string(), page_size));
                Ok(sessions.clone())
            },
            |_| None,
            |iso| iso.to_string(),
        )
        .unwrap();
        assert_eq!(seen, vec![("tit".to_string(), 50)]);
        assert_eq!(found.len(), 1);
        let blocked: Vec<AppSession> = Vec::new();
        let _ = blocked;
        let none = search_session_mentions(false, "x", None, &mut |_, _| panic!("must not call"), |_| None, |s| s.into()).unwrap();
        assert!(none.is_empty());
    }
}
