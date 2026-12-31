//! Port of packages/app-client/src/composables/useDocumentTitle.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::storage::{
    default_browser_tab_title_segments, BrowserTabTitleSegment, BrowserTabTitleToken,
};

pub fn workspace_root_basename(root: &str) -> String {
    let trimmed = root.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return root.to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .map(|value| value.to_string())
        .unwrap_or_else(|| trimmed.to_string())
}

pub fn format_document_title(
    web_title: &str,
    workspace_root: Option<&str>,
    session_title: &str,
    segments: Option<&[BrowserTabTitleSegment]>,
    workspace_name: Option<&str>,
) -> String {
    let override_title = web_title.trim();
    let named = workspace_name.map(str::trim).unwrap_or("");
    let ws_label = if !override_title.is_empty() {
        override_title.to_string()
    } else if !named.is_empty() {
        named.to_string()
    } else if let Some(root) = workspace_root {
        workspace_root_basename(root)
    } else {
        String::new()
    };
    let sess_label = session_title.trim();
    let defaults;
    let segments = match segments {
        Some(segments) => segments,
        None => {
            defaults = default_browser_tab_title_segments();
            &defaults
        }
    };
    let mut parts: Vec<String> = Vec::new();
    for segment in segments {
        if !segment.enabled {
            continue;
        }
        let value = match segment.id {
            BrowserTabTitleToken::Workspace => ws_label.as_str(),
            BrowserTabTitleToken::Session => sess_label,
        };
        if !value.is_empty() {
            parts.push(value.to_string());
        }
    }
    if parts.is_empty() {
        "Kimi Code".to_string()
    } else {
        parts.join(" · ")
    }
}

pub fn use_document_title(
    web_title: &str,
    active_workspace_root: Option<&str>,
    active_session_title: &str,
    segments: Option<&[BrowserTabTitleSegment]>,
    active_workspace_name: Option<&str>,
) -> String {
    format_document_title(web_title, active_workspace_root, active_session_title, segments, active_workspace_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::storage::BrowserTabTitleSegment;
    use crate::packages::app_core::src::lib::storage::BrowserTabTitleToken;

    #[core::prelude::v1::test]
    fn computes_workspace_basenames() {
        assert_eq!(workspace_root_basename("/Users/me/project/"), "project");
        assert_eq!(workspace_root_basename("C:\\work\\repo\\\\"), "repo");
        assert_eq!(workspace_root_basename("///"), "///");
        assert_eq!(workspace_root_basename(""), "");
    }

    #[core::prelude::v1::test]
    fn formats_titles_with_override_and_name_priority() {
        assert_eq!(
            format_document_title("", Some("/work/kimi-code"), "Fix tests", None, None),
            "kimi-code · Fix tests"
        );
        assert_eq!(
            format_document_title(" Custom Web ", Some("/work/kimi-code"), "Fix", None, Some("Named")),
            "Custom Web · Fix"
        );
        assert_eq!(
            format_document_title("", Some("/work/kimi-code"), "Fix", None, Some("Named")),
            "Named · Fix"
        );
    }

    #[core::prelude::v1::test]
    fn respects_segment_order_visibility_and_fallback() {
        let segments = vec![
            BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: true },
            BrowserTabTitleSegment { id: BrowserTabTitleToken::Workspace, enabled: false },
        ];
        assert_eq!(
            format_document_title("", Some("/w/repo"), "  Chat  ", Some(&segments), None),
            "Chat"
        );
        let disabled = vec![
            BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: false },
            BrowserTabTitleSegment { id: BrowserTabTitleToken::Workspace, enabled: false },
        ];
        assert_eq!(
            format_document_title("", Some("/w/repo"), "Chat", Some(&disabled), None),
            "Kimi Code"
        );
        assert_eq!(
            format_document_title("", None, "", None, None),
            "Kimi Code"
        );
    }
}