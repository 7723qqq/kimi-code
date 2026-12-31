//! Port of `packages/app-components/src/worktree/createCardActions.ts` (67 lines).
//!
//! The TS composable returns `{ card, busyAction, run }`: `card` is the invalid
//! card view falling back to the decision card view for the active session's
//! worktree, `busyAction` gates concurrent runs, and `run` dispatches one action
//! to the Kimi web client (or opens the worktree settings for `manage`).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSessionWorktree;
use crate::packages::app_components::src::worktree::create_presentation::{
    create_decision_card_view, create_invalid_card_view, CreateCardView,
};
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/createCardActions.ts";
pub const TS_LINES: usize = 67;

pub const TS_FUNCTIONS: &[&str] = &["useCreateCardActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CreateCardActions", "interface"),
    ("useCreateCardActions", "function"),
];

/// `CreateCardActionId` members, in declaration order.
pub const CREATE_CARD_ACTION_ID_VALUES: &[&str] = &[
    "retry",
    "createFromLocal",
    "createFromRemote",
    "useLocal",
    "manage",
    "recreate",
    "viewOutput",
    "stop",
];

/// `CreateCardActionId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateCardActionId {
    Retry,
    CreateFromLocal,
    CreateFromRemote,
    UseLocal,
    Manage,
    Recreate,
    ViewOutput,
    Stop,
}

impl CreateCardActionId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Retry => "retry",
            Self::CreateFromLocal => "createFromLocal",
            Self::CreateFromRemote => "createFromRemote",
            Self::UseLocal => "useLocal",
            Self::Manage => "manage",
            Self::Recreate => "recreate",
            Self::ViewOutput => "viewOutput",
            Self::Stop => "stop",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let id = match value {
            "retry" => Self::Retry,
            "createFromLocal" => Self::CreateFromLocal,
            "createFromRemote" => Self::CreateFromRemote,
            "useLocal" => Self::UseLocal,
            "manage" => Self::Manage,
            "recreate" => Self::Recreate,
            "viewOutput" => Self::ViewOutput,
            "stop" => Self::Stop,
            _ => return None,
        };
        Some(id)
    }
}

/// One `dispatch` outcome: a worktree request, or the already resolved
/// boolean the TS returns through `Promise.resolve(false)`.
#[derive(Clone, Debug, PartialEq)]
pub enum CardDispatch {
    WorktreeAction { segment: &'static str, body: Value },
    Resolved(bool),
}

/// `dispatch` without the client: the action id maps to the request the
/// desktop transport sends. `retry` sends no input, `createFromLocal` /
/// `createFromRemote` override the retry body, `useLocal` / `recreate` / `stop`
/// are their own segments, and `manage` / `viewOutput` / unknown ids resolve to
/// `false` without a request.
pub fn dispatch(id: &str) -> CardDispatch {
    dispatch_action(id)
}

pub fn use_create_card_actions<'a>(host: &'a mut dyn CreateCardHost) -> CreateCardActions<'a> {
    CreateCardActions::new(host)
}

pub fn dispatch_action(id: &str) -> CardDispatch {
    match CreateCardActionId::parse(id) {
        Some(CreateCardActionId::Retry) => CardDispatch::WorktreeAction {
            segment: "retry",
            body: json!({}),
        },
        Some(CreateCardActionId::CreateFromLocal) => CardDispatch::WorktreeAction {
            segment: "retry",
            body: json!({ "use_remote": false }),
        },
        Some(CreateCardActionId::CreateFromRemote) => CardDispatch::WorktreeAction {
            segment: "retry",
            body: json!({ "use_remote": true, "include_local_changes": false }),
        },
        Some(CreateCardActionId::UseLocal) => CardDispatch::WorktreeAction {
            segment: "use_local",
            body: json!({}),
        },
        Some(CreateCardActionId::Recreate) => CardDispatch::WorktreeAction {
            segment: "recreate",
            body: json!({}),
        },
        Some(CreateCardActionId::Stop) => CardDispatch::WorktreeAction {
            segment: "cancel",
            body: json!({}),
        },
        Some(CreateCardActionId::Manage) | Some(CreateCardActionId::ViewOutput) | None => {
            CardDispatch::Resolved(false)
        }
    }
}

/// The `useKimiWebClient()` surface `useCreateCardActions` touches.
pub trait CreateCardHost {
    /// `client.activeSessionId`.
    fn active_session_id(&self) -> Option<String>;
    /// `client.activeSessionWorktree` (the active session's `worktree`).
    fn active_session_worktree(&self) -> Option<AppSessionWorktree>;
    /// `runSessionWorktreeAction`: performs the request and reports success.
    fn run_session_worktree_action(&mut self, session_id: &str, segment: &str, body: &Value) -> bool;
    /// `openWorktreeSettings`.
    fn open_worktree_settings(&mut self);
}

pub struct DesktopCreateCardHost<'a> {
    pub active_session: &'a mut Option<crate::packages::app_core::src::api::types::AppSession>,
    pub open_settings: &'a mut dyn FnMut(),
}

impl CreateCardHost for DesktopCreateCardHost<'_> {
    fn active_session_id(&self) -> Option<String> { self.active_session.as_ref().map(|session| session.id.clone()) }
    fn active_session_worktree(&self) -> Option<AppSessionWorktree> { self.active_session.as_ref().map(|session| session.worktree.clone()) }
    fn run_session_worktree_action(&mut self, session_id: &str, segment: &str, body: &Value) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let action = match segment { "use_local" => "useLocal", "retry" | "cancel" | "recreate" => segment, _ => { host::warn("invalid worktree card action"); return false; } };
        let mut input = serde_json::Map::new();
        for (wire, app) in [("include_local_changes", "includeLocalChanges"), ("use_remote", "useRemote")] {
            if let Some(value) = body.get(wire).or_else(|| body.get(app)) { input.insert(app.into(), value.clone()); }
        }
        match host::call("sessionWorktreeAction", json!([session_id, action, input]))
            .and_then(crate::packages::app_client::src::client::usePromptPipeline::app_session_from_value) {
            Ok(session) => { if self.active_session_id().as_deref() == Some(session_id) { *self.active_session = Some(session); } true }
            Err(error) => { host::warn(&error); false }
        }
    }
    fn open_worktree_settings(&mut self) { (self.open_settings)(); }
}

/// `useCreateCardActions()`: the card view, the busy action and `run`.
pub struct CreateCardActions<'a> {
    host: &'a mut dyn CreateCardHost,
    /// `busyAction`: the action in flight, `null` when idle.
    pub busy_action: Option<CreateCardActionId>,
}

impl<'a> CreateCardActions<'a> {
    pub fn new(host: &'a mut dyn CreateCardHost) -> Self {
        Self {
            host,
            busy_action: None,
        }
    }

    /// `card`: the invalid card view first, then the decision card view.
    pub fn card(&self, locale: Locale) -> Option<CreateCardView> {
        let worktree = self.host.active_session_worktree()?;
        create_invalid_card_view(Some(&worktree), locale)
            .or_else(|| create_decision_card_view(Some(&worktree), locale))
    }

    /// `run`: `manage` always opens the worktree settings; every other action
    /// needs an active session and an idle `busy_action`, and clears the busy
    /// action once the dispatch settles (the TS `finally`).
    pub fn run(&mut self, id: CreateCardActionId) {
        if id == CreateCardActionId::Manage {
            self.host.open_worktree_settings();
            return;
        }
        let Some(session_id) = self.host.active_session_id() else {
            return;
        };
        if self.busy_action.is_some() {
            return;
        }
        self.busy_action = Some(id);
        match dispatch_action(id.as_str()) {
            CardDispatch::WorktreeAction { segment, body } => {
                self.host
                    .run_session_worktree_action(&session_id, segment, &body);
            }
            CardDispatch::Resolved(_) => {}
        }
        self.busy_action = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::{
        AppWorktreeSetup, AppWorktreeSetupFailure, AppWorktreeSetupStep,
    };

    #[derive(Default)]
    struct FakeHost {
        session: Option<String>,
        worktree: Option<AppSessionWorktree>,
        succeed: bool,
        dispatched: Vec<(String, String, Value)>,
        settings_opened: usize,
    }

    impl CreateCardHost for FakeHost {
        fn active_session_id(&self) -> Option<String> {
            self.session.clone()
        }
        fn active_session_worktree(&self) -> Option<AppSessionWorktree> {
            self.worktree.clone()
        }
        fn run_session_worktree_action(&mut self, session_id: &str, segment: &str, body: &Value) -> bool {
            self.dispatched
                .push((session_id.to_string(), segment.to_string(), body.clone()));
            self.succeed
        }
        fn open_worktree_settings(&mut self) {
            self.settings_opened += 1;
        }
    }

    fn worktree(status: &str, failure_kind: Option<&str>, steps: Vec<AppWorktreeSetupStep>) -> AppSessionWorktree {
        AppSessionWorktree {
            setup: AppWorktreeSetup {
                status: json!(status),
                purpose: "create".into(),
                steps,
                failure: AppWorktreeSetupFailure {
                    kind: failure_kind.map(|kind| json!(kind)).unwrap_or(Value::Null),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn parses_every_action_id() {
        assert_eq!(CREATE_CARD_ACTION_ID_VALUES.len(), 8);
        for value in CREATE_CARD_ACTION_ID_VALUES {
            assert_eq!(CreateCardActionId::parse(value).unwrap().as_str(), *value);
        }
        assert_eq!(CreateCardActionId::parse("nope"), None);
    }

    #[core::prelude::v1::test]
    fn dispatches_every_action() {
        assert_eq!(
            dispatch_action("retry"),
            CardDispatch::WorktreeAction { segment: "retry", body: json!({}) }
        );
        assert_eq!(
            dispatch_action("createFromLocal"),
            CardDispatch::WorktreeAction { segment: "retry", body: json!({ "use_remote": false }) }
        );
        assert_eq!(
            dispatch_action("createFromRemote"),
            CardDispatch::WorktreeAction {
                segment: "retry",
                body: json!({ "use_remote": true, "include_local_changes": false }),
            }
        );
        assert_eq!(
            dispatch_action("useLocal"),
            CardDispatch::WorktreeAction { segment: "use_local", body: json!({}) }
        );
        assert_eq!(
            dispatch_action("recreate"),
            CardDispatch::WorktreeAction { segment: "recreate", body: json!({}) }
        );
        assert_eq!(
            dispatch_action("stop"),
            CardDispatch::WorktreeAction { segment: "cancel", body: json!({}) }
        );
        assert_eq!(dispatch_action("manage"), CardDispatch::Resolved(false));
        assert_eq!(dispatch_action("viewOutput"), CardDispatch::Resolved(false));
        assert_eq!(dispatch_action("unknown"), CardDispatch::Resolved(false));
    }

    #[core::prelude::v1::test]
    fn card_follows_the_active_worktree_and_runs_actions() {
        let mut host = FakeHost::default();
        {
            let actions = CreateCardActions::new(&mut host);
            assert!(actions.card(Locale::En).is_none());
        }
        host.worktree = Some(worktree("local", None, Vec::new()));
        {
            let actions = CreateCardActions::new(&mut host);
            assert!(actions.card(Locale::En).is_none());
        }
        host.worktree = Some(worktree("failed", Some("fetch_failed"), Vec::new()));
        {
            let actions = CreateCardActions::new(&mut host);
            let card = actions.card(Locale::En).unwrap();
            assert_eq!(card.kind.as_deref(), Some("fetchFailed"));
            let ids: Vec<CreateCardActionId> = card.actions.iter().map(|action| action.id).collect();
            assert_eq!(
                ids,
                vec![CreateCardActionId::CreateFromLocal, CreateCardActionId::Retry]
            );
            assert!(card.actions.last().unwrap().primary);
        }
        host.worktree = Some(AppSessionWorktree {
            branch: "feature".into(),
            ..worktree("ready", None, Vec::new())
        });
        host.worktree.as_mut().unwrap().missing = true;
        {
            let actions = CreateCardActions::new(&mut host);
            let card = actions.card(Locale::En).unwrap();
            assert_eq!(card.phase.as_deref(), Some("missing"));
            assert_eq!(card.actions.len(), 2);
        }

        host.session = Some("s1".into());
        {
            let mut actions = CreateCardActions::new(&mut host);
            actions.run(CreateCardActionId::Retry);
            assert!(actions.busy_action.is_none());
            actions.run(CreateCardActionId::Manage);
            actions.run(CreateCardActionId::ViewOutput);
        }
        assert_eq!(
            host.dispatched,
            vec![("s1".to_string(), "retry".to_string(), json!({}))]
        );
        assert_eq!(host.settings_opened, 1);
    }
}
