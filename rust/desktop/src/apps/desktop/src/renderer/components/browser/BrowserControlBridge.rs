//! GPUI browser-control bridge: native control surface state, live webview input
//! events, bridge activity/pointer events, dialog history, and UI actions.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::main::browser::activity::browser_activity_for;
use crate::apps::desktop::src::main::browser::browser_elements_read::uuid_v4;
use crate::apps::desktop::src::main::browser::live::{
    browser_control_input_inbox, BrowserControlInputEvent,
};
use crate::apps::desktop::src::renderer::components::browser::BrowserControlSurface::{
    browser_control_send_ui, browser_control_take_ui, BrowserControlActivityState,
    BrowserControlPointerState, BrowserControlSurfaceState, BrowserControlUiAction,
};
use crate::apps::desktop::src::renderer::components::browser::BrowserDeviceToolbar::browser_t;
use crate::apps::desktop::src::renderer::lib::browserControlPresentation::{
    build_browser_control_config, Translate,
};
use crate::apps::desktop::src::shared::browser_control::{
    browser_control_pointer_to_value, browser_control_surface_to_value, BrowserControlPointer,
    BrowserControlPresentation, BrowserControlSurface, BrowserTabControl,
};
use crate::apps::desktop::src::shared::browser_dialogs::{
    browser_dialog_record_to_value, BrowserDialogRecord,
};
use crate::apps::desktop::src::shared::browser_overlay::PendingPageDialog;
use crate::apps::desktop::src::shared::browser_overlay_model::browser_now_ms;
use crate::apps::desktop::src::shared::browser_run::{
    browser_controller_label, same_browser_subagent_run, BrowserController, BrowserSubagentRun,
};
use crate::prelude::*;

pub const GPUI_BROWSER_ID: &str = "browser-1";
pub const POINTER_IDLE_RESET_MS: f64 = 2_500.0;
pub const DIALOG_HISTORY_LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserControlActiveActivity {
    pub tab_id: String,
    pub browser_id: String,
    pub id: u64,
    pub kind: String,
    pub scan: bool,
    pub target: Option<String>,
    pub rect: Option<(f64, f64, f64, f64)>,
    pub pointer_kind: Option<String>,
    pub pointer_up: bool,
    pub pointer_point: Option<(f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct BrowserControlRuntime {
    pub state: BrowserControlSurfaceState,
    pub presentation: Option<Value>,
    pub revision: i64,
    pub started_at: f64,
    pub surface_key: Option<(String, u64, Option<String>)>,
    pub activity_seq: u64,
    pub activities: std::collections::HashMap<String, BrowserControlActiveActivity>,
    pub pointer_at: f64,
    pub last_bounds: (f64, f64),
    pub dialog_history: Vec<(String, Value)>,
    pub dialog_version: u64,
    pub published_dialog_version: u64,
    pub mode_synced: std::collections::HashMap<String, (u64, String)>,
}

impl Default for BrowserControlRuntime {
    fn default() -> Self {
        Self {
            state: BrowserControlSurfaceState::new(),
            presentation: None,
            revision: 0,
            started_at: 0.0,
            surface_key: None,
            activity_seq: 0,
            activities: std::collections::HashMap::new(),
            pointer_at: 0.0,
            last_bounds: (0.0, 0.0),
            dialog_history: Vec::new(),
            dialog_version: 0,
            published_dialog_version: 0,
            mode_synced: std::collections::HashMap::new(),
        }
    }
}

pub fn browser_control_translate(locale: Locale) -> Translate {
    Box::new(move |key, params| {
        let mut out = browser_t(locale, key);
        if let Some(params) = params {
            for (name, value) in params {
                let text = match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                out = out.replace(&format!("{{{name}}}"), &text);
            }
        }
        out
    })
}

pub fn browser_control_build_presentation(
    controls: Vec<Value>,
    locale: Locale,
    color_scheme: &str,
    prefers_dark: bool,
    reduced_motion: bool,
) -> Value {
    let t = browser_control_translate(locale);
    build_browser_control_config(
        controls,
        &t,
        Some(color_scheme),
        prefers_dark,
        reduced_motion,
    )
}

pub fn browser_controller_value(controller: &BrowserController) -> Value {
    let mut out = serde_json::Map::new();
    out.insert(
        "run".to_string(),
        json!({
            "agentId": controller.run.agent_id,
            "generation": controller.run.generation,
            "turnId": controller.run.turn_id,
        }),
    );
    if let Some(profile) = &controller.profile {
        out.insert("profile".to_string(), json!(profile));
    }
    if let Some(description) = &controller.description {
        out.insert("description".to_string(), json!(description));
    }
    Value::Object(out)
}

fn truncate_label(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max).collect();
        out.push('…');
        out
    }
}

pub fn browser_control_activity_target(input: &Value) -> Option<String> {
    let object = input.as_object()?;
    for key in ["target", "selector", "url", "query", "text", "name"] {
        if let Some(text) = object.get(key).and_then(Value::as_str) {
            if !text.trim().is_empty() {
                return Some(truncate_label(text, 80));
            }
        }
    }
    if let Some(target) = object.get("target").and_then(Value::as_object) {
        for key in ["name", "label", "selector", "text"] {
            if let Some(text) = target.get(key).and_then(Value::as_str) {
                if !text.trim().is_empty() {
                    return Some(truncate_label(text, 80));
                }
            }
        }
    }
    None
}

pub fn browser_control_activity_rect(input: &Value) -> Option<(f64, f64, f64, f64)> {
    let object = input.as_object()?;
    for key in ["rect", "bounds"] {
        if let Some(rect) = object.get(key).and_then(Value::as_object) {
            let x = rect.get("x").and_then(Value::as_f64)?;
            let y = rect.get("y").and_then(Value::as_f64)?;
            let width = rect.get("width").and_then(Value::as_f64)?;
            let height = rect.get("height").and_then(Value::as_f64)?;
            if [x, y, width, height].iter().all(|value| value.is_finite()) {
                return Some((x, y, width, height));
            }
        }
    }
    None
}

pub fn browser_control_pointer_point(input: &Value, rect: Option<(f64, f64, f64, f64)>) -> Option<(f64, f64)> {
    if let Some(object) = input.as_object() {
        if let (Some(x), Some(y)) = (
            object.get("x").and_then(Value::as_f64),
            object.get("y").and_then(Value::as_f64),
        ) {
            if x.is_finite() && y.is_finite() {
                return Some((x, y));
            }
        }
        if let Some(point) = object.get("point").and_then(Value::as_object) {
            if let (Some(x), Some(y)) = (
                point.get("x").and_then(Value::as_f64),
                point.get("y").and_then(Value::as_f64),
            ) {
                if x.is_finite() && y.is_finite() {
                    return Some((x, y));
                }
            }
        }
    }
    rect.map(|(x, y, width, height)| (x + width / 2.0, y + height / 2.0))
}

pub fn browser_control_activity_pointer(kind: &str) -> Option<(&'static str, bool)> {
    match kind {
        "clicking" => Some(("down", true)),
        "hovering" => Some(("move", false)),
        "scrolling" => Some(("scroll", false)),
        "dragging" => Some(("down", true)),
        "typing" => Some(("type", false)),
        "pressing" => Some(("key", false)),
        _ => None,
    }
}

pub fn browser_control_activity_value(
    browser_id: &str,
    revision: i64,
    activity: Option<&BrowserControlActiveActivity>,
) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("browserId".to_string(), json!(browser_id));
    object.insert("revision".to_string(), json!(revision));
    match activity {
        None => {
            object.insert("activity".to_string(), Value::Null);
        }
        Some(activity) => {
            object.insert("id".to_string(), json!(activity.id));
            object.insert("activity".to_string(), json!(activity.kind));
            object.insert("scan".to_string(), json!(activity.scan));
            if let Some(target) = &activity.target {
                object.insert("target".to_string(), json!(target));
            }
            if let Some((x, y, width, height)) = activity.rect {
                object.insert(
                    "rect".to_string(),
                    json!({ "x": x, "y": y, "width": width, "height": height }),
                );
            }
        }
    }
    Value::Object(object)
}

pub fn browser_control_tab_presentation(tab: &BrowserTabState) -> Option<Value> {
    let control = tab.controlled.as_ref()?;
    let session_id = if control.session_id.is_empty() {
        "session".to_string()
    } else {
        control.session_id.clone()
    };
    let turn_id = if control.turn_id.is_empty() {
        "main".to_string()
    } else {
        control.turn_id.clone()
    };
    let mut out = serde_json::Map::new();
    out.insert("browserId".to_string(), json!(GPUI_BROWSER_ID));
    out.insert("sessionId".to_string(), json!(session_id));
    out.insert("turnId".to_string(), json!(turn_id));
    out.insert("status".to_string(), json!(control.status));
    if let Some(controller) = &control.controller {
        out.insert("controller".to_string(), browser_controller_value(controller));
    }
    Some(Value::Object(out))
}

pub fn browser_control_dialog_record_value(
    dialog: &PendingPageDialog,
    accept: bool,
    by_agent: bool,
    text: Option<&str>,
    now_ms: f64,
) -> Option<Value> {
    let allowed = [
        "alert",
        "confirm",
        "prompt",
        "beforeunload",
        "file",
        "upload",
        "download",
        "external-app",
        "print",
        "screen-capture",
        "bluetooth",
        "file-picker",
    ];
    if !allowed.contains(&dialog.kind.as_str()) {
        return None;
    }
    let outcome = if dialog.kind == "beforeunload" {
        if accept { "left" } else { "stayed" }
    } else if accept {
        "accepted"
    } else {
        "dismissed"
    };
    let record = BrowserDialogRecord {
        id: dialog.dialog_id.clone(),
        kind: dialog.kind.clone(),
        origin: dialog.origin.clone(),
        message: if dialog.message.is_empty() {
            None
        } else {
            Some(dialog.message.clone())
        },
        text: if dialog.kind == "prompt" && accept {
            text.map(str::to_string)
        } else {
            None
        },
        outcome: outcome.to_string(),
        answerer: if by_agent { "agent" } else { "user" }.to_string(),
        opened_at: dialog.opened_at_ms as f64,
        settled_at: now_ms,
        files: dialog.files.clone(),
        download_id: None,
    };
    Some(browser_dialog_record_to_value(&record))
}

fn value_revision(surface: &Value) -> i64 {
    surface.get("revision").and_then(Value::as_i64).unwrap_or(0)
}

impl Desktop {
    pub fn browser_control_current_turn_id(&self) -> String {
        self.view
            .get("turns")
            .and_then(Value::as_array)
            .and_then(|turns| turns.last())
            .and_then(|turn| turn.get("turn_id"))
            .and_then(Value::as_str)
            .filter(|turn_id| !turn_id.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| "main".to_string())
    }

    pub fn browser_control_controls(&self) -> Vec<Value> {
        self.browser_tabs
            .iter()
            .filter_map(browser_control_tab_presentation)
            .collect()
    }

    pub fn browser_control_set_page_mode(&mut self, tab_id: &str, mode: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.browser_tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let Some(view) = tab.view.clone() else {
            return;
        };
        let value = if mode.is_empty() {
            "null".to_string()
        } else {
            serde_json::to_string(mode).unwrap_or_else(|_| "null".to_string())
        };
        let script = format!("try{{window.__kimiBrowserControlMode={value};}}catch(e){{}}");
        view.update(cx, |wv, _cx| {
            let _ = wv.raw().evaluate_script(&script);
        });
    }

    pub fn browser_control_refresh_presentation(&mut self, cx: &mut Context<Self>) {
        let controls = self.browser_control_controls();
        let locale = self.locale();
        let color_scheme = self.theme_scheme.clone();
        let prefers_dark = color_scheme == "dark";
        let config = browser_control_build_presentation(
            controls,
            locale,
            &color_scheme,
            prefers_dark,
            false,
        );
        self.browser_control.presentation = Some(config);
        self.browser_control_refresh_surface();
    }

    pub fn browser_control_active_tab_id(&self) -> Option<String> {
        if let Some((tab_id, _, _)) = &self.browser_control.surface_key {
            if self
                .browser_tabs
                .iter()
                .any(|tab| tab.id == *tab_id && tab.controlled.is_some())
            {
                return Some(tab_id.clone());
            }
        }
        self.browser_tabs
            .iter()
            .find(|tab| tab.controlled.is_some())
            .map(|tab| tab.id.clone())
    }

    pub fn browser_control_control_tab(
        &mut self,
        tab_id: &str,
        session_id: Option<&str>,
        controller: Option<BrowserController>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.browser_tabs.iter().any(|tab| tab.id == tab_id) {
            return false;
        }
        let previous: Vec<String> = self
            .browser_tabs
            .iter()
            .filter_map(|tab| tab.controlled.as_ref().map(|_| tab.id.clone()))
            .filter(|id| id != tab_id)
            .collect();
        for id in previous {
            self.browser_control_set_page_mode(&id, "", cx);
        }
        let selected = self.selected.clone().unwrap_or_default();
        let session_id = session_id
            .filter(|session| !session.is_empty())
            .map(str::to_string)
            .unwrap_or(selected);
        let turn_id = self.browser_control_current_turn_id();
        let lease_id = uuid_v4();
        self.browser_control.activities.clear();
        for tab in &mut self.browser_tabs {
            tab.controlled = None;
        }
        if let Some(tab) = self.browser_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.controlled = Some(BrowserTabControl {
                lease_id,
                session_id: session_id.clone(),
                turn_id,
                status: "running".to_string(),
                controller,
            });
        }
        self.bridge_controlled_tab = Some(tab_id.to_string());
        self.bridge_controlled_session = if session_id.is_empty() {
            None
        } else {
            Some(session_id)
        };
        native_download_set_controls(self.browser_tabs.iter().filter_map(|tab| tab.controlled.as_ref().map(|control| (tab.id.clone(), control.lease_id.clone()))).collect());
        native_download_attribute_agent(tab_id);
        self.browser_control.started_at = browser_now_ms() as f64;
        self.browser_control.surface_key = None;
        self.browser_control.activities.remove(tab_id);
        self.browser_control_set_page_mode(tab_id, "running", cx);
        let mode_key = self
            .browser_tabs
            .iter()
            .find(|tab| tab.id == tab_id && !tab.loading)
            .map(|tab| (tab.generation, tab.url.clone()));
        if let Some(mode_key) = mode_key {
            self.browser_control.mode_synced.insert(tab_id.to_string(), mode_key);
        } else {
            self.browser_control.mode_synced.remove(tab_id);
        }
        self.browser_control_refresh_presentation(cx);
        true
    }

    pub fn browser_control_release_tab(&mut self, tab_id: &str, cx: &mut Context<Self>) -> bool {
        let existed = self
            .browser_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.controlled.is_some())
            .unwrap_or(false);
        if !existed {
            return false;
        }
        self.browser_control_clear_tab_control(tab_id, cx);
        true
    }

    pub fn browser_control_clear_tab_control(&mut self, tab_id: &str, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        for tab in &mut self.browser_tabs {
            if tab.id == tab_id && tab.controlled.take().is_some() {
                changed = true;
            }
        }
        if self.bridge_controlled_tab.as_deref() == Some(tab_id) {
            self.bridge_controlled_tab = None;
            self.bridge_controlled_session = None;
            changed = true;
        }
        self.browser_control_set_page_mode(tab_id, "", cx);
        self.browser_control.mode_synced.remove(tab_id);
        if changed {
            self.browser_control_release_activity_for(tab_id);
            if self
                .browser_control
                .surface_key
                .as_ref()
                .map(|(id, _, _)| id == tab_id)
                .unwrap_or(false)
            {
                self.browser_control.surface_key = None;
            }
            self.browser_control_refresh_presentation(cx);
        }
        changed
    }

    pub fn browser_control_forget_tabs(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let mut changed = false;
        for id in ids {
            if self.bridge_controlled_tab.as_deref() == Some(id.as_str()) {
                self.bridge_controlled_tab = None;
                self.bridge_controlled_session = None;
                changed = true;
            }
            self.browser_control_release_activity_for(id);
            self.browser_control_set_page_mode(id, "", cx);
            self.browser_control.mode_synced.remove(id);
            if self
                .browser_control
                .surface_key
                .as_ref()
                .map(|(tab_id, _, _)| tab_id == id)
                .unwrap_or(false)
            {
                self.browser_control.surface_key = None;
                changed = true;
            }
        }
        if changed {
            self.browser_control_refresh_presentation(cx);
        }
    }

    pub fn browser_control_release_run(
        &mut self,
        session_id: &str,
        run: &BrowserSubagentRun,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<String> = self
            .browser_tabs
            .iter()
            .filter(|tab| {
                tab.controlled.as_ref().is_some_and(|control| {
                    control.session_id == session_id
                        && control
                            .controller
                            .as_ref()
                            .is_some_and(|controller| same_browser_subagent_run(&controller.run, run))
                })
            })
            .map(|tab| tab.id.clone())
            .collect();
        for id in ids {
            self.browser_control_clear_tab_control(&id, cx);
        }
    }

    pub fn browser_control_release_main_control(&mut self, session_id: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .browser_tabs
            .iter()
            .filter(|tab| {
                tab.controlled.as_ref().is_some_and(|control| {
                    control.session_id == session_id && control.controller.is_none()
                })
            })
            .map(|tab| tab.id.clone())
            .collect();
        for id in ids {
            self.browser_control_clear_tab_control(&id, cx);
        }
    }

    pub fn browser_control_sync_main_controls(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.selected.clone() else {
            return;
        };
        let running = self.is_running;
        let mut changed = false;
        let mut release = Vec::new();
        for tab in &mut self.browser_tabs {
            let Some(control) = tab.controlled.as_mut() else {
                continue;
            };
            if control.controller.is_some() || control.session_id != session_id {
                continue;
            }
            if !running {
                release.push(tab.id.clone());
            } else if control.status != "running" {
                control.status = "running".to_string();
                changed = true;
            }
        }
        for id in release {
            self.browser_control_clear_tab_control(&id, cx);
        }
        if changed {
            self.browser_control_refresh_presentation(cx);
        }
    }

    pub fn browser_control_publish_dialogs(&mut self) {
        let Some(surface) = self.browser_control.state.surface.as_ref() else {
            return;
        };
        let browser_id = surface
            .get("browserId")
            .and_then(Value::as_str)
            .unwrap_or(GPUI_BROWSER_ID)
            .to_string();
        let revision = value_revision(surface);
        let tab_id = self
            .browser_control
            .surface_key
            .as_ref()
            .map(|(tab_id, _, _)| tab_id.clone());
        let Some(tab_id) = tab_id else {
            return;
        };
        let records: Vec<Value> = self
            .browser_control
            .dialog_history
            .iter()
            .filter(|(id, _)| *id == tab_id)
            .map(|(_, record)| record.clone())
            .collect();
        let payload = json!({
            "browserId": browser_id,
            "revision": revision,
            "records": records,
        });
        self.browser_control.state.receive_dialogs(&payload);
        self.browser_control.published_dialog_version = self.browser_control.dialog_version;
    }

    pub fn browser_control_publish_activity(&mut self, tab_id: &str) {
        let Some(surface) = self.browser_control.state.surface.as_ref() else {
            return;
        };
        let browser_id = surface
            .get("browserId")
            .and_then(Value::as_str)
            .unwrap_or(GPUI_BROWSER_ID)
            .to_string();
        let revision = value_revision(surface);
        let activity = self.browser_control.activities.get(tab_id).cloned();
        let payload = browser_control_activity_value(&browser_id, revision, activity.as_ref());
        self.browser_control.state.receive_activity(&payload);
    }

    pub fn browser_control_publish_pointer(
        &mut self,
        kind: &str,
        point: Option<(f64, f64)>,
        drag: bool,
    ) -> bool {
        let Some(surface) = self.browser_control.state.surface.as_ref() else {
            return false;
        };
        let browser_id = surface
            .get("browserId")
            .and_then(Value::as_str)
            .unwrap_or(GPUI_BROWSER_ID)
            .to_string();
        let revision = value_revision(surface);
        let pointer = BrowserControlPointer {
            browser_id,
            revision,
            kind: kind.to_string(),
            x: point.map(|(x, _)| x),
            y: point.map(|(_, y)| y),
            drag: if drag { Some(true) } else { None },
        };
        let now = browser_now_ms() as f64;
        let accepted = self
            .browser_control
            .state
            .receive_pointer(&browser_control_pointer_to_value(&pointer), now);
        if accepted {
            self.browser_control.pointer_at = now;
        }
        accepted
    }

    pub fn browser_control_refresh_surface(&mut self) {
        let now = browser_now_ms() as f64;
        let active = if self.panel_open && self.panel_page == PanelPage::Browser {
            self.browser_tabs.get(self.browser_active_tab).and_then(|tab| {
                tab.controlled
                    .as_ref()
                    .filter(|control| control.status == "running")
                    .map(|control| (tab.id.clone(), control.clone()))
            })
        } else {
            None
        };
        let Some((tab_id, control)) = active else {
            self.browser_control.surface_key = None;
            self.browser_control.state.receive_surface(None);
            return;
        };
        let Some(config) = self.browser_control.presentation.clone() else {
            self.browser_control.surface_key = None;
            self.browser_control.state.receive_surface(None);
            return;
        };
        let controller_label = control
            .controller
            .as_ref()
            .map(browser_controller_label);
        let key = (
            tab_id.clone(),
            self.browser_control.started_at.to_bits(),
            controller_label.clone(),
        );
        let changed = self.browser_control.surface_key.as_ref() != Some(&key);
        if changed {
            self.browser_control.revision += 1;
            self.browser_control.surface_key = Some(key);
            self.browser_control.published_dialog_version = 0;
        }
        let surface = BrowserControlSurface {
            browser_id: GPUI_BROWSER_ID.to_string(),
            revision: self.browser_control.revision,
            started_at: self.browser_control.started_at,
            labels: config.get("labels").cloned().unwrap_or(Value::Null),
            controller: controller_label,
            color_scheme: config
                .get("colorScheme")
                .and_then(Value::as_str)
                .unwrap_or("dark")
                .to_string(),
            reduced_motion: config
                .get("reducedMotion")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            corners: [0.0; 4],
            insets: [0.0; 4],
        };
        self.browser_control
            .state
            .receive_surface(Some(browser_control_surface_to_value(&surface)));
        if self.browser_control.published_dialog_version != self.browser_control.dialog_version
            || changed
        {
            self.browser_control_publish_dialogs();
        }
        if self.browser_control.activities.contains_key(&tab_id) {
            self.browser_control_publish_activity(&tab_id);
        }
        if self.browser_control.last_bounds != self.browser_host_bounds {
            self.browser_control.last_bounds = self.browser_host_bounds;
            self.browser_control.state.receive_resizing(now);
        }
    }

    pub fn browser_control_begin_activity(
        &mut self,
        op: &str,
        input: &Value,
        tab_id: &str,
        cx: &mut Context<Self>,
    ) {
        if tab_id.is_empty() {
            return;
        }
        let Some(controlled) = self
            .browser_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.controlled.as_ref())
            .filter(|control| control.status == "running")
            .cloned()
        else {
            return;
        };
        let Some(activity) = browser_activity_for(op) else {
            return;
        };
        let kind = activity.activity.as_str().to_string();
        let scan = activity.scan;
        let rect = browser_control_activity_rect(input);
        let target = browser_control_activity_target(input);
        self.browser_control.activity_seq += 1;
        let id = self.browser_control.activity_seq;
        let pointer = browser_control_activity_pointer(&kind);
        let point = browser_control_pointer_point(input, rect).or_else(|| {
            if matches!(kind.as_str(), "typing" | "pressing" | "scrolling") {
                Some((
                    self.browser_host_bounds.0 / 2.0,
                    self.browser_host_bounds.1 / 2.0,
                ))
            } else {
                None
            }
        });
        let entry = BrowserControlActiveActivity {
            tab_id: tab_id.to_string(),
            browser_id: GPUI_BROWSER_ID.to_string(),
            id,
            kind,
            scan,
            target,
            rect,
            pointer_kind: pointer.map(|(kind, _)| kind.to_string()),
            pointer_up: pointer.map(|(_, up)| up).unwrap_or(false),
            pointer_point: point,
        };
        let pointer_kind = entry.pointer_kind.clone();
        let pointer_point = entry.pointer_point;
        self.browser_control
            .activities
            .insert(tab_id.to_string(), entry);
        self.browser_control_publish_activity(tab_id);
        if let Some(pointer_kind) = pointer_kind {
            if pointer_kind == "down" {
                let _ = self.browser_control_publish_pointer("move", pointer_point, true);
                let _ = self.browser_control_publish_pointer("down", pointer_point, true);
            } else {
                let _ = self.browser_control_publish_pointer(&pointer_kind, pointer_point, false);
            }
        }
        let _ = controlled;
        let _ = cx;
    }

    pub fn browser_control_release_activity_for(&mut self, tab_id: &str) {
        let Some(activity) = self.browser_control.activities.remove(tab_id) else {
            return;
        };
        self.browser_control_publish_activity(tab_id);
        if activity.pointer_up {
            let point = activity.pointer_point;
            let _ = self.browser_control_publish_pointer("up", point, false);
        }
    }

    pub fn browser_control_reconcile_activities(&mut self, _cx: &mut Context<Self>) {
        if self.browser_control.activities.is_empty() {
            return;
        }
        let pending_tabs: std::collections::HashSet<String> = self
            .bridge_pending
            .iter()
            .filter(|pending| !pending.tab_id.is_empty())
            .map(|pending| pending.tab_id.clone())
            .collect();
        let finished: Vec<String> = self
            .browser_control
            .activities
            .keys()
            .filter(|tab_id| !pending_tabs.contains(*tab_id))
            .cloned()
            .collect();
        for tab_id in finished {
            self.browser_control_release_activity_for(&tab_id);
        }
    }

    pub fn browser_control_process_input_events(&mut self, cx: &mut Context<Self>) {
        let events: Vec<BrowserControlInputEvent> = {
            let mut inbox = browser_control_input_inbox()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inbox.drain(..).collect()
        };
        let now = browser_now_ms() as f64;
        for event in events {
            if event.kind == "permission-answer" {
                native_download_attribute_user(&event.tab_id);
                continue;
            }
            let Some(control) = self
                .browser_tabs
                .iter()
                .find(|tab| tab.id == event.tab_id)
                .and_then(|tab| tab.controlled.clone())
            else {
                if event.kind == "input" || (event.kind == "pointer" && matches!(event.pointer_kind.as_str(), "down" | "key" | "scroll" | "type")) { native_download_attribute_user(&event.tab_id); }
                continue;
            };
            if control.status != "running" && (event.kind == "input" || (event.kind == "pointer" && matches!(event.pointer_kind.as_str(), "down" | "key" | "scroll" | "type"))) { native_download_attribute_user(&event.tab_id); }
            match event.kind.as_str() {
                "resize" => {
                    if self.browser_control.state.surface.is_some() {
                        self.browser_control.state.receive_resizing(now);
                    }
                }
                "input" => {
                    if control.status == "running" {
                        self.browser_control.state.warn_blocked(now);
                    } else {
                        self.browser_control_clear_tab_control(&event.tab_id, cx);
                    }
                }
                "pointer" => {
                    let kind = event.pointer_kind.as_str();
                    if control.status != "running" {
                        if matches!(kind, "down" | "up" | "scroll" | "key" | "type") {
                            self.browser_control_clear_tab_control(&event.tab_id, cx);
                        }
                    } else if matches!(kind, "down" | "up" | "scroll" | "key" | "type") {
                        self.browser_control.state.warn_blocked(now);
                    } else if kind == "move" || kind == "down" || kind == "up" {
                        let Some(surface) = self.browser_control.state.surface.as_ref() else {
                            continue;
                        };
                        let browser_id = surface
                            .get("browserId")
                            .and_then(Value::as_str)
                            .unwrap_or(GPUI_BROWSER_ID)
                            .to_string();
                        let revision = value_revision(surface);
                        let payload = json!({
                            "browserId": browser_id,
                            "revision": revision,
                            "kind": kind,
                            "x": event.x,
                            "y": event.y,
                            "drag": event.drag,
                        });
                        if self
                            .browser_control
                            .state
                            .receive_pointer(&payload, now)
                        {
                            self.browser_control.pointer_at = now;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn browser_control_process_ui_actions(&mut self, cx: &mut Context<Self>) {
        let actions = browser_control_take_ui();
        for action in actions {
            match action {
                BrowserControlUiAction::WarnBlocked => {
                    self.browser_control
                        .state
                        .warn_blocked(browser_now_ms() as f64);
                }
                BrowserControlUiAction::ToggleRecords => {
                    self.browser_control.state.toggle_popover();
                }
                BrowserControlUiAction::TakeOver => {
                    let ids: Vec<String> = if let Some(tab_id) =
                        self.browser_control_active_tab_id()
                    {
                        vec![tab_id]
                    } else {
                        self.browser_tabs
                            .iter()
                            .filter(|tab| tab.controlled.is_some())
                            .map(|tab| tab.id.clone())
                            .collect()
                    };
                    for tab_id in ids {
                        native_download_attribute_user(&tab_id);
                        self.browser_control_clear_tab_control(&tab_id, cx);
                    }
                }
                BrowserControlUiAction::Download { record_id, action } => {
                    let record = self
                        .browser_control
                        .state
                        .records
                        .iter()
                        .find(|record| record.get("id").and_then(Value::as_str) == Some(record_id.as_str()))
                        .cloned();
                    let Some(record) = record else {
                        continue;
                    };
                    let path = record
                        .get("files")
                        .and_then(Value::as_array)
                        .and_then(|files| files.first())
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let Some(path) = path else {
                        continue;
                    };
                    match action.as_str() {
                        "show" => {
                            if let Some(id) = record.get("downloadId").and_then(Value::as_str) {
                                if let Err(error) = native_download_open(id, "show", self.locale()) { self.status = error; }
                            }
                        }
                        "move" => {
                            let source = PathBuf::from(&path);
                            let dir = source
                                .parent()
                                .map(Path::to_path_buf)
                                .unwrap_or_else(|| PathBuf::from("."));
                            let suggested = source
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("download")
                                .to_string();
                            let Some(download_id) = record.get("downloadId").and_then(Value::as_str).map(str::to_string) else { continue; };
                            let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
                            cx.spawn(async move |weak, acx| {
                                let picked = rx.await;
                                let _ = weak.update(acx, |this, cx| {
                                    match picked {
                                        Ok(Ok(Some(dest))) => {
                                            match native_download_move(&download_id, &source.to_string_lossy(), &dest.to_string_lossy()) {
                                                Ok(true) => {}
                                                Ok(false) => this.status = "Browser download can no longer be moved from this path".to_string(),
                                                Err(error) => this.status = error,
                                            }
                                        }
                                        _ => {}
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub fn browser_control_record_dialog(
        &mut self,
        dialog: &PendingPageDialog,
        accept: bool,
        by_agent: bool,
        text: Option<&str>,
    ) {
        let now = browser_now_ms() as f64;
        let Some(record) =
            browser_control_dialog_record_value(dialog, accept, by_agent, text, now)
        else {
            return;
        };
        self.browser_control
            .dialog_history
            .push((dialog.tab_id.clone(), record));
        let excess = self
            .browser_control
            .dialog_history
            .len()
            .saturating_sub(DIALOG_HISTORY_LIMIT);
        if excess > 0 {
            self.browser_control.dialog_history.drain(..excess);
        }
        self.browser_control.dialog_version += 1;
        self.browser_control.published_dialog_version = 0;
        if let Some((tab_id, _, _)) = self.browser_control.surface_key.clone() {
            if tab_id == dialog.tab_id {
                self.browser_control_publish_dialogs();
            }
        }
    }

    pub fn browser_control_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let before = self.browser_control_state_signature();
        self.browser_control_sync_main_controls(cx);
        self.browser_control_reconcile_activities(cx);
        self.browser_control_process_input_events(cx);
        self.browser_control_process_ui_actions(cx);
        let now = browser_now_ms() as f64;
        self.browser_control.state.tick(now);
        if let Some(pointer) = self.browser_control.state.pointer.as_mut() {
            if !self.browser_control.state.pressed
                && pointer.kind != "move"
                && self.browser_control.pointer_at > 0.0
                && now - self.browser_control.pointer_at > POINTER_IDLE_RESET_MS
            {
                pointer.kind = "move".to_string();
            }
        }
        let loading_tabs: Vec<String> = self
            .browser_tabs
            .iter()
            .filter_map(|tab| {
                let control = tab.controlled.as_ref()?;
                if control.status == "running" && tab.loading {
                    Some(tab.id.clone())
                } else {
                    None
                }
            })
            .collect();
        for tab_id in loading_tabs {
            self.browser_control.mode_synced.remove(&tab_id);
        }
        let mode_targets: Vec<(String, u64, String)> = self
            .browser_tabs
            .iter()
            .filter_map(|tab| {
                let control = tab.controlled.as_ref()?;
                if control.status != "running" || tab.loading || tab.view.is_none() {
                    return None;
                }
                let key = (tab.generation, tab.url.clone());
                if self.browser_control.mode_synced.get(&tab.id) == Some(&key) {
                    return None;
                }
                Some((tab.id.clone(), tab.generation, tab.url.clone()))
            })
            .collect();
        for (tab_id, generation, url) in mode_targets {
            self.browser_control_set_page_mode(&tab_id, "running", cx);
            self.browser_control
                .mode_synced
                .insert(tab_id, (generation, url));
        }
        self.browser_control_refresh_surface();
        before != self.browser_control_state_signature()
    }

    fn browser_control_state_signature(
        &self,
    ) -> (
        bool,
        Option<BrowserControlPointerState>,
        bool,
        bool,
        bool,
        usize,
        Option<BrowserControlActivityState>,
        usize,
        bool,
        i64,
    ) {
        let state = &self.browser_control.state;
        (
            state.surface.is_some(),
            state.pointer.clone(),
            state.pressed,
            state.blocked,
            state.popover_open,
            state.records.len(),
            state.activity.clone(),
            state.rings.len(),
            state.resizing,
            (state.clock / 1000.0).floor() as i64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog() -> PendingPageDialog {
        PendingPageDialog {
            dialog_id: "dialog-1".to_string(),
            tab_id: "tab-1".to_string(),
            kind: "confirm".to_string(),
            origin: "https://example.test".to_string(),
            message: "Continue?".to_string(),
            default_value: None,
            accept: None,
            multiple: None,
            files: None,
            target: None,
            repeat: None,
            opened_at_ms: 1000,
            user_only: false,
            agent_choice: None,
            linger_until: None,
        }
    }

    #[core::prelude::v1::test]
    fn builds_presentation_config_and_activity_payloads() {
        let config = browser_control_build_presentation(
            vec![json!({ "browserId": GPUI_BROWSER_ID, "sessionId": "s1", "turnId": "t1", "status": "running" })],
            Locale::En,
            "dark",
            false,
            true,
        );
        assert_eq!(config["colorScheme"], "dark");
        assert_eq!(config["reducedMotion"], true);
        assert_eq!(config["controls"][0]["browserId"], GPUI_BROWSER_ID);
        assert_eq!(config["labels"]["running"], "Agent is in control");
        let activity = BrowserControlActiveActivity {
            tab_id: "tab-1".to_string(),
            browser_id: GPUI_BROWSER_ID.to_string(),
            id: 7,
            kind: "clicking".to_string(),
            scan: false,
            target: Some("Submit".to_string()),
            rect: Some((1.0, 2.0, 30.0, 40.0)),
            pointer_kind: Some("down".to_string()),
            pointer_up: true,
            pointer_point: Some((5.0, 6.0)),
        };
        let value = browser_control_activity_value(GPUI_BROWSER_ID, 3, Some(&activity));
        assert_eq!(value["browserId"], GPUI_BROWSER_ID);
        assert_eq!(value["revision"], 3);
        assert_eq!(value["id"], 7);
        assert_eq!(value["activity"], "clicking");
        assert_eq!(value["target"], "Submit");
        assert_eq!(value["rect"]["width"], 30.0);
        let none = browser_control_activity_value(GPUI_BROWSER_ID, 3, None);
        assert_eq!(none["activity"], Value::Null);
    }

    #[core::prelude::v1::test]
    fn extracts_activity_target_rect_and_pointer_points() {
        let input = json!({
            "selector": "#submit",
            "rect": { "x": 10, "y": 20, "width": 30, "height": 40 }
        });
        assert_eq!(
            browser_control_activity_target(&input).as_deref(),
            Some("#submit")
        );
        assert_eq!(
            browser_control_activity_rect(&input),
            Some((10.0, 20.0, 30.0, 40.0))
        );
        assert_eq!(
            browser_control_pointer_point(&input, browser_control_activity_rect(&input)),
            Some((25.0, 40.0))
        );
        assert_eq!(
            browser_control_pointer_point(&json!({"point":{"x":3,"y":4}}), None),
            Some((3.0, 4.0))
        );
        assert_eq!(browser_control_activity_pointer("clicking"), Some(("down", true)));
        assert_eq!(browser_control_activity_pointer("hovering"), Some(("move", false)));
        assert_eq!(browser_control_activity_pointer("reading"), None);
    }

    #[core::prelude::v1::test]
    fn converts_dialog_settlement_to_record() {
        let record = browser_control_dialog_record_value(&dialog(), true, true, None, 2000.0).unwrap();
        assert_eq!(record["id"], "dialog-1");
        assert_eq!(record["kind"], "confirm");
        assert_eq!(record["outcome"], "accepted");
        assert_eq!(record["answerer"], "agent");
        assert_eq!(record["origin"], "https://example.test");
        assert_eq!(record["openedAt"], 1000.0);
        assert_eq!(record["settledAt"], 2000.0);
        let dismissed = browser_control_dialog_record_value(&dialog(), false, false, None, 3000.0).unwrap();
        assert_eq!(dismissed["outcome"], "dismissed");
        assert_eq!(dismissed["answerer"], "user");
        let mut unknown = dialog();
        unknown.kind = "unknown".to_string();
        assert!(browser_control_dialog_record_value(&unknown, true, false, None, 1.0).is_none());
    }

    #[core::prelude::v1::test]
    fn tab_presentation_maps_controller_and_defaults() {
        let tab = BrowserTabState {
            view: None,
            url: String::new(),
            id: "tab-1".to_string(),
            generation: 0,
            title_cache: String::new(),
            custom_title: String::new(),
            favicon: None,
            loading: false,
            muted: false,
            zoom_factor: 1.0,
            device: None,
            emulate_focus: false,
            controlled: Some(BrowserTabControl {
                lease_id: "lease".to_string(),
                session_id: "s1".to_string(),
                turn_id: "t1".to_string(),
                status: "running".to_string(),
                controller: Some(BrowserController {
                    run: BrowserSubagentRun {
                        agent_id: "a1".to_string(),
                        generation: 2,
                        turn_id: 3,
                    },
                    profile: Some("coder".to_string()),
                    description: None,
                }),
            }),
        };
        let value = browser_control_tab_presentation(&tab).unwrap();
        assert_eq!(value["browserId"], GPUI_BROWSER_ID);
        assert_eq!(value["sessionId"], "s1");
        assert_eq!(value["controller"]["run"]["agentId"], "a1");
        assert_eq!(value["controller"]["profile"], "coder");
        let mut plain = tab.clone();
        plain.controlled = None;
        assert!(browser_control_tab_presentation(&plain).is_none());
    }
}

#[cfg(test)]
mod bridge_extra_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn shared_tab_control_builds_presentation_and_running_flag() {
        let control = BrowserTabControl {
            lease_id: "lease-1".to_string(),
            session_id: "session-1".to_string(),
            turn_id: "turn-1".to_string(),
            status: "running".to_string(),
            controller: None,
        };
        assert!(control.is_running());
        let presentation = control.presentation(GPUI_BROWSER_ID);
        assert_eq!(presentation.browser_id, GPUI_BROWSER_ID);
        assert_eq!(presentation.session_id, "session-1");
        assert_eq!(presentation.turn_id.as_deref(), Some("turn-1"));
        assert_eq!(presentation.status, "running");
        let paused = BrowserTabControl { status: "paused".to_string(), ..control };
        assert!(!paused.is_running());
    }
}
