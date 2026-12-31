//! Browser overlay menu model (shared/browser-overlay-model.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Default)]
pub struct BrowserOverlayMenuData {
    pub menu_id: String,
    pub anchor: (f32, f32, f32, f32),
    pub placement: String,
    pub offset: f32,
    pub width: f32,
    pub max_height: Option<f32>,
    pub auto_width: bool,
    pub preserve_focus: bool,
    pub initial_focus_first: bool,
    pub items: Vec<BrowserOverlayEntryData>,
    pub footer_start: Option<usize>,
    pub query: String,
}



pub fn browser_overlay_cfg_menu(m: BrowserOverlayMenuData) -> BrowserOverlayConfigData {
    BrowserOverlayConfigData::Menu {
        menu_id: m.menu_id,
        anchor: m.anchor,
        placement: m.placement,
        offset: m.offset,
        width: m.width,
        max_height: m.max_height,
        auto_width: m.auto_width,
        preserve_focus: m.preserve_focus,
        initial_focus_first: m.initial_focus_first,
        items: m.items,
        footer_start: m.footer_start,
        query: m.query,
    }
}

pub fn browser_overlay_menu_of(cfg: &BrowserOverlayConfigData) -> Option<BrowserOverlayMenuData> {
    match cfg {
        BrowserOverlayConfigData::Menu {
            menu_id,
            anchor,
            placement,
            offset,
            width,
            max_height,
            auto_width,
            preserve_focus,
            initial_focus_first,
            items,
            footer_start,
            query,
        } => Some(BrowserOverlayMenuData {
            menu_id: menu_id.clone(),
            anchor: *anchor,
            placement: placement.clone(),
            offset: *offset,
            width: *width,
            max_height: *max_height,
            auto_width: *auto_width,
            preserve_focus: *preserve_focus,
            initial_focus_first: *initial_focus_first,
            items: items.clone(),
            footer_start: *footer_start,
            query: query.clone(),
        }),
        _ => None,
    }
}

pub fn browser_next_dialog_id() -> String {
    format!(
        "dialog-{}",
        BROWSER_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1
    )
}

pub fn browser_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Port of `apps/desktop/src/shared/browser-overlay-model.ts` (46 lines):
// strict `ModelSelectMenuPayloadSchema` validator and `asModelSelectMenuPayload`.
// ---------------------------------------------------------------------------

pub const TS_SOURCE: &str = "apps/desktop/src/shared/browser-overlay-model.ts";
pub const TS_LINES: usize = 46;

pub const TS_FUNCTIONS: &[&str] = &["asModelSelectMenuPayload"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("browserValidators", "const"),
    ("asModelSelectMenuPayload", "function"),
];

fn u16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn is_str_len(value: &Value, min: usize, max: usize) -> bool {
    value
        .as_str()
        .map(|text| {
            let n = u16_len(text);
            n >= min && n <= max
        })
        .unwrap_or(false)
}

fn is_str_array(value: &Value, max_items: usize, item_max: usize) -> bool {
    let Some(items) = value.as_array() else {
        return false;
    };
    items.len() <= max_items && items.iter().all(|v| is_str_len(v, 0, item_max))
}

fn is_only_keys(obj: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    obj.keys().all(|k| allowed.contains(&k.as_str()))
}

fn is_menu_model(value: &Value) -> bool {
    const ALLOWED: &[&str] = &[
        "id",
        "provider",
        "model",
        "displayName",
        "maxContextSize",
        "capabilities",
        "supportEfforts",
        "defaultEffort",
    ];
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !is_only_keys(obj, ALLOWED) {
        return false;
    }
    if !obj.get("id").map(|v| is_str_len(v, 1, 512)).unwrap_or(false) {
        return false;
    }
    if !obj.get("provider").map(|v| is_str_len(v, 1, 256)).unwrap_or(false) {
        return false;
    }
    if !obj.get("model").map(|v| is_str_len(v, 1, 512)).unwrap_or(false) {
        return false;
    }
    if let Some(v) = obj.get("displayName") {
        if !is_str_len(v, 0, 512) {
            return false;
        }
    }
    let Some(max_ctx) = obj.get("maxContextSize").and_then(Value::as_f64) else {
        return false;
    };
    if !max_ctx.is_finite() || max_ctx < 0.0 {
        return false;
    }
    if let Some(v) = obj.get("capabilities") {
        if !is_str_array(v, 32, 64) {
            return false;
        }
    }
    if let Some(v) = obj.get("supportEfforts") {
        if !is_str_array(v, 16, 32) {
            return false;
        }
    }
    if let Some(v) = obj.get("defaultEffort") {
        if !is_str_len(v, 0, 32) {
            return false;
        }
    }
    true
}

fn is_menu_provider(value: &Value) -> bool {
    const ALLOWED: &[&str] = &["id", "label"];
    let Some(obj) = value.as_object() else {
        return false;
    };
    is_only_keys(obj, ALLOWED)
        && obj.get("id").map(|v| is_str_len(v, 1, 256)).unwrap_or(false)
        && obj.get("label").map(|v| is_str_len(v, 0, 256)).unwrap_or(false)
}

fn is_menu_option(value: &Value) -> bool {
    const ALLOWED: &[&str] = &[
        "id",
        "label",
        "description",
        "value",
        "selected",
        "disabled",
        "placement",
    ];
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !is_only_keys(obj, ALLOWED) {
        return false;
    }
    if !obj.get("id").map(|v| is_str_len(v, 1, 256)).unwrap_or(false) {
        return false;
    }
    if !obj.get("label").map(|v| is_str_len(v, 0, 512)).unwrap_or(false) {
        return false;
    }
    if let Some(v) = obj.get("description") {
        if !is_str_len(v, 0, 512) {
            return false;
        }
    }
    if let Some(v) = obj.get("value") {
        if !is_str_len(v, 0, 256) {
            return false;
        }
    }
    if let Some(v) = obj.get("selected") {
        if !v.is_boolean() {
            return false;
        }
    }
    if let Some(v) = obj.get("disabled") {
        if !v.is_boolean() {
            return false;
        }
    }
    matches!(obj.get("placement").and_then(Value::as_str), Some("top" | "actions"))
}

fn is_menu_model_array(value: &Value, max_items: usize) -> bool {
    value
        .as_array()
        .map(|items| items.len() <= max_items && items.iter().all(is_menu_model))
        .unwrap_or(false)
}

pub fn is_model_select_menu_payload(value: &Value) -> bool {
    const ALLOWED: &[&str] = &[
        "models",
        "recentModels",
        "providerModels",
        "providers",
        "activeProvider",
        "activeProviderLabel",
        "currentModelId",
        "currentEffort",
        "defaultModelId",
        "effortDescriptions",
        "options",
    ];
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !is_only_keys(obj, ALLOWED) {
        return false;
    }
    if !obj.get("models").map(|v| is_menu_model_array(v, 2048)).unwrap_or(false) {
        return false;
    }
    if !obj.get("recentModels").map(|v| is_menu_model_array(v, 3)).unwrap_or(false) {
        return false;
    }
    if !obj.get("providerModels").map(|v| is_menu_model_array(v, 2048)).unwrap_or(false) {
        return false;
    }
    let Some(providers) = obj.get("providers").and_then(Value::as_array) else {
        return false;
    };
    if providers.len() > 256 || !providers.iter().all(is_menu_provider) {
        return false;
    }
    if !obj.get("activeProvider").map(|v| is_str_len(v, 0, 256)).unwrap_or(false) {
        return false;
    }
    if !obj.get("activeProviderLabel").map(|v| is_str_len(v, 0, 256)).unwrap_or(false) {
        return false;
    }
    if let Some(v) = obj.get("currentModelId") {
        if !is_str_len(v, 0, 512) {
            return false;
        }
    }
    if let Some(v) = obj.get("currentEffort") {
        if !is_str_len(v, 0, 32) {
            return false;
        }
    }
    if let Some(v) = obj.get("defaultModelId") {
        if !is_str_len(v, 0, 512) {
            return false;
        }
    }
    if let Some(v) = obj.get("effortDescriptions") {
        let Some(map) = v.as_object() else {
            return false;
        };
        if !map.iter().all(|(k, val)| {
            let klen = u16_len(k);
            (1..=32).contains(&klen) && is_str_len(val, 0, 1024)
        }) {
            return false;
        }
    }
    if let Some(v) = obj.get("options") {
        let Some(items) = v.as_array() else {
            return false;
        };
        if items.len() > 32 || !items.iter().all(is_menu_option) {
            return false;
        }
    }
    true
}

/// TS `asModelSelectMenuPayload`.
pub fn as_model_select_menu_payload(value: &Value) -> Option<Value> {
    is_model_select_menu_payload(value).then(|| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_payload() -> Value {
        json!({
            "models": [{
                "id": "m1",
                "provider": "moonshot",
                "model": "kimi-k2",
                "displayName": "Kimi K2",
                "maxContextSize": 128000,
                "capabilities": ["vision"],
                "supportEfforts": ["low", "high"],
                "defaultEffort": "high"
            }],
            "recentModels": [],
            "providerModels": [],
            "providers": [{ "id": "moonshot", "label": "Moonshot" }],
            "activeProvider": "moonshot",
            "activeProviderLabel": "Moonshot",
            "effortDescriptions": { "high": "Deep thinking" },
            "options": [{ "id": "opt1", "label": "Manage", "placement": "actions" }]
        })
    }

    #[core::prelude::v1::test]
    fn validates_model_select_menu_payload_strictly() {
        let ok = valid_payload();
        assert!(as_model_select_menu_payload(&ok).is_some());

        let mut extra = valid_payload();
        extra.as_object_mut().unwrap().insert("unknown".into(), json!(true));
        assert!(as_model_select_menu_payload(&extra).is_none());

        let mut bad_placement = valid_payload();
        bad_placement["options"][0]["placement"] = json!("bottom");
        assert!(as_model_select_menu_payload(&bad_placement).is_none());

        let mut too_many_recent = valid_payload();
        let model = too_many_recent["models"][0].clone();
        too_many_recent["recentModels"] = json!([model, model, model, model]);
        assert!(as_model_select_menu_payload(&too_many_recent).is_none());

        let mut neg_ctx = valid_payload();
        neg_ctx["models"][0]["maxContextSize"] = json!(-1);
        assert!(as_model_select_menu_payload(&neg_ctx).is_none());

        let mut empty_effort_key = valid_payload();
        empty_effort_key["effortDescriptions"] = json!({ "": "bad" });
        assert!(as_model_select_menu_payload(&empty_effort_key).is_none());
    }
}

