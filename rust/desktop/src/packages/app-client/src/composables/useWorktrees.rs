//! Port of `packages/app-client/src/composables/useWorktrees.ts` (144 lines).
//! Synchronous port of the worktree composable: refs become shared state
//! fields, async API calls invoke the injected `KimiWebApi::call` boundary
//! with positional JSON argument arrays, and errors are captured exactly like
//! the TS `messageOf(error)` branches.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use crate::packages::app_client::src::client::deps::{get_kimi_web_api, KimiWebApi};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorktrees.ts";
pub const TS_LINES: usize = 144;

pub const TS_FUNCTIONS: &[&str] = &["useWorktrees"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorktreeCreateInput", "interface"),
    ("WorktreeRemovalInput", "interface"),
    ("WorktreeRemoveInput", "interface"),
    ("UseWorktrees", "interface"),
    ("useWorktrees", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeCreateInput {
    pub name: Option<String>,
    pub base: Option<String>,
    pub branch: Option<String>,
}

impl WorktreeCreateInput {
    fn to_json(&self) -> Value {
        let mut object = Map::new();
        if let Some(name) = &self.name {
            object.insert("name".into(), Value::String(name.clone()));
        }
        if let Some(base) = &self.base {
            object.insert("base".into(), Value::String(base.clone()));
        }
        if let Some(branch) = &self.branch {
            object.insert("branch".into(), Value::String(branch.clone()));
        }
        Value::Object(object)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemovalInput {
    pub path: String,
    pub deleteBranch: Option<bool>,
    pub excludeSessionId: Option<String>,
}

impl WorktreeRemovalInput {
    fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("path".into(), Value::String(self.path.clone()));
        if let Some(delete_branch) = self.deleteBranch {
            object.insert("deleteBranch".into(), Value::Bool(delete_branch));
        }
        if let Some(exclude_session_id) = &self.excludeSessionId {
            object.insert("excludeSessionId".into(), Value::String(exclude_session_id.clone()));
        }
        Value::Object(object)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeRemoveInput {
    pub removal: WorktreeRemovalInput,
    pub discard: Value,
    pub force: Option<bool>,
}

impl WorktreeRemoveInput {
    fn to_json(&self) -> Value {
        let mut object = self.removal.to_json().as_object().cloned().unwrap_or_default();
        object.insert("discard".into(), self.discard.clone());
        if let Some(force) = self.force {
            object.insert("force".into(), Value::Bool(force));
        }
        Value::Object(object)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreesState {
    pub listing: Option<Value>,
    pub loading: bool,
    pub creating: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct UseWorktrees {
    state: Arc<Mutex<WorktreesState>>,
    api: Arc<dyn KimiWebApi>,
}

impl std::fmt::Debug for UseWorktrees {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UseWorktrees")
            .field("state", &self.state.lock().map(|s| s.clone()))
            .finish()
    }
}

fn lock_state(state: &Mutex<WorktreesState>) -> std::sync::MutexGuard<'_, WorktreesState> {
    state.lock().unwrap_or_else(|error| error.into_inner())
}

impl UseWorktrees {
    pub fn state(&self) -> WorktreesState {
        lock_state(&self.state).clone()
    }
    pub fn listing(&self) -> Option<Value> {
        lock_state(&self.state).listing.clone()
    }
    pub fn loading(&self) -> bool {
        lock_state(&self.state).loading
    }
    pub fn creating(&self) -> bool {
        lock_state(&self.state).creating
    }
    pub fn error(&self) -> Option<String> {
        lock_state(&self.state).error.clone()
    }

    pub fn refresh(&self, workspace_id: &str) {
        lock_state(&self.state).loading = true;
        lock_state(&self.state).error = None;
        let result = self.api.call("listWorkspaceWorktrees", &json!([workspace_id]));
        match result {
            Ok(listing) => lock_state(&self.state).listing = Some(listing),
            Err(error) => lock_state(&self.state).error = Some(error),
        }
        lock_state(&self.state).loading = false;
    }

    pub fn create(&self, workspace_id: &str, input: &WorktreeCreateInput) -> Option<Value> {
        lock_state(&self.state).creating = true;
        lock_state(&self.state).error = None;
        let result = self
            .api
            .call("createWorktree", &json!([workspace_id, input.to_json()]))
            .and_then(|created| {
                // await refresh(workspaceId)
                lock_state(&self.state).loading = true;
                lock_state(&self.state).error = None;
                let refresh_result = self.api.call("listWorkspaceWorktrees", &json!([workspace_id]));
                match refresh_result {
                    Ok(listing) => lock_state(&self.state).listing = Some(listing),
                    Err(error) => lock_state(&self.state).error = Some(error),
                }
                lock_state(&self.state).loading = false;
                Ok(created)
            });
        let out = match result {
            Ok(created) => Some(created),
            Err(error) => {
                lock_state(&self.state).error = Some(error);
                None
            }
        };
        lock_state(&self.state).creating = false;
        out
    }

    pub fn inspect_removal(
        &self,
        workspace_id: &str,
        input: &WorktreeRemovalInput,
    ) -> Option<Value> {
        lock_state(&self.state).error = None;
        match self
            .api
            .call("inspectWorktreeRemoval", &json!([workspace_id, input.to_json()]))
        {
            Ok(check) => Some(check),
            Err(error) => {
                lock_state(&self.state).error = Some(error);
                None
            }
        }
    }

    pub fn remove(&self, workspace_id: &str, input: &WorktreeRemoveInput) -> bool {
        lock_state(&self.state).error = None;
        match self
            .api
            .call("removeWorkspaceWorktree", &json!([workspace_id, input.to_json()]))
        {
            Err(error) => {
                lock_state(&self.state).error = Some(error);
                false
            }
            Ok(_) => {
                lock_state(&self.state).loading = true;
                lock_state(&self.state).error = None;
                match self.api.call("listWorkspaceWorktrees", &json!([workspace_id])) {
                    Ok(listing) => lock_state(&self.state).listing = Some(listing),
                    Err(error) => lock_state(&self.state).error = Some(error),
                }
                lock_state(&self.state).loading = false;
                true
            }
        }
    }

    pub fn open_session_at(&self, workspace_id: &str, path: &str) -> Result<Value, String> {
        let _ = workspace_id;
        lock_state(&self.state).error = None;
        match self.api.call("createSession", &json!([{ "cwd": path }])) {
            Ok(session) => Ok(session),
            Err(error) => {
                lock_state(&self.state).error = Some(error.clone());
                Err(error)
            }
        }
    }

    pub fn move_current_session(&self, session_id: &str, path: &str) -> Option<Value> {
        lock_state(&self.state).error = None;
        match self
            .api
            .call("moveSession", &json!([session_id, path]))
        {
            Ok(session) => Some(session),
            Err(error) => {
                lock_state(&self.state).error = Some(error);
                None
            }
        }
    }
}

impl Default for UseWorktrees {
    fn default() -> Self {
        match get_kimi_web_api() {
            Ok(api) => useWorktrees(api),
            Err(_) => useWorktrees(Arc::new(UnavailableApi)),
        }
    }
}

struct UnavailableApi;
impl KimiWebApi for UnavailableApi {
    fn call(&self, method: &str, _params: &Value) -> Result<Value, String> {
        Err(format!("getKimiWebApi is unavailable for {method}"))
    }
}

pub fn useWorktrees(api: Arc<dyn KimiWebApi>) -> UseWorktrees {
    UseWorktrees {
        state: Arc::new(Mutex::new(WorktreesState::default())),
        api,
    }
}

pub fn use_worktrees_default() -> Result<UseWorktrees, String> {
    Ok(useWorktrees(get_kimi_web_api()?))
}

fn message_of(error: &str) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeApi {
        calls: Mutex<Vec<(String, Value)>>,
        fail: Option<(&'static str, &'static str)>,
        listing: Value,
        created: Value,
        check: Value,
        removed: Value,
        session: Value,
    }

    impl FakeApi {
        fn new() -> Self {
            Self {
                calls: Mutex::new(vec![]),
                fail: None,
                listing: json!({"worktrees": []}),
                created: json!({"path": "/w/new"}),
                check: json!({"canRemove": true}),
                removed: json!({"deleted": true}),
                session: json!({"id": "s1", "cwd": "/w/new"}),
            }
        }
    }

    impl KimiWebApi for FakeApi {
        fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
            self.calls.lock().unwrap().push((method.to_string(), params.clone()));
            if let Some((failed_method, message)) = self.fail {
                if failed_method == method {
                    return Err(message.to_string());
                }
            }
            Ok(match method {
                "listWorkspaceWorktrees" => self.listing.clone(),
                "createWorktree" => self.created.clone(),
                "inspectWorktreeRemoval" => self.check.clone(),
                "removeWorkspaceWorktree" => self.removed.clone(),
                "createSession" | "moveSession" => self.session.clone(),
                _ => Value::Null,
            })
        }
    }

    #[core::prelude::v1::test]
    fn refresh_create_remove_and_error_paths() {
        let api = Arc::new(FakeApi::new());
        let wt = useWorktrees(api.clone());
        wt.refresh("w1");
        assert_eq!(wt.listing(), Some(json!({"worktrees": []})));
        assert!(!wt.loading());
        assert_eq!(wt.error(), None);
        let created = wt.create(
            "w1",
            &WorktreeCreateInput {
                name: Some("feat".into()),
                base: Some("main".into()),
                branch: None,
            },
        );
        assert_eq!(created, Some(json!({"path": "/w/new"})));
        assert!(!wt.creating());
        let calls = api.calls.lock().unwrap().clone();
        assert_eq!(calls[1].0, "createWorktree");
        assert_eq!(calls[1].1, json!(["w1", {"name": "feat", "base": "main"}]));
        assert_eq!(calls[2].0, "listWorkspaceWorktrees");

        let removed = wt.remove(
            "w1",
            &WorktreeRemoveInput {
                removal: WorktreeRemovalInput {
                    path: "/w/new".into(),
                    deleteBranch: Some(true),
                    excludeSessionId: None,
                },
                discard: json!({"uncommittedFiles": 2, "uniqueCommits": 1}),
                force: Some(true),
            },
        );
        assert!(removed);
        let calls = api.calls.lock().unwrap().clone();
        assert_eq!(calls[3].0, "removeWorkspaceWorktree");
        assert_eq!(
            calls[3].1,
            json!(["w1", {"path": "/w/new", "deleteBranch": true, "discard": {"uncommittedFiles": 2, "uniqueCommits": 1}, "force": true}])
        );

        let failing = Arc::new(FakeApi {
            fail: Some(("listWorkspaceWorktrees", "boom")),
            ..FakeApi::new()
        });
        let wt = useWorktrees(failing.clone());
        wt.refresh("w1");
        assert_eq!(wt.error().as_deref(), Some("boom"));
        assert_eq!(wt.listing(), None);
        assert!(!wt.loading());
        let failing_create = Arc::new(FakeApi {
            fail: Some(("createWorktree", "nope")),
            ..FakeApi::new()
        });
        let wt = useWorktrees(failing_create);
        assert_eq!(wt.create("w1", &WorktreeCreateInput::default()), None);
        assert_eq!(wt.error().as_deref(), Some("nope"));
        assert!(!wt.creating());
    }

    #[core::prelude::v1::test]
    fn inspect_open_and_move_session() {
        let api = Arc::new(FakeApi::new());
        let wt = useWorktrees(api.clone());
        let check = wt.inspect_removal(
            "w1",
            &WorktreeRemovalInput { path: "/w/a".into(), ..Default::default() },
        );
        assert_eq!(check, Some(json!({"canRemove": true})));
        let session = wt.open_session_at("w1", "/w/new").unwrap();
        assert_eq!(session["id"], "s1");
        let moved = wt.move_current_session("s1", "/w/new");
        assert_eq!(moved, Some(json!({"id": "s1", "cwd": "/w/new"})));
        let calls = api.calls.lock().unwrap().clone();
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["inspectWorktreeRemoval", "createSession", "moveSession"]);
        assert_eq!(calls[1].1, json!([{"cwd": "/w/new"}]));

        let failing = Arc::new(FakeApi {
            fail: Some(("moveSession", "gone")),
            ..FakeApi::new()
        });
        let wt = useWorktrees(failing);
        assert_eq!(wt.move_current_session("s1", "/x"), None);
        assert_eq!(wt.error().as_deref(), Some("gone"));
        let failing_open = Arc::new(FakeApi {
            fail: Some(("createSession", "no-session")),
            ..FakeApi::new()
        });
        let wt = useWorktrees(failing_open);
        let err = wt.open_session_at("w1", "/x").unwrap_err();
        assert_eq!(err, "no-session");
        assert_eq!(wt.error().as_deref(), Some("no-session"));
    }
}
