//! Port of packages/app-client/src/lib/worktreeManage.ts.

pub type Translate<'a> = dyn Fn(&str, &[(&str, String)]) -> String + 'a;

pub const MB: f64 = 1024.0 * 1024.0;
pub const GB: f64 = 1024.0 * MB;

fn js_num(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

pub fn format_worktree_size(bytes: Option<f64>) -> String {
    let Some(bytes) = bytes else {
        return String::new();
    };
    if !bytes.is_finite() || bytes < 0.0 {
        return String::new();
    }
    if bytes >= GB {
        format!("{:.1} GB", bytes / GB)
    } else {
        format!("{} MB", (bytes / MB).round())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeDeleteRisk {
    pub uncommitted_files: f64,
    pub unpushed_commits: f64,
    pub detached: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeDeleteTarget {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub project_name: String,
    pub session_count: f64,
    pub risk: Option<WorktreeDeleteRisk>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeDeleteRowIcon {
    Folder,
    Message,
    AlertTriangle,
    CircleCheck,
}

impl WorktreeDeleteRowIcon {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Message => "message",
            Self::AlertTriangle => "alert-triangle",
            Self::CircleCheck => "circle-check",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeDeleteRowKind {
    Target,
    Sessions,
    Risk,
    Safe,
    Unknown,
    Retained,
}

impl WorktreeDeleteRowKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Target => "target",
            Self::Sessions => "sessions",
            Self::Risk => "risk",
            Self::Safe => "safe",
            Self::Unknown => "unknown",
            Self::Retained => "retained",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeDeleteRowTone {
    Muted,
    Warning,
}

impl WorktreeDeleteRowTone {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Muted => "muted",
            Self::Warning => "warning",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeRemovalState {
    Waiting,
    Deleting,
    Deleted,
    Failed,
}

impl WorktreeRemovalState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Deleting => "deleting",
            Self::Deleted => "deleted",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeDeleteListItem {
    pub key: String,
    pub name: String,
    pub name_is_directory: bool,
    pub meta: Option<String>,
    pub loss: Option<String>,
    pub state: Option<WorktreeRemovalState>,
    pub state_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeDeleteRow {
    pub key: WorktreeDeleteRowKind,
    pub icon: WorktreeDeleteRowIcon,
    pub tone: WorktreeDeleteRowTone,
    pub text: String,
    pub trailing: Option<String>,
    pub items: Option<Vec<WorktreeDeleteListItem>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct EffectiveRisk {
    files: f64,
    commits: f64,
}

fn effective_risk(risk: &WorktreeDeleteRisk, delete_branch: bool) -> EffectiveRisk {
    EffectiveRisk {
        files: risk.uncommitted_files.max(0.0),
        commits: if delete_branch || risk.detached == Some(true) {
            risk.unpushed_commits.max(0.0)
        } else {
            0.0
        },
    }
}

fn is_risky(risk: EffectiveRisk) -> bool {
    risk.files > 0.0 || risk.commits > 0.0
}

fn risk_sentence(risk: EffectiveRisk, t: &Translate) -> String {
    let files = t("worktreeManage.filesUncommitted", &[("n", js_num(risk.files))]);
    let commits = t("worktreeManage.commitsUnpushed", &[("n", js_num(risk.commits))]);
    if risk.files > 0.0 && risk.commits > 0.0 {
        return t("worktreeManage.riskBoth", &[("files", files), ("commits", commits)]);
    }
    t(
        "worktreeManage.riskOne",
        &[("what", if risk.files > 0.0 { files } else { commits })],
    )
}

fn risk_short(risk: EffectiveRisk, t: &Translate) -> String {
    let files = t("worktreeManage.shortUncommitted", &[("n", js_num(risk.files))]);
    let commits = t("worktreeManage.shortUnpushed", &[("n", js_num(risk.commits))]);
    if risk.files > 0.0 && risk.commits > 0.0 {
        return t("worktreeManage.shortJoin", &[("files", files), ("commits", commits)]);
    }
    if risk.files > 0.0 {
        return files;
    }
    if risk.commits > 0.0 {
        commits
    } else {
        String::new()
    }
}

pub fn worktree_risk_row(
    risk: Option<&WorktreeDeleteRisk>,
    delete_branch: bool,
    t: &Translate,
) -> WorktreeDeleteRow {
    let Some(risk) = risk else {
        return WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Unknown,
            icon: WorktreeDeleteRowIcon::AlertTriangle,
            tone: WorktreeDeleteRowTone::Warning,
            text: t("worktreeManage.riskUnknown", &[]),
            trailing: None,
            items: None,
        };
    };
    let effective = effective_risk(risk, delete_branch);
    if is_risky(effective) {
        return WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Risk,
            icon: WorktreeDeleteRowIcon::AlertTriangle,
            tone: WorktreeDeleteRowTone::Warning,
            text: risk_sentence(effective, t),
            trailing: None,
            items: None,
        };
    }
    WorktreeDeleteRow {
        key: WorktreeDeleteRowKind::Safe,
        icon: WorktreeDeleteRowIcon::CircleCheck,
        tone: WorktreeDeleteRowTone::Muted,
        text: t(
            if delete_branch {
                "worktreeManage.noRiskWithBranch"
            } else {
                "worktreeManage.noRisk"
            },
            &[],
        ),
        trailing: None,
        items: None,
    }
}

pub fn worktree_target_label(name: &str, branch: Option<&str>) -> String {
    branch.unwrap_or(name).to_string()
}

pub fn worktree_target_is_directory(branch: Option<&str>) -> bool {
    branch.is_none()
}

pub fn worktree_delete_rows(
    targets: &[WorktreeDeleteTarget],
    delete_branch: bool,
    t: &Translate,
) -> Vec<WorktreeDeleteRow> {
    let mut rows = Vec::new();
    let batch = targets.len() > 1;
    let Some(first) = targets.first() else {
        return rows;
    };
    if batch {
        let risky = |target: &WorktreeDeleteTarget| -> bool {
            target
                .risk
                .as_ref()
                .map(|risk| is_risky(effective_risk(risk, delete_branch)))
                .unwrap_or(false)
        };
        let mut ordered: Vec<&WorktreeDeleteTarget> = targets.iter().collect();
        ordered.sort_by_key(|target| if risky(target) { 0 } else { 1 });
        let items = ordered
            .into_iter()
            .map(|target| {
                let loss = match target.risk.as_ref() {
                    None => t("worktreeManage.shortUnknown", &[]),
                    Some(risk) => risk_short(effective_risk(risk, delete_branch), t),
                };
                WorktreeDeleteListItem {
                    key: target.path.clone(),
                    name: worktree_target_label(&target.name, target.branch.as_deref()),
                    name_is_directory: worktree_target_is_directory(target.branch.as_deref()),
                    meta: Some(target.project_name.clone()),
                    loss: Some(loss),
                    state: None,
                    state_text: None,
                }
            })
            .collect();
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Target,
            icon: WorktreeDeleteRowIcon::Folder,
            tone: WorktreeDeleteRowTone::Muted,
            text: t(
                if delete_branch {
                    "worktreeManage.targetListWithBranches"
                } else {
                    "worktreeManage.targetList"
                },
                &[],
            ),
            trailing: Some(t(
                "worktreeManage.targetTotal",
                &[("n", js_num(targets.len() as f64))],
            )),
            items: Some(items),
        });
    } else {
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Target,
            icon: WorktreeDeleteRowIcon::Folder,
            tone: WorktreeDeleteRowTone::Muted,
            text: t(
                if delete_branch {
                    "worktreeManage.targetDirectoryAndBranch"
                } else {
                    "worktreeManage.targetDirectory"
                },
                &[(
                    "branch",
                    worktree_target_label(&first.name, first.branch.as_deref()),
                )],
            ),
            trailing: None,
            items: None,
        });
    }
    let sessions: f64 = targets
        .iter()
        .map(|target| target.session_count.max(0.0))
        .sum();
    if sessions > 0.0 {
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Sessions,
            icon: WorktreeDeleteRowIcon::Message,
            tone: WorktreeDeleteRowTone::Muted,
            text: t(
                if batch {
                    "worktreeManage.sessionsAffectedBatch"
                } else {
                    "worktreeManage.sessionsAffected"
                },
                &[("n", js_num(sessions))],
            ),
            trailing: None,
            items: None,
        });
    }
    if !batch {
        rows.push(worktree_risk_row(first.risk.as_ref(), delete_branch, t));
        return rows;
    }
    let risky_count = targets
        .iter()
        .filter(|target| {
            target
                .risk
                .as_ref()
                .map(|risk| is_risky(effective_risk(risk, delete_branch)))
                .unwrap_or(false)
        })
        .count();
    let unknown_count = targets
        .iter()
        .filter(|target| target.risk.is_none())
        .count();
    if risky_count > 0 {
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Risk,
            icon: WorktreeDeleteRowIcon::AlertTriangle,
            tone: WorktreeDeleteRowTone::Warning,
            text: t(
                "worktreeManage.riskBatch",
                &[("n", js_num(risky_count as f64))],
            ),
            trailing: None,
            items: None,
        });
    }
    if unknown_count > 0 {
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Unknown,
            icon: WorktreeDeleteRowIcon::AlertTriangle,
            tone: WorktreeDeleteRowTone::Warning,
            text: t(
                "worktreeManage.riskUnknownBatch",
                &[("n", js_num(unknown_count as f64))],
            ),
            trailing: None,
            items: None,
        });
    }
    if risky_count == 0 && unknown_count == 0 {
        rows.push(WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Safe,
            icon: WorktreeDeleteRowIcon::CircleCheck,
            tone: WorktreeDeleteRowTone::Muted,
            text: t(
                if delete_branch {
                    "worktreeManage.noRiskWithBranch"
                } else {
                    "worktreeManage.noRisk"
                },
                &[],
            ),
            trailing: None,
            items: None,
        });
    }
    rows
}

pub struct WorktreeSessionDeleteInput<'a> {
    pub title: &'a str,
    pub other_sessions: f64,
    pub risk: Option<WorktreeDeleteRisk>,
    pub delete_branch: bool,
}

pub fn worktree_session_delete_rows(
    input: &WorktreeSessionDeleteInput,
    t: &Translate,
) -> Vec<WorktreeDeleteRow> {
    if input.other_sessions > 0.0 {
        return vec![
            WorktreeDeleteRow {
                key: WorktreeDeleteRowKind::Target,
                icon: WorktreeDeleteRowIcon::Message,
                tone: WorktreeDeleteRowTone::Muted,
                text: t(
                    "worktreeManage.sessionTargetShared",
                    &[("title", input.title.to_string())],
                ),
                trailing: None,
                items: None,
            },
            WorktreeDeleteRow {
                key: WorktreeDeleteRowKind::Retained,
                icon: WorktreeDeleteRowIcon::Folder,
                tone: WorktreeDeleteRowTone::Muted,
                text: t(
                    "worktreeManage.sessionRetained",
                    &[("n", js_num(input.other_sessions))],
                ),
                trailing: None,
                items: None,
            },
        ];
    }
    vec![
        WorktreeDeleteRow {
            key: WorktreeDeleteRowKind::Target,
            icon: WorktreeDeleteRowIcon::Message,
            tone: WorktreeDeleteRowTone::Muted,
            text: t(
                "worktreeManage.sessionTarget",
                &[("title", input.title.to_string())],
            ),
            trailing: None,
            items: None,
        },
        worktree_risk_row(input.risk.as_ref(), input.delete_branch, t),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeManageLabel {
    Archived,
    Deleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeManageRowStatus {
    Idle,
    Deleting,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeRemoveFailureReason {
    InUse,
    SessionBusy,
    Unknown,
}

impl WorktreeRemoveFailureReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InUse => "in_use",
            Self::SessionBusy => "session_busy",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "in_use" => Self::InUse,
            "session_busy" => Self::SessionBusy,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeSessionSummary {
    pub id: String,
    pub title: String,
    pub archived: bool,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppWorktree {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub size_bytes: Option<f64>,
    pub sessions: Vec<WorktreeSessionSummary>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeRemovalItem {
    pub state: WorktreeRemovalState,
    pub reason: Option<WorktreeRemoveFailureReason>,
    pub output: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeManageRow {
    pub path: String,
    pub title: String,
    pub title_is_directory: bool,
    pub label: Option<WorktreeManageLabel>,
    pub branch: Option<String>,
    pub size_bytes: Option<f64>,
    pub sessions_in_use: usize,
    pub no_session: bool,
    pub open_session_id: Option<String>,
    pub busy: bool,
    pub status: WorktreeManageRowStatus,
    pub failure_reason: Option<WorktreeRemoveFailureReason>,
    pub output: Option<String>,
    pub deletable: bool,
}

pub fn worktree_manage_row(
    worktree: &AppWorktree,
    removal: Option<&WorktreeRemovalItem>,
    deleted_session_title: Option<&str>,
) -> WorktreeManageRow {
    let primary = worktree
        .sessions
        .iter()
        .find(|session| !session.archived)
        .or_else(|| worktree.sessions.first());
    let session_gone = primary.is_none() && deleted_session_title.is_some();
    let label = if session_gone {
        Some(WorktreeManageLabel::Deleted)
    } else if primary.map(|session| session.archived).unwrap_or(false) {
        Some(WorktreeManageLabel::Archived)
    } else {
        None
    };
    let busy = worktree.sessions.iter().any(|session| session.busy);
    let status = match removal.map(|removal| removal.state) {
        Some(WorktreeRemovalState::Waiting) | Some(WorktreeRemovalState::Deleting) => {
            WorktreeManageRowStatus::Deleting
        }
        Some(WorktreeRemovalState::Failed) => WorktreeManageRowStatus::Failed,
        _ => WorktreeManageRowStatus::Idle,
    };
    let title = if let Some(primary) = primary {
        primary.title.clone()
    } else if let Some(deleted) = deleted_session_title {
        deleted.to_string()
    } else {
        worktree.name.clone()
    };
    let mut row = WorktreeManageRow {
        path: worktree.path.clone(),
        title,
        title_is_directory: primary.is_none() && deleted_session_title.is_none(),
        label,
        branch: worktree.branch.clone(),
        size_bytes: worktree.size_bytes,
        sessions_in_use: worktree.sessions.len(),
        no_session: primary.is_none() && !session_gone,
        open_session_id: primary
            .filter(|session| !session.archived)
            .map(|session| session.id.clone()),
        busy,
        status,
        failure_reason: None,
        output: None,
        deletable: !busy && status != WorktreeManageRowStatus::Deleting,
    };
    if status == WorktreeManageRowStatus::Failed {
        row.failure_reason = Some(
            removal
                .and_then(|removal| removal.reason)
                .unwrap_or(WorktreeRemoveFailureReason::Unknown),
        );
        if let Some(output) = removal.and_then(|removal| removal.output.as_ref()) {
            if !output.is_empty() {
                row.output = Some(output.clone());
            }
        }
    }
    row
}

pub fn worktree_failure_text(
    reason: Option<WorktreeRemoveFailureReason>,
    t: &Translate,
) -> String {
    match reason {
        Some(WorktreeRemoveFailureReason::InUse) => t("worktreeManage.failedInUse", &[]),
        Some(WorktreeRemoveFailureReason::SessionBusy) => t("worktreeManage.failedSessionBusy", &[]),
        _ => t("worktreeManage.failedGeneric", &[]),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeRemovalProgressItem {
    pub path: String,
    pub name: String,
    pub name_is_directory: bool,
    pub state: WorktreeRemovalState,
    pub branch_deleted: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeRemovalProgress {
    pub items: Vec<WorktreeRemovalProgressItem>,
    pub total: usize,
    pub completed: usize,
    pub deleted: usize,
    pub failed: usize,
    pub running: bool,
}

fn progress_order(state: WorktreeRemovalState) -> u8 {
    match state {
        WorktreeRemovalState::Failed => 0,
        WorktreeRemovalState::Deleting => 1,
        WorktreeRemovalState::Deleted => 2,
        WorktreeRemovalState::Waiting => 3,
    }
}

pub fn worktree_removal_progress(items: &[WorktreeRemovalProgressItem]) -> WorktreeRemovalProgress {
    let deleted = items
        .iter()
        .filter(|item| item.state == WorktreeRemovalState::Deleted)
        .count();
    let failed = items
        .iter()
        .filter(|item| item.state == WorktreeRemovalState::Failed)
        .count();
    let mut ordered = items.to_vec();
    ordered.sort_by_key(|item| progress_order(item.state));
    WorktreeRemovalProgress {
        items: ordered,
        total: items.len(),
        completed: deleted + failed,
        deleted,
        failed,
        running: deleted + failed < items.len(),
    }
}

pub fn worktree_removal_state_text(state: WorktreeRemovalState, t: &Translate) -> String {
    match state {
        WorktreeRemovalState::Waiting => t("worktreeManage.stateWaiting", &[]),
        WorktreeRemovalState::Deleting => t("worktreeManage.stateDeleting", &[]),
        WorktreeRemovalState::Deleted => t("worktreeManage.stateDeleted", &[]),
        WorktreeRemovalState::Failed => t("worktreeManage.stateFailed", &[]),
    }
}

pub fn worktree_removal_summary_text(
    items: &[WorktreeRemovalProgressItem],
    t: &Translate,
) -> String {
    let deleted: Vec<&WorktreeRemovalProgressItem> = items
        .iter()
        .filter(|item| item.state == WorktreeRemovalState::Deleted)
        .collect();
    let failed: Vec<&WorktreeRemovalProgressItem> = items
        .iter()
        .filter(|item| item.state == WorktreeRemovalState::Failed)
        .collect();
    if !failed.is_empty() {
        if items.len() == 1 {
            return t(
                "worktreeManage.summarySingleFailed",
                &[("name", failed[0].name.clone())],
            );
        }
        let failed_text = t(
            "worktreeManage.failedCount",
            &[("n", js_num(failed.len() as f64))],
        );
        if deleted.is_empty() {
            return failed_text;
        }
        let deleted_text = t(
            "worktreeManage.deletedCount",
            &[("n", js_num(deleted.len() as f64))],
        );
        return t(
            "worktreeManage.summaryJoin",
            &[("first", deleted_text), ("second", failed_text)],
        );
    }
    let branches = deleted
        .iter()
        .filter(|item| item.branch_deleted == Some(true))
        .count();
    if deleted.len() == 1 {
        return t(
            if branches == 1 {
                "worktreeManage.toastDeletedWithBranch"
            } else {
                "worktreeManage.toastDeleted"
            },
            &[("name", deleted[0].name.clone())],
        );
    }
    if branches == 0 {
        return t(
            "worktreeManage.toastDeletedBatch",
            &[("n", js_num(deleted.len() as f64))],
        );
    }
    if branches == deleted.len() {
        return t(
            "worktreeManage.toastDeletedBatchWithBranches",
            &[("n", js_num(deleted.len() as f64))],
        );
    }
    let deleted_text = t(
        "worktreeManage.deletedCount",
        &[("n", js_num(deleted.len() as f64))],
    );
    let branches_text = t(
        "worktreeManage.branchesDeletedCount",
        &[("n", js_num(branches as f64))],
    );
    t(
        "worktreeManage.summaryJoin",
        &[("first", deleted_text), ("second", branches_text)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translate(key: &str, params: &[(&str, String)]) -> String {
        if params.is_empty() {
            return key.to_string();
        }
        let joined = params
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(",");
        format!("{key}({joined})")
    }

    #[core::prelude::v1::test]
    fn formats_sizes_and_risk_rows() {
        assert_eq!(format_worktree_size(None), "");
        assert_eq!(format_worktree_size(Some(-1.0)), "");
        assert_eq!(format_worktree_size(Some(5.0 * MB)), "5 MB");
        assert_eq!(format_worktree_size(Some(1.25 * GB)), "1.2 GB");
        let risk = WorktreeDeleteRisk { uncommitted_files: 2.0, unpushed_commits: 3.0, detached: None };
        let row = worktree_risk_row(Some(&risk), true, &translate);
        assert_eq!(row.key, WorktreeDeleteRowKind::Risk);
        assert!(row.text.contains("riskBoth(files=worktreeManage.filesUncommitted(n=2),commits=worktreeManage.commitsUnpushed(n=3))"));
        let row = worktree_risk_row(Some(&risk), false, &translate);
        assert!(row.text.starts_with("worktreeManage.riskOne"));
        let safe = worktree_risk_row(None, false, &translate);
        assert_eq!(safe.key, WorktreeDeleteRowKind::Unknown);
        let clean = WorktreeDeleteRisk { uncommitted_files: 0.0, unpushed_commits: 0.0, detached: None };
        assert_eq!(worktree_risk_row(Some(&clean), true, &translate).key, WorktreeDeleteRowKind::Safe);
    }

    #[core::prelude::v1::test]
    fn builds_single_and_batch_delete_rows() {
        let single = WorktreeDeleteTarget {
            path: "/w1".to_string(),
            name: "w1".to_string(),
            branch: Some("feat".to_string()),
            project_name: "P".to_string(),
            session_count: 2.0,
            risk: Some(WorktreeDeleteRisk { uncommitted_files: 1.0, unpushed_commits: 0.0, detached: None }),
        };
        let rows = worktree_delete_rows(&[single], true, &translate);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].key, WorktreeDeleteRowKind::Target);
        assert!(rows[0].text.contains("targetDirectoryAndBranch(branch=feat)"));
        assert_eq!(rows[1].key, WorktreeDeleteRowKind::Sessions);
        assert!(rows[1].text.contains("sessionsAffected(n=2)"));
        assert_eq!(rows[2].key, WorktreeDeleteRowKind::Risk);

        let target = |path: &str, risky: bool, risk_none: bool| WorktreeDeleteTarget {
            path: path.to_string(),
            name: path.to_string(),
            branch: None,
            project_name: "P".to_string(),
            session_count: 0.0,
            risk: if risk_none {
                None
            } else {
                Some(WorktreeDeleteRisk { uncommitted_files: if risky { 1.0 } else { 0.0 }, unpushed_commits: 0.0, detached: None })
            },
        };
        let rows = worktree_delete_rows(&[target("/a", false, false), target("/b", true, false), target("/c", false, true)], false, &translate);
        assert_eq!(rows[0].key, WorktreeDeleteRowKind::Target);
        let items = rows[0].items.as_ref().unwrap();
        assert_eq!(items[0].key, "/b");
        assert_eq!(items[1].key, "/a");
        assert_eq!(items[1].loss.as_deref(), Some(""));
        assert_eq!(items[2].loss.as_deref(), Some("worktreeManage.shortUnknown"));
        assert_eq!(rows[1].key, WorktreeDeleteRowKind::Risk);
        assert!(rows[1].text.contains("riskBatch(n=1)"));
        assert_eq!(rows[2].key, WorktreeDeleteRowKind::Unknown);
        assert!(rows[2].text.contains("riskUnknownBatch(n=1)"));
    }

    #[core::prelude::v1::test]
    fn builds_manage_rows_and_failure_text() {
        let worktree = AppWorktree {
            path: "/w".to_string(),
            name: "worktree".to_string(),
            branch: Some("b".to_string()),
            size_bytes: Some(10.0),
            sessions: vec![
                WorktreeSessionSummary { id: "s1".to_string(), title: "archived".to_string(), archived: true, busy: false },
                WorktreeSessionSummary { id: "s2".to_string(), title: "active".to_string(), archived: false, busy: true },
            ],
        };
        let row = worktree_manage_row(&worktree, None, None);
        assert_eq!(row.title, "active");
        assert_eq!(row.open_session_id.as_deref(), Some("s2"));
        assert!(row.busy);
        assert!(!row.deletable);
        assert_eq!(row.status, WorktreeManageRowStatus::Idle);
        let removal = WorktreeRemovalItem {
            state: WorktreeRemovalState::Failed,
            reason: Some(WorktreeRemoveFailureReason::InUse),
            output: Some("boom".to_string()),
        };
        let row = worktree_manage_row(&worktree, Some(&removal), None);
        assert_eq!(row.status, WorktreeManageRowStatus::Failed);
        assert_eq!(row.failure_reason, Some(WorktreeRemoveFailureReason::InUse));
        assert_eq!(row.output.as_deref(), Some("boom"));
        let directory = AppWorktree { path: "/d".to_string(), name: "d".to_string(), branch: None, size_bytes: None, sessions: Vec::new() };
        let row = worktree_manage_row(&directory, None, None);
        assert!(row.title_is_directory);
        assert!(row.no_session);
        assert!(row.deletable);
        let row = worktree_manage_row(&directory, None, Some("deleted"));
        assert_eq!(row.label, Some(WorktreeManageLabel::Deleted));
        assert!(!row.no_session);
        assert_eq!(worktree_failure_text(Some(WorktreeRemoveFailureReason::SessionBusy), &translate), "worktreeManage.failedSessionBusy");
        let input = WorktreeSessionDeleteInput { title: "t", other_sessions: 2.0, risk: None, delete_branch: false };
        let rows = worktree_session_delete_rows(&input, &translate);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].key, WorktreeDeleteRowKind::Retained);
    }

    #[core::prelude::v1::test]
    fn summarizes_removal_progress_and_texts() {
        let item = |name: &str, state: WorktreeRemovalState, branch_deleted: Option<bool>| WorktreeRemovalProgressItem {
            path: format!("/{name}"),
            name: name.to_string(),
            name_is_directory: false,
            state,
            branch_deleted,
        };
        let items = vec![
            item("a", WorktreeRemovalState::Waiting, None),
            item("b", WorktreeRemovalState::Deleted, Some(true)),
            item("c", WorktreeRemovalState::Failed, None),
        ];
        let progress = worktree_removal_progress(&items);
        assert_eq!(progress.total, 3);
        assert_eq!(progress.completed, 2);
        assert_eq!(progress.deleted, 1);
        assert_eq!(progress.failed, 1);
        assert!(progress.running);
        assert_eq!(progress.items[0].name, "c");
        assert_eq!(worktree_removal_state_text(WorktreeRemovalState::Deleting, &translate), "worktreeManage.stateDeleting");
        let text = worktree_removal_summary_text(&items, &translate);
        assert!(text.starts_with("worktreeManage.summaryJoin"));
        let one_failed = vec![item("x", WorktreeRemovalState::Failed, None)];
        assert_eq!(worktree_removal_summary_text(&one_failed, &translate), "worktreeManage.summarySingleFailed(name=x)");
        let one_deleted = vec![item("x", WorktreeRemovalState::Deleted, Some(true))];
        assert_eq!(worktree_removal_summary_text(&one_deleted, &translate), "worktreeManage.toastDeletedWithBranch(name=x)");
        let two_deleted = vec![item("x", WorktreeRemovalState::Deleted, Some(true)), item("y", WorktreeRemovalState::Deleted, None)];
        assert!(worktree_removal_summary_text(&two_deleted, &translate).contains("branchesDeletedCount(n=1)"));
    }
}