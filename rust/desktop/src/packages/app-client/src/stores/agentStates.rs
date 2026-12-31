//! Port of packages/app-client/src/stores/agentStates.ts.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSpecGoal {
    pub phase: String,
    pub round: i64,
    pub blocked_reason: Option<String>,
    pub last_verdict: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppAgentState {
    pub status: String,
    pub compacting: bool,
    pub compacting_started_at: Option<i64>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub permission_mode: Option<String>,
    pub plan_mode: bool,
    pub spec_mode: Option<bool>,
    pub spec_goal: Option<AppSpecGoal>,
    pub swarm_mode: bool,
    pub hello_world_mode: Option<bool>,
    pub tower_mode: bool,
    pub profile_revision: Option<i64>,
    pub pending_compaction: Option<serde_json::Value>,
    pub plan_mode_available: Option<bool>,
    pub swarm_mode_available: Option<bool>,
    pub tower_mode_available: Option<bool>,
    pub goal_mode_available: Option<bool>,
}

pub fn agent_state_from_api(value: &serde_json::Value) -> Result<AppAgentState, String> {
    use serde_json::Value;
    let object = value.as_object().ok_or("expected agent state object")?;
    let string = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_string);
    let boolean = |key: &str| object.get(key).and_then(Value::as_bool);
    Ok(AppAgentState { status: string("status").unwrap_or_else(|| "idle".into()), compacting: boolean("compacting").unwrap_or(false),
        compacting_started_at: object.get("compactingStartedAt").and_then(Value::as_i64), model: string("model"), thinking: string("thinking"),
        permission_mode: string("permissionMode"), plan_mode: boolean("planMode").unwrap_or(false), spec_mode: boolean("specMode"),
        spec_goal: object.get("specGoal").filter(|goal| goal.is_object()).map(|goal| AppSpecGoal {
            phase: goal.get("phase").and_then(Value::as_str).unwrap_or("").into(), round: goal.get("round").and_then(Value::as_i64).unwrap_or(0),
            blocked_reason: goal.get("blockedReason").and_then(Value::as_str).map(str::to_string), last_verdict: goal.get("lastVerdict").cloned(),
        }),
        swarm_mode: boolean("swarmMode").unwrap_or(false), hello_world_mode: boolean("helloWorldMode"), tower_mode: boolean("towerMode").unwrap_or(false),
        profile_revision: object.get("profileRevision").and_then(Value::as_i64), pending_compaction: object.get("pendingCompaction").cloned(),
        plan_mode_available: boolean("planModeAvailable"), swarm_mode_available: boolean("swarmModeAvailable"), tower_mode_available: boolean("towerModeAvailable"), goal_mode_available: boolean("goalModeAvailable") })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppAgentUsage {
    pub context_tokens: i64,
    pub context_limit: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppTodoItem {
    pub title: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentEntry {
    pub state: Option<AppAgentState>,
    pub usage: Option<AppAgentUsage>,
    pub todos: Option<Vec<AppTodoItem>>,
}

pub fn with_latest_settings(applied: Option<&AppAgentState>, next: AppAgentState) -> AppAgentState {
    let Some(applied) = applied else {
        return next;
    };
    let (Some(applied_rev), Some(next_rev)) = (applied.profile_revision, next.profile_revision) else {
        return next;
    };
    if next_rev >= applied_rev {
        return next;
    }
    let mut merged = applied.clone();
    merged.status = next.status;
    merged.compacting = next.compacting;
    merged.compacting_started_at = next.compacting_started_at;
    merged
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentStatesStore {
    pub by_session: HashMap<String, HashMap<String, AgentEntry>>,
}

impl AgentStatesStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry_mut(&mut self, session_id: &str, agent_id: &str) -> &mut AgentEntry {
        self.by_session
            .entry(session_id.to_string())
            .or_default()
            .entry(agent_id.to_string())
            .or_default()
    }

    pub fn state_of(&self, session_id: &str, agent_id: &str) -> Option<&AppAgentState> {
        self.by_session
            .get(session_id)?
            .get(agent_id)?
            .state
            .as_ref()
    }

    pub fn running(&self, session_id: &str, agent_id: &str) -> bool {
        self.state_of(session_id, agent_id)
            .map(|state| state.status == "running")
            .unwrap_or(false)
    }

    pub fn usage_of(&self, session_id: &str, agent_id: &str) -> Option<&AppAgentUsage> {
        self.by_session
            .get(session_id)?
            .get(agent_id)?
            .usage
            .as_ref()
    }

    pub fn todos_of(&self, session_id: &str, agent_id: &str) -> Vec<AppTodoItem> {
        self.by_session
            .get(session_id)
            .and_then(|agents| agents.get(agent_id))
            .and_then(|entry| entry.todos.as_ref())
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_state(&mut self, session_id: &str, agent_id: &str, state: AppAgentState) -> AppAgentState {
        let entry = self.entry_mut(session_id, agent_id);
        let merged = with_latest_settings(entry.state.as_ref(), state);
        entry.state = Some(merged.clone());
        merged
    }

    pub fn apply_settings(&mut self, session_id: &str, agent_id: &str, state: AppAgentState) {
        let entry = self.entry_mut(session_id, agent_id);
        let current = entry.state.clone();
        let settings = with_latest_settings(current.as_ref(), state);
        entry.state = Some(match current {
            None => settings,
            Some(current) => {
                let mut merged = settings;
                merged.status = current.status;
                merged.compacting = current.compacting;
                merged.compacting_started_at = current.compacting_started_at;
                merged
            }
        });
    }

    pub fn forget_profile_revisions(&mut self, served_by: impl Fn(&str) -> bool) {
        for (session_id, agents) in self.by_session.iter_mut() {
            if !served_by(session_id) {
                continue;
            }
            for entry in agents.values_mut() {
                if let Some(state) = entry.state.as_mut() {
                    state.profile_revision = None;
                }
            }
        }
    }

    pub fn set_usage(&mut self, session_id: &str, agent_id: &str, usage: AppAgentUsage) {
        self.entry_mut(session_id, agent_id).usage = Some(usage);
    }

    pub fn set_todos(&mut self, session_id: &str, agent_id: &str, todos: Vec<AppTodoItem>) {
        self.entry_mut(session_id, agent_id).todos = Some(todos);
    }

    pub fn forget_session(&mut self, session_id: &str) {
        self.by_session.remove(session_id);
    }

    pub fn forget_agent(&mut self, session_id: &str, agent_id: &str) {
        if let Some(agents) = self.by_session.get_mut(session_id) {
            agents.remove(agent_id);
        }
    }

    pub fn reset_agent_states(&mut self) {
        self.by_session.clear();
    }

    fn entry_for(&mut self, session_id: &str, agent_id: &str) -> &mut AgentEntry {
        self.by_session
            .entry(session_id.to_string())
            .or_default()
            .entry(agent_id.to_string())
            .or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_optional_profile_fields_and_full_spec_run() {
        let state = agent_state_from_api(&serde_json::json!({ "status": "running", "specMode": true,
            "specGoal": { "phase": "review", "round": 3, "blockedReason": "approval", "lastVerdict": { "ok": false } },
            "pendingCompaction": { "reason": "threshold" }, "towerModeAvailable": false, "profileRevision": 4 })).unwrap();
        assert_eq!(state.model, None);
        assert_eq!(state.permission_mode, None);
        assert_eq!(state.spec_goal.as_ref().unwrap().blocked_reason.as_deref(), Some("approval"));
        assert_eq!(state.spec_goal.as_ref().unwrap().last_verdict, Some(serde_json::json!({ "ok": false })));
        assert_eq!(state.tower_mode_available, Some(false));
        assert_eq!(state.plan_mode_available, None);
        assert_eq!(state.pending_compaction, Some(serde_json::json!({ "reason": "threshold" })));
        assert!(agent_state_from_api(&serde_json::Value::Null).is_err());
    }

    fn state(status: &str, revision: Option<i64>) -> AppAgentState {
        AppAgentState {
            status: status.to_string(),
            compacting: false,
            compacting_started_at: None,
            model: None,
            thinking: None,
            permission_mode: None,
            plan_mode: false,
            spec_mode: None,
            spec_goal: None,
            swarm_mode: false,
            hello_world_mode: None,
            tower_mode: false,
            profile_revision: revision,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn keeps_older_profile_settings_but_takes_live_status() {
        let applied = state("idle", Some(5));
        let mut next = state("running", Some(4));
        next.compacting = true;
        next.model = Some("ignored".to_string());
        let merged = with_latest_settings(Some(&applied), next);
        assert_eq!(merged.profile_revision, Some(5));
        assert_eq!(merged.status, "running");
        assert!(merged.compacting);
        let newer = with_latest_settings(Some(&applied), state("idle", Some(6)));
        assert_eq!(newer.profile_revision, Some(6));
        let no_rev = with_latest_settings(Some(&applied), state("idle", None));
        assert_eq!(no_rev.profile_revision, None);
    }

    #[core::prelude::v1::test]
    fn stores_state_usage_todos_and_forgets_by_predicate() {
        let mut store = AgentStatesStore::new();
        let first = store.set_state("s1", "a1", state("running", Some(2)));
        assert!(store.running("s1", "a1"));
        assert_eq!(first.profile_revision, Some(2));
        store.apply_settings("s1", "a1", state("idle", Some(3)));
        assert!(store.running("s1", "a1"));
        assert_eq!(store.state_of("s1", "a1").unwrap().profile_revision, Some(3));

        store.set_usage("s1", "a1", AppAgentUsage { context_tokens: 10, context_limit: Some(100) });
        store.set_todos(
            "s1",
            "a1",
            vec![AppTodoItem { title: "t".to_string(), status: "pending".to_string() }],
        );
        assert_eq!(store.usage_of("s1", "a1").unwrap().context_tokens, 10);
        assert_eq!(store.todos_of("s1", "a1").len(), 1);
        assert!(store.todos_of("s1", "missing").is_empty());

        store.forget_profile_revisions(|sid| sid == "s1");
        assert_eq!(store.state_of("s1", "a1").unwrap().profile_revision, None);
        store.forget_agent("s1", "a1");
        assert!(store.state_of("s1", "a1").is_none());
        store.set_state("s2", "a2", state("idle", None));
        store.forget_session("s2");
        assert!(store.state_of("s2", "a2").is_none());
        store.reset_agent_states();
        assert!(store.by_session.is_empty());
    }
}


pub fn agent_states_store() -> std::sync::Arc<std::sync::Mutex<AgentStatesStore>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<AgentStatesStore>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(AgentStatesStore::new()))).clone()
}

pub fn agentStatesStore() -> std::sync::Arc<std::sync::Mutex<AgentStatesStore>> {
    agent_states_store()
}
