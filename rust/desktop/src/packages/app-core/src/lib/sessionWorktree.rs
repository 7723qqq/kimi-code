//! Port of packages/app-core/src/lib/sessionWorktree.ts.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeFailure {
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeSetup {
    pub status: String,
    pub failure: Option<WorktreeFailure>,
}

impl Default for WorktreeSetup {
    fn default() -> Self {
        Self {
            status: "local".to_string(),
            failure: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SessionWorktree {
    pub path: Option<String>,
    pub setup: WorktreeSetup,
    pub missing: bool,
    pub branch_missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnvironmentKind {
    Local,
    Worktree,
    SettingUp,
    Invalid,
}

pub fn is_worktree_session(worktree: Option<&SessionWorktree>) -> bool {
    match worktree {
        Some(worktree) => worktree.path.is_some() && worktree.setup.status != "local",
        None => false,
    }
}

pub fn is_session_worktree_setting_up(worktree: Option<&SessionWorktree>) -> bool {
    worktree
        .map(|worktree| worktree.setup.status == "running")
        .unwrap_or(false)
}

pub fn is_session_worktree_invalid(worktree: Option<&SessionWorktree>) -> bool {
    worktree
        .map(|worktree| worktree.setup.status != "local" && worktree.missing)
        .unwrap_or(false)
}

pub fn classify_session_environment(worktree: Option<&SessionWorktree>) -> SessionEnvironmentKind {
    if is_session_worktree_setting_up(worktree) {
        return SessionEnvironmentKind::SettingUp;
    }
    if is_session_worktree_invalid(worktree) {
        return SessionEnvironmentKind::Invalid;
    }
    if is_worktree_session(worktree) {
        return SessionEnvironmentKind::Worktree;
    }
    SessionEnvironmentKind::Local
}

pub fn session_environment_tag(worktree: Option<&SessionWorktree>) -> Option<SessionEnvironmentKind> {
    match classify_session_environment(worktree) {
        SessionEnvironmentKind::Local => None,
        kind => Some(kind),
    }
}

pub fn session_worktree_holds_prompts(worktree: Option<&SessionWorktree>) -> bool {
    worktree
        .map(|worktree| {
            worktree.setup.status != "ready" && worktree.setup.status != "local"
        })
        .unwrap_or(false)
}

pub fn session_worktree_blocks_send(worktree: Option<&SessionWorktree>) -> bool {
    is_session_worktree_invalid(worktree) && !session_worktree_holds_prompts(worktree)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionWorktreeCard {
    FetchFailed,
    FetchTimeout,
    Conflict,
    DiskFull,
    CreateFailed,
    Stopped,
    Missing,
    MissingBranchGone,
}

impl SessionWorktreeCard {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FetchFailed => "fetchFailed",
            Self::FetchTimeout => "fetchTimeout",
            Self::Conflict => "conflict",
            Self::DiskFull => "diskFull",
            Self::CreateFailed => "createFailed",
            Self::Stopped => "stopped",
            Self::Missing => "missing",
            Self::MissingBranchGone => "missingBranchGone",
        }
    }
}

fn failure_card(kind: &str) -> Option<SessionWorktreeCard> {
    match kind {
        "fetch_failed" => Some(SessionWorktreeCard::FetchFailed),
        "fetch_timeout" => Some(SessionWorktreeCard::FetchTimeout),
        "conflict" => Some(SessionWorktreeCard::Conflict),
        "disk_full" => Some(SessionWorktreeCard::DiskFull),
        "create_failed" => Some(SessionWorktreeCard::CreateFailed),
        _ => None,
    }
}

pub fn session_worktree_card(worktree: Option<&SessionWorktree>) -> Option<SessionWorktreeCard> {
    let worktree = worktree?;
    match worktree.setup.status.as_str() {
        "running" | "local" => None,
        "failed" => match worktree.setup.failure.as_ref() {
            None => Some(SessionWorktreeCard::CreateFailed),
            Some(failure) => failure_card(&failure.kind),
        },
        "stopped" => Some(SessionWorktreeCard::Stopped),
        "ready" => {
            if !worktree.missing {
                None
            } else if worktree.branch_missing {
                Some(SessionWorktreeCard::MissingBranchGone)
            } else {
                Some(SessionWorktreeCard::Missing)
            }
        }
        _ => None,
    }
}

pub fn session_working_directory(cwd: &str, worktree: Option<&SessionWorktree>) -> String {
    if is_worktree_session(worktree) {
        if let Some(path) = worktree.and_then(|worktree| worktree.path.as_ref()) {
            return path.clone();
        }
    }
    cwd.to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewSessionEnvironment {
    Local,
    Worktree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeAvailability {
    Available,
    Loading,
    NotGitRepo,
    RemoteHost,
    Failed,
}

impl WorktreeAvailability {
    pub fn id(&self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Loading => "loading",
            Self::NotGitRepo => "not_git_repo",
            Self::RemoteHost => "remote_host",
            Self::Failed => "check_failed",
        }
    }
}

pub fn worktree_availability_id(availability: WorktreeAvailability) -> &'static str {
    availability.id()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGitBranch {
    pub name: String,
    pub remote_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorkspaceGitBranches {
    pub is_repo: bool,
    pub dirty: bool,
    pub head_branch: Option<String>,
    pub branches: Vec<AppGitBranch>,
    pub worktree_unavailable_reason: Option<String>,
}

pub fn worktree_unavailable_reason(
    availability: WorktreeAvailability,
    info: Option<&WorkspaceGitBranches>,
    error_kind: Option<&str>,
) -> Option<String> {
    if availability == WorktreeAvailability::Available {
        return None;
    }
    if availability == WorktreeAvailability::Loading {
        return Some("loading".to_string());
    }
    if availability == WorktreeAvailability::RemoteHost {
        return Some("remote_host".to_string());
    }
    if let Some(reason) = info.and_then(|info| info.worktree_unavailable_reason.as_ref()) {
        return Some(reason.clone());
    }
    if availability == WorktreeAvailability::NotGitRepo {
        return Some("not_git_repo".to_string());
    }
    if info.is_some() && resolve_worktree_source(info, None).is_none() {
        return Some("repo_check_failed".to_string());
    }
    if error_kind == Some("request_failed") {
        return Some("request_failed".to_string());
    }
    Some("repo_check_failed".to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeSourcePreference {
    pub branch: String,
    pub include_local_changes: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeSourceSelection {
    pub branch: AppGitBranch,
    pub include_local_changes: bool,
    pub is_default: bool,
}

pub fn default_worktree_source_branch(info: &WorkspaceGitBranches) -> Option<AppGitBranch> {
    if let Some(head_branch) = info.head_branch.as_ref() {
        if let Some(branch) = info.branches.iter().find(|branch| &branch.name == head_branch) {
            return Some(branch.clone());
        }
    }
    info.branches.first().cloned()
}

pub fn can_include_local_changes(info: &WorkspaceGitBranches, branch: &str) -> bool {
    info.dirty && info.head_branch.as_deref() == Some(branch)
}

pub fn resolve_worktree_source(
    info: Option<&WorkspaceGitBranches>,
    remembered: Option<&WorktreeSourcePreference>,
) -> Option<WorktreeSourceSelection> {
    let info = info?;
    if !info.is_repo {
        return None;
    }
    if let Some(remembered) = remembered {
        if let Some(branch) = info
            .branches
            .iter()
            .find(|branch| branch.name == remembered.branch)
        {
            return Some(WorktreeSourceSelection {
                branch: branch.clone(),
                include_local_changes: remembered.include_local_changes == Some(true)
                    && can_include_local_changes(info, &branch.name),
                is_default: false,
            });
        }
    }
    let fallback = default_worktree_source_branch(info)?;
    Some(WorktreeSourceSelection {
        branch: fallback,
        include_local_changes: false,
        is_default: true,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AppWorktreeSetupRequest {
    pub source_branch: String,
    pub include_local_changes: bool,
    pub use_remote: bool,
}

pub fn build_worktree_setup_request(
    selection: &WorktreeSourceSelection,
    use_remote: bool,
) -> AppWorktreeSetupRequest {
    AppWorktreeSetupRequest {
        source_branch: selection.branch.name.clone(),
        include_local_changes: selection.include_local_changes,
        use_remote: use_remote && selection.branch.remote_ref.is_some(),
    }
}

pub fn effective_new_session_environment(
    preferred: NewSessionEnvironment,
    availability: WorktreeAvailability,
) -> NewSessionEnvironment {
    if preferred == NewSessionEnvironment::Worktree && availability == WorktreeAvailability::Available {
        NewSessionEnvironment::Worktree
    } else {
        NewSessionEnvironment::Local
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppWorktree {
    pub workspace_id: Option<String>,
    pub repo_root: String,
    pub workspace_name: Option<String>,
    pub size_bytes: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeProjectGroup {
    pub key: String,
    pub workspace_id: Option<String>,
    pub repo_root: String,
    pub name: String,
    pub items: Vec<AppWorktree>,
    pub size_bytes: Option<f64>,
}

pub fn group_worktrees_by_project(items: &[AppWorktree]) -> Vec<WorktreeProjectGroup> {
    let mut groups: Vec<WorktreeProjectGroup> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    for item in items {
        let key = item
            .workspace_id
            .clone()
            .unwrap_or_else(|| item.repo_root.clone());
        let index = match index_by_key.get(&key) {
            Some(index) => *index,
            None => {
                let index = groups.len();
                groups.push(WorktreeProjectGroup {
                    key: key.clone(),
                    workspace_id: item.workspace_id.clone(),
                    repo_root: item.repo_root.clone(),
                    name: item
                        .workspace_name
                        .clone()
                        .unwrap_or_else(|| super::path_basename::path_basename(&item.repo_root)),
                    items: Vec::new(),
                    size_bytes: None,
                });
                index_by_key.insert(key, index);
                index
            }
        };
        let group = &mut groups[index];
        group.items.push(item.clone());
        if let Some(size) = item.size_bytes {
            group.size_bytes = Some(group.size_bytes.unwrap_or(0.0) + size);
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> WorkspaceGitBranches {
        WorkspaceGitBranches {
            is_repo: true,
            dirty: true,
            head_branch: Some("main".to_string()),
            branches: vec![
                AppGitBranch { name: "dev".to_string(), remote_ref: None },
                AppGitBranch { name: "main".to_string(), remote_ref: Some("origin/main".to_string()) },
            ],
            worktree_unavailable_reason: None,
        }
    }

    #[core::prelude::v1::test]
    fn classifies_worktree_environments_and_cards() {
        let local = SessionWorktree { path: None, setup: WorktreeSetup::default(), missing: false, branch_missing: false };
        assert_eq!(classify_session_environment(Some(&local)), SessionEnvironmentKind::Local);
        assert!(session_environment_tag(Some(&local)).is_none());
        let running = SessionWorktree { path: Some("/w".to_string()), setup: WorktreeSetup { status: "running".to_string(), failure: None }, missing: false, branch_missing: false };
        assert_eq!(classify_session_environment(Some(&running)), SessionEnvironmentKind::SettingUp);
        assert!(session_worktree_holds_prompts(Some(&running)));
        assert!(!session_worktree_blocks_send(Some(&running)));
        let invalid = SessionWorktree { path: Some("/w".to_string()), setup: WorktreeSetup { status: "ready".to_string(), failure: None }, missing: true, branch_missing: true };
        assert_eq!(classify_session_environment(Some(&invalid)), SessionEnvironmentKind::Invalid);
        assert_eq!(session_worktree_card(Some(&invalid)), Some(SessionWorktreeCard::MissingBranchGone));
        assert_eq!(session_environment_tag(Some(&invalid)), Some(SessionEnvironmentKind::Invalid));
        let failed = SessionWorktree { path: Some("/w".to_string()), setup: WorktreeSetup { status: "failed".to_string(), failure: Some(super::WorktreeFailure { kind: "disk_full".to_string() }) }, missing: false, branch_missing: false };
        assert_eq!(session_worktree_card(Some(&failed)), Some(SessionWorktreeCard::DiskFull));
        assert_eq!(session_working_directory("/repo", Some(&failed)), "/w");
        assert_eq!(session_working_directory("/repo", Some(&local)), "/repo");
        assert_eq!(session_worktree_card(None), None);
    }

    #[core::prelude::v1::test]
    fn resolves_source_and_unavailable_reason() {
        let info = info();
        assert!(can_include_local_changes(&info, "main"));
        assert!(!can_include_local_changes(&info, "dev"));
        let selection = resolve_worktree_source(Some(&info), None).unwrap();
        assert_eq!(selection.branch.name, "main");
        assert!(selection.is_default);
        assert!(!selection.include_local_changes);
        let remembered = WorktreeSourcePreference { branch: "main".to_string(), include_local_changes: Some(true) };
        let selection = resolve_worktree_source(Some(&info), Some(&remembered)).unwrap();
        assert!(selection.include_local_changes);
        assert!(!selection.is_default);
        let request = build_worktree_setup_request(&selection, true);
        assert!(request.include_local_changes);
        assert!(request.use_remote);
        assert_eq!(request.source_branch, "main");
        assert_eq!(effective_new_session_environment(NewSessionEnvironment::Worktree, WorktreeAvailability::Available), NewSessionEnvironment::Worktree);
        assert_eq!(effective_new_session_environment(NewSessionEnvironment::Worktree, WorktreeAvailability::Loading), NewSessionEnvironment::Local);
        assert_eq!(worktree_unavailable_reason(WorktreeAvailability::Available, Some(&info), None), None);
        assert_eq!(worktree_unavailable_reason(WorktreeAvailability::Loading, None, None).as_deref(), Some("loading"));
        assert_eq!(worktree_unavailable_reason(WorktreeAvailability::RemoteHost, None, None).as_deref(), Some("remote_host"));
        let mut empty = info.clone();
        empty.branches.clear();
        empty.head_branch = None;
        assert_eq!(worktree_unavailable_reason(WorktreeAvailability::Failed, Some(&empty), None).as_deref(), Some("repo_check_failed"));
        assert_eq!(worktree_unavailable_reason(WorktreeAvailability::Failed, None, Some("request_failed")).as_deref(), Some("request_failed"));
    }

    #[core::prelude::v1::test]
    fn groups_worktrees_and_aggregates_sizes() {
        let groups = group_worktrees_by_project(&[
            AppWorktree { workspace_id: Some("w1".to_string()), repo_root: "/a/repo".to_string(), workspace_name: None, size_bytes: Some(10.0) },
            AppWorktree { workspace_id: None, repo_root: "/b/repo".to_string(), workspace_name: Some("Bee".to_string()), size_bytes: None },
            AppWorktree { workspace_id: Some("w1".to_string()), repo_root: "/a/repo".to_string(), workspace_name: None, size_bytes: Some(5.0) },
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].key, "w1");
        assert_eq!(groups[0].name, "repo");
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].size_bytes, Some(15.0));
        assert_eq!(groups[1].name, "Bee");
        assert_eq!(groups[1].size_bytes, None);
    }
}