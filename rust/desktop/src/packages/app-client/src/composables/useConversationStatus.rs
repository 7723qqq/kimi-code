//! Port of `packages/app-client/src/composables/useConversationStatus.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::packages::app_core::src::api::types::{AppModel, AppSession, GitStatusEntry};
use crate::packages::app_core::src::client::types::ConversationStatus;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useConversationStatus.ts";
pub const TS_LINES: usize = 78;

pub const TS_FUNCTIONS: &[&str] = &["useConversationStatus"];

#[derive(Clone, Debug, PartialEq)]
pub struct ConversationGitInfo {
    pub branch: String,
    pub ahead: f64,
    pub behind: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationChange {
    pub path: String,
    pub status: String,
}

pub fn conversation_git_info(
    active_session_id: Option<&str>,
    git_status_by_session: &HashMap<String, GitStatusEntry>,
) -> Option<ConversationGitInfo> {
    let sid = active_session_id.filter(|sid| !sid.is_empty())?;
    let git_status = git_status_by_session.get(sid)?;
    Some(ConversationGitInfo {
        branch: git_status.branch.clone(),
        ahead: git_status.ahead,
        behind: git_status.behind,
    })
}

pub fn conversation_changes(
    active_session_id: Option<&str>,
    git_status_by_session: &HashMap<String, GitStatusEntry>,
) -> Vec<ConversationChange> {
    let Some(sid) = active_session_id.filter(|sid| !sid.is_empty()) else { return Vec::new() };
    let Some(git_status) = git_status_by_session.get(sid) else { return Vec::new() };
    let Some(entries) = git_status.entries.as_object() else { return Vec::new() };
    let mut changes: Vec<ConversationChange> = entries
        .iter()
        .filter_map(|(path, status)| {
            status.as_str().map(|status| ConversationChange {
                path: path.clone(),
                status: status.to_string(),
            })
        })
        .collect();
    changes.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()).then_with(|| a.path.cmp(&b.path)));
    changes
}

pub struct ConversationStatusInput<'a> {
    pub active_session_id: Option<&'a str>,
    pub sessions: &'a [AppSession],
    pub git_status_by_session: &'a HashMap<String, GitStatusEntry>,
    pub unavailable_model_sessions: &'a [String],
    pub models: &'a [AppModel],
    pub resolved_send_model: Option<&'a str>,
    pub permission: &'a str,
}

pub fn conversation_status(input: &ConversationStatusInput<'_>) -> ConversationStatus {
    let active_session = input
        .sessions
        .iter()
        .find(|session| Some(session.id.as_str()) == input.active_session_id);
    let git_info = conversation_git_info(input.active_session_id, input.git_status_by_session);
    let branch = git_info
        .as_ref()
        .map(|info| info.branch.clone())
        .unwrap_or_else(|| {
            active_session
                .map(|session| {
                    session
                        .cwd
                        .rsplit('/')
                        .next()
                        .unwrap_or(session.cwd.as_str())
                        .to_string()
                })
                .unwrap_or_else(|| "main".to_string())
        });
    let unavailable = active_session.is_some_and(|session| {
        input.unavailable_model_sessions.iter().any(|id| id == &session.id)
    });
    let raw_model = if unavailable {
        "—".to_string()
    } else {
        input.resolved_send_model.unwrap_or("—").to_string()
    };
    let matched = input
        .models
        .iter()
        .find(|model| model.id == raw_model)
        .or_else(|| input.models.iter().find(|model| model.model == raw_model));
    let matched_title = matched.and_then(|model| {
        if !model.displayName.is_empty() {
            Some(model.displayName.clone())
        } else if !model.model.is_empty() {
            Some(model.model.clone())
        } else {
            None
        }
    });
    let display_model = matched_title.unwrap_or_else(|| {
        if raw_model.contains('/') {
            raw_model.rsplit('/').next().unwrap_or(&raw_model).to_string()
        } else {
            raw_model.clone()
        }
    });
    let model_id = matched.map(|model| model.id.clone()).unwrap_or_else(|| raw_model.clone());
    ConversationStatus {
        model: display_model,
        modelId: model_id,
        ctxUsed: active_session.map(|session| session.usage.contextTokens).unwrap_or(0.0),
        ctxMax: active_session.map(|session| session.usage.contextLimit).unwrap_or(0.0),
        permission: input.permission.to_string(),
        branch,
        cwd: active_session.map(|session| session.cwd.clone()).unwrap_or_default(),
        isGitRepo: git_info.is_some(),
    }
}

pub fn create_conversation_status(input: &ConversationStatusInput<'_>) -> ConversationStatus {
    conversation_status(input)
}

pub fn use_conversation_status(input: &ConversationStatusInput<'_>) -> ConversationStatus {
    create_conversation_status(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn git(branch: &str) -> GitStatusEntry {
        GitStatusEntry {
            branch: branch.into(),
            ahead: 2.0,
            behind: 1.0,
            entries: json!({"src/z.ts": "M", "README.md": "A", "skip": 1}),
            ..Default::default()
        }
    }

    fn model(id: &str, model: &str, display: &str) -> AppModel {
        AppModel { id: id.into(), provider: "p".into(), model: model.into(), displayName: display.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn extracts_git_info_and_sorted_changes() {
        let mut map = HashMap::new();
        map.insert("s1".to_string(), git("feature"));
        assert_eq!(conversation_git_info(None, &map), None);
        assert_eq!(conversation_git_info(Some("missing"), &map), None);
        assert_eq!(
            conversation_git_info(Some("s1"), &map),
            Some(ConversationGitInfo { branch: "feature".into(), ahead: 2.0, behind: 1.0 })
        );
        let changes = conversation_changes(Some("s1"), &map);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0], ConversationChange { path: "README.md".into(), status: "A".into() });
        assert_eq!(changes[1], ConversationChange { path: "src/z.ts".into(), status: "M".into() });
        assert!(conversation_changes(Some("missing"), &map).is_empty());
    }

    #[core::prelude::v1::test]
    fn builds_conversation_status_with_fallbacks() {
        let session = AppSession {
            id: "s1".into(),
            cwd: "/repo/kimi".into(),
            model: "managed/k3".into(),
            usage: crate::packages::app_core::src::api::types::AppSessionUsage {
                contextTokens: 10.0,
                contextLimit: 100.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let models = vec![model("managed/k3", "k3", "Kimi K3")];
        let mut git_map = HashMap::new();
        git_map.insert("s1".to_string(), git("feature"));
        let status = conversation_status(&ConversationStatusInput {
            active_session_id: Some("s1"),
            sessions: std::slice::from_ref(&session),
            git_status_by_session: &git_map,
            unavailable_model_sessions: &[],
            models: &models,
            resolved_send_model: Some("managed/k3"),
            permission: "auto",
        });
        assert_eq!(status.model, "Kimi K3");
        assert_eq!(status.modelId, "managed/k3");
        assert_eq!(status.ctxUsed, 10.0);
        assert_eq!(status.ctxMax, 100.0);
        assert_eq!(status.permission, "auto");
        assert_eq!(status.branch, "feature");
        assert_eq!(status.cwd, "/repo/kimi");
        assert!(status.isGitRepo);

        let no_git = HashMap::new();
        let draft = conversation_status(&ConversationStatusInput {
            active_session_id: None,
            sessions: &[],
            git_status_by_session: &no_git,
            unavailable_model_sessions: &[],
            models: &models,
            resolved_send_model: Some("provider/k3"),
            permission: "plan",
        });
        assert_eq!(draft.branch, "main");
        assert_eq!(draft.model, "k3");
        assert_eq!(draft.modelId, "provider/k3");
        assert_eq!(draft.permission, "plan");
        assert!(!draft.isGitRepo);

        let unavailable = conversation_status(&ConversationStatusInput {
            active_session_id: Some("s1"),
            sessions: std::slice::from_ref(&session),
            git_status_by_session: &git_map,
            unavailable_model_sessions: &["s1".into()],
            models: &models,
            resolved_send_model: Some("managed/k3"),
            permission: "auto",
        });
        assert_eq!(unavailable.model, "—");
        assert_eq!(unavailable.modelId, "—");
    }
}
