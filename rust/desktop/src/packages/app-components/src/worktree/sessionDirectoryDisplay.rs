//! Port of packages/app-components/src/worktree/sessionDirectoryDisplay.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeBase {
    pub branch: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWorktreeInfo {
    pub path: Option<String>,
    pub branch: Option<String>,
    pub base: Option<WorktreeBase>,
    pub setup_status: String,
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWorktreeDisplay {
    pub path: String,
    pub branch: Option<String>,
    pub base: Option<WorktreeBase>,
    pub missing: bool,
}

pub fn session_worktree_display(session_worktree: Option<&SessionWorktreeInfo>) -> Option<SessionWorktreeDisplay> {
    let worktree = session_worktree?;
    if worktree.setup_status == "local" {
        return None;
    }
    let path = worktree.path.clone()?;
    Some(SessionWorktreeDisplay {
        path,
        branch: worktree.branch.clone(),
        base: worktree.base.clone(),
        missing: worktree.missing,
    })
}

pub fn shorten_home_path(path: &str, home: Option<&str>) -> String {
    let base = home.unwrap_or("").trim_end_matches(['/', '\\']);
    if !base.is_empty() && (path == base || path.starts_with(&format!("{}/", base))) {
        return format!("~{}", &path[base.len()..]);
    }
    if let Some(rest) = path.strip_prefix("/Users/").or_else(|| path.strip_prefix("/home/")) {
        let mut parts = rest.splitn(2, '/');
        let _user = parts.next();
        return match parts.next() {
            Some(tail) => format!("~/{}", tail),
            None => "~".to_string(),
        };
    }
    path.to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequestStateKey {
    Open,
    Closed,
    Merged,
    Draft,
    Unknown,
}

pub fn pull_request_state_key(state: &str) -> PullRequestStateKey {
    let normalized = state.trim().to_lowercase().replace('_', "-");
    match normalized.as_str() {
        "open" => PullRequestStateKey::Open,
        "closed" => PullRequestStateKey::Closed,
        "merged" => PullRequestStateKey::Merged,
        "draft" => PullRequestStateKey::Draft,
        _ => PullRequestStateKey::Unknown,
    }
}

pub fn pull_request_state_label(state: &str) -> &'static str {
    match pull_request_state_key(state) {
        PullRequestStateKey::Open => "Open",
        PullRequestStateKey::Closed => "Closed",
        PullRequestStateKey::Merged => "Merged",
        PullRequestStateKey::Draft => "Draft",
        PullRequestStateKey::Unknown => "Unknown",
    }
}

pub fn pull_request_icon(state: &str) -> &'static str {
    if pull_request_state_key(state) == PullRequestStateKey::Merged {
        "git-merge"
    } else {
        "git-pull-request"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_local_worktrees_and_shortens_home() {
        let local = SessionWorktreeInfo {
            path: Some("/repo".into()),
            branch: None,
            base: None,
            setup_status: "local".into(),
            missing: false,
        };
        assert!(session_worktree_display(Some(&local)).is_none());
        let worktree = SessionWorktreeInfo {
            path: Some("/wt/feature".into()),
            branch: Some("feat".into()),
            base: None,
            setup_status: "ready".into(),
            missing: true,
        };
        let display = session_worktree_display(Some(&worktree)).unwrap();
        assert_eq!(display.branch.as_deref(), Some("feat"));
        assert!(display.missing);
        assert_eq!(shorten_home_path("/Users/a/proj/x", None), "~/proj/x");
        assert_eq!(shorten_home_path("/home/u/repo", Some("/home/u/")), "~/repo");
        assert_eq!(shorten_home_path("/tmp/x", Some("/home/u")), "/tmp/x");
    }

    #[core::prelude::v1::test]
    fn normalizes_pull_request_states() {
        assert_eq!(pull_request_state_key("IN_PROGRESS"), PullRequestStateKey::Unknown);
        assert_eq!(pull_request_state_label("MERGED"), "Merged");
        assert_eq!(pull_request_state_label("draft"), "Draft");
        assert_eq!(pull_request_icon("merged"), "git-merge");
        assert_eq!(pull_request_icon("open"), "git-pull-request");
    }
}