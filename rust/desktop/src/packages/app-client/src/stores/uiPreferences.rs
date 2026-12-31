//! Port of `packages/app-client/src/stores/uiPreferences.ts`.
//!
//! The TS store wires the app-core `uiPreferences` engine to the daemon API.
//! Rust keeps that orchestration over the ported `UiPrefSync` engine with an
//! injectable API: buffered events while loading, flush scheduling, settle and
//! requeue rules, and the legacy-import path.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

use crate::packages::app_core::src::lib::ui_preferences::{
    ui_pref_err_kind, UiPrefErrKind, UiPrefEventOutcome, UiPrefSync,
};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/uiPreferences.ts";
pub const TS_LINES: usize = 158;

pub const TS_FUNCTIONS: &[&str] = &["setUiPreferencesHooks", "uiPreferencesStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UiPreferencesHooks", "interface"),
    ("setUiPreferencesHooks", "function"),
    ("uiPreferencesStore", "function"),
];

pub const UI_PREFERENCES_IMPORT_VERSION: i64 = 2;

pub type OperationFailureHook = std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>;
fn operation_failure_hook() -> &'static std::sync::Mutex<Option<OperationFailureHook>> {
    static HOOK: std::sync::OnceLock<std::sync::Mutex<Option<OperationFailureHook>>> = std::sync::OnceLock::new();
    HOOK.get_or_init(|| std::sync::Mutex::new(None))
}
pub fn install_operation_failure_hook(hook: Option<OperationFailureHook>) {
    *operation_failure_hook().lock().unwrap_or_else(|error| error.into_inner()) = hook;
}
fn report_operation_failure(operation: &str, error: &UiPreferencesLoadError) {
    let hook = operation_failure_hook().lock().unwrap_or_else(|error| error.into_inner()).clone();
    if let Some(hook) = hook {
        let message = match error { UiPreferencesLoadError::Api { message, .. } | UiPreferencesLoadError::Network { message, .. } | UiPreferencesLoadError::Other(message) => message };
        hook(operation, message);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiPreferencesHooks {
    pub has_operation_failure: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BufferedEvent {
    pub revision: i64,
    pub changed: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiPreferencesLoadError {
    Api { code: i64, message: String },
    Network { status: Option<f64>, message: String },
    Other(String),
}

/// TS `isNotFound` / `isUnreachable` over the daemon error shapes.
pub fn is_not_found(error: &UiPreferencesLoadError) -> bool {
    match error {
        UiPreferencesLoadError::Api { code, .. } => *code == 404,
        UiPreferencesLoadError::Network { status, .. } => *status == Some(404.0),
        UiPreferencesLoadError::Other(_) => false,
    }
}

pub fn is_unreachable(error: &UiPreferencesLoadError) -> bool {
    matches!(error, UiPreferencesLoadError::Network { status: None, .. })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiSnapshot {
    pub revision: i64,
    pub values: Map<String, Value>,
}

/// Legacy preference values eligible for the one-time import; the desktop
/// entity owns the PREF table (`Desktop::ui_pref_legacy_values`).
pub trait LegacyPreferenceSource {
    fn legacy_values(&self) -> Value;
}

#[derive(Clone, Debug, Default)]
pub struct EmptyLegacyPreferenceSource;

impl LegacyPreferenceSource for EmptyLegacyPreferenceSource {
    fn legacy_values(&self) -> Value {
        serde_json::json!({})
    }
}

pub trait UiPreferencesApi {
    fn get_ui_preferences(&mut self) -> Result<UiSnapshot, UiPreferencesLoadError>;
    fn import_ui_preferences(&mut self, legacy: &Map<String, Value>, client_id: &str) -> Result<(), UiPreferencesLoadError>;
    fn patch_ui_preferences(
        &mut self,
        ops: &[Value],
        client_id: &str,
    ) -> Result<Option<(i64, Map<String, Value>)>, UiPreferencesLoadError>;
}

#[derive(Default)]
pub struct DesktopUiPreferencesApi;

fn preference_api_error(message: String) -> UiPreferencesLoadError {
    if let Some(code) = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse::<i64>().ok()) {
        UiPreferencesLoadError::Api { code, message }
    } else if let Some(status) = message.strip_prefix("HTTP ").and_then(|rest| rest.split_whitespace().next()).and_then(|status| status.parse::<f64>().ok()) {
        UiPreferencesLoadError::Network { status: Some(status), message }
    } else if message.starts_with("connect ") || message.starts_with("read:") || message.starts_with("write:") {
        UiPreferencesLoadError::Network { status: None, message }
    } else { UiPreferencesLoadError::Other(message) }
}

fn preference_api_call(method: &str, params: Value) -> Result<Value, UiPreferencesLoadError> {
    crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call(method, &params)).map_err(preference_api_error)
}

impl UiPreferencesApi for DesktopUiPreferencesApi {
    fn get_ui_preferences(&mut self) -> Result<UiSnapshot, UiPreferencesLoadError> {
        let data = preference_api_call("getUiPreferences", serde_json::json!([]))?;
        Ok(UiSnapshot { revision: data.get("revision").and_then(Value::as_i64).ok_or_else(|| UiPreferencesLoadError::Other("getUiPreferences: missing revision".into()))?,
            values: data.get("values").and_then(Value::as_object).cloned().ok_or_else(|| UiPreferencesLoadError::Other("getUiPreferences: missing values".into()))? })
    }
    fn import_ui_preferences(&mut self, legacy: &Map<String, Value>, client_id: &str) -> Result<(), UiPreferencesLoadError> {
        preference_api_call("importUiPreferences", serde_json::json!([legacy, client_id])).map(|_| ())
    }
    fn patch_ui_preferences(&mut self, ops: &[Value], client_id: &str) -> Result<Option<(i64, Map<String, Value>)>, UiPreferencesLoadError> {
        let data = preference_api_call("patchUiPreferences", serde_json::json!([ops, client_id]))?;
        if data.is_null() { return Ok(None); }
        let revision = data.get("revision").and_then(Value::as_i64).ok_or_else(|| UiPreferencesLoadError::Other("patchUiPreferences: missing revision".into()))?;
        let changed = data.get("changed").and_then(Value::as_object).cloned().ok_or_else(|| UiPreferencesLoadError::Other("patchUiPreferences: missing changed".into()))?;
        Ok(Some((revision, changed)))
    }
}

pub fn set_ui_preferences_hooks<F>(hooks: UiPreferencesHooks, f: F) -> UiPreferencesHooks
where
    F: FnOnce(&UiPreferencesHooks),
{
    f(&hooks);
    hooks
}

pub fn ui_preferences_store<'a>(
    sync: &'a mut UiPrefSync,
    api: &'a mut dyn UiPreferencesApi,
    hooks: UiPreferencesHooks,
    client_id: &str,
    imported_version: i64,
    bound: bool,
) -> UiPreferencesStore<'a> {
    UiPreferencesStore::new(sync, api, hooks, client_id, imported_version, bound)
}

pub struct UiPreferencesStore<'a> {
    pub sync: &'a mut UiPrefSync,
    api: &'a mut dyn UiPreferencesApi,
    legacy: Option<&'a dyn LegacyPreferenceSource>,
    hooks: UiPreferencesHooks,
    client_id: String,
    imported_version: i64,
    loading: bool,
    buffered: Vec<BufferedEvent>,
    flush_scheduled: bool,
    flushing: bool,
    api_imports: Vec<Map<String, Value>>,
    pub synced: bool,
    pub live_synced: bool,
}

impl<'a> UiPreferencesStore<'a> {
    pub fn new(
        sync: &'a mut UiPrefSync,
        api: &'a mut dyn UiPreferencesApi,
        hooks: UiPreferencesHooks,
        client_id: &str,
        imported_version: i64,
        bound: bool,
    ) -> Self {
        let synced = !bound || sync.server_mode;
        Self {
            sync,
            api,
            legacy: None,
            hooks,
            client_id: client_id.to_string(),
            imported_version,
            loading: false,
            buffered: Vec::new(),
            flush_scheduled: false,
            flushing: false,
            api_imports: Vec::new(),
            synced,
            live_synced: !bound,
        }
    }

    pub fn with_legacy_source(mut self, source: &'a dyn LegacyPreferenceSource) -> Self {
        self.legacy = Some(source);
        self
    }

    /// Legacy maps already sent through `import_ui_preferences` (test probe).
    pub fn imported_values(&self) -> Vec<Map<String, Value>> {
        self.api_imports.clone()
    }

    pub fn hooks(&self) -> &UiPreferencesHooks {
        &self.hooks
    }

    pub fn pending_buffered(&self) -> usize {
        self.buffered.len()
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// TS `fetchSnapshot`: skip the legacy import when already current.
    pub fn fetch_snapshot(&mut self) -> Result<UiSnapshot, UiPreferencesLoadError> {
        let snapshot = self.api.get_ui_preferences()?;
        if self.imported_version >= UI_PREFERENCES_IMPORT_VERSION && snapshot.revision > 0 {
            return Ok(snapshot);
        }
        let use_v2_keys = self.imported_version == 1 && snapshot.revision > 0;
        let legacy = self.legacy.map(|source| source.legacy_values()).unwrap_or(Value::Null);
        let legacy = filter_legacy_keys(&legacy, use_v2_keys);
        if legacy.is_empty() {
            self.sync.mark_imported();
            return Ok(snapshot);
        }
        self.api.import_ui_preferences(&legacy, &self.client_id)?;
        self.api_imports.push(legacy.clone());
        self.sync.mark_imported();
        self.api.get_ui_preferences()
    }

    pub fn load(&mut self) {
        self.loading = true;
        match self.fetch_snapshot() {
            Ok(snapshot) => {
                self.sync.apply_snapshot(snapshot.revision, snapshot.values);
                let buffered = std::mem::take(&mut self.buffered);
                for event in buffered {
                    self.sync.apply_event(event.revision, &event.changed);
                }
            }
            Err(error) => {
                if is_not_found(&error) {
                    self.sync.fall_back_to_local();
                } else if !is_unreachable(&error) {
                    self.hooks.has_operation_failure = true;
                    report_operation_failure("loadUiPreferences", &error);
                }
            }
        }
        self.buffered.clear();
        self.synced = true;
        self.live_synced = true;
        self.loading = false;
        if self.sync.has_queued() {
            self.schedule_flush();
        }
    }

    /// TS `refresh`: a single in-flight load is shared.
    pub fn refresh(&mut self) -> bool {
        if !self.sync.server_mode && self.sync.revision.is_none() {
            // `!uiPreferences.bound` in TS: unbound engines resolve immediately.
            if self.sync.values.is_empty() {
                return false;
            }
        }
        if self.loading {
            return true;
        }
        self.load();
        true
    }

    pub fn apply_server_event(&mut self, revision: i64, changed: Map<String, Value>) {
        if self.loading {
            self.buffered.push(BufferedEvent { revision, changed });
            return;
        }
        let (outcome, _) = self.sync.apply_event(revision, &changed);
        if outcome == UiPrefEventOutcome::Behind {
            let _ = self.refresh();
        }
    }

    pub fn schedule_flush(&mut self) -> bool {
        if self.flush_scheduled {
            return false;
        }
        self.flush_scheduled = true;
        true
    }

    /// The microtask running a scheduled flush.
    pub fn run_scheduled_flush(&mut self) {
        self.flush_scheduled = false;
        self.flush();
    }

    pub fn flush(&mut self) {
        if self.flushing {
            return;
        }
        if !self.sync.server_mode || !self.sync.has_queued() {
            return;
        }
        let ops = self.sync.take_queued();
        self.flushing = true;
        self.send(&ops);
        self.flushing = false;
    }

    pub fn send(&mut self, ops: &[Value]) {
        match self.api.patch_ui_preferences(ops, &self.client_id) {
            Ok(result) => {
                let (stale, _) = self.sync.settle(ops, result);
                if stale {
                    let _ = self.refresh();
                }
            }
            Err(error) => {
                if is_unreachable(&error) {
                    self.sync.requeue(ops);
                    return;
                }
                self.sync.settle(ops, None);
                if is_not_found(&error) {
                    self.sync.fall_back_to_local();
                    return;
                }
                self.hooks.has_operation_failure = true;
                report_operation_failure("patchUiPreferences", &error);
                let _ = self.refresh();
                return;
            }
        }
        if self.sync.has_queued() {
            self.schedule_flush();
        }
    }
}

fn filter_legacy_keys(legacy: &Value, v2_only: bool) -> Map<String, Value> {
    let Some(map) = legacy.as_object() else {
        return Map::new();
    };
    if !v2_only {
        return map.clone();
    }
    let v2_keys = [
        "pinned_sessions",
        "pinned_order",
        "workspace_order",
        "workspace_sort",
        "workspace_recency_floor",
        "hidden_workspaces",
        "collapsed_workspaces",
        "sessions_section_collapsed",
        "pinned_display_mode",
        "sidebar_view_mode",
        "onboarding_completed",
    ];
    map.iter()
        .filter(|(key, _)| v2_keys.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::ui_preferences::{UiPrefErrKind, UiPrefSync};
    use serde_json::json;

    struct Api {
        snapshot: Result<UiSnapshot, UiPreferencesLoadError>,
        imports: Vec<Map<String, Value>>,
        patch_result: Result<Option<(i64, Map<String, Value>)>, UiPreferencesLoadError>,
        patched: Vec<Vec<Value>>,
    }

    impl Default for Api {
        fn default() -> Self {
            Self {
                snapshot: Ok(UiSnapshot { revision: 1, values: Map::new() }),
                imports: Vec::new(),
                patch_result: Ok(None),
                patched: Vec::new(),
            }
        }
    }

    impl UiPreferencesApi for Api {
        fn get_ui_preferences(&mut self) -> Result<UiSnapshot, UiPreferencesLoadError> {
            self.snapshot.clone()
        }
        fn import_ui_preferences(&mut self, legacy: &Map<String, Value>, _: &str) -> Result<(), UiPreferencesLoadError> {
            self.imports.push(legacy.clone());
            Ok(())
        }
        fn patch_ui_preferences(&mut self, ops: &[Value], _: &str) -> Result<Option<(i64, Map<String, Value>)>, UiPreferencesLoadError> {
            self.patched.push(ops.to_vec());
            self.patch_result.clone()
        }
    }

    fn engine() -> UiPrefSync {
        let mut sync = UiPrefSync::bind("test-server".to_string());
        sync.persist = false;
        sync.server_mode = true;
        sync.revision = Some(1);
        sync.imported = true;
        sync
    }

    #[core::prelude::v1::test]
    fn classifies_load_errors() {
        assert!(is_not_found(&UiPreferencesLoadError::Api { code: 404, message: String::new() }));
        assert!(is_not_found(&UiPreferencesLoadError::Network { status: Some(404.0), message: String::new() }));
        assert!(!is_not_found(&UiPreferencesLoadError::Other("x".into())));
        assert!(is_unreachable(&UiPreferencesLoadError::Network { status: None, message: String::new() }));
        assert!(!is_unreachable(&UiPreferencesLoadError::Network { status: Some(500.0), message: String::new() }));
        assert!(!is_unreachable(&UiPreferencesLoadError::Api { code: 0, message: String::new() }));
    }

    #[core::prelude::v1::test]
    fn loads_snapshot_and_buffers_events() {
        let mut sync = engine();
        let mut api = Api { snapshot: Ok(UiSnapshot { revision: 3, values: Map::new() }), ..Default::default() };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.loading = true;
        let mut changed = Map::new();
        changed.insert("k".into(), json!(1));
        store.apply_server_event(4, changed);
        assert_eq!(store.pending_buffered(), 1);
        store.loading = false;
        store.load();
        assert_eq!(store.pending_buffered(), 0);
        assert!(store.synced && store.live_synced);
        // Buffered event (revision 4) is replayed after the snapshot.
        assert_eq!(store.sync.revision, Some(4));
    }

    #[core::prelude::v1::test]
    fn falls_back_on_404_and_reports_other_failures() {
        let mut sync = engine();
        let mut api = Api {
            snapshot: Err(UiPreferencesLoadError::Api { code: 404, message: "missing".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.load();
        assert!(!store.sync.server_mode);

        let mut sync = engine();
        let mut api = Api {
            snapshot: Err(UiPreferencesLoadError::Api { code: 500, message: "boom".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.load();
        assert!(store.hooks.has_operation_failure);

        // Unreachable errors are silent.
        let mut sync = engine();
        let mut api = Api {
            snapshot: Err(UiPreferencesLoadError::Network { status: None, message: "down".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.load();
        assert!(!store.hooks.has_operation_failure);
    }

    struct Legacy;
    impl LegacyPreferenceSource for Legacy {
        fn legacy_values(&self) -> Value {
            json!({ "pinned_sessions": ["s1"], "view_mode": "flat" })
        }
    }

    #[core::prelude::v1::test]
    fn imports_legacy_values_only_when_needed() {
        let mut sync = engine();
        sync.imported = false;
        let mut api = Api::default();
        let legacy = Legacy;
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 1, true)
            .with_legacy_source(&legacy);
        let snapshot = store.fetch_snapshot().unwrap();
        assert_eq!(snapshot.revision, 1);
        let imported_after = store.sync.imported;
        let imported = store.imported_values();
        // importedVersion 1 + revision > 0 keeps only the V2 key set.
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].get("pinned_sessions"), Some(&json!(["s1"])));
        assert!(!imported[0].contains_key("view_mode"));
        assert!(imported_after);

        let mut sync = engine();
        sync.imported = true;
        let mut api = Api::default();
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true)
            .with_legacy_source(&legacy);
        let _ = store.fetch_snapshot().unwrap();
        assert!(store.sync.imported);
    }

    #[core::prelude::v1::test]
    fn flushes_queued_ops_and_handles_failures() {
        let mut sync = engine();
        sync.queued = vec![json!({ "op": "set", "key": "k", "value": 1 })];
        let mut api = Api::default();
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.flush();
        assert!(!store.sync.has_queued());
        drop(store);
        assert_eq!(api.patched.len(), 1);

        // Unreachable requeues the ops.
        let mut sync = engine();
        let ops = vec![json!({ "op": "set", "key": "k", "value": 1 })];
        sync.queued = ops.clone();
        let mut api = Api {
            patch_result: Err(UiPreferencesLoadError::Network { status: None, message: "down".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.flush();
        assert!(store.sync.has_queued());

        // 404 settles the ops and falls back to local.
        let mut sync = engine();
        sync.queued = ops.clone();
        let mut api = Api {
            patch_result: Err(UiPreferencesLoadError::Api { code: 404, message: "missing".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.flush();
        assert!(!store.sync.server_mode);
        assert!(!store.sync.has_queued());

        // Other errors settle and report.
        let mut sync = engine();
        sync.queued = ops;
        let mut api = Api {
            patch_result: Err(UiPreferencesLoadError::Api { code: 500, message: "boom".into() }),
            ..Default::default()
        };
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        store.flush();
        assert!(store.hooks.has_operation_failure);
    }

    #[core::prelude::v1::test]
    fn schedules_one_flush_at_a_time() {
        let mut sync = engine();
        let mut api = Api::default();
        let mut store = UiPreferencesStore::new(&mut sync, &mut api, UiPreferencesHooks::default(), "c1", 2, true);
        assert!(store.schedule_flush());
        assert!(!store.schedule_flush());
        store.run_scheduled_flush();
        assert!(store.schedule_flush());
        assert_eq!(ui_pref_err_kind(404, "") , UiPrefErrKind::NotFound);
    }
}
