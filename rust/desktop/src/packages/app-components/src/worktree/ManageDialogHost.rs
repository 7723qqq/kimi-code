//! Desktop methods ported from worktree/ManageDialogHost.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn wt_branches_info(&self) -> Option<&Value> {
        if self.wt_branches_root.is_empty() {
            return None;
        }
        self.wt_branches.as_ref()
    }

    pub fn wt_availability(&self) -> &'static str {
        let Some(info) = self.wt_branches_info() else {
            return "loading";
        };
        if info.get("error").is_some() {
            return "failed";
        }
        if info.get("is_repo").and_then(Value::as_bool) != Some(true) {
            return "notGitRepo";
        }
        if self.wt_resolve_branch(info).is_none() {
            return "failed";
        }
        "available"
    }

    pub fn wt_resolve_branch(&self, info: &Value) -> Option<String> {
        let branches: Vec<String> = info
            .get("branches")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| b.get("name").and_then(Value::as_str).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(pick) = &self.wt_branch_pick {
            if branches.contains(pick) {
                return Some(pick.clone());
            }
        }
        let head = info.get("head_branch").and_then(Value::as_str).unwrap_or("");
        if !head.is_empty() && branches.iter().any(|b| b == head) {
            return Some(head.to_string());
        }
        branches.into_iter().next()
    }

    pub fn wt_can_include(&self, branch: &str) -> bool {
        let Some(info) = self.wt_branches_info() else {
            return false;
        };
        info.get("dirty").and_then(Value::as_bool).unwrap_or(false)
            && info.get("head_branch").and_then(Value::as_str) == Some(branch)
    }

    pub fn wt_selected_remote_ref(&self, branch: &str) -> Option<String> {
        let info = self.wt_branches_info()?;
        info.get("branches")?
            .as_array()?
            .iter()
            .find(|b| b.get("name").and_then(Value::as_str) == Some(branch))
            .and_then(|b| b.get("remote_ref"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
    }

    pub fn wt_effective_worktree(&self) -> bool {
        self.wt_env_worktree && self.wt_availability() == "available"
    }

    pub fn new_session_worktree_request(&self) -> Option<(String, bool, bool)> {
        self.new_session_worktree_request_for(&workspace_root())
    }

    pub fn new_session_worktree_request_for(&self, root: &str) -> Option<(String, bool, bool)> {
        if !self.wt_effective_worktree() || self.wt_branches_root != root {
            return None;
        }
        let info = self.wt_branches_info()?;
        let branch = self.wt_resolve_branch(info)?;
        let include_local = self.wt_include_local && self.wt_can_include(&branch);
        let use_remote = self.wt_use_remote
            && self.wt_selected_remote_ref(&branch).is_some();
        Some((branch, include_local, use_remote))
    }

    pub fn wt_persist_prefs(&self, root: &str) {
        let Some(branch) = self.wt_branch_pick.clone() else {
            return;
        };
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        let source = if self.wt_include_local {
            json!({ "branch": branch, "includeLocalChanges": true })
        } else {
            json!({ "branch": branch })
        };
        if let Some(map) = prefs.get_mut("worktreeSourceByRoot").and_then(Value::as_object_mut) {
            map.insert(root.to_string(), source);
        } else {
            prefs.as_object_mut().unwrap().insert(
                "worktreeSourceByRoot".to_string(),
                json!({ root: source }),
            );
        }
        if let Some(map) = prefs.get_mut("worktreeUseRemoteByRoot").and_then(Value::as_object_mut) {
            map.insert(root.to_string(), json!(self.wt_use_remote));
        } else {
            prefs.as_object_mut().unwrap().insert(
                "worktreeUseRemoteByRoot".to_string(),
                json!({ root: self.wt_use_remote }),
            );
        }
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn selected_worktree_value(&self) -> Option<Value> {
        let sid = self.selected.as_ref()?;
        self.sessions
            .iter()
            .find(|s| &s.id == sid)
            .and_then(|s| s.worktree.clone())
    }

    pub fn wt_run_card_action(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "viewOutput" {
            self.wt_card_output_open = !self.wt_card_output_open;
            cx.notify();
            return;
        }
        if id == "manage" {
            self.panel_open = true;
            self.panel_page = PanelPage::Settings;
            self.settings_section = "workspaces".to_string();
            self.settings_error = None;
            cx.notify();
            return;
        }
        if self.wt_card_busy.is_some() {
            return;
        }
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let (segment, body): (&str, Value) = match id {
            "retry" => ("retry", json!({})),
            "createFromLocal" => ("retry", json!({ "use_remote": false })),
            "createFromRemote" => (
                "retry",
                json!({ "use_remote": true, "include_local_changes": false }),
            ),
            "useLocal" => ("use_local", json!({})),
            "recreate" => ("recreate", json!({})),
            "stop" => ("cancel", json!({})),
            _ => return,
        };
        self.wt_card_busy = Some(id.to_string());
        if self.cmd_tx.send(UiCmd::SessionWorktreeAction(sid, segment.to_string(), body)).is_err() {
            self.wt_card_busy = None;
            self.context_error = Some(t(self.locale(), "warnings.wsTitle").to_string());
        }
        cx.notify();
    }

    pub fn wt_progress_block_el(
        &mut self,
        th: Theme,
        wt: &Value,
        session_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use super::CreateProgressBlock::{NativeCreateProgressBlock, worktree_presentation};
        if wt.get("setup").is_none() { return div().into_any_element(); }
        div().w_full().max_w(px(READ_COL_W)).child(NativeCreateProgressBlock::new(
            SharedString::from(format!("worktree-progress:{session_id}")),
            worktree_presentation(wt), Some(session_id.to_string()), self.locale(),
        )).into_any_element()
    }

    pub fn wt_card_el(&mut self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.pending.is_some() {
            return None;
        }
        use super::CreateProgressBlock::worktree_presentation;
        use super::CreateDecisionCard::NativeCreateDecisionCard;
        use super::createCardActions::CreateCardActionId;
        use super::create_presentation::{create_decision_card_view, create_invalid_card_view};
        let worktree = worktree_presentation(&self.selected_worktree_value()?);
        let view = create_invalid_card_view(Some(&worktree), self.locale())
            .or_else(|| create_decision_card_view(Some(&worktree), self.locale()))?;
        let session = self.selected.clone()?;
        let desktop = cx.entity().downgrade();
        let expected_session = session.clone();
        Some(NativeCreateDecisionCard::new(SharedString::from(format!("worktree-card:{session}")), view,
            self.wt_card_busy.as_deref().and_then(CreateCardActionId::parse), self.locale(),
            move |action, _, cx| { let _ = desktop.update(cx, |desktop, cx| {
                if desktop.selected.as_ref() == Some(&expected_session) { desktop.wt_run_card_action(action.as_str(), cx); }
            }); },
        ).into_any_element())
    }
}

fn on_prompt_cancel(source: &str) -> &'static str {
    if source == "button" { "create" } else { "dismiss" }
}
