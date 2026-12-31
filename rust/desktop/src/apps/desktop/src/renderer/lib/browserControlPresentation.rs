//! Port of `apps/desktop/src/renderer/lib/browserControlPresentation.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserControlPresentation.ts";
pub const TS_LINES: usize = 58;

pub const BROWSER_DIALOG_RECORD_KINDS: &[&str] = &[
    "alert", "confirm", "prompt", "beforeunload", "file", "upload", "download",
    "external-app", "print", "screen-capture", "bluetooth", "file-picker",
];
pub const BROWSER_DIALOG_RECORD_OUTCOMES: &[&str] = &[
    "accepted", "dismissed", "left", "stayed", "uploaded", "saved", "denied",
    "timed-out", "cancelled", "blocked", "too-large",
];
pub const BROWSER_DIALOG_RECORD_ANSWERERS: &[&str] = &["agent", "user", "auto"];
pub const BROWSER_CONTROL_ACTIVITIES: &[&str] = &[
    "reading", "inspecting", "capturing", "clicking", "hovering", "typing", "pressing",
    "selecting", "checking", "scrolling", "dragging", "navigating", "waiting", "answering",
];

pub type Translate = Box<dyn Fn(&str, Option<&Map<String, Value>>) -> String>;

fn named(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect()
}

fn label_map(names: &[&str], t: &Translate, prefix: &str) -> Map<String, Value> {
    let mut out = Map::new();
    for name in names {
        let mut params = Map::new();
        params.insert("name".into(), Value::String((*name).to_string()));
        out.insert((*name).to_string(), Value::String(t(&format!("{prefix}.{name}"), Some(&params))));
    }
    out
}

pub fn browser_control_dialog_labels(t: &Translate) -> Value {
    json!({
        "button": t("browser.dialogRecords.button", None),
        "title": t("browser.dialogRecords.title", None),
        "answeredBy": t("browser.dialogRecords.answeredBy", Some(&named(&[("outcome", "{outcome}"), ("answerer", "{answerer}")]))),
        "showInFolder": t("browser.dialogRecords.showInFolder", None),
        "move": t("browser.dialogRecords.move", None),
        "kinds": Value::Object(label_map(BROWSER_DIALOG_RECORD_KINDS, t, "browser.dialogRecords.kinds")),
        "outcomes": Value::Object(label_map(BROWSER_DIALOG_RECORD_OUTCOMES, t, "browser.dialogRecords.outcomes")),
        "answerers": Value::Object(label_map(BROWSER_DIALOG_RECORD_ANSWERERS, t, "browser.dialogRecords.answerers")),
    })
}

pub fn build_browser_control_config(
    controls: Vec<Value>,
    t: &Translate,
    color_scheme: Option<&str>,
    prefers_dark: bool,
    reduced_motion: bool,
) -> Value {
    let mut activities = Map::new();
    for name in BROWSER_CONTROL_ACTIVITIES {
        activities.insert((*name).to_string(), Value::String(t(&format!("browser.controlActivities.{name}"), None)));
    }
    let dark = color_scheme == Some("dark") || (color_scheme != Some("light") && prefers_dark);
    json!({
        "controls": controls,
        "labels": {
            "running": t("browser.controlOverlayRunning", None),
            "elapsed": t("browser.controlElapsed", Some(&named(&[("time", "{time}")]))),
            "takeover": t("browser.controlTakeover", None),
            "takeoverHint": t("browser.controlTakeoverHint", None),
            "pointer": t("browser.controlPointer", None),
            "typing": t("browser.controlTyping", None),
            "key": t("browser.controlKey", None),
            "scrolling": t("browser.controlScroll", None),
            "activityTarget": t("browser.controlActivityTarget", Some(&named(&[("activity", "{activity}"), ("target", "{target}")]))),
            "activities": Value::Object(activities),
            "dialogs": browser_control_dialog_labels(t),
        },
        "colorScheme": if dark { "dark" } else { "light" },
        "reducedMotion": reduced_motion,
    })
}

pub trait BrowserControlPresentationBridge {
    fn browser_set_controls(&mut self, config: &Value);
    fn on_browser_control_ownership(&mut self, callback: Box<dyn Fn(Value) + Send>) -> Box<dyn Fn()>;
}

#[derive(Default)]
pub struct DesktopBrowserControlPresentationBridge {
    pub config: Value,
    listeners: std::sync::Arc<std::sync::Mutex<Vec<(u64, Box<dyn Fn(Value) + Send>)>>>,
    next_id: u64,
}

impl DesktopBrowserControlPresentationBridge {
    pub fn emit_ownership(&self, payload: Value) {
        if let Ok(list) = self.listeners.lock() {
            for (_, cb) in list.iter() {
                cb(payload.clone());
            }
        }
    }
}

impl BrowserControlPresentationBridge for DesktopBrowserControlPresentationBridge {
    fn browser_set_controls(&mut self, config: &Value) {
        self.config = config.clone();
    }

    fn on_browser_control_ownership(&mut self, callback: Box<dyn Fn(Value) + Send>) -> Box<dyn Fn()> {
        let id = self.next_id;
        self.next_id += 1;
        if let Ok(mut list) = self.listeners.lock() {
            list.push((id, callback));
        }
        let listeners = self.listeners.clone();
        Box::new(move || {
            if let Ok(mut list) = listeners.lock() {
                list.retain(|(existing, _)| *existing != id);
            }
        })
    }
}

pub struct BrowserControlPresentationWatch {
    off_ownership: Option<Box<dyn Fn()>>,
    stopped: bool,
}

impl BrowserControlPresentationWatch {
    pub fn is_active(&self) -> bool {
        !self.stopped
    }

    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Some(off) = self.off_ownership.take() {
            off();
        }
    }
}

impl Drop for BrowserControlPresentationWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn watch_browser_control_presentation(
    bridge: Option<&mut dyn BrowserControlPresentationBridge>,
    on_ownership: Option<Box<dyn Fn(Value) + Send>>,
) -> BrowserControlPresentationWatch {
    let Some(bridge) = bridge else {
        return BrowserControlPresentationWatch { off_ownership: None, stopped: true };
    };
    let off_ownership = on_ownership.map(|callback| bridge.on_browser_control_ownership(callback));
    BrowserControlPresentationWatch { off_ownership, stopped: false }
}

pub fn update_browser_control_presentation(
    bridge: &mut dyn BrowserControlPresentationBridge,
    controls: Vec<Value>,
    t: &Translate,
    color_scheme: Option<&str>,
    prefers_dark: bool,
    reduced_motion: bool,
) -> Value {
    let config = build_browser_control_config(controls, t, color_scheme, prefers_dark, reduced_motion);
    bridge.browser_set_controls(&config);
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(key: &str, params: Option<&Map<String, Value>>) -> String {
        match params.and_then(|p| p.get("name")).and_then(Value::as_str) {
            Some(n) => format!("{key}:{n}"),
            None => key.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn maps_labels_and_scheme() {
        let tr: Translate = Box::new(t);
        let labels = browser_control_dialog_labels(&tr);
        assert_eq!(labels["kinds"]["alert"], "browser.dialogRecords.kinds.alert:alert");
        assert_eq!(labels["answerers"]["auto"], "browser.dialogRecords.answerers.auto:auto");
        let cfg = build_browser_control_config(vec![json!({"browserId":"b"})], &tr, Some("light"), true, false);
        assert_eq!(cfg["colorScheme"], "light");
        assert_eq!(cfg["labels"]["activities"]["typing"], "browser.controlActivities.typing");
        let cfg2 = build_browser_control_config(vec![], &tr, Some("system"), true, true);
        assert_eq!(cfg2["colorScheme"], "dark");
        assert_eq!(cfg2["reducedMotion"], true);
    }

    struct MockBridge {
        sent: Vec<Value>,
        ownership: Option<Box<dyn Fn(Value) + Send>>,
    }

    impl BrowserControlPresentationBridge for MockBridge {
        fn browser_set_controls(&mut self, config: &Value) {
            self.sent.push(config.clone());
        }
        fn on_browser_control_ownership(&mut self, callback: Box<dyn Fn(Value) + Send>) -> Box<dyn Fn()> {
            self.ownership = Some(callback);
            Box::new(|| {})
        }
    }

    #[core::prelude::v1::test]
    fn watches_and_pushes_presentation() {
        let tr: Translate = Box::new(t);
        let mut bridge = MockBridge { sent: vec![], ownership: None };
        let mut watch = watch_browser_control_presentation(None, None);
        assert!(!watch.is_active());
        watch.stop();

        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_cb = seen.clone();
        let mut watch = watch_browser_control_presentation(
            Some(&mut bridge),
            Some(Box::new(move |value| seen_cb.lock().unwrap().push(value))),
        );
        assert!(watch.is_active());
        assert!(bridge.ownership.is_some());
        let config = update_browser_control_presentation(
            &mut bridge,
            vec![json!({"browserId": "b"})],
            &tr,
            Some("dark"),
            false,
            true,
        );
        assert_eq!(config["colorScheme"], "dark");
        assert_eq!(config["reducedMotion"], true);
        assert_eq!(bridge.sent.len(), 1);
        assert_eq!(bridge.sent[0], config);
        (bridge.ownership.take().unwrap())(json!({"browserId": "b", "controlled": true}));
        assert_eq!(seen.lock().unwrap().len(), 1);
        watch.stop();
        assert!(!watch.is_active());
    }
}