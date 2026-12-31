//! Port of `packages/app-client/src/composables/useWorkspaceLoader.ts`.

use crate::packages::app_core::src::api::types::AppWorkspace;
use crate::packages::app_core::src::lib::path_basename::path_basename;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceLoader.ts";
pub const TS_LINES: usize = 79;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FsHomeResult {
    pub home: String,
    pub recentRoots: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceLoadStep {
    List,
    Home,
}

pub trait WorkspaceLoadTrace {
    fn list(&mut self, request: &mut dyn FnMut() -> Result<Vec<AppWorkspace>, String>) -> Result<Vec<AppWorkspace>, String>;
    fn home(&mut self, request: &mut dyn FnMut() -> Result<FsHomeResult, String>) -> Result<FsHomeResult, String>;
}

pub trait WorkspaceLoaderHost {
    fn claim_unseen_workspace_ids(&mut self, candidates: &[String]) -> Vec<String>;
    fn removal_checkpoint(&self) -> u64;
    fn merge_listed_workspaces(&mut self, list: Vec<AppWorkspace>, requested_at: u64);
    fn release_unseen_workspace_ids(&mut self, ids: Vec<String>);
    fn name_overrides_by_id(&self) -> std::collections::HashMap<String, String>;
    fn forget_workspace_name_override(&mut self, workspace_id: &str);
    fn apply_workspace_rename(&mut self, workspace_id: &str, name: &str);
    fn clear_workspaces(&mut self);
    fn apply_workspace_list(&mut self, list: Vec<AppWorkspace>, requested_at: u64);
    fn set_fs_home(&mut self, home: Option<String>, recent_roots: Vec<String>);
    fn session_workspace_ids(&self) -> Vec<String>;
    fn list_workspaces(&mut self) -> Result<Vec<AppWorkspace>, String>;
    fn update_workspace(&mut self, workspace_id: &str, name: &str) -> Result<(), String>;
    fn get_fs_home(&mut self) -> Result<FsHomeResult, String>;
    fn log_warn(&mut self, message: &str, error: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspaceLoaderHost {
    pub overrides: std::collections::HashMap<String, String>,
    pub fs_home: Option<String>,
    pub recent_roots: Vec<String>,
}

impl WorkspaceLoaderHost for DesktopWorkspaceLoaderHost {
    fn claim_unseen_workspace_ids(&mut self, candidates: &[String]) -> Vec<String> { super::super::stores::workspaces::workspacesStore().claimUnseenWorkspaceIdsFromIds(candidates) }
    fn removal_checkpoint(&self) -> u64 { super::super::stores::workspaces::workspacesStore().removalCheckpoint() }
    fn merge_listed_workspaces(&mut self, list: Vec<AppWorkspace>, requested_at: u64) { super::super::stores::workspaces::workspacesStore().mergeListedWorkspaces(list, requested_at); }
    fn release_unseen_workspace_ids(&mut self, ids: Vec<String>) { super::super::stores::workspaces::workspacesStore().releaseUnseenWorkspaceIds(&ids); }
    fn name_overrides_by_id(&self) -> std::collections::HashMap<String, String> { super::super::stores::workspaces::workspacesStore().nameOverridesById().into_iter().collect() }
    fn forget_workspace_name_override(&mut self, workspace_id: &str) { self.overrides.remove(workspace_id); super::super::stores::workspaces::workspacesStore().forgetWorkspaceNameOverride(workspace_id); }
    fn apply_workspace_rename(&mut self, workspace_id: &str, name: &str) {
        self.overrides.insert(workspace_id.to_string(), name.to_string());
        super::super::stores::workspaces::workspacesStore().applyWorkspaceRename(workspace_id, name);
    }
    fn clear_workspaces(&mut self) { super::super::stores::workspaces::workspacesStore().clearWorkspaces(); }
    fn apply_workspace_list(&mut self, list: Vec<AppWorkspace>, requested_at: u64) { super::super::stores::workspaces::workspacesStore().applyWorkspaceList(list, requested_at); }
    fn set_fs_home(&mut self, home: Option<String>, recent_roots: Vec<String>) {
        self.fs_home = home.clone();
        self.recent_roots = recent_roots.clone();
        super::super::stores::workspaces::workspacesStore().setFsHome(home, recent_roots);
    }
    fn session_workspace_ids(&self) -> Vec<String> {
        super::super::stores::sessions::sessions_store_snapshot().sessions.into_iter().filter_map(|session| (!session.workspaceId.is_empty()).then_some(session.workspaceId)).collect()
    }
    fn list_workspaces(&mut self) -> Result<Vec<AppWorkspace>, String> {
        let data = super::super::client::deps::get_kimi_web_api()?.call("listWorkspaces", &serde_json::json!([]))?;
        let list = data.as_array().ok_or("listWorkspaces: expected array")?;
        if list.iter().any(|value| value.get("id").and_then(serde_json::Value::as_str).is_none()) { return Err("listWorkspaces: workspace requires id".into()); }
        Ok(list.iter().map(super::super::stores::workspaces::merged_workspace_from_value).collect())
    }
    fn update_workspace(&mut self, workspace_id: &str, name: &str) -> Result<(), String> {
        super::super::client::deps::get_kimi_web_api()?.call("updateWorkspace", &serde_json::json!([workspace_id, { "name": name }])).map(|_| ())
    }
    fn get_fs_home(&mut self) -> Result<FsHomeResult, String> {
        let data = super::super::client::deps::get_kimi_web_api()?.call("getFsHome", &serde_json::json!([]))?;
        Ok(FsHomeResult { home: data.get("home").and_then(serde_json::Value::as_str).ok_or("getFsHome: missing home")?.into(),
            recentRoots: data.get("recentRoots").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(serde_json::Value::as_str).map(str::to_string).collect() })
    }
    fn log_warn(&mut self, message: &str, error: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(&format!("{message}: {error}"));
    }
}

pub struct WorkspaceLoader;

impl WorkspaceLoader {
    pub fn new() -> Self {
        Self
    }

    pub fn list_unseen_workspaces<H: WorkspaceLoaderHost>(
        &mut self,
        host: &mut H,
        candidates: &[String],
    ) {
        let unseen = host.claim_unseen_workspace_ids(candidates);
        if unseen.is_empty() {
            return;
        }
        let requested_at = host.removal_checkpoint();
        match host.list_workspaces() {
            Ok(list) => host.merge_listed_workspaces(list, requested_at),
            Err(error) => {
                host.release_unseen_workspace_ids(unseen);
                host.log_warn("[kimi-code] listing the projects of unseen sessions failed", &error);
            }
        }
    }

    pub fn move_workspace_name_overrides_to_server<H: WorkspaceLoaderHost>(
        &mut self,
        host: &mut H,
        list: &[AppWorkspace],
    ) {
        let overrides = host.name_overrides_by_id();
        let mut updates: Vec<(String, String, String)> = Vec::new();
        for workspace in list {
            let Some(name) = overrides.get(&workspace.id).cloned() else { continue; };
            let named_on_server = workspace.name != path_basename(&workspace.root);
            if !named_on_server && workspace.name != name {
                match host.update_workspace(&workspace.id, &name) {
                    Ok(()) => {}
                    Err(_) => continue,
                }
            }
            let final_name = if named_on_server {
                workspace.name.clone()
            } else {
                name
            };
            updates.push((workspace.id.clone(), final_name.clone(), final_name));
        }
        for (workspace_id, final_name, _) in updates {
            host.forget_workspace_name_override(&workspace_id);
            host.apply_workspace_rename(&workspace_id, &final_name);
        }
    }

    pub fn load_workspaces<H: WorkspaceLoaderHost>(
        &mut self,
        host: &mut H,
        mut trace: Option<&mut dyn WorkspaceLoadTrace>,
    ) {
        let requested_at = host.removal_checkpoint();
        let list_result: Result<Vec<AppWorkspace>, String> = {
            let mut request = || host.list_workspaces();
            match trace.as_deref_mut() {
                Some(trace) => trace.list(&mut request),
                None => request(),
            }
        };
        let list = match list_result {
            Ok(list) => Some(list),
            Err(error) => {
                host.log_warn("[kimi-code] listing projects failed", &error);
                None
            }
        };
        let home_result: Result<FsHomeResult, String> = {
            let mut request = || host.get_fs_home();
            match trace.as_deref_mut() {
                Some(trace) => trace.home(&mut request),
                None => request(),
            }
        };
        let home = home_result.unwrap_or_else(|_| FsHomeResult {
            home: String::new(),
            recentRoots: vec![],
        });
        match list {
            None => host.clear_workspaces(),
            Some(list) => {
                host.apply_workspace_list(list.clone(), requested_at);
                self.move_workspace_name_overrides_to_server(host, &list);
                let candidates = host.session_workspace_ids();
                self.list_unseen_workspaces(host, &candidates);
            }
        }
        let home_value = if home.home.is_empty() { None } else { Some(home.home) };
        host.set_fs_home(home_value, home.recentRoots);
    }

    pub fn observe_unseen_workspaces<H: WorkspaceLoaderHost>(
        &mut self,
        host: &mut H,
        previous_session_ids: &[String],
        next: &[(String, String)],
    ) {
        let known: std::collections::HashSet<&str> =
            previous_session_ids.iter().map(String::as_str).collect();
        let unseen: Vec<String> = next
            .iter()
            .filter(|(session_id, _)| !known.contains(session_id.as_str()))
            .map(|(_, workspace_id)| workspace_id.clone())
            .collect();
        if unseen.is_empty() {
            return;
        }
        self.list_unseen_workspaces(host, &unseen);
    }
}

impl Default for WorkspaceLoader {
    fn default() -> Self {
        Self::new()
    }
}

pub fn use_workspace_loader() -> WorkspaceLoader {
    WorkspaceLoader::new()
}

pub fn useWorkspaceLoader() -> WorkspaceLoader {
    WorkspaceLoader::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Host {
        ready: HashMap<String, String>,
        unseen_claimed: Vec<Vec<String>>,
        unseen_released: Vec<Vec<String>>,
        merged: Vec<(Vec<AppWorkspace>, u64)>,
        listed: Result<Vec<AppWorkspace>, String>,
        home: Result<FsHomeResult, String>,
        updates: Vec<(String, String)>,
        update_err: bool,
        overrides: HashMap<String, String>,
        forgotten: Vec<String>,
        renamed: Vec<(String, String)>,
        cleared: usize,
        applied: Vec<(Vec<AppWorkspace>, u64)>,
        fs_home: Option<(Option<String>, Vec<String>)>,
        warnings: Vec<String>,
        session_ws: Vec<String>,
        checkpoint: u64,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                ready: HashMap::new(),
                unseen_claimed: vec![],
                unseen_released: vec![],
                merged: vec![],
                listed: Ok(vec![]),
                home: Ok(FsHomeResult::default()),
                updates: vec![],
                update_err: false,
                overrides: HashMap::new(),
                forgotten: vec![],
                renamed: vec![],
                cleared: 0,
                applied: vec![],
                fs_home: None,
                warnings: vec![],
                session_ws: vec![],
                checkpoint: 0,
            }
        }
    }

    impl WorkspaceLoaderHost for Host {
        fn claim_unseen_workspace_ids(&mut self, candidates: &[String]) -> Vec<String> {
            let mut out = Vec::new();
            for id in candidates {
                if !self.ready.contains_key(id) && !out.contains(id) {
                    out.push(id.clone());
                    self.ready.insert(id.clone(), "claimed".into());
                }
            }
            self.unseen_claimed.push(out.clone());
            out
        }
        fn removal_checkpoint(&self) -> u64 { self.checkpoint }
        fn merge_listed_workspaces(&mut self, list: Vec<AppWorkspace>, requested_at: u64) {
            self.merged.push((list.clone(), requested_at));
            for ws in list { self.ready.insert(ws.id, ws.name); }
        }
        fn release_unseen_workspace_ids(&mut self, ids: Vec<String>) {
            for id in &ids { self.ready.remove(id); }
            self.unseen_released.push(ids);
        }
        fn name_overrides_by_id(&self) -> HashMap<String, String> { self.overrides.clone() }
        fn forget_workspace_name_override(&mut self, id: &str) {
            self.overrides.remove(id);
            self.forgotten.push(id.to_string());
        }
        fn apply_workspace_rename(&mut self, id: &str, name: &str) {
            self.renamed.push((id.to_string(), name.to_string()));
        }
        fn clear_workspaces(&mut self) { self.cleared += 1; }
        fn apply_workspace_list(&mut self, list: Vec<AppWorkspace>, requested_at: u64) {
            self.applied.push((list, requested_at));
        }
        fn set_fs_home(&mut self, home: Option<String>, recent: Vec<String>) {
            self.fs_home = Some((home, recent));
        }
        fn session_workspace_ids(&self) -> Vec<String> { self.session_ws.clone() }
        fn list_workspaces(&mut self) -> Result<Vec<AppWorkspace>, String> { self.listed.clone() }
        fn update_workspace(&mut self, id: &str, name: &str) -> Result<(), String> {
            self.updates.push((id.to_string(), name.to_string()));
            if self.update_err { Err("nope".into()) } else { Ok(()) }
        }
        fn get_fs_home(&mut self) -> Result<FsHomeResult, String> { self.home.clone() }
        fn log_warn(&mut self, message: &str, error: &str) {
            self.warnings.push(format!("{message}|{error}"));
        }
    }

    fn ws(id: &str, root: &str, name: &str) -> AppWorkspace {
        AppWorkspace { id: id.into(), root: root.into(), name: name.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn unseen_claims_merge_and_release_on_failure() {
        let mut host = Host::default();
        host.ready.insert("w1".into(), "a".into());
        host.listed = Ok(vec![ws("w1", "/repo/a", "a")]);
        let mut loader = WorkspaceLoader::new();
        loader.list_unseen_workspaces(&mut host, &["w1".into(), "w2".into(), "w2".into()]);
        assert_eq!(host.merged[0].0[0].id, "w1");
        assert_eq!(host.unseen_claimed[0], vec!["w2"]);
        // Once claimed, repeating is a no-op.
        let calls = host.unseen_claimed.len();
        loader.list_unseen_workspaces(&mut host, &["w2".into()]);
        assert_eq!(host.unseen_claimed.len(), calls + 1);

        let mut host = Host::default();
        host.listed = Err("boom".into());
        loader.list_unseen_workspaces(&mut host, &["w3".into()]);
        assert_eq!(host.unseen_released, vec![vec!["w3".to_string()]]);
        assert!(host.warnings[0].starts_with("[kimi-code] listing the projects of unseen sessions failed|boom"));
    }

    #[core::prelude::v1::test]
    fn name_overrides_move_to_server_or_apply_locally() {
        let mut host = Host::default();
        host.overrides.insert("w1".into(), "Mine".into());
        host.overrides.insert("w2".into(), "Server".into());
        host.overrides.insert("w3".into(), "LocalOnly".into());
        let list = vec![
            ws("w1", "/repo/a", "a"),          // namedOnServer=false, different -> update
            ws("w2", "/repo/b", "Server"),      // namedOnServer=true
            ws("w4", "/repo/d", "d"),           // no override
        ];
        let mut loader = WorkspaceLoader::new();
        loader.move_workspace_name_overrides_to_server(&mut host, &list);
        assert_eq!(host.updates, vec![("w1".to_string(), "Mine".to_string())]);
        assert_eq!(host.forgotten, vec!["w1".to_string(), "w2".to_string()]);
        assert_eq!(host.renamed, vec![("w1".to_string(), "Mine".to_string()), ("w2".to_string(), "Server".to_string())]);
        assert_eq!(host.overrides.get("w3").map(String::as_str), Some("LocalOnly"));
        // Update failure leaves the local override in place.
        let mut host = Host::default();
        host.overrides.insert("w1".into(), "Mine".into());
        host.update_err = true;
        loader.move_workspace_name_overrides_to_server(&mut host, &[ws("w1", "/repo/a", "a")]);
        assert!(host.forgotten.is_empty());
        assert!(host.renamed.is_empty());
    }

    struct Trace {
        steps: Vec<WorkspaceLoadStep>,
    }
    impl WorkspaceLoadTrace for Trace {
        fn list(&mut self, request: &mut dyn FnMut() -> Result<Vec<AppWorkspace>, String>) -> Result<Vec<AppWorkspace>, String> {
            self.steps.push(WorkspaceLoadStep::List);
            request()
        }
        fn home(&mut self, request: &mut dyn FnMut() -> Result<FsHomeResult, String>) -> Result<FsHomeResult, String> {
            self.steps.push(WorkspaceLoadStep::Home);
            request()
        }
    }

    #[core::prelude::v1::test]
    fn load_applies_list_home_and_fallback_paths() {
        let mut host = Host::default();
        host.checkpoint = 7;
        host.listed = Ok(vec![ws("w1", "/repo/a", "a")]);
        host.home = Ok(FsHomeResult { home: "/home/me".into(), recentRoots: vec!["/repo".into()] });
        host.overrides.insert("w1".into(), "Custom".into());
        host.session_ws = vec!["w1".into(), "w9".into()];
        let mut trace = Trace { steps: vec![] };
        let mut loader = WorkspaceLoader::new();
        loader.load_workspaces(&mut host, Some(&mut trace));
        assert_eq!(trace.steps, vec![WorkspaceLoadStep::List, WorkspaceLoadStep::Home]);
        assert_eq!(host.applied[0].1, 7);
        assert_eq!(host.renamed, vec![("w1".to_string(), "Custom".to_string())]);
        assert_eq!(host.fs_home, Some((Some("/home/me".into()), vec!["/repo".into()])));
        // w9 unseen triggers listing and merge.
        assert_eq!(host.merged.len(), 1);

        // list failure clears workspaces; home failure falls back to empty.
        let mut host = Host::default();
        host.listed = Err("down".into());
        host.home = Err("no home".into());
        loader.load_workspaces(&mut host, None);
        assert_eq!(host.cleared, 1);
        assert_eq!(host.fs_home, Some((None, vec![])));
        assert_eq!(host.warnings[0], "[kimi-code] listing projects failed|down");

        // empty home string becomes None.
        let mut host = Host::default();
        host.listed = Ok(vec![]);
        host.home = Ok(FsHomeResult { home: String::new(), recentRoots: vec!["/x".into()] });
        loader.load_workspaces(&mut host, None);
        assert_eq!(host.fs_home, Some((None, vec!["/x".into()])));
    }

    #[core::prelude::v1::test]
    fn observe_unseen_only_lists_new_session_workspaces() {
        let mut host = Host::default();
        host.listed = Ok(vec![]);
        let mut loader = WorkspaceLoader::new();
        loader.observe_unseen_workspaces(
            &mut host,
            &["s1".into()],
            &[("s1".into(), "w1".into()), ("s2".into(), "w2".into())],
        );
        assert_eq!(host.unseen_claimed, vec![vec!["w2".to_string()]]);
        // No new sessions -> no listing request.
        loader.observe_unseen_workspaces(&mut host, &["s1".into()], &[("s1".into(), "w1".into())]);
        assert_eq!(host.unseen_claimed.len(), 1);
    }
}
