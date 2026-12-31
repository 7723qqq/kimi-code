//! Port of `packages/app-client/src/stores/models.ts` (313 lines).
//!
//! Full state store for models, providers, host catalogs, skills caches and
//! recent-model persistence. API calls go through the real `getKimiWebApi` /
//! `getDeviceApi` client deps.
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    non_snake_case,
    non_upper_case_globals
)]

use crate::prelude::*;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/models.ts";
pub const TS_LINES: usize = 313;

pub const TS_FUNCTIONS: &[&str] = &["modelsStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("SkillsRequest", "type"), ("modelsStore", "function")];

pub const RECENT_MODELS_HISTORY_LIMIT: usize = 20;
pub const RECENT_MODELS_STORAGE_KEY: &str = "kimi-web.recent-models";

pub type AppModel = Value;
pub type AppProvider = Value;
pub type AppSkill = Value;
pub type AppCatalogProvider = Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadRequestOptions {
    pub background: bool,
    pub signal: Option<AbortSignal>,
}

#[derive(Clone, Debug, Default)]
pub struct AbortSignal {
    aborted: Arc<AtomicBool>,
}

impl AbortSignal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
    }

    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }
}

impl PartialEq for AbortSignal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.aborted, &other.aborted)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CatalogState {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

impl CatalogState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Loading => "loading",
            Self::Ready => "ready",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkillsRequest {
    pub id: u64,
    pub signal: Option<AbortSignal>,
}

pub trait ModelsStringStorage: StringStorage + Send {}
impl<T: StringStorage + Send> ModelsStringStorage for T {}

pub type SharedModelsStorage = Arc<Mutex<Box<dyn ModelsStringStorage>>>;

#[derive(Default)]
pub struct MemoryModelsStorage {
    data: HashMap<String, String>,
}

impl MemoryModelsStorage {
    pub fn new() -> Self {
        Self::default()
    }
}

impl StringStorage for MemoryModelsStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
        Ok(self.data.get(key).cloned())
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
        self.data.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn remove_item(&mut self, key: &str) -> Result<(), ()> {
        self.data.remove(key);
        Ok(())
    }
}

fn global_models_storage() -> SharedModelsStorage {
    static STORAGE: OnceLock<SharedModelsStorage> = OnceLock::new();
    STORAGE
        .get_or_init(|| {
            #[cfg(test)]
            let storage: Box<dyn ModelsStringStorage> = Box::new(MemoryModelsStorage::new());
            #[cfg(not(test))]
            let storage: Box<dyn ModelsStringStorage> = Box::new(crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage::shared());
            Arc::new(Mutex::new(storage))
        })
        .clone()
}

pub fn set_global_models_storage(storage: Box<dyn ModelsStringStorage>) {
    *global_models_storage().lock().unwrap() = storage;
}

fn storage_get(storage: &SharedModelsStorage, key: &str) -> Option<String> {
    let guard = storage.lock().unwrap();
    safe_get_string(&**guard, key)
}

fn storage_set(storage: &SharedModelsStorage, key: &str, value: &str) {
    let mut guard = storage.lock().unwrap();
    safe_set_string(&mut **guard, key, value);
}

pub fn load_recent_models_from(storage: &SharedModelsStorage) -> Vec<String> {
    let Some(raw) = storage_get(storage, RECENT_MODELS_STORAGE_KEY) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    match value {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn save_recent_models_to(storage: &SharedModelsStorage, ids: &[String]) {
    let serialized = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
    storage_set(storage, RECENT_MODELS_STORAGE_KEY, &serialized);
}

#[derive(Default)]
struct ModelsState {
    models: Vec<AppModel>,
    recent_model_ids: Vec<String>,
    providers: Vec<AppProvider>,
    skills_by_session: HashMap<String, Vec<AppSkill>>,
    skills_by_workspace: HashMap<String, Vec<AppSkill>>,
    skills_fetched_by_session: HashSet<String>,
    skills_fetched_by_workspace: HashSet<String>,
    skills_fetch_inflight_session: HashMap<String, SkillsRequest>,
    skills_fetch_inflight_workspace: HashMap<String, SkillsRequest>,
    draft_model: Option<String>,
    default_model: Option<String>,
    models_ready: bool,
    active_host_id: Option<String>,
    models_by_host: HashMap<String, Vec<AppModel>>,
    default_model_by_host: HashMap<String, Option<String>>,
    providers_by_host: HashMap<String, Vec<AppProvider>>,
    catalog_providers: Vec<AppCatalogProvider>,
    catalog_state: CatalogState,
    next_request_id: u64,
}

#[derive(Clone)]
pub struct ModelsStore {
    state: Arc<Mutex<ModelsState>>,
    storage: SharedModelsStorage,
}

fn preset_catalog_ids() -> HashSet<&'static str> {
    let presets = &crate::packages::app_core::src::lib::provider_presets::PROVIDER_PRESETS;
    let mut ids = HashSet::new();
    for preset in presets.iter() {
        ids.insert(preset.catalog_id);
        for id in preset.catalog_ids.iter() {
            ids.insert(*id);
        }
    }
    ids
}

fn parse_list(value: Value) -> Result<Vec<Value>, String> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err("expected array response".into()),
    }
}

impl ModelsStore {
    pub fn with_storage(storage: SharedModelsStorage) -> Self {
        let recent_model_ids = load_recent_models_from(&storage);
        let state = ModelsState {
            recent_model_ids,
            ..Default::default()
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            storage,
        }
    }

    pub fn new() -> Self {
        Self::with_storage(global_models_storage())
    }

    pub fn models(&self) -> Vec<AppModel> {
        self.state.lock().unwrap().models.clone()
    }

    pub fn recent_model_ids(&self) -> Vec<String> {
        self.state.lock().unwrap().recent_model_ids.clone()
    }

    pub fn providers(&self) -> Vec<AppProvider> {
        self.state.lock().unwrap().providers.clone()
    }

    pub fn draft_model(&self) -> Option<String> {
        self.state.lock().unwrap().draft_model.clone()
    }

    pub fn default_model(&self) -> Option<String> {
        self.state.lock().unwrap().default_model.clone()
    }

    pub fn models_ready(&self) -> bool {
        self.state.lock().unwrap().models_ready
    }

    pub fn has_models(&self) -> bool {
        !self.state.lock().unwrap().models.is_empty()
    }

    pub fn active_host_id(&self) -> Option<String> {
        self.state.lock().unwrap().active_host_id.clone()
    }

    pub fn models_by_host(&self) -> HashMap<String, Vec<AppModel>> {
        self.state.lock().unwrap().models_by_host.clone()
    }

    pub fn default_model_by_host(&self) -> HashMap<String, Option<String>> {
        self.state.lock().unwrap().default_model_by_host.clone()
    }

    pub fn providers_by_host(&self) -> HashMap<String, Vec<AppProvider>> {
        self.state.lock().unwrap().providers_by_host.clone()
    }

    pub fn active_models(&self) -> Vec<AppModel> {
        let state = self.state.lock().unwrap();
        match &state.active_host_id {
            None => state.models.clone(),
            Some(host_id) => state
                .models_by_host
                .get(host_id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn active_default_model(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        match &state.active_host_id {
            None => state.default_model.clone(),
            Some(host_id) => state
                .default_model_by_host
                .get(host_id)
                .cloned()
                .unwrap_or(None),
        }
    }

    pub fn active_providers(&self) -> Vec<AppProvider> {
        let state = self.state.lock().unwrap();
        match &state.active_host_id {
            None => state.providers.clone(),
            Some(host_id) => state
                .providers_by_host
                .get(host_id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn catalog_providers(&self) -> Vec<AppCatalogProvider> {
        self.state.lock().unwrap().catalog_providers.clone()
    }

    pub fn catalog_state(&self) -> CatalogState {
        self.state.lock().unwrap().catalog_state
    }

    pub fn skills_by_session(&self) -> HashMap<String, Vec<AppSkill>> {
        self.state.lock().unwrap().skills_by_session.clone()
    }

    pub fn skills_by_workspace(&self) -> HashMap<String, Vec<AppSkill>> {
        self.state.lock().unwrap().skills_by_workspace.clone()
    }

    pub fn skills_fetched_by_session(&self) -> HashSet<String> {
        self.state.lock().unwrap().skills_fetched_by_session.clone()
    }

    pub fn skills_fetched_by_workspace(&self) -> HashSet<String> {
        self.state
            .lock()
            .unwrap()
            .skills_fetched_by_workspace
            .clone()
    }

    pub fn load_catalog_providers(&self) -> bool {
        {
            let mut state = self.state.lock().unwrap();
            if state.catalog_state == CatalogState::Loading {
                return false;
            }
            state.catalog_state = CatalogState::Loading;
        }
        let result = crate::packages::app_client::src::client::deps::get_kimi_web_api()
            .and_then(|api| api.call("listCatalogProviders", &serde_json::json!([])))
            .and_then(parse_list);
        match result {
            Ok(items) => {
                let presets = preset_catalog_ids();
                let filtered: Vec<Value> = items
                    .into_iter()
                    .filter(|item| {
                        item.get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| presets.contains(id))
                    })
                    .collect();
                let mut state = self.state.lock().unwrap();
                state.catalog_providers = filtered;
                state.catalog_state = CatalogState::Ready;
                true
            }
            Err(_) => {
                let mut state = self.state.lock().unwrap();
                state.catalog_state = CatalogState::Error;
                false
            }
        }
    }

    pub fn resolve_send_model(
        &self,
        session_model: Option<&str>,
        include_draft: bool,
    ) -> Option<String> {
        let draft = if include_draft {
            self.state.lock().unwrap().draft_model.clone()
        } else {
            None
        };
        let active_models = self.active_models();
        let default_model = self.active_default_model();
        let pairs: Vec<(&str, &str)> = active_models
            .iter()
            .filter_map(|model| {
                let id = model.get("id")?.as_str()?;
                let name = model.get("model")?.as_str()?;
                Some((id, name))
            })
            .collect();
        crate::packages::app_client::src::lib::chat_gate::resolve_chat_model(
            session_model,
            draft.as_deref(),
            default_model.as_deref(),
            &pairs,
        )
    }

    pub fn set_active_host(&self, host_id: Option<String>) {
        self.state.lock().unwrap().active_host_id = host_id;
    }

    pub fn apply_host_catalog(&self, host_id: &str, models: Vec<Value>, providers: Vec<Value>, default_model: Option<String>) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.models_by_host.insert(host_id.into(), models);
        state.providers_by_host.insert(host_id.into(), providers);
        state.default_model_by_host.insert(host_id.into(), default_model);
    }

    pub fn load_host_catalog(&self, host_id: &str) -> Result<(), String> {
        let api = crate::packages::app_client::src::client::deps::get_device_api(Some(host_id))?;
        let list = parse_list(api.call("listModels", &serde_json::json!([]))?)?;
        let config = api.call("getConfig", &serde_json::json!([]))?;
        let providers = api
            .call("listProviders", &serde_json::json!([]))
            .and_then(parse_list)
            .unwrap_or_default();
        let default_model = config
            .get("defaultModel")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut state = self.state.lock().unwrap();
        state.models_by_host.insert(host_id.to_string(), list);
        state
            .default_model_by_host
            .insert(host_id.to_string(), default_model);
        state
            .providers_by_host
            .insert(host_id.to_string(), providers);
        Ok(())
    }

    pub fn set_host_default_model(&self, host_id: &str, id: Option<String>) {
        self.state
            .lock()
            .unwrap()
            .default_model_by_host
            .insert(host_id.to_string(), id);
    }

    pub fn remove_hosts(&self, host_ids: &[String]) {
        if host_ids.is_empty() {
            return;
        }
        let removed: HashSet<&str> = host_ids.iter().map(String::as_str).collect();
        let mut state = self.state.lock().unwrap();
        if state
            .active_host_id
            .as_deref()
            .is_some_and(|id| removed.contains(id))
        {
            state.active_host_id = None;
        }
        let mut models_changed = false;
        for host_id in &removed {
            if state.models_by_host.remove(*host_id).is_some() {
                models_changed = true;
            }
        }
        let _ = models_changed;
        let mut defaults_changed = false;
        for host_id in &removed {
            if state.default_model_by_host.remove(*host_id).is_some() {
                defaults_changed = true;
            }
        }
        let _ = defaults_changed;
        if host_ids
            .iter()
            .any(|host_id| state.providers_by_host.contains_key(host_id))
        {
            state
                .providers_by_host
                .retain(|host_id, _| !removed.contains(host_id.as_str()));
        }
    }

    pub fn set_models(&self, next: Vec<AppModel>) {
        self.state.lock().unwrap().models = next;
    }

    pub fn set_providers(&self, next: Vec<AppProvider>) {
        self.state.lock().unwrap().providers = next;
    }

    pub fn set_draft_model(&self, id: Option<String>) {
        self.state.lock().unwrap().draft_model = id;
    }

    pub fn set_default_model(&self, id: Option<String>) {
        self.state.lock().unwrap().default_model = id;
    }

    pub fn set_models_ready(&self, ready: bool) {
        self.state.lock().unwrap().models_ready = ready;
    }

    pub fn set_skills_for_session(&self, session_id: &str, list: Vec<AppSkill>) {
        self.state
            .lock()
            .unwrap()
            .skills_by_session
            .insert(session_id.to_string(), list);
    }

    pub fn set_skills_for_workspace(&self, workspace_id: &str, list: Vec<AppSkill>) {
        self.state
            .lock()
            .unwrap()
            .skills_by_workspace
            .insert(workspace_id.to_string(), list);
    }

    pub fn invalidate_skills_for_session(&self, session_id: &str) {
        let mut state = self.state.lock().unwrap();
        state.skills_fetch_inflight_session.remove(session_id);
        state.skills_by_session.remove(session_id);
        state.skills_fetched_by_session.remove(session_id);
    }

    pub fn invalidate_skills_for_workspace(&self, workspace_id: &str) {
        let mut state = self.state.lock().unwrap();
        state.skills_fetch_inflight_workspace.remove(workspace_id);
        state.skills_by_workspace.remove(workspace_id);
        state.skills_fetched_by_workspace.remove(workspace_id);
    }

    pub fn note_recent_model(&self, model_id: &str, previous_model_id: Option<&str>) {
        if model_id.is_empty() {
            return;
        }
        let mut prioritized: Vec<String> = Vec::new();
        for id in [Some(model_id), previous_model_id].into_iter().flatten() {
            if !id.is_empty() && !prioritized.iter().any(|existing| existing == id) {
                prioritized.push(id.to_string());
            }
        }
        let next: Vec<String> = {
            let state = self.state.lock().unwrap();
            let mut combined = prioritized.clone();
            for id in &state.recent_model_ids {
                if !prioritized.iter().any(|existing| existing == id) {
                    combined.push(id.clone());
                }
            }
            combined.truncate(RECENT_MODELS_HISTORY_LIMIT);
            combined
        };
        self.state.lock().unwrap().recent_model_ids = next.clone();
        save_recent_models_to(&self.storage, &next);
    }

    pub fn refresh_recent_models(&self) {
        let recent = load_recent_models_from(&self.storage);
        self.state.lock().unwrap().recent_model_ids = recent;
    }

    fn options_param(options: Option<&ReadRequestOptions>) -> Option<Value> {
        options.map(|opts| serde_json::json!({ "background": opts.background }))
    }

    pub fn load_skills_for_session(
        &self,
        session_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> bool {
        if options
            .and_then(|opts| opts.signal.as_ref())
            .is_some_and(AbortSignal::aborted)
        {
            return false;
        }
        let request = {
            let mut state = self.state.lock().unwrap();
            if let Some(existing) = state.skills_fetch_inflight_session.get(session_id) {
                let existing_aborted = existing.signal.as_ref().is_some_and(AbortSignal::aborted);
                let same_signal = existing.signal.is_none()
                    || existing.signal.as_ref() == options.and_then(|o| o.signal.as_ref());
                if !existing_aborted && same_signal {
                    return false;
                }
            }
            state.next_request_id += 1;
            let request = SkillsRequest {
                id: state.next_request_id,
                signal: options.and_then(|opts| opts.signal.clone()),
            };
            state
                .skills_fetch_inflight_session
                .insert(session_id.to_string(), request.clone());
            state.skills_fetched_by_session.remove(session_id);
            request
        };
        let params = match Self::options_param(options) {
            Some(opts) => serde_json::json!([session_id, opts]),
            None => serde_json::json!([session_id]),
        };
        let mut cancelled = false;
        let outcome = crate::packages::app_client::src::client::deps::get_kimi_web_api()
            .and_then(|api| api.call("listSkills", &params))
            .and_then(parse_list);
        let succeeded = match outcome {
            Ok(list) => {
                let aborted = request.signal.as_ref().is_some_and(AbortSignal::aborted);
                let still_current = {
                    let state = self.state.lock().unwrap();
                    state
                        .skills_fetch_inflight_session
                        .get(session_id)
                        .is_some_and(|current| current.id == request.id)
                };
                if aborted || !still_current {
                    false
                } else {
                    self.set_skills_for_session(session_id, list);
                    true
                }
            }
            Err(error) => {
                cancelled = error == "AbortError";
                false
            }
        };
        let mut state = self.state.lock().unwrap();
        let still_current = state
            .skills_fetch_inflight_session
            .get(session_id)
            .is_some_and(|current| current.id == request.id);
        if still_current {
            state.skills_fetch_inflight_session.remove(session_id);
            let aborted = request.signal.as_ref().is_some_and(AbortSignal::aborted);
            if !aborted && !cancelled {
                state
                    .skills_fetched_by_session
                    .insert(session_id.to_string());
            }
        }
        succeeded
    }

    pub fn load_skills_for_workspace(
        &self,
        workspace_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> bool {
        if options
            .and_then(|opts| opts.signal.as_ref())
            .is_some_and(AbortSignal::aborted)
        {
            return false;
        }
        let request = {
            let mut state = self.state.lock().unwrap();
            if let Some(existing) = state.skills_fetch_inflight_workspace.get(workspace_id) {
                let existing_aborted = existing.signal.as_ref().is_some_and(AbortSignal::aborted);
                let same_signal = existing.signal.is_none()
                    || existing.signal.as_ref() == options.and_then(|o| o.signal.as_ref());
                if !existing_aborted && same_signal {
                    return false;
                }
            }
            state.next_request_id += 1;
            let request = SkillsRequest {
                id: state.next_request_id,
                signal: options.and_then(|opts| opts.signal.clone()),
            };
            state
                .skills_fetch_inflight_workspace
                .insert(workspace_id.to_string(), request.clone());
            state.skills_fetched_by_workspace.remove(workspace_id);
            request
        };
        let params = match Self::options_param(options) {
            Some(opts) => serde_json::json!([workspace_id, opts]),
            None => serde_json::json!([workspace_id]),
        };
        let mut cancelled = false;
        let outcome = crate::packages::app_client::src::client::deps::get_kimi_web_api()
            .and_then(|api| api.call("listSkillsForWorkspace", &params))
            .and_then(parse_list);
        let succeeded = match outcome {
            Ok(list) => {
                let aborted = request.signal.as_ref().is_some_and(AbortSignal::aborted);
                let still_current = {
                    let state = self.state.lock().unwrap();
                    state
                        .skills_fetch_inflight_workspace
                        .get(workspace_id)
                        .is_some_and(|current| current.id == request.id)
                };
                if aborted || !still_current {
                    false
                } else {
                    self.set_skills_for_workspace(workspace_id, list);
                    true
                }
            }
            Err(error) => {
                cancelled = error == "AbortError";
                false
            }
        };
        let mut state = self.state.lock().unwrap();
        let still_current = state
            .skills_fetch_inflight_workspace
            .get(workspace_id)
            .is_some_and(|current| current.id == request.id);
        if still_current {
            state.skills_fetch_inflight_workspace.remove(workspace_id);
            let aborted = request.signal.as_ref().is_some_and(AbortSignal::aborted);
            if !aborted && !cancelled {
                state
                    .skills_fetched_by_workspace
                    .insert(workspace_id.to_string());
            }
        }
        succeeded
    }
}

pub fn models_store() -> ModelsStore {
    use_models_store()
}

fn global_models_store() -> &'static Mutex<Option<ModelsStore>> {
    static STORE: OnceLock<Mutex<Option<ModelsStore>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

pub fn use_models_store() -> ModelsStore {
    let mut guard = global_models_store().lock().unwrap();
    if guard.is_none() {
        *guard = Some(ModelsStore::new());
    }
    guard.as_ref().unwrap().clone()
}

pub fn reset_models_store_for_tests() {
    *global_models_store().lock().unwrap() = None;
}

/// The models store is process-wide and is reset by the models *and* hosts
/// suites, so every test touching it shares this one lock.
#[cfg(test)]
pub fn models_store_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn modelsStore() -> ModelsStore {
    models_store()
}

pub fn useModelsStore() -> ModelsStore {
    use_models_store()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::client::deps::{
        set_kimi_client_deps, HostRoutingControls, KimiClientDeps, KimiWebApi,
    };
    use serde_json::json;
    use std::cell::RefCell;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    thread_local! {
        static ABORT_DURING: RefCell<Option<AbortSignal>> = const { RefCell::new(None) };
    }

    struct MockApi {
        calls: Mutex<Vec<(String, Value)>>,
        handler: Box<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>,
    }

    impl KimiWebApi for MockApi {
        fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((method.to_string(), params.clone()));
            (self.handler)(method, params)
        }
    }

    struct Routing(Arc<dyn KimiWebApi>);

    impl HostRoutingControls for Routing {
        fn device_api(&self, _host_id: Option<&str>) -> Option<Arc<dyn KimiWebApi>> {
            Some(self.0.clone())
        }
    }

    fn install_api<F>(handler: F) -> Arc<MockApi>
    where
        F: Fn(&str, &Value) -> Result<Value, String> + Send + Sync + 'static,
    {
        let api = Arc::new(MockApi {
            calls: Mutex::new(Vec::new()),
            handler: Box::new(handler),
        });
        let shared: Arc<dyn KimiWebApi> = api.clone();
        let for_api = shared.clone();
        set_kimi_client_deps(KimiClientDeps {
            api: Box::new(move || Ok(for_api.clone())),
            t: Box::new(|key, _| key.to_string()),
            host_routing: Some(Box::new(Routing(shared))),
            locale: None,
        });
        api
    }

    fn storage_with_recent(ids: Option<Value>) -> SharedModelsStorage {
        let mut memory = MemoryModelsStorage::new();
        if let Some(value) = ids {
            memory
                .set_item(RECENT_MODELS_STORAGE_KEY, &value.to_string())
                .unwrap();
        }
        Arc::new(Mutex::new(Box::new(memory) as Box<dyn ModelsStringStorage>))
    }

    #[core::prelude::v1::test]
    fn store_flows_for_catalog_hosts_models_and_recent_ids() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _models_guard = crate::packages::app_client::src::stores::models::models_store_test_lock();
        let api = install_api(|method, params| match method {
            "listCatalogProviders" => Ok(json!([
                { "id": "kimi-for-coding", "name": "Kimi" },
                { "id": "not-a-preset", "name": "Other" },
                { "id": "kimi-code-plan-cn", "name": "CN" }
            ])),
            "listModels" => Ok(json!([{ "id": "m1", "model": "kimi-k1" }])),
            "getConfig" => Ok(json!({ "defaultModel": "m1" })),
            "listProviders" => Err("providers offline".into()),
            _ => Err(format!("unexpected {method} {params}")),
        });
        let storage = storage_with_recent(Some(json!(["old", 42, "keep"])));
        let store = ModelsStore::with_storage(storage.clone());
        assert_eq!(store.recent_model_ids(), vec!["old", "keep"]);

        assert_eq!(store.catalog_state(), CatalogState::Idle);
        assert!(store.load_catalog_providers());
        let catalog = store.catalog_providers();
        assert_eq!(catalog.len(), 2);
        assert_eq!(store.catalog_state(), CatalogState::Ready);
        assert!(api
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|(name, params)| name == "listCatalogProviders" && params == &json!([])));

        assert!(store.load_host_catalog("h1").is_ok());
        assert_eq!(
            store
                .models_by_host()
                .get("h1")
                .cloned()
                .unwrap_or_default(),
            vec![json!({ "id": "m1", "model": "kimi-k1" })]
        );
        assert_eq!(
            store
                .default_model_by_host()
                .get("h1")
                .cloned()
                .flatten()
                .as_deref(),
            Some("m1")
        );
        assert_eq!(
            store
                .providers_by_host()
                .get("h1")
                .cloned()
                .unwrap_or_default(),
            Vec::<Value>::new()
        );

        store.set_active_host(Some("h1".into()));
        assert_eq!(
            store.active_models(),
            vec![json!({ "id": "m1", "model": "kimi-k1" })]
        );
        assert_eq!(store.active_default_model().as_deref(), Some("m1"));
        assert!(store.active_providers().is_empty());

        store.set_active_host(None);
        store.set_models(vec![json!({ "id": "g1", "model": "global-model" })]);
        store.set_default_model(Some("g1".into()));
        store.set_draft_model(Some("g1".into()));
        store.set_models_ready(true);
        assert!(store.has_models());
        assert!(store.models_ready());
        assert_eq!(
            store.resolve_send_model(Some("g1"), false).as_deref(),
            Some("g1")
        );
        assert_eq!(
            store.resolve_send_model(Some("missing"), true).as_deref(),
            Some("g1")
        );
        assert_eq!(
            store.resolve_send_model(Some("missing"), false).as_deref(),
            Some("g1")
        );
        store.set_default_model(None);
        assert_eq!(store.resolve_send_model(Some("missing"), false), None);
        assert_eq!(
            store.resolve_send_model(Some("missing"), true).as_deref(),
            Some("g1")
        );

        store.set_active_host(Some("h1".into()));
        store.set_host_default_model("h1", Some("m2".into()));
        assert_eq!(store.active_default_model().as_deref(), Some("m2"));
        store.remove_hosts(&["h1".into()]);
        assert_eq!(store.active_host_id(), None);
        assert!(!store.models_by_host().contains_key("h1"));
        assert!(!store.default_model_by_host().contains_key("h1"));
        assert!(!store.providers_by_host().contains_key("h1"));

        store.note_recent_model("a", None);
        store.note_recent_model("b", Some("a"));
        store.note_recent_model("", Some("x"));
        assert_eq!(store.recent_model_ids(), vec!["b", "a", "old", "keep"]);
        for i in 0..25 {
            store.note_recent_model(&format!("m{i}"), None);
        }
        let expected = store.recent_model_ids();
        assert_eq!(expected.len(), RECENT_MODELS_HISTORY_LIMIT);
        assert_eq!(expected[0], "m24");
        let raw = storage_get(&storage, RECENT_MODELS_STORAGE_KEY).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&raw).unwrap(),
            json!(expected)
        );

        let invalid = storage_with_recent(Some(json!({ "bad": true })));
        assert!(load_recent_models_from(&invalid).is_empty());
        reset_models_store_for_tests();
        let singleton = use_models_store();
        store.set_models(vec![json!({ "id": "x", "model": "y" })]);
        assert_ne!(singleton.models(), store.models());
    }

    #[core::prelude::v1::test]
    fn skills_loading_dedup_invalidation_abort_and_errors() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _models_guard = crate::packages::app_client::src::stores::models::models_store_test_lock();
        static NESTED_RESULT: Mutex<Option<bool>> = Mutex::new(None);
        static HOLDER: Mutex<Option<ModelsStore>> = Mutex::new(None);
        *NESTED_RESULT.lock().unwrap() = None;
        *HOLDER.lock().unwrap() = None;
        let counter = Arc::new(Mutex::new(0usize));
        let counter_handler = counter.clone();
        let api = install_api(move |method, params| {
            let id = params.get(0).and_then(Value::as_str).unwrap_or("");
            match (method, id) {
                ("listSkills", "s1") => Ok(json!([{ "name": "review" }])),
                ("listSkills", "loop") => {
                    *counter_handler.lock().unwrap() += 1;
                    let nested = HOLDER
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|store| store.load_skills_for_session("loop", None))
                        .unwrap_or(false);
                    *NESTED_RESULT.lock().unwrap() = Some(nested);
                    Ok(json!([{ "name": "looped" }]))
                }
                ("listSkills", "abort-during") => {
                    ABORT_DURING.with(|cell| {
                        if let Some(signal) = cell.borrow().as_ref() {
                            signal.abort();
                        }
                    });
                    Ok(json!([{ "name": "never" }]))
                }
                ("listSkills", "err-abort") => Err("AbortError".into()),
                ("listSkills", "err-other") => Err("boom".into()),
                ("listSkills", "mid-invalidate") => {
                    if let Some(store) = HOLDER.lock().unwrap().as_ref() {
                        store.invalidate_skills_for_session("mid-invalidate");
                    }
                    Ok(json!([{ "name": "dropped" }]))
                }
                ("listSkills", "cached") => Ok(json!([{ "name": "cached-skill" }])),
                ("listSkillsForWorkspace", "w1") => Ok(json!([{ "name": "workspace-skill" }])),
                ("listSkillsForWorkspace", "werr") => Err("boom".into()),
                _ => Err(format!("unexpected {method} {id}")),
            }
        });
        let store = ModelsStore::with_storage(storage_with_recent(None));
        *HOLDER.lock().unwrap() = Some(store.clone());

        let opts = ReadRequestOptions {
            background: false,
            signal: None,
        };
        assert!(store.load_skills_for_session("s1", Some(&opts)));
        assert_eq!(
            store
                .skills_by_session()
                .get("s1")
                .cloned()
                .unwrap_or_default(),
            vec![json!({ "name": "review" })]
        );
        assert!(store.skills_fetched_by_session().contains("s1"));
        let call = api
            .calls
            .lock()
            .unwrap()
            .iter()
            .find(|(m, _)| m == "listSkills")
            .cloned()
            .unwrap();
        assert_eq!(call.1, json!(["s1", { "background": false }]));

        assert!(store.load_skills_for_session("loop", None));
        assert_eq!(*counter.lock().unwrap(), 1);
        assert_eq!(*NESTED_RESULT.lock().unwrap(), Some(false));
        assert_eq!(
            store
                .skills_by_session()
                .get("loop")
                .cloned()
                .unwrap_or_default(),
            vec![json!({ "name": "looped" })]
        );

        store.invalidate_skills_for_session("s1");
        assert!(!store.skills_by_session().contains_key("s1"));
        assert!(!store.skills_fetched_by_session().contains("s1"));
        store.load_skills_for_session("cached", None);
        assert!(store.skills_fetched_by_session().contains("cached"));
        assert!(!store.load_skills_for_session("mid-invalidate", None));
        assert!(!store.skills_by_session().contains_key("mid-invalidate"));
        assert!(!store.skills_fetched_by_session().contains("mid-invalidate"));

        let pre = AbortSignal::new();
        pre.abort();
        let before = api.calls.lock().unwrap().len();
        assert!(!store.load_skills_for_session(
            "s1",
            Some(&ReadRequestOptions {
                background: true,
                signal: Some(pre)
            })
        ));
        assert_eq!(api.calls.lock().unwrap().len(), before);

        let during = AbortSignal::new();
        ABORT_DURING.with(|cell| *cell.borrow_mut() = Some(during.clone()));
        assert!(!store.load_skills_for_session(
            "abort-during",
            Some(&ReadRequestOptions {
                background: true,
                signal: Some(during)
            })
        ));
        ABORT_DURING.with(|cell| *cell.borrow_mut() = None);
        assert!(!store.skills_by_session().contains_key("abort-during"));
        assert!(!store.skills_fetched_by_session().contains("abort-during"));

        assert!(!store.load_skills_for_session("err-abort", None));
        assert!(!store.skills_fetched_by_session().contains("err-abort"));
        assert!(!store.load_skills_for_session("err-other", None));
        assert!(store.skills_fetched_by_session().contains("err-other"));

        assert!(store.load_skills_for_workspace("w1", None));
        assert_eq!(
            store
                .skills_by_workspace()
                .get("w1")
                .cloned()
                .unwrap_or_default(),
            vec![json!({ "name": "workspace-skill" })]
        );
        assert!(store.skills_fetched_by_workspace().contains("w1"));
        assert!(!store.load_skills_for_workspace("werr", None));
        assert!(store.skills_fetched_by_workspace().contains("werr"));
        store.invalidate_skills_for_workspace("w1");
        assert!(!store.skills_by_workspace().contains_key("w1"));
        assert!(!store.skills_fetched_by_workspace().contains("w1"));

        *HOLDER.lock().unwrap() = None;
    }
}
