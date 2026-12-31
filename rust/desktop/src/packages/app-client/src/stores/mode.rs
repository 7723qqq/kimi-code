//! Port of `packages/app-client/src/stores/mode.ts` (442 lines).
//! Full synchronous port of the Pinia mode store: draft/session mode maps,
//! persisted mode maps, pending-write markers, profile persistence hooks,
//! and all setters/togglers/reset semantics.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::packages::app_client::src::client::useModelProviderState::PersistSessionProfilePatch;
use crate::packages::app_client::src::stores::sessions;
use crate::packages::app_core::src::api::types::AppSpecRun;
use crate::packages::app_core::src::lib::plan_mode::{
    mark_plan_pending, PlanModeState,
};
use crate::packages::app_core::src::lib::safe_storage::{
    safe_get_string, safe_remove, safe_set_string, StringStorage,
};
use crate::packages::app_core::src::lib::swarm_mode::{
    mark_swarm_pending, SwarmModeState,
};
use crate::packages::app_core::src::lib::tower_mode::{
    mark_tower_pending, TowerModeState,
};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/mode.ts";
pub const TS_LINES: usize = 442;

pub const TS_FUNCTIONS: &[&str] = &["setModeHooks", "modeStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ModeHooks", "interface"),
    ("setModeHooks", "function"),
    ("modeStore", "function"),
];

pub const STORAGE_KEY_THINKING: &str = "kimi-web.thinking";
pub const STORAGE_KEY_PLAN_MODE: &str = "kimi-web.plan-mode";
pub const STORAGE_KEY_PLAN_ARMED: &str = "kimi-web.plan-armed";
pub const STORAGE_KEY_SWARM_MODE: &str = "kimi-web.swarm-mode";
pub const STORAGE_KEY_TOWER_MODE: &str = "kimi-web.tower-mode";
pub const STORAGE_KEY_GOAL_MODE: &str = "kimi-web.goal-mode";

pub type PersistSessionProfileFn =
    Arc<dyn Fn(&PersistSessionProfilePatch, Option<&str>) -> bool + Send + Sync>;
pub type NotifySwarmEnabledFn = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct ModeHooks {
    pub persistSessionProfile: PersistSessionProfileFn,
    pub notifySwarmEnabled: Option<NotifySwarmEnabledFn>,
}

impl std::fmt::Debug for ModeHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModeHooks")
            .field("persistSessionProfile", &"<fn>")
            .field("notifySwarmEnabled", &self.notifySwarmEnabled.is_some())
            .finish()
    }
}

fn hooks_slot() -> &'static Mutex<Option<ModeHooks>> {
    static SLOT: OnceLock<Mutex<Option<ModeHooks>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn lock_hooks() -> MutexGuard<'static, Option<ModeHooks>> {
    hooks_slot().lock().unwrap_or_else(|error| error.into_inner())
}

pub fn setModeHooks(next: Option<ModeHooks>) {
    *lock_hooks() = next;
}

fn current_hooks() -> Option<ModeHooks> {
    lock_hooks().clone()
}

fn persist_with_hooks(patch: PersistSessionProfilePatch, session_id: Option<&str>) -> bool {
    match current_hooks() {
        Some(hooks) => (hooks.persistSessionProfile)(&patch, session_id),
        None => true,
    }
}

fn notify_swarm_enabled_with_hooks() {
    if let Some(hooks) = current_hooks() {
        if let Some(notify) = hooks.notifySwarmEnabled {
            notify();
        }
    }
}

/// Ordered string -> bool map matching JS plain-object property order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeBoolMap(pub Vec<(String, bool)>);

impl ModeBoolMap {
    pub fn get(&self, key: &str) -> Option<bool> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
    }
    pub fn get_or(&self, key: &str, fallback: bool) -> bool {
        self.get(key).unwrap_or(fallback)
    }
    pub fn insert(&mut self, key: &str, value: bool) {
        if let Some((_, existing)) = self.0.iter_mut().find(|(k, _)| k == key) {
            *existing = value;
        } else {
            self.0.push((key.to_string(), value));
        }
    }
    pub fn is_true(&self, key: &str) -> bool {
        self.get(key) == Some(true)
    }
    fn to_storage_json(&self) -> String {
        let entries: Vec<String> = self
            .0
            .iter()
            .filter(|(_, value)| *value)
            .map(|(key, _)| {
                format!(
                    "{}:true",
                    serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into())
                )
            })
            .collect();
        format!("{{{}}}", entries.join(","))
    }
    fn from_storage_value(value: &Value) -> Self {
        let mut map = ModeBoolMap::default();
        if let Some(object) = value.as_object() {
            for (key, value) in object {
                if *value == Value::Bool(true) {
                    map.insert(key, true);
                }
            }
        }
        map
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeNumberMap(pub Vec<(String, u64)>);

impl ModeNumberMap {
    pub fn get(&self, key: &str) -> Option<u64> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
    }
    pub fn insert(&mut self, key: &str, value: u64) {
        if let Some((_, existing)) = self.0.iter_mut().find(|(k, _)| k == key) {
            *existing = value;
        } else {
            self.0.push((key.to_string(), value));
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeSpecGoalMap(pub Vec<(String, AppSpecRun)>);

impl ModeSpecGoalMap {
    pub fn get(&self, key: &str) -> Option<&AppSpecRun> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn insert(&mut self, key: &str, value: AppSpecRun) {
        if let Some((_, existing)) = self.0.iter_mut().find(|(k, _)| k == key) {
            *existing = value;
        } else {
            self.0.push((key.to_string(), value));
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftModes {
    pub planMode: bool,
    pub specMode: bool,
    pub swarmMode: bool,
    pub helloWorldMode: bool,
    pub towerMode: bool,
    pub towerBase: Option<String>,
    pub goalMode: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeStoreState {
    pub thinking: Option<String>,
    pub draftThinkingExplicit: bool,
    pub thinkingBySession: Vec<(String, String)>,
    pub pendingThinkingBySession: ModeNumberMap,
    pub planModeBySession: ModeBoolMap,
    pub planArmedBySession: ModeBoolMap,
    pub pendingPlanBySession: ModeNumberMap,
    pub swarmModeBySession: ModeBoolMap,
    pub pendingSwarmBySession: ModeNumberMap,
    pub towerModeBySession: ModeBoolMap,
    pub pendingTowerBySession: ModeNumberMap,
    pub goalModeBySession: ModeBoolMap,
    pub specModeBySession: ModeBoolMap,
    pub specGoalBySession: ModeSpecGoalMap,
    pub helloWorldModeBySession: ModeBoolMap,
    pub draftModes: DraftModes,
}

impl ModeStoreState {
    pub fn planMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            None => self.draftModes.planMode,
            Some(sid) => self.planModeBySession.get_or(sid, false),
        }
    }
    pub fn planArmed(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            Some(sid) => self.planArmedBySession.get_or(sid, false),
            None => self.draftModes.planMode,
        }
    }
    pub fn specMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            None => self.draftModes.specMode,
            Some(sid) => self.specModeBySession.get_or(sid, false),
        }
    }
    pub fn specGoal(&self, active_session_id: Option<&str>) -> Option<AppSpecRun> {
        active_session_id.and_then(|sid| self.specGoalBySession.get(sid).cloned())
    }
    pub fn swarmMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            None => self.draftModes.swarmMode,
            Some(sid) => self.swarmModeBySession.get_or(sid, false),
        }
    }
    pub fn helloWorldMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            None => self.draftModes.helloWorldMode,
            Some(sid) => self.helloWorldModeBySession.get_or(sid, false),
        }
    }
    pub fn towerMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            None => self.draftModes.towerMode,
            Some(sid) => self.towerModeBySession.get_or(sid, false),
        }
    }
    pub fn goalMode(&self, active_session_id: Option<&str>) -> bool {
        match active_session_id {
            Some(sid) => self.goalModeBySession.get_or(sid, false),
            None => self.draftModes.goalMode,
        }
    }
}

fn load_mode_map_from_storage(storage: &dyn StringStorage, key: &str) -> ModeBoolMap {
    let Some(raw) = safe_get_string(storage, key) else {
        return ModeBoolMap::default();
    };
    if raw.is_empty() {
        return ModeBoolMap::default();
    }
    match serde_json::from_str::<Value>(&raw) {
        Ok(value @ Value::Object(_)) => ModeBoolMap::from_storage_value(&value),
        _ => ModeBoolMap::default(),
    }
}

fn save_mode_map_to_storage(storage: &mut dyn StringStorage, key: &str, map: &ModeBoolMap) {
    let raw = map.to_storage_json();
    safe_set_string(storage, key, &raw);
}

fn lock_state(slot: &Mutex<ModeStoreState>) -> MutexGuard<'_, ModeStoreState> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

struct ProcessStorage(Mutex<HashMap<String, String>>);

impl StringStorage for ProcessStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
        Ok(self.0.lock().unwrap_or_else(|error| error.into_inner()).get(key).cloned())
    }
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
        self.0.lock().unwrap_or_else(|error| error.into_inner()).insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn remove_item(&mut self, key: &str) -> Result<(), ()> {
        self.0.lock().unwrap_or_else(|error| error.into_inner()).remove(key);
        Ok(())
    }
}

/// Store handle mirroring the Pinia singleton return value of `useModeStore`.
#[derive(Clone)]
pub struct ModeStore {
    state: Arc<Mutex<ModeStoreState>>,
    storage: Arc<Mutex<Box<dyn StringStorage + Send>>>,
}

fn initialize_state(storage: &mut dyn StringStorage) -> ModeStoreState {
    safe_remove(storage, STORAGE_KEY_THINKING);
    ModeStoreState {
        planModeBySession: load_mode_map_from_storage(storage, STORAGE_KEY_PLAN_MODE),
        planArmedBySession: load_mode_map_from_storage(storage, STORAGE_KEY_PLAN_ARMED),
        swarmModeBySession: load_mode_map_from_storage(storage, STORAGE_KEY_SWARM_MODE),
        towerModeBySession: load_mode_map_from_storage(storage, STORAGE_KEY_TOWER_MODE),
        goalModeBySession: load_mode_map_from_storage(storage, STORAGE_KEY_GOAL_MODE),
        ..ModeStoreState::default()
    }
}


impl ModeStore {
    pub fn new(storage: Box<dyn StringStorage + Send>) -> Self {
        let mut storage = storage;
        let state = initialize_state(&mut *storage);
        Self {
            state: Arc::new(Mutex::new(state)),
            storage: Arc::new(Mutex::new(storage)),
        }
    }

    pub fn snapshot(&self) -> ModeStoreState {
        lock_state(&self.state).clone()
    }

    pub fn set_pipeline_flag(&self, sid: &str, name: &str, enabled: bool) {
        let mut state = lock_state(&self.state);
        match name {
            "planArmed" => state.planArmedBySession.insert(sid, enabled),
            "planMode" => state.planModeBySession.insert(sid, enabled),
            "towerMode" => state.towerModeBySession.insert(sid, enabled),
            "goalMode" => state.goalModeBySession.insert(sid, enabled),
            _ => return,
        }
        self.save_plan_mode_to_storage(&state);
        self.save_tower_mode_to_storage(&state);
    }

    pub fn forget_session(&self, sid: &str) {
        let mut state = lock_state(&self.state);
        let state = &mut *state;
        for flags in [&mut state.planModeBySession, &mut state.planArmedBySession, &mut state.swarmModeBySession, &mut state.towerModeBySession,
            &mut state.goalModeBySession, &mut state.specModeBySession, &mut state.helloWorldModeBySession] { flags.0.retain(|(key, _)| key != sid); }
        state.pendingThinkingBySession.0.retain(|(key, _)| key != sid);
        state.pendingPlanBySession.0.retain(|(key, _)| key != sid);
        state.pendingSwarmBySession.0.retain(|(key, _)| key != sid);
        state.pendingTowerBySession.0.retain(|(key, _)| key != sid);
        state.thinkingBySession.retain(|(key, _)| key != sid);
        state.specGoalBySession.0.retain(|(key, _)| key != sid);
        self.save_plan_mode_to_storage(&state); self.save_swarm_mode_to_storage(&state);
        self.save_tower_mode_to_storage(&state); self.save_goal_mode_to_storage(&state);
    }

    pub fn ack_profile_tokens(&self, tokens: &crate::packages::app_client::src::composables::useSessionProfile::ProfileWriteTokens, sid: &str) {
        let mut state = lock_state(&self.state);
        if tokens.thinking.is_some() && state.pendingThinkingBySession.get(sid) == tokens.thinking { state.pendingThinkingBySession.0.retain(|(key, _)| key != sid); }
        if tokens.swarm.is_some() && state.pendingSwarmBySession.get(sid) == tokens.swarm { state.pendingSwarmBySession.0.retain(|(key, _)| key != sid); }
        if tokens.tower.is_some() && state.pendingTowerBySession.get(sid) == tokens.tower { state.pendingTowerBySession.0.retain(|(key, _)| key != sid); }
        if tokens.plan.is_some() && state.pendingPlanBySession.get(sid) == tokens.plan { state.pendingPlanBySession.0.retain(|(key, _)| key != sid); }
    }

    pub fn fold_agent_settings(&self, sid: &str, agent: &crate::packages::app_client::src::stores::agent_states::AppAgentState) {
        let mut state = lock_state(&self.state);
        if state.pendingThinkingBySession.get(sid).is_none() {
            if let Some(thinking) = &agent.thinking {
                if let Some((_, value)) = state.thinkingBySession.iter_mut().find(|(key, _)| key == sid) { *value = thinking.clone(); }
                else { state.thinkingBySession.push((sid.into(), thinking.clone())); }
            } else { state.thinkingBySession.retain(|(key, _)| key != sid); }
        }
        if state.pendingPlanBySession.get(sid).is_none() { state.planModeBySession.insert(sid, agent.plan_mode); }
        if state.pendingSwarmBySession.get(sid).is_none() { state.swarmModeBySession.insert(sid, agent.swarm_mode); }
        if state.pendingTowerBySession.get(sid).is_none() { state.towerModeBySession.insert(sid, agent.tower_mode); }
        if let Some(mode) = agent.spec_mode { state.specModeBySession.insert(sid, mode); }
        if let Some(goal) = &agent.spec_goal { state.specGoalBySession.insert(sid, AppSpecRun { phase: goal.phase.clone(), round: goal.round as f64,
            blockedReason: goal.blocked_reason.clone().unwrap_or_default(), lastVerdict: goal.last_verdict.clone().unwrap_or(Value::Null) }); }
        if agent.spec_mode == Some(false) { state.specGoalBySession.0.retain(|(key, _)| key != sid); }
        if let Some(mode) = agent.hello_world_mode { state.helloWorldModeBySession.insert(sid, mode); }
        self.save_tower_mode_to_storage(&state);
    }

    fn save_plan_mode_to_storage(&self, state: &ModeStoreState) {
        let mut storage = self.storage.lock().unwrap_or_else(|e| e.into_inner());
        save_mode_map_to_storage(&mut **storage, STORAGE_KEY_PLAN_ARMED, &state.planArmedBySession);
    }
    fn save_swarm_mode_to_storage(&self, state: &ModeStoreState) {
        let mut storage = self.storage.lock().unwrap_or_else(|e| e.into_inner());
        save_mode_map_to_storage(&mut **storage, STORAGE_KEY_SWARM_MODE, &state.swarmModeBySession);
    }
    fn save_tower_mode_to_storage(&self, state: &ModeStoreState) {
        let mut storage = self.storage.lock().unwrap_or_else(|e| e.into_inner());
        save_mode_map_to_storage(&mut **storage, STORAGE_KEY_TOWER_MODE, &state.towerModeBySession);
    }
    fn save_goal_mode_to_storage(&self, state: &ModeStoreState) {
        let mut storage = self.storage.lock().unwrap_or_else(|e| e.into_inner());
        save_mode_map_to_storage(&mut **storage, STORAGE_KEY_GOAL_MODE, &state.goalModeBySession);
    }

    pub fn save_plan_mode_to_storage_now(&self) {
        let state = lock_state(&self.state);
        self.save_plan_mode_to_storage(&state);
    }
    pub fn save_swarm_mode_to_storage_now(&self) {
        let state = lock_state(&self.state);
        self.save_swarm_mode_to_storage(&state);
    }
    pub fn save_tower_mode_to_storage_now(&self) {
        let state = lock_state(&self.state);
        self.save_tower_mode_to_storage(&state);
    }
    pub fn save_goal_mode_to_storage_now(&self) {
        let state = lock_state(&self.state);
        self.save_goal_mode_to_storage(&state);
    }

    pub fn plan_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).planMode(sid.as_deref())
    }
    pub fn plan_armed(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).planArmed(sid.as_deref())
    }
    pub fn commit_armed_plan_mode(&self, session_id: &str) -> bool {
        {
            let mut state = lock_state(&self.state);
            if !state.planArmedBySession.is_true(session_id) { return true; }
            state.planArmedBySession.insert(session_id, false);
            self.save_plan_mode_to_storage(&state);
            if state.planModeBySession.is_true(session_id) { return true; }
        }
        let patch = PersistSessionProfilePatch { planMode: Some(true), towerMode: Some(false), ..Default::default() };
        if !persist_with_hooks(patch, Some(session_id)) { return false; }
        let mut state = lock_state(&self.state);
        state.planModeBySession.insert(session_id, true);
        state.towerModeBySession.insert(session_id, false);
        self.save_plan_mode_to_storage(&state);
        self.save_tower_mode_to_storage(&state);
        true
    }
    pub fn spec_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).specMode(sid.as_deref())
    }
    pub fn spec_goal(&self) -> Option<AppSpecRun> {
        let sid = sessions::active_session_id();
        lock_state(&self.state).specGoal(sid.as_deref())
    }
    pub fn swarm_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).swarmMode(sid.as_deref())
    }
    pub fn hello_world_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).helloWorldMode(sid.as_deref())
    }
    pub fn tower_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).towerMode(sid.as_deref())
    }
    pub fn goal_mode(&self) -> bool {
        let sid = sessions::active_session_id();
        lock_state(&self.state).goalMode(sid.as_deref())
    }

    pub fn set_plan_mode(&self, on: bool) {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            if on {
                // `void setTowerMode(false)` - turn off tower and ignore its
                // returned persistence promise.
                let _ = self.set_tower_mode(false, None);
            }
            {
                let mut state = lock_state(&self.state);
                state.planArmedBySession.insert(&sid, on);
                self.save_plan_mode_to_storage(&state);
                if !on && state.planModeBySession.get_or(&sid, false) {
                    state.planModeBySession.insert(&sid, false);
                    let mut plan_state = PlanModeState {
                        plan_mode_by_session: HashMap::new(),
                        pending_plan_by_session: HashMap::new(),
                    };
                    let token = mark_plan_pending(&mut plan_state, &sid);
                    state.pendingPlanBySession.insert(&sid, token);
                    drop(state);
                    let patch = PersistSessionProfilePatch { planMode: Some(false), ..Default::default() };
                    let _ = persist_with_hooks(patch, Some(&sid));
                }
            }
        } else {
            let mut state = lock_state(&self.state);
            if on && state.draftModes.towerMode {
                state.draftModes.towerMode = false;
            }
            state.draftModes.planMode = on;
        }
    }

    pub fn set_swarm_mode(&self, on: bool) {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            if on {
                let mut state = lock_state(&self.state);
                state.towerModeBySession.insert(&sid, false);
                self.save_tower_mode_to_storage(&state);
                let mut tower_state = TowerModeState {
                    tower_mode_by_session: HashMap::new(),
                    pending_tower_by_session: HashMap::new(),
                };
                let token = mark_tower_pending(&mut tower_state, &sid);
                state.pendingTowerBySession.insert(&sid, token);
                if state.specModeBySession.is_true(&sid) {
                    state.specModeBySession.insert(&sid, false);
                }
                if state.helloWorldModeBySession.is_true(&sid) {
                    state.helloWorldModeBySession.insert(&sid, false);
                }
            }
            {
                let mut state = lock_state(&self.state);
                state.swarmModeBySession.insert(&sid, on);
                self.save_swarm_mode_to_storage(&state);
                let mut swarm_state = SwarmModeState {
                    swarm_mode_by_session: HashMap::new(),
                    pending_swarm_by_session: HashMap::new(),
                };
                let token = mark_swarm_pending(&mut swarm_state, &sid);
                state.pendingSwarmBySession.insert(&sid, token);
            }
            let patch = PersistSessionProfilePatch {
                swarmMode: Some(on),
                towerMode: if on { Some(false) } else { None },
                ..Default::default()
            };
            let _ = persist_with_hooks(patch, Some(&sid));
        } else {
            let mut state = lock_state(&self.state);
            if on {
                if state.draftModes.towerMode {
                    state.draftModes.towerMode = false;
                    state.draftModes.towerBase = None;
                }
                if state.draftModes.specMode {
                    state.draftModes.specMode = false;
                }
                if state.draftModes.helloWorldMode {
                    state.draftModes.helloWorldMode = false;
                }
            }
            state.draftModes.swarmMode = on;
        }
    }

    pub fn set_tower_mode(&self, on: bool, base: Option<String>) -> bool {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            if on {
                let mut state = lock_state(&self.state);
                state.swarmModeBySession.insert(&sid, false);
                self.save_swarm_mode_to_storage(&state);
                let mut swarm_state = SwarmModeState {
                    swarm_mode_by_session: HashMap::new(),
                    pending_swarm_by_session: HashMap::new(),
                };
                let token = mark_swarm_pending(&mut swarm_state, &sid);
                state.pendingSwarmBySession.insert(&sid, token);
                if state.planArmedBySession.get_or(&sid, false) {
                    state.planArmedBySession.insert(&sid, false);
                }
                state.planModeBySession.insert(&sid, false);
                self.save_plan_mode_to_storage(&state);
                let mut plan_state = PlanModeState {
                    plan_mode_by_session: HashMap::new(),
                    pending_plan_by_session: HashMap::new(),
                };
                let token = mark_plan_pending(&mut plan_state, &sid);
                state.pendingPlanBySession.insert(&sid, token);
                if state.specModeBySession.is_true(&sid) {
                    state.specModeBySession.insert(&sid, false);
                }
                if state.helloWorldModeBySession.is_true(&sid) {
                    state.helloWorldModeBySession.insert(&sid, false);
                }
            }
            {
                let mut state = lock_state(&self.state);
                state.towerModeBySession.insert(&sid, on);
                self.save_tower_mode_to_storage(&state);
                let mut tower_state = TowerModeState {
                    tower_mode_by_session: HashMap::new(),
                    pending_tower_by_session: HashMap::new(),
                };
                let token = mark_tower_pending(&mut tower_state, &sid);
                state.pendingTowerBySession.insert(&sid, token);
            }
            let patch = PersistSessionProfilePatch {
                towerMode: Some(on),
                towerBase: if on { base } else { None },
                swarmMode: if on { Some(false) } else { None },
                planMode: if on { Some(false) } else { None },
                ..Default::default()
            };
            persist_with_hooks(patch, Some(&sid))
        } else {
            let mut state = lock_state(&self.state);
            if on {
                if state.draftModes.swarmMode {
                    state.draftModes.swarmMode = false;
                }
                if state.draftModes.planMode {
                    state.draftModes.planMode = false;
                }
                if state.draftModes.specMode {
                    state.draftModes.specMode = false;
                }
                if state.draftModes.helloWorldMode {
                    state.draftModes.helloWorldMode = false;
                }
            }
            state.draftModes.towerMode = on;
            state.draftModes.towerBase = if on { base } else { None };
            true
        }
    }

    pub fn set_goal_mode(&self, on: bool) {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            let mut state = lock_state(&self.state);
            state.goalModeBySession.insert(&sid, on);
            self.save_goal_mode_to_storage(&state);
        } else {
            lock_state(&self.state).draftModes.goalMode = on;
        }
    }

    pub fn set_spec_mode(&self, on: bool) -> bool {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            if on {
                let mut state = lock_state(&self.state);
                if state.towerModeBySession.is_true(&sid) {
                    state.towerModeBySession.insert(&sid, false);
                    self.save_tower_mode_to_storage(&state);
                }
                if state.swarmModeBySession.is_true(&sid) {
                    state.swarmModeBySession.insert(&sid, false);
                    self.save_swarm_mode_to_storage(&state);
                }
                if state.planArmedBySession.is_true(&sid) {
                    state.planArmedBySession.insert(&sid, false);
                    self.save_plan_mode_to_storage(&state);
                }
                if state.planModeBySession.is_true(&sid) {
                    state.planModeBySession.insert(&sid, false);
                }
                if state.helloWorldModeBySession.is_true(&sid) {
                    state.helloWorldModeBySession.insert(&sid, false);
                }
            }
            lock_state(&self.state).specModeBySession.insert(&sid, on);
            let patch = PersistSessionProfilePatch { specMode: Some(on), ..Default::default() };
            persist_with_hooks(patch, Some(&sid))
        } else {
            let mut state = lock_state(&self.state);
            if on {
                if state.draftModes.towerMode {
                    state.draftModes.towerMode = false;
                    state.draftModes.towerBase = None;
                }
                if state.draftModes.swarmMode {
                    state.draftModes.swarmMode = false;
                }
                if state.draftModes.planMode {
                    state.draftModes.planMode = false;
                }
                if state.draftModes.helloWorldMode {
                    state.draftModes.helloWorldMode = false;
                }
            }
            state.draftModes.specMode = on;
            true
        }
    }

    pub fn set_hello_world_mode(
        &self,
        on: bool,
        trigger: Option<&str>,
        task: Option<&str>,
    ) -> bool {
        let sid = sessions::active_session_id();
        if let Some(sid) = sid {
            if on {
                let mut state = lock_state(&self.state);
                if state.towerModeBySession.is_true(&sid) {
                    state.towerModeBySession.insert(&sid, false);
                    self.save_tower_mode_to_storage(&state);
                }
                if state.swarmModeBySession.is_true(&sid) {
                    state.swarmModeBySession.insert(&sid, false);
                    self.save_swarm_mode_to_storage(&state);
                }
                if state.specModeBySession.is_true(&sid) {
                    state.specModeBySession.insert(&sid, false);
                }
            }
            lock_state(&self.state).helloWorldModeBySession.insert(&sid, on);
            let value = if on && (trigger.is_some() || task.is_some()) {
                let mut object = serde_json::Map::new();
                object.insert("enabled".into(), Value::Bool(on));
                if let Some(trigger) = trigger {
                    object.insert("trigger".into(), Value::String(trigger.to_string()));
                }
                if let Some(task) = task {
                    object.insert("task".into(), Value::String(task.to_string()));
                }
                Value::Object(object)
            } else {
                Value::Bool(on)
            };
            let patch = PersistSessionProfilePatch {
                helloWorldMode: Some(value),
                ..Default::default()
            };
            persist_with_hooks(patch, Some(&sid))
        } else {
            let mut state = lock_state(&self.state);
            if on {
                if state.draftModes.towerMode {
                    state.draftModes.towerMode = false;
                    state.draftModes.towerBase = None;
                }
                if state.draftModes.swarmMode {
                    state.draftModes.swarmMode = false;
                }
                if state.draftModes.specMode {
                    state.draftModes.specMode = false;
                }
            }
            state.draftModes.helloWorldMode = on;
            true
        }
    }

    pub fn toggle_plan_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.planArmedBySession.get_or(sid, false) || state.planModeBySession.get_or(sid, false),
                None => state.draftModes.planMode,
            }
        };
        self.set_plan_mode(!current);
    }

    pub fn enable_swarm_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.swarmModeBySession.get_or(sid, false),
                None => state.draftModes.swarmMode,
            }
        };
        if current {
            return;
        }
        self.set_swarm_mode(true);
        notify_swarm_enabled_with_hooks();
    }

    pub fn toggle_swarm_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.swarmModeBySession.get_or(sid, false),
                None => state.draftModes.swarmMode,
            }
        };
        if current {
            self.set_swarm_mode(false);
            return;
        }
        self.enable_swarm_mode();
    }

    pub fn toggle_goal_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.goalModeBySession.get_or(sid, false),
                None => state.draftModes.goalMode,
            }
        };
        self.set_goal_mode(!current);
    }

    pub fn toggle_tower_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.towerModeBySession.get_or(sid, false),
                None => state.draftModes.towerMode,
            }
        };
        let _ = self.set_tower_mode(!current, None);
    }

    pub fn toggle_spec_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.specModeBySession.get_or(sid, false),
                None => state.draftModes.specMode,
            }
        };
        let _ = self.set_spec_mode(!current);
    }

    pub fn toggle_hello_world_mode(&self) {
        let sid = sessions::active_session_id();
        let current = {
            let state = lock_state(&self.state);
            match sid.as_deref() {
                Some(sid) => state.helloWorldModeBySession.get_or(sid, false),
                None => state.draftModes.helloWorldMode,
            }
        };
        let _ = self.set_hello_world_mode(!current, None, None);
    }

    pub fn reset_mode(&self) {
        *lock_state(&self.state) = ModeStoreState::default();
    }
}

pub fn modeStore() -> ModeStore {
    static GLOBAL: OnceLock<ModeStore> = OnceLock::new();
    GLOBAL
        .get_or_init(|| {
            #[cfg(test)]
            let storage: Box<dyn StringStorage + Send> = Box::new(ProcessStorage(Mutex::new(HashMap::new())));
            #[cfg(not(test))]
            let storage: Box<dyn StringStorage + Send> = Box::new(crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage::shared());
            ModeStore::new(storage)
        })
        .clone()
}

pub fn mode_store() -> ModeStore {
    modeStore()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::sessions::{reset_sessions_store, set_active_session_id};
    use std::sync::Mutex as StdMutex;
    use std::sync::MutexGuard as StdMutexGuard;

    #[derive(Clone, Default)]
    struct SharedStorage(Arc<StdMutex<HashMap<String, String>>>);
    impl StringStorage for SharedStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0.lock().unwrap().insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    fn store_with(entries: &[(&str, &str)]) -> (ModeStore, SharedStorage) {
        let shared = SharedStorage::default();
        for (k, v) in entries {
            shared.0.lock().unwrap().insert(k.to_string(), v.to_string());
        }
        (ModeStore::new(Box::new(shared.clone())), shared)
    }

    fn test_guard() -> StdMutexGuard<'static, ()> {
        static LOCK: OnceLock<StdMutex<()>> = OnceLock::new();
        let guard = LOCK.get_or_init(|| StdMutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
        reset_sessions_store();
        setModeHooks(None);
        guard
    }

    #[core::prelude::v1::test]
    fn loads_and_removes_thinking_storage() {
        let _guard = test_guard();
        let (store, shared) = store_with(&[
            (STORAGE_KEY_THINKING, "on"),
            (STORAGE_KEY_PLAN_MODE, r#"{"s1":true,"s2":false,"x":1}"#),
            (STORAGE_KEY_PLAN_ARMED, "not json"),
            (STORAGE_KEY_SWARM_MODE, "[]"),
            (STORAGE_KEY_TOWER_MODE, r#"{"s1":true}"#),
            (STORAGE_KEY_GOAL_MODE, r#"{"s1":true}"#),
        ]);
        assert!(!shared.0.lock().unwrap().contains_key(STORAGE_KEY_THINKING));
        let snap = store.snapshot();
        assert_eq!(snap.planModeBySession.get("s1"), Some(true));
        assert_eq!(snap.planModeBySession.get("s2"), None);
        assert!(snap.planArmedBySession.0.is_empty());
        assert!(snap.swarmModeBySession.0.is_empty());
        assert_eq!(snap.towerModeBySession.get("s1"), Some(true));
        assert_eq!(snap.goalModeBySession.get("s1"), Some(true));
    }

    #[core::prelude::v1::test]
    fn draft_mode_getters_and_setters() {
        let _guard = test_guard();
        set_active_session_id(None);
        let (store, _) = store_with(&[]);
        assert!(!store.plan_mode());
        store.set_plan_mode(true);
        assert!(store.plan_mode());
        assert!(store.plan_armed());
        store.set_swarm_mode(true);
        assert!(store.swarm_mode());
        // Draft setSwarmMode does not clear planMode.
        assert!(store.plan_mode());
        let hits = Arc::new(StdMutex::new(Vec::<String>::new()));
        let h2 = hits.clone();
        setModeHooks(Some(ModeHooks {
            persistSessionProfile: Arc::new(move |_, _| { h2.lock().unwrap().push("p".into()); true }),
            notifySwarmEnabled: Some(Arc::new({
                let h3 = hits.clone();
                move || h3.lock().unwrap().push("n".into())
            })),
        }));
        store.enable_swarm_mode();
        assert!(hits.lock().unwrap().is_empty());
        store.set_swarm_mode(false);
        assert!(!store.swarm_mode());
        store.toggle_spec_mode();
        assert!(store.spec_mode());
        assert!(store.set_tower_mode(true, Some("main".into())));
        assert!(store.tower_mode());
        assert_eq!(store.snapshot().draftModes.towerBase.as_deref(), Some("main"));
        assert!(!store.spec_mode());
        store.toggle_goal_mode();
        assert!(store.goal_mode());
        store.reset_mode();
        assert!(!store.goal_mode());
        assert!(!store.tower_mode());
        setModeHooks(None);
    }

    #[core::prelude::v1::test]
    fn session_modes_persist_and_call_hooks_in_order() {
        let _guard = test_guard();
        let (store, shared) = store_with(&[(STORAGE_KEY_PLAN_MODE, r#"{"s1":true}"#)]);
        set_active_session_id(Some("s1".into()));
        assert!(store.plan_mode());
        let calls: Arc<StdMutex<Vec<(PersistSessionProfilePatch, Option<String>)>>> = Arc::new(StdMutex::new(vec![]));
        let calls2 = calls.clone();
        let notifies = Arc::new(StdMutex::new(0usize));
        let n2 = notifies.clone();
        setModeHooks(Some(ModeHooks {
            persistSessionProfile: Arc::new(move |patch, sid| {
                calls2.lock().unwrap().push((patch.clone(), sid.map(str::to_string)));
                true
            }),
            notifySwarmEnabled: Some(Arc::new(move || *n2.lock().unwrap() += 1)),
        }));
        // Turning plan off marks pending and persists planMode:false.
        store.set_plan_mode(false);
        assert!(!store.plan_mode());
        assert!(store.snapshot().pendingPlanBySession.get("s1").is_some());
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(calls.lock().unwrap()[0].0.planMode, Some(false));
        assert_eq!(shared.0.lock().unwrap().get(STORAGE_KEY_PLAN_ARMED).map(String::as_str), Some("{}"));

        // Swarm on turns tower/spec/hello off, saves tower and swarm maps, marks pending.
        store.set_spec_mode(true);
        store.set_tower_mode(true, Some("base".into()));
        assert!(store.tower_mode());
        let last_patch = calls.lock().unwrap().last().unwrap().0.clone();
        assert_eq!(last_patch.towerMode, Some(true));
        assert_eq!(last_patch.towerBase.as_deref(), Some("base"));
        assert_eq!(last_patch.swarmMode, Some(false));
        assert_eq!(last_patch.planMode, Some(false));
        assert_eq!(shared.0.lock().unwrap().get(STORAGE_KEY_TOWER_MODE).map(String::as_str), Some(r#"{"s1":true}"#));
        store.set_swarm_mode(true);
        assert!(store.swarm_mode());
        assert!(!store.tower_mode());
        assert!(!store.hello_world_mode());
        assert!(store.snapshot().pendingTowerBySession.get("s1").is_some());
        assert!(store.snapshot().pendingSwarmBySession.get("s1").is_some());
        assert_eq!(shared.0.lock().unwrap().get(STORAGE_KEY_SWARM_MODE).map(String::as_str), Some(r#"{"s1":true}"#));
        store.set_hello_world_mode(true, Some("manual"), Some("task"));
        assert_eq!(calls.lock().unwrap().last().unwrap().0.helloWorldMode, Some(serde_json::json!({"enabled": true, "trigger": "manual", "task": "task"})));
        store.toggle_swarm_mode();
        assert!(*notifies.lock().unwrap() >= 1usize);
        store.set_goal_mode(true);
        assert!(store.goal_mode());
        assert_eq!(shared.0.lock().unwrap().get(STORAGE_KEY_GOAL_MODE).map(String::as_str), Some(r#"{"s1":true}"#));
        setModeHooks(None);
        reset_sessions_store();
    }

    #[core::prelude::v1::test]
    fn default_hook_returns_true_and_switching_plan_off_calls_tower_off() {
        let _guard = test_guard();
        set_active_session_id(None);
        let (store, _) = store_with(&[]);
        assert!(store.set_spec_mode(true));
        assert!(store.set_hello_world_mode(true, None, None));
        assert!(store.set_tower_mode(false, None));
        assert!(store.set_hello_world_mode(false, None, None));
        // Draft spec/tower/hello all cleared when enabling another exclusive mode.
        store.set_tower_mode(true, Some("b".into()));
        store.set_spec_mode(true);
        assert!(!store.tower_mode());
        assert_eq!(store.snapshot().draftModes.towerBase, None);
        store.set_swarm_mode(true);
        assert!(!store.spec_mode());
        store.set_plan_mode(true);
        // Draft setPlanMode only clears towerMode; swarmMode stays true.
        assert!(store.swarm_mode());
        store.set_hello_world_mode(true, None, None);
        assert!(store.hello_world_mode());
        assert!(store.plan_mode());
        assert!(!store.swarm_mode());
    }
}
