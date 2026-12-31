//! Port of `packages/app-components/src/worktree/SessionHoverCard.vue` (192 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/SessionHoverCard.vue";
pub const TS_LINES: usize = 192;

pub const TS_FUNCTIONS: &[&str] = &["prTrackingOutcome"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn pr_tracking_outcome(url: &str) -> &'static str {
    if url.is_empty() {
        "error"
    } else {
        "ok"
    }
}

pub fn session_hover_card_el(title: &str, dirs: &[HoverDirectory], th: Theme) -> Div {
    let mut card = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()));
    for d in dirs {
        let mut row = div().flex().flex_col().gap(px(2.)).text_size(px(11.));
        row = row.child(div().text_color(if d.missing { th.danger } else { th.text }).truncate().child(d.display_path.clone()));
        if let Some(branch) = d.branch.as_deref().filter(|s| !s.is_empty()) {
            row = row.child(div().text_color(th.faint).child(branch.to_string()));
        }
        card = card.child(row);
    }
    card
}

use crate::packages::app_client::src::stores::sessionInfo::{
    SessionFolderGitState, SessionFolderInfoRow,
};
use crate::packages::app_components::src::worktree::session_directory_display::shorten_home_path;
use crate::packages::app_core::src::api::types::{AppSessionWorktree, GitStatusEntry};
use crate::packages::app_core::src::client::types::Session;
use crate::packages::app_core::src::lib::git_status_summary::summarize_git_status;
use crate::packages::app_core::src::lib::path_basename::basename;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverBase {
    pub r#ref: String,
    pub remote: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HoverPullRequest {
    pub number: f64,
    pub state: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HoverDirectory {
    pub path: String,
    pub display_path: String,
    pub name: String,
    pub primary: bool,
    pub missing: bool,
    pub worktree: bool,
    pub base: Option<HoverBase>,
    pub branch: Option<String>,
    pub not_pushed: bool,
    pub pull_request: Option<HoverPullRequest>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHoverCardProps {
    pub session: Session,
    pub locale: Locale,
}

pub trait SessionHoverCardHost {
    fn session_record(&self, session_id: &str) -> Option<Session>;
    fn session_worktree(&self, session_id: &str) -> Option<AppSessionWorktree>;
    fn session_panel_roots(&self, session: &Session) -> Vec<String>;
    fn fs_home(&self) -> Option<String>;
    fn workspace_name_for_session(&self, session_id: &str, workspace_id: &str) -> Option<String>;
    fn directory_info(&self, session_id: &str, path: &str) -> Option<SessionFolderInfoRow>;
    fn open_url(&mut self, url: &str);
    fn track(&mut self, event: &str, payload: Value);
}

#[derive(Default)]
pub struct DesktopSessionHoverCardHost {
    pub opened_urls: Vec<String>,
    pub sessions: Vec<Session>,
    pub records: Vec<crate::packages::app_core::src::api::types::AppSession>,
    pub workspaces: Vec<crate::packages::app_core::src::client::types::WorkspaceView>,
    pub info: crate::packages::app_client::src::stores::sessionInfo::SessionInfoState,
    pub home: Option<String>,
}

impl SessionHoverCardHost for DesktopSessionHoverCardHost {
    fn session_record(&self, session_id: &str) -> Option<Session> { self.sessions.iter().find(|session| session.id == session_id).cloned() }
    fn session_worktree(&self, session_id: &str) -> Option<AppSessionWorktree> { self.records.iter().find(|session| session.id == session_id).map(|session| session.worktree.clone()) }
    fn session_panel_roots(&self, session: &Session) -> Vec<String> {
        use crate::packages::app_core::src::lib::panel_roots::{panel_roots, PanelRootSession, PanelRootWorkspace};
        let record = self.records.iter().find(|record| record.id == session.id);
        let workspace = self.workspaces.iter().find(|workspace| workspace.id == session.workspaceId)
            .map(|workspace| PanelRootWorkspace { root: workspace.root.clone(), additional_dirs: workspace.additionalDirs.clone() });
        let cwd = record.map(crate::packages::app_client::src::stores::sessionInfo::session_working_directory_of).unwrap_or_else(|| session.cwd.clone());
        panel_roots(Some(&PanelRootSession { cwd }), workspace.as_ref()).roots
    }
    fn fs_home(&self) -> Option<String> { self.home.clone() }
    fn workspace_name_for_session(&self, _: &str, workspace_id: &str) -> Option<String> { self.workspaces.iter().find(|workspace| workspace.id == workspace_id).map(|workspace| workspace.name.clone()) }
    fn directory_info(&self, session_id: &str, path: &str) -> Option<SessionFolderInfoRow> {
        let folder = self.info.observedBySession.get(session_id).or_else(|| self.info.foldersBySession.get(session_id))?.iter().find(|folder| folder.path == path)?;
        Some(SessionFolderInfoRow { path: folder.path.clone(), primary: folder.primary,
            state: self.info.stateBySession.get(session_id).and_then(|states| states.get(path)).cloned().unwrap_or_default(),
            statusLoading: self.info.statusLoadingBySession.get(session_id) == Some(&true),
            pullRequestLoading: self.info.pullRequestLoadingBySession.get(session_id).and_then(|states| states.get(path)) == Some(&true) })
    }
    fn open_url(&mut self, url: &str) { crate::prelude::open_url(url); self.opened_urls.push(url.to_string()); }
    fn track(&mut self, event: &str, payload: Value) { crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHoverCardState {
    pub props: SessionHoverCardProps,
    pub events: Vec<String>,
}

impl SessionHoverCardState {
    pub fn new(props: SessionHoverCardProps) -> Self {
        Self { props, events: Vec::new() }
    }

    pub fn sync_props(&mut self, props: SessionHoverCardProps) {
        self.props = props;
    }

    pub fn open_pull_request(
        &mut self,
        host: &mut dyn SessionHoverCardHost,
        url: &str,
        in_worktree: bool,
    ) {
        if in_worktree {
            host.track(
                "worktree_artifact_opened",
                json!({
                    "target": "pr",
                    "source": "session_row",
                    "outcome": pr_tracking_outcome(url),
                }),
            );
        } else {
            host.track("session_menu_action", json!({ "action": "openPr" }));
        }
        host.open_url(url);
    }

    fn pull_request_from_json(value: &Value) -> Option<HoverPullRequest> {
        let object = value.as_object()?;
        Some(HoverPullRequest {
            number: object.get("number").and_then(Value::as_f64).unwrap_or(0.0),
            state: object
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            url: object
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
    }

    fn worktree_display(&self, host: &dyn SessionHoverCardHost) -> Option<AppSessionWorktree> {
        let worktree = host.session_worktree(&self.props.session.id)?;
        if worktree.path.is_empty() || worktree.setup.status.as_str() == Some("local") {
            return None;
        }
        Some(worktree)
    }

    pub fn home(&self, host: &dyn SessionHoverCardHost) -> Option<String> {
        if self.props.session.hostId.is_empty() {
            host.fs_home()
        } else {
            None
        }
    }

    pub fn roots(&self, host: &dyn SessionHoverCardHost) -> Vec<String> {
        let record = host.session_record(&self.props.session.id);
        let found = host
            .session_panel_roots(record.as_ref().unwrap_or(&self.props.session));
        if !found.is_empty() {
            return found;
        }
        if !self.props.session.cwd.is_empty() {
            vec![self.props.session.cwd.clone()]
        } else {
            Vec::new()
        }
    }

    pub fn project_name(&self, host: &dyn SessionHoverCardHost) -> Option<String> {
        let record = host.session_record(&self.props.session.id);
        let workspace_id = if !self.props.session.workspaceId.is_empty() {
            self.props.session.workspaceId.as_str()
        } else {
            record
                .as_ref()
                .map(|record| record.workspaceId.as_str())
                .unwrap_or("")
        };
        if workspace_id.is_empty() {
            return None;
        }
        host.workspace_name_for_session(&self.props.session.id, workspace_id)
    }

    pub fn directories(&self, host: &dyn SessionHoverCardHost) -> Vec<HoverDirectory> {
        let record = host.session_record(&self.props.session.id);
        let worktree = self.worktree_display(host);
        let home = self.home(host);
        let project_name = self.project_name(host);
        let roots = self.roots(host);
        roots
            .into_iter()
            .enumerate()
            .map(|(index, path)| {
                let primary = index == 0;
                let state = host.directory_info(&self.props.session.id, &path);
                let git = state.as_ref().and_then(|row| match &row.state {
                    SessionFolderGitState::Ready { value } => Some(summarize_git_status(value)),
                    _ => None,
                });
                let own_worktree = if primary { worktree.as_ref() } else { None };
                let missing = own_worktree.is_some_and(|worktree| worktree.missing)
                    || state
                        .as_ref()
                        .is_some_and(|row| row.state == SessionFolderGitState::Missing);
                let listed = if primary {
                    let from_record = record
                        .as_ref()
                        .map(|record| &record.pullRequest)
                        .filter(|value| !value.is_null());
                    let from_session = (!self.props.session.pullRequest.is_null())
                        .then_some(&self.props.session.pullRequest);
                    from_record
                        .or(from_session)
                        .and_then(Self::pull_request_from_json)
                } else {
                    None
                };
                let head_label = git.as_ref().map(|git| {
                    if git.detached {
                        t(self.props.locale, "worktreeSession.detachedHead").replace(
                            "{sha}",
                            git.short_head.as_deref().unwrap_or(""),
                        )
                    } else {
                        git.branch.clone()
                    }
                });
                let branch = head_label
                    .clone()
                    .filter(|label| !label.is_empty())
                    .or_else(|| {
                        own_worktree
                            .map(|worktree| worktree.branch.clone())
                            .filter(|branch| !branch.is_empty())
                    });
                let not_pushed = !missing && git.as_ref().is_some_and(|git| git.not_pushed);
                let pull_request = if missing {
                    None
                } else if let Some(git) = git.as_ref() {
                    Self::pull_request_from_json(&git.pull_request)
                } else {
                    listed
                };
                let name = if let Some(worktree) = own_worktree {
                    project_name
                        .clone()
                        .unwrap_or_else(|| basename(&worktree.path))
                } else {
                    basename(&path)
                };
                HoverDirectory {
                    display_path: shorten_home_path(&path, home.as_deref()),
                    path,
                    name,
                    primary,
                    missing,
                    worktree: own_worktree.is_some(),
                    base: own_worktree.map(|worktree| HoverBase {
                        r#ref: worktree.base.r#ref.clone(),
                        remote: worktree.base.remote,
                    }),
                    branch,
                    not_pushed,
                    pull_request,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reports_pr_open_outcome_from_url_presence() {
        assert_eq!(pr_tracking_outcome("https://github.com/a/b/pull/1"), "ok");
        assert_eq!(pr_tracking_outcome(""), "error");
    }
}
