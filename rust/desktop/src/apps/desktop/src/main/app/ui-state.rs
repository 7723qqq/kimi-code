//! Port of `apps/desktop/src/main/app/ui-state.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

use crate::prelude::*;


pub fn initial_locale() -> Locale {
    let path = kimi_home().join("desktop-ui-state.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(l) = v.get("locale").and_then(|x| x.as_str()) {
                if l == "en" || l == "zh" {
                    return Locale::parse(l);
                }
            }
        }
    }
    if std::env::var("KIMI_LANG")
        .map(|v| v.trim().to_lowercase().starts_with("zh"))
        .unwrap_or(false)
        || std::env::var("LANG")
            .map(|v| v.to_lowercase().contains("zh"))
            .unwrap_or(false)
        || std::env::var("LANGUAGE")
            .map(|v| v.to_lowercase().contains("zh"))
            .unwrap_or(false)
    {
        Locale::Zh
    } else {
        Locale::En
    }
}

pub fn read_ui_state_value() -> Value {
    let path = kimi_home().join("desktop-ui-state.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

pub fn initial_locale_with(snapshot: &Value) -> Locale {
    if let Some(l) = snapshot.get("locale").and_then(|x| x.as_str()) {
        if l == "en" || l == "zh" {
            return Locale::parse(l);
        }
    }
    initial_locale()
}

pub fn load_ui_state(value: &Value) -> (
    Vec<String>,
    std::collections::HashMap<String, bool>,
    std::collections::HashMap<String, String>,
    String,
    String,
) {
    let pinned = value
        .get("pinned")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    let unread = value
        .get("unread")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b)))
                .collect()
        })
        .unwrap_or_default();
    let last_seen = value
        .get("last_seen")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let color_scheme = value
        .get("color_scheme")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let locale = value
        .get("locale")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (pinned, unread, last_seen, color_scheme, locale)
}

// ---------------------------------------------------------------------------
// UI preferences server sync.
// Port of packages/app-core/src/lib/uiPreferences.ts (UiPreferencesState)
// and packages/app-client/src/stores/uiPreferences.ts (load/flush/send),
// against the kap-server routes GET/PATCH /api/v1/ui-preferences and
// POST /api/v1/ui-preferences:import, plus the `ui_preferences` global WS
// event (envelope payload {revision, changed, client_id}).
// Persistence mirrors the TS localStorage triple (cache / outbox /
// imported flag, keyed by server key) in one file, desktop-ui-pref-sync.json.
//
// Key ownership rule: only PREF keys with a Rust field are written from
// here (see ui_pref_legacy_values / ui_pref_apply_keys). Server keys the
// Rust UI does not own (sidebar.pinned_workspaces, sidebar.workspace_order,
// sidebar.workspace_sort, sidebar.workspace_recency_floor,
// sidebar.hidden_workspace_ids, sidebar.pinned_collapsed,
// sidebar.pinned_session_display_mode) round-trip through `values`
// untouched and are never written with `set`, so other clients' choices
// survive. Rust-only local keys (unread, last_seen, color_scheme, locale,
// collapsed/expanded groups are translated, side_tab, perm_*) never sync.


pub fn read_local_json_for_init() -> Value {
    let path = kimi_home().join("desktop-prefs.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}
