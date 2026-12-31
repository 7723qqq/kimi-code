//! Port of apps/desktop/src/shared/browser-control.ts (validators + pure duration).

use serde_json::{json, Map, Value};

use super::browser_dialogs::{
    as_browser_dialog_records, BROWSER_DIALOG_RECORD_ANSWERERS, BROWSER_DIALOG_RECORD_KINDS,
    BROWSER_DIALOG_RECORD_OUTCOMES,
};
use super::browser_run::{as_browser_subagent_run, is_browser_id, BrowserController, BrowserSubagentRun};

pub const BROWSER_CONTROL_ACTIVITIES: [&str; 14] = [
    "reading", "inspecting", "capturing", "clicking", "hovering", "typing", "pressing",
    "selecting", "checking", "scrolling", "dragging", "navigating", "waiting", "answering",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserControlActivityKind {
    Reading,
    Inspecting,
    Capturing,
    Clicking,
    Hovering,
    Typing,
    Pressing,
    Selecting,
    Checking,
    Scrolling,
    Dragging,
    Navigating,
    Waiting,
    Answering,
}

impl BrowserControlActivityKind {
    pub fn as_str(&self) -> &'static str {
        BROWSER_CONTROL_ACTIVITIES[*self as usize]
    }

    pub fn from_str(value: &str) -> Option<Self> {
        BROWSER_CONTROL_ACTIVITIES
            .iter()
            .position(|name| *name == value)
            .map(|index| match index {
                0 => Self::Reading,
                1 => Self::Inspecting,
                2 => Self::Capturing,
                3 => Self::Clicking,
                4 => Self::Hovering,
                5 => Self::Typing,
                6 => Self::Pressing,
                7 => Self::Selecting,
                8 => Self::Checking,
                9 => Self::Scrolling,
                10 => Self::Dragging,
                11 => Self::Navigating,
                12 => Self::Waiting,
                _ => Self::Answering,
            })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlPresentation {
    pub browser_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub status: String,
    pub controller: Option<BrowserController>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlSurface {
    pub browser_id: String,
    pub revision: i64,
    pub started_at: f64,
    pub labels: Value,
    pub controller: Option<String>,
    pub color_scheme: String,
    pub reduced_motion: bool,
    pub corners: [f64; 4],
    pub insets: [f64; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlPointer {
    pub browser_id: String,
    pub revision: i64,
    pub kind: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub drag: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlActivity {
    pub browser_id: String,
    pub revision: i64,
    pub id: Option<i64>,
    pub activity: Option<String>,
    pub scan: Option<bool>,
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlDialogs {
    pub browser_id: String,
    pub revision: i64,
    pub records: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTabControl {
    pub lease_id: String,
    pub session_id: String,
    pub turn_id: String,
    pub status: String,
    pub controller: Option<BrowserController>,
}

impl BrowserTabControl {
    pub fn presentation(&self, browser_id: &str) -> BrowserControlPresentation {
        BrowserControlPresentation {
            browser_id: browser_id.to_string(),
            session_id: self.session_id.clone(),
            turn_id: Some(self.turn_id.clone()),
            status: self.status.clone(),
            controller: self.controller.clone(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.status == "running"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlDownloadAction {
    pub browser_id: String,
    pub revision: i64,
    pub record_id: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlOwnership {
    pub session_ids: Vec<String>,
    pub runs: Vec<(String, BrowserSubagentRun)>,
    pub browser_ids: Vec<String>,
}

fn read_label(object: &serde_json::Map<String, Value>, key: &str) -> bool {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(|text| text.encode_utf16().count() <= 500)
        .unwrap_or(false)
}

fn valid_controller(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(run) = as_browser_subagent_run(object.get("run").unwrap_or(&Value::Null)) else {
        return false;
    };
    let _ = run;
    object
        .get("profile")
        .map(|v| v.is_null() || v.is_string())
        .unwrap_or(true)
        && object
            .get("description")
            .map(|v| v.is_null() || v.is_string())
            .unwrap_or(true)
}

fn valid_labels(value: &Value) -> bool {
    let Some(labels) = value.as_object() else {
        return false;
    };
    for key in [
        "running", "elapsed", "takeover", "takeoverHint", "pointer", "typing", "key", "scrolling",
        "activityTarget",
    ] {
        if !read_label(labels, key) {
            return false;
        }
    }
    let Some(activities) = labels.get("activities").and_then(Value::as_object) else {
        return false;
    };
    if !BROWSER_CONTROL_ACTIVITIES
        .iter()
        .all(|name| read_label(activities, name))
    {
        return false;
    }
    if let Some(dialogs_value) = labels.get("dialogs") {
        let Some(dialogs) = dialogs_value.as_object() else {
            return false;
        };
        for key in ["button", "title", "answeredBy", "showInFolder", "move"] {
            if !read_label(dialogs, key) {
                return false;
            }
        }
        for (key, names) in [
            ("kinds", &BROWSER_DIALOG_RECORD_KINDS[..]),
            ("outcomes", &BROWSER_DIALOG_RECORD_OUTCOMES[..]),
            ("answerers", &BROWSER_DIALOG_RECORD_ANSWERERS[..]),
        ] {
            let Some(record) = dialogs.get(key).and_then(Value::as_object) else {
                return false;
            };
            if !names.iter().all(|name| read_label(record, name)) {
                return false;
            }
        }
    }
    true
}

pub fn is_browser_control_config(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(controls) = object.get("controls").and_then(Value::as_array) else {
        return false;
    };
    if controls.len() > 1000 {
        return false;
    }
    for control in controls {
        let Some(control) = control.as_object() else {
            return false;
        };
        if !control.get("browserId").map(is_browser_id).unwrap_or(false)
            || !control.get("sessionId").map(is_browser_id).unwrap_or(false)
        {
            return false;
        }
        let Some(turn_id) = control.get("turnId") else {
            return false;
        };
        if !(turn_id.is_null() || is_browser_id(turn_id)) {
            return false;
        }
        if !control
            .get("status")
            .and_then(Value::as_str)
            .map(|status| matches!(status, "running" | "paused" | "unknown" | "idle"))
            .unwrap_or(false)
        {
            return false;
        }
        if let Some(controller) = control.get("controller") {
            if !valid_controller(controller) {
                return false;
            }
        }
    }
    if !object.get("labels").map(valid_labels).unwrap_or(false) {
        return false;
    }
    if !object
        .get("colorScheme")
        .and_then(Value::as_str)
        .map(|scheme| matches!(scheme, "light" | "dark"))
        .unwrap_or(false)
    {
        return false;
    }
    matches!(object.get("reducedMotion"), Some(Value::Bool(_)))
}

pub fn is_browser_control_ownership(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(session_ids) = object.get("sessionIds").and_then(Value::as_array) else {
        return false;
    };
    if !session_ids.iter().all(is_browser_id) {
        return false;
    }
    let Some(runs) = object.get("runs").and_then(Value::as_array) else {
        return false;
    };
    for run in runs {
        let Some(run_object) = run.as_object() else {
            return false;
        };
        if !run_object.get("sessionId").map(is_browser_id).unwrap_or(false) {
            return false;
        }
        if run_object
            .get("run")
            .and_then(as_browser_subagent_run)
            .is_none()
        {
            return false;
        }
    }
    let Some(browser_ids) = object.get("browserIds").and_then(Value::as_array) else {
        return false;
    };
    browser_ids.iter().all(is_browser_id)
}

pub fn browser_control_duration(started_at: f64, now: f64) -> String {
    let elapsed_ms = now - started_at;
    let seconds = if elapsed_ms.is_finite() {
        (elapsed_ms / 1000.0).floor().max(0.0)
    } else {
        0.0
    } as i64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn parse_browser_control_pointer(value: &Value) -> Option<BrowserControlPointer> {
    let object = value.as_object()?;
    let browser_id = object.get("browserId")?.as_str()?;
    if !is_browser_id(&Value::String(browser_id.to_string())) {
        return None;
    }
    let revision = object.get("revision")?.as_i64()?;
    if !(-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&revision) {
        return None;
    }
    let kind = object.get("kind")?.as_str()?;
    if !matches!(kind, "move" | "down" | "up" | "type" | "key" | "scroll" | "reset" | "blocked") {
        return None;
    }
    Some(BrowserControlPointer {
        browser_id: browser_id.to_string(),
        revision,
        kind: kind.to_string(),
        x: object.get("x").and_then(Value::as_f64),
        y: object.get("y").and_then(Value::as_f64),
        drag: object.get("drag").and_then(Value::as_bool),
    })
}

pub fn parse_browser_control_download_action(value: &Value) -> Option<BrowserControlDownloadAction> {
    let object = value.as_object()?;
    if object.len() != 4 {
        return None;
    }
    let browser_id = object.get("browserId")?.as_str()?;
    let revision = object.get("revision")?.as_i64()?;
    let record_id = object.get("recordId")?.as_str()?;
    let action = object.get("action")?.as_str()?;
    if !is_browser_id(&Value::String(browser_id.to_string()))
        || !is_browser_id(&Value::String(record_id.to_string()))
        || !matches!(action, "show" | "move")
    {
        return None;
    }
    Some(BrowserControlDownloadAction {
        browser_id: browser_id.to_string(),
        revision,
        record_id: record_id.to_string(),
        action: action.to_string(),
    })
}


pub fn parse_browser_control_dialogs(value: &Value) -> Option<BrowserControlDialogs> {
    let object = value.as_object()?;
    let browser_id = object.get("browserId")?.as_str()?;
    if !is_browser_id(&Value::String(browser_id.to_string())) {
        return None;
    }
    let revision = object.get("revision")?.as_i64()?;
    let records_value = object.get("records")?;
    as_browser_dialog_records(records_value)?;
    let records = records_value.as_array()?.clone();
    Some(BrowserControlDialogs {
        browser_id: browser_id.to_string(),
        revision,
        records,
    })
}

/// `BrowserControlTakeoverSchema`: `{ browserId: Id, revision: integer }`.
pub fn is_browser_control_takeover(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(browser_id) = object.get("browserId").and_then(Value::as_str) else {
        return false;
    };
    if !is_browser_id(&Value::String(browser_id.to_string())) {
        return false;
    }
    object
        .get("revision")
        .and_then(Value::as_f64)
        .map(|revision| {
            revision.is_finite()
                && revision.fract() == 0.0
                && (-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&revision)
        })
        .unwrap_or(false)
}

pub fn browser_control_surface_to_value(surface: &BrowserControlSurface) -> Value {
    let mut out = Map::new();
    out.insert("browserId".into(), json!(surface.browser_id));
    out.insert("revision".into(), json!(surface.revision));
    out.insert("startedAt".into(), json!(surface.started_at));
    out.insert("labels".into(), surface.labels.clone());
    if let Some(controller) = &surface.controller {
        out.insert("controller".into(), json!(controller));
    }
    out.insert("colorScheme".into(), json!(surface.color_scheme));
    out.insert("reducedMotion".into(), json!(surface.reduced_motion));
    out.insert("corners".into(), json!(surface.corners));
    out.insert("insets".into(), json!(surface.insets));
    Value::Object(out)
}

pub fn browser_control_pointer_to_value(pointer: &BrowserControlPointer) -> Value {
    let mut out = Map::new();
    out.insert("browserId".into(), json!(pointer.browser_id));
    out.insert("revision".into(), json!(pointer.revision));
    out.insert("kind".into(), json!(pointer.kind));
    if let Some(x) = pointer.x {
        out.insert("x".into(), json!(x));
    }
    if let Some(y) = pointer.y {
        out.insert("y".into(), json!(y));
    }
    if let Some(drag) = pointer.drag {
        out.insert("drag".into(), json!(drag));
    }
    Value::Object(out)
}

pub fn browser_control_ownership_to_value(ownership: &BrowserControlOwnership) -> Value {
    let runs: Vec<Value> = ownership
        .runs
        .iter()
        .map(|(session_id, run)| {
            json!({
                "sessionId": session_id,
                "run": {
                    "agentId": run.agent_id,
                    "generation": run.generation,
                    "turnId": run.turn_id,
                }
            })
        })
        .collect();
    json!({
        "sessionIds": ownership.session_ids,
        "runs": runs,
        "browserIds": ownership.browser_ids,
    })
}

fn labels_for(names: &[&str]) -> Value {
    let mut map = serde_json::Map::new();
    for name in names {
        map.insert((*name).to_string(), serde_json::json!("string"));
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map, Value};

    fn valid_config() -> Value {
        let mut activities = Map::new();
        for name in BROWSER_CONTROL_ACTIVITIES {
            activities.insert(name.to_string(), Value::String(name.to_string()));
        }
        let mut labels = Map::new();
        for key in [
            "running", "elapsed", "takeover", "takeoverHint", "pointer", "typing", "key", "scrolling",
            "activityTarget",
        ] {
            labels.insert(key.to_string(), Value::String("L".to_string()));
        }
        labels.insert("activities".to_string(), Value::Object(activities));
        json!({
            "controls": [{"browserId": "b1", "sessionId": "s1", "turnId": null, "status": "running"}],
            "labels": labels,
            "colorScheme": "dark",
            "reducedMotion": false
        })
    }

    #[core::prelude::v1::test]
    fn validates_control_config_and_rejects_bad_shapes() {
        let config = valid_config();
        assert!(is_browser_control_config(&config));
        let mut bad = config.clone();
        bad["controls"][0]["turnId"] = json!(1);
        assert!(!is_browser_control_config(&bad));
        let mut bad = config.clone();
        bad["colorScheme"] = json!("sepia");
        assert!(!is_browser_control_config(&bad));
        let mut bad = config;
        bad["labels"]["activities"].as_object_mut().unwrap().remove("reading");
        assert!(!is_browser_control_config(&bad));
    }

    #[core::prelude::v1::test]
    fn formats_duration_and_validates_pointer_and_download_action() {
        assert_eq!(browser_control_duration(1000.0, 1000.0), "0:00");
        assert_eq!(browser_control_duration(1000.0, 62_900.0), "1:01");
        assert_eq!(browser_control_duration(1000.0, 0.0), "0:00");
        let pointer = parse_browser_control_pointer(&json!({"browserId": "b1", "revision": 2, "kind": "move", "x": 2.5})).unwrap();
        assert_eq!(pointer.x, Some(2.5));
        assert!(parse_browser_control_pointer(&json!({"browserId": "b1", "revision": 2, "kind": "bad"})).is_none());
        let action = parse_browser_control_download_action(&json!({"browserId": "b1", "revision": 1, "recordId": "r1", "action": "show"})).unwrap();
        assert_eq!(action.action, "show");
        assert!(parse_browser_control_download_action(&json!({"browserId": "b1", "revision": 1, "recordId": "r1", "action": "show", "extra": true})).is_none());
    }
}