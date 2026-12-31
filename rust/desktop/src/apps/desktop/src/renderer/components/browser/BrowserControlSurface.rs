//! Browser agent-control overlay surface.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserControlSurface.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::shared::browser_control::{
    browser_control_duration, parse_browser_control_dialogs, parse_browser_control_pointer,
    BrowserControlDialogs, BrowserControlPointer,
};
use crate::apps::desktop::src::renderer::lib::browserDialogRecords::browser_dialog_record_icon;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserControlSurface.vue";
pub const TS_LINES: usize = 342;

pub const TS_FUNCTIONS: &[&str] = &["targetStyle", "edgeStyle", "receivePointer", "receiveActivity"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const RESIZE_SETTLE_MS: u64 = 150;
pub const TITLE_LINGER_MS: u64 = 1000;
pub const TARGET_VISIBLE_MS: u64 = 600;
pub const MAX_RINGS: usize = 8;
pub const MAX_SCANS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserControlPointerState {
    pub x: f64,
    pub y: f64,
    pub kind: String,
    pub instant: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserControlActivityState {
    pub id: Option<i64>,
    pub kind: String,
    pub target: Option<String>,
    pub rect: Option<(f64, f64, f64, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserControlSurfaceState {
    pub surface: Option<Value>,
    pub pointer: Option<BrowserControlPointerState>,
    pub pressed: bool,
    pub blocked: bool,
    pub blocked_until: f64,
    pub popover_open: bool,
    pub records: Vec<Value>,
    pub seen: Vec<String>,
    pub rings: Vec<(u64, f64, f64)>,
    pub next_ring: u64,
    pub activity: Option<BrowserControlActivityState>,
    pub scans: Vec<u64>,
    pub scanned_activities: Vec<i64>,
    pub next_scan: u64,
    pub resizing: bool,
    pub resizing_until: f64,
    pub clock: f64,
}

fn value_logical_id(value: &Value) -> Option<String> {
    value
        .get("browserId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn value_revision(value: &Value) -> i64 {
    value.get("revision").and_then(Value::as_i64).unwrap_or(0)
}

fn record_key(record: &Value) -> String {
    let id = record.get("id").and_then(Value::as_str).unwrap_or("");
    let settled = record.get("settledAt").and_then(Value::as_f64).unwrap_or(0.0);
    format!("{id}:{settled}")
}

pub fn browser_control_target_style(
    version: (f64, f64),
    activity: Option<&BrowserControlActivityState>,
) -> Option<(f64, f64, f64, f64)> {
    let rect = activity?.rect?;
    let left = rect.0.max(0.0);
    let top = rect.1.max(0.0);
    let width = version.0.min(rect.0 + rect.2) - left;
    let height = version.1.min(rect.1 + rect.3) - top;
    if width > 0.0 && height > 0.0 {
        Some((left, top, width, height))
    } else {
        None
    }
}

pub fn browser_control_pointer_label(
    labels: &Value,
    pointer: Option<&BrowserControlPointerState>,
) -> String {
    let pointer = match pointer {
        Some(pointer) => pointer,
        None => return String::new(),
    };
    let key = match pointer.kind.as_str() {
        "type" => "typing",
        "key" => "key",
        "scroll" => "scrolling",
        _ => "pointer",
    };
    labels
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

pub fn browser_control_record_answer(labels: &Value, record: &Value) -> String {
    let dialogs = labels.get("dialogs").cloned().unwrap_or(Value::Null);
    let template = dialogs.get("answeredBy").and_then(Value::as_str).unwrap_or("");
    let outcome = record.get("outcome").and_then(Value::as_str).unwrap_or("");
    let answerer = record.get("answerer").and_then(Value::as_str).unwrap_or("");
    let outcome_label = dialogs
        .get("outcomes")
        .and_then(|v| v.get(outcome))
        .and_then(Value::as_str)
        .unwrap_or(outcome);
    let answerer_label = dialogs
        .get("answerers")
        .and_then(|v| v.get(answerer))
        .and_then(Value::as_str)
        .unwrap_or(answerer);
    template
        .replace("{outcome}", outcome_label)
        .replace("{answerer}", answerer_label)
}

impl BrowserControlSurfaceState {
    pub fn new() -> Self {
        let mut state = Self::default();
        state.seen = Vec::new();
        state
    }

    pub fn surface_labels(&self) -> Value {
        self.surface
            .as_ref()
            .and_then(|surface| surface.get("labels"))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn elapsed(&self, now_ms: f64) -> String {
        let Some(surface) = self.surface.as_ref() else {
            return String::new();
        };
        let started = surface.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0);
        let template = surface
            .get("labels")
            .and_then(|labels| labels.get("elapsed"))
            .and_then(Value::as_str)
            .unwrap_or("{time}");
        template.replace("{time}", &browser_control_duration(started, now_ms))
    }

    pub fn status_title(&self, labels: &Value) -> String {
        let running = labels.get("running").and_then(Value::as_str).unwrap_or("");
        let mut title = running.to_string();
        if let Some(activity) = &self.activity {
            let name = labels
                .get("activities")
                .and_then(|activities| activities.get(&activity.kind))
                .and_then(Value::as_str)
                .unwrap_or(&activity.kind);
            title = match activity.target.as_deref() {
                Some(target) => labels
                    .get("activityTarget")
                    .and_then(Value::as_str)
                    .unwrap_or("{activity} · {target}")
                    .replace("{activity}", name)
                    .replace("{target}", target),
                None => name.to_string(),
            };
        }
        match self
            .surface
            .as_ref()
            .and_then(|surface| surface.get("controller"))
            .and_then(Value::as_str)
        {
            Some(controller) => format!("{controller} · {title}"),
            None => title,
        }
    }

    pub fn receive_surface(&mut self, next: Option<Value>) {
        let same_revision = self
            .surface
            .as_ref()
            .map(value_revision)
            == next.as_ref().map(value_revision)
            && self.surface.is_some() == next.is_some();
        if !same_revision {
            self.pointer = None;
            self.rings.clear();
            self.pressed = false;
            self.blocked = false;
            self.blocked_until = 0.0;
            self.activity = None;
            self.scans.clear();
            self.scanned_activities.clear();
            self.records.clear();
            self.seen.clear();
            self.popover_open = false;
        }
        self.surface = next;
    }

    fn current_matches(&self, browser_id: &str, revision: i64) -> bool {
        let Some(surface) = &self.surface else {
            return false;
        };
        value_logical_id(surface).as_deref() == Some(browser_id)
            && value_revision(surface) == revision
    }

    pub fn receive_pointer(&mut self, value: &Value, now_ms: f64) -> bool {
        let Some(pointer) = parse_browser_control_pointer(value) else {
            return false;
        };
        if !self.current_matches(&pointer.browser_id, pointer.revision) {
            return false;
        }
        if pointer.kind == "blocked" {
            self.warn_blocked(now_ms);
            return true;
        }
        if pointer.kind == "reset" {
            self.pointer = None;
            self.rings.clear();
            self.pressed = false;
            return true;
        }
        if let (Some(x), Some(y)) = (pointer.x, pointer.y) {
            let instant = self.pointer.is_none() || pointer.drag == Some(true);
            self.pointer = Some(BrowserControlPointerState {
                x,
                y,
                kind: pointer.kind.clone(),
                instant,
            });
        } else if let Some(current) = self.pointer.as_mut() {
            current.kind = pointer.kind.clone();
        }
        if pointer.kind == "down" && self.pointer.is_some() {
            self.pressed = true;
        } else if pointer.kind == "up" {
            self.pressed = false;
            if let Some(current) = self.pointer.as_ref() {
                self.next_ring += 1;
                let id = self.next_ring;
                self.rings.push((id, current.x, current.y));
                if self.rings.len() > MAX_RINGS {
                    self.rings.remove(0);
                }
            }
        }
        true
    }

    pub fn warn_blocked(&mut self, now_ms: f64) {
        self.blocked = true;
        self.blocked_until = now_ms + 1000.0;
    }

    pub fn receive_activity(&mut self, value: &Value) {
        let Some(browser_id) = value.get("browserId").and_then(Value::as_str) else {
            return;
        };
        let revision = value_revision(value);
        if !self.current_matches(browser_id, revision) {
            return;
        }
        let id = value.get("id").and_then(Value::as_i64);
        let activity = value.get("activity").and_then(Value::as_str);
        let target = value.get("target").and_then(Value::as_str).map(str::to_string);
        if activity.is_none() {
            self.activity = None;
            return;
        }
        let scan = value.get("scan").and_then(Value::as_bool).unwrap_or(false);
        if scan {
            if let Some(id) = id {
                if !self.scanned_activities.contains(&id) {
                    self.scanned_activities.push(id);
                    if self.scanned_activities.len() > 32 {
                        self.scanned_activities.remove(0);
                    }
                    self.next_scan += 1;
                    let next = self.next_scan;
                    self.scans.push(next);
                    if self.scans.len() > MAX_SCANS {
                        self.scans.remove(0);
                    }
                }
            }
        }
        let rect = value.get("rect").and_then(|rect| {
            let object = rect.as_object()?;
            Some((
                object.get("x")?.as_f64()?,
                object.get("y")?.as_f64()?,
                object.get("width")?.as_f64()?,
                object.get("height")?.as_f64()?,
            ))
        });
        self.activity = Some(BrowserControlActivityState {
            id,
            kind: activity.unwrap_or("").to_string(),
            target,
            rect,
        });
    }

    pub fn receive_dialogs(&mut self, value: &Value) {
        let Some(dialogs) = parse_browser_control_dialogs(value) else {
            return;
        };
        if !self.current_matches(&dialogs.browser_id, dialogs.revision) {
            return;
        }
        self.records = dialogs.records;
        if self.popover_open {
            self.mark_records_seen();
        }
        if self.records.is_empty() {
            self.popover_open = false;
        }
    }

    pub fn receive_resizing(&mut self, now_ms: f64) {
        self.resizing = true;
        self.resizing_until = now_ms + RESIZE_SETTLE_MS as f64;
    }

    pub fn tick(&mut self, now_ms: f64) {
        self.clock = now_ms;
        if self.blocked && now_ms >= self.blocked_until {
            self.blocked = false;
        }
        if self.resizing && now_ms >= self.resizing_until {
            self.resizing = false;
        }
    }

    pub fn mark_records_seen(&mut self) {
        self.seen = self.records.iter().map(record_key).collect();
    }

    pub fn toggle_popover(&mut self) {
        self.popover_open = !self.popover_open;
        if self.popover_open {
            self.mark_records_seen();
        }
    }

    pub fn unseen_count(&self) -> usize {
        self.records
            .iter()
            .filter(|record| !self.seen.contains(&record_key(record)))
            .count()
    }

    pub fn newest_records(&self) -> Vec<Value> {
        self.records.iter().rev().cloned().collect()
    }

    pub fn record_icon(record: &Value) -> &'static str {
        record
            .get("kind")
            .and_then(Value::as_str)
            .map(browser_dialog_record_icon)
            .unwrap_or("dialog")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserControlUiAction {
    TakeOver,
    ToggleRecords,
    WarnBlocked,
    Download { record_id: String, action: String },
}

fn browser_control_ui_inbox() -> &'static std::sync::Mutex<Vec<BrowserControlUiAction>> {
    static INBOX: std::sync::OnceLock<std::sync::Mutex<Vec<BrowserControlUiAction>>> =
        std::sync::OnceLock::new();
    INBOX.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn browser_control_send_ui(action: BrowserControlUiAction) {
    let mut inbox = browser_control_ui_inbox()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if inbox.len() < 64 {
        inbox.push(action);
    }
}

pub fn browser_control_take_ui() -> Vec<BrowserControlUiAction> {
    let mut inbox = browser_control_ui_inbox()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    inbox.drain(..).collect()
}

pub fn browser_control_surface_el(th: Theme, state: &BrowserControlSurfaceState) -> AnyElement {
    browser_control_surface_el_sized(th, state, (1200.0, 800.0))
}

pub fn browser_control_surface_el_sized(
    th: Theme,
    state: &BrowserControlSurfaceState,
    viewport: (f64, f64),
) -> AnyElement {
    let Some(_surface) = &state.surface else {
        return div().into_any_element();
    };
    let labels = state.surface_labels();
    let title = state.status_title(&labels);
    let elapsed = state.elapsed(state.clock);
    let dialogs = labels.get("dialogs").cloned().unwrap_or(Value::Null);
    let show_label = dialogs
        .get("showInFolder")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let move_label = dialogs
        .get("move")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut toolbar = div()
        .id("browser-control-toolbar")
        .absolute()
        .bottom(px(20.))
        .left(px(20.))
        .right(px(20.))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .rounded(px(20.))
        .border(px(1.))
        .border_color(if state.blocked { th.danger } else { th.line })
        .bg(th.bg)
        .px(px(12.))
        .py(px(6.))
        .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(12.)).text_color(th.text).child(title))
                .child(div().text_size(px(11.)).text_color(th.muted).child(elapsed)),
        )
        .child(div().flex_1());
    let unseen = state.unseen_count();
    if !state.records.is_empty() {
        toolbar = toolbar.child(
            div()
                .id("browser-control-records")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(10.))
                .border(px(1.))
                .border_color(th.line)
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.text)
                .child(if unseen > 0 {
                    if unseen > 99 {
                        "99+".to_string()
                    } else {
                        unseen.to_string()
                    }
                } else {
                    "•".to_string()
                })
                .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                    cx.stop_propagation();
                    browser_control_send_ui(BrowserControlUiAction::ToggleRecords);
                }),
        );
    }
    toolbar = toolbar.child(
        div()
            .id("browser-control-takeover")
            .px(px(12.))
            .py(px(5.))
            .rounded(px(14.))
            .border(px(1.))
            .border_color(th.line)
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(th.text)
            .child(
                labels
                    .get("takeover")
                    .and_then(Value::as_str)
                    .unwrap_or("Take over")
                    .to_string(),
            )
            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                cx.stop_propagation();
                browser_control_send_ui(BrowserControlUiAction::TakeOver);
            }),
    );
    let mut root = div()
        .id("browser-control-surface")
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
            cx.stop_propagation();
            browser_control_send_ui(BrowserControlUiAction::WarnBlocked);
        })
        .on_mouse_down(MouseButton::Right, |_ev, _w, cx| {
            cx.stop_propagation();
            browser_control_send_ui(BrowserControlUiAction::WarnBlocked);
        })
        .child(toolbar);
    for (ring_id, x, y) in &state.rings {
        root = root.child(
            div()
                .id(("browser-control-ring", *ring_id))
                .absolute()
                .left(px((*x - 9.0) as f32))
                .top(px((*y - 9.0) as f32))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .border(px(1.5))
                .border_color(th.accent),
        );
    }
    if let Some(pointer) = &state.pointer {
        let label = browser_control_pointer_label(&labels, Some(pointer));
        root = root.child(
            div()
                .id("browser-control-pointer")
                .absolute()
                .left(px(pointer.x as f32))
                .top(px(pointer.y as f32))
                .when(state.pressed, |d| {
                    d.border(px(1.)).border_color(th.accent).rounded_full()
                })
                .child(
                    div()
                        .ml(px(12.))
                        .px(px(6.))
                        .rounded(px(8.))
                        .bg(th.text)
                        .text_color(th.bg)
                        .text_size(px(10.))
                        .child(label),
                ),
        );
    }
    if let Some((x, y, width, height)) =
        browser_control_target_style(viewport, state.activity.as_ref())
    {
        root = root.child(
            div()
                .id("browser-control-target")
                .absolute()
                .left(px(x as f32))
                .top(px(y as f32))
                .w(px(width as f32))
                .h(px(height as f32))
                .border(px(1.))
                .border_color(th.accent)
                .rounded(px(4.)),
        );
    }
    if state.popover_open && !state.records.is_empty() {
        let mut list = div()
            .id("browser-control-popover")
            .absolute()
            .bottom(px(60.))
            .left(px(20.))
            .right(px(20.))
            .max_h(px(220.))
            .overflow_y_scroll()
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .flex()
            .flex_col()
            .p(px(4.))
            .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                cx.stop_propagation();
            });
        for record in state.newest_records() {
            let icon = BrowserControlSurfaceState::record_icon(&record);
            let kind = record.get("kind").and_then(Value::as_str).unwrap_or("");
            let outcome = record.get("outcome").and_then(Value::as_str).unwrap_or("");
            let origin = record.get("origin").and_then(Value::as_str).unwrap_or("");
            let answer = browser_control_record_answer(&labels, &record);
            let record_id = record
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let has_files = record
                .get("files")
                .and_then(Value::as_array)
                .map(|files| !files.is_empty())
                .unwrap_or(false);
            let mut row = div()
                .id(format!(
                    "browser-control-record-{icon}-{outcome}-{origin}-{record_id}"
                ))
                .flex()
                .flex_col()
                .px(px(8.))
                .py(px(4.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(format!("{} · {}", kind, origin)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(answer),
                );
            if record.get("message").and_then(Value::as_str).is_some() {
                row = row.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.text)
                        .child(
                            record
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        ),
                );
            }
            if has_files && !record_id.is_empty() {
                let mut actions = div().flex().flex_row().gap_1().mt(px(2.));
                if !show_label.is_empty() {
                    let rid = record_id.clone();
                    actions = actions.child(
                        div()
                            .id(format!("browser-control-show-{record_id}"))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(7.))
                            .border(px(1.))
                            .border_color(th.line)
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.text)
                            .child(show_label.clone())
                            .on_mouse_down(MouseButton::Left, move |_ev, _w, cx| {
                                cx.stop_propagation();
                                browser_control_send_ui(BrowserControlUiAction::Download {
                                    record_id: rid.clone(),
                                    action: "show".to_string(),
                                });
                            }),
                    );
                }
                if !move_label.is_empty() {
                    let rid = record_id.clone();
                    actions = actions.child(
                        div()
                            .id(format!("browser-control-move-{record_id}"))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(7.))
                            .border(px(1.))
                            .border_color(th.line)
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.text)
                            .child(move_label.clone())
                            .on_mouse_down(MouseButton::Left, move |_ev, _w, cx| {
                                cx.stop_propagation();
                                browser_control_send_ui(BrowserControlUiAction::Download {
                                    record_id: rid.clone(),
                                    action: "move".to_string(),
                                });
                            }),
                    );
                }
                row = row.child(actions);
            }
            list = list.child(row);
        }
        root = root.child(list);
    }
    root.into_any_element()
}

/// `edgeStyle`: computes CSS inset and border-radius values for the control edge overlay.
pub fn edge_style(insets: [f64; 4], corners: &[f64]) -> Value {
    let [top, right, bottom, left] = insets;
    let radius = corners
        .iter()
        .map(|r| format!("{r}px"))
        .collect::<Vec<_>>()
        .join(" ");
    json!({
        "top": format!("{top}px"),
        "right": format!("{right}px"),
        "bottom": format!("{bottom}px"),
        "left": format!("{left}px"),
        "borderRadius": radius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn surface_json() -> Value {
        json!({
            "browserId": "b1",
            "revision": 2,
            "startedAt": 1000.0,
            "labels": {
                "running": "Running",
                "elapsed": "Elapsed {time}",
                "takeover": "Take over",
                "pointer": "Pointer",
                "typing": "Typing",
                "key": "Key",
                "scrolling": "Scrolling",
                "activityTarget": "{activity} on {target}",
                "activities": { "click": "Click" },
                "dialogs": {
                    "button": "Dialogs",
                    "title": "Dialogs",
                    "answeredBy": "{answerer} chose {outcome}",
                    "showInFolder": "Show",
                    "move": "Move",
                    "kinds": { "download": "Download" },
                    "outcomes": { "saved": "Saved" },
                    "answerers": { "user": "User" }
                }
            },
            "colorScheme": "dark",
            "reducedMotion": false,
            "corners": [0.0, 0.0, 0.0, 0.0],
            "insets": [0.0, 0.0, 0.0, 0.0]
        })
    }

    #[core::prelude::v1::test]
    fn tracks_pointer_clicks_and_resets_on_revision_change() {
        let mut state = BrowserControlSurfaceState::new();
        state.receive_surface(Some(surface_json()));
        assert_eq!(state.elapsed(62_900.0), "Elapsed 1:01");
        assert!(state.receive_pointer(&json!({"browserId":"b1","revision":2,"kind":"move","x":10,"y":20}), 0.0));
        assert!(state.receive_pointer(&json!({"browserId":"b1","revision":2,"kind":"down"}), 0.0));
        assert!(state.pressed);
        assert!(state.receive_pointer(&json!({"browserId":"b1","revision":2,"kind":"up"}), 0.0));
        assert!(!state.pressed);
        assert_eq!(state.rings.len(), 1);
        assert_eq!(browser_control_pointer_label(&state.surface_labels(), state.pointer.as_ref()), "Pointer");
        assert!(!state.receive_pointer(&json!({"browserId":"b1","revision":3,"kind":"move","x":1,"y":1}), 0.0));
        state.receive_pointer(&json!({"browserId":"b1","revision":2,"kind":"reset"}), 0.0);
        assert!(state.pointer.is_none());
        state.receive_activity(&json!({"browserId":"b1","revision":2,"id":7,"activity":"click","target":"Button","rect":{"x":1,"y":2,"width":10,"height":20}}));
        assert_eq!(state.status_title(&state.surface_labels()), "Click on Button");
        assert_eq!(browser_control_target_style((1200.0, 800.0), state.activity.as_ref()), Some((1.0, 2.0, 10.0, 20.0)));
        assert!(state.receive_pointer(&json!({"browserId":"b1","revision":2,"kind":"blocked"}), 100.0));
        assert!(state.blocked);
        state.tick(1200.0);
        assert!(!state.blocked);
    }

    #[core::prelude::v1::test]
    fn tracks_dialog_records_and_seen_state() {
        let mut state = BrowserControlSurfaceState::new();
        state.receive_surface(Some(surface_json()));
        state.receive_dialogs(&json!({
            "browserId": "b1",
            "revision": 2,
            "records": [{ "id": "r1", "kind": "download", "origin": "https://example.com", "outcome": "saved", "answerer": "user", "openedAt": 1, "settledAt": 5 }]
        }));
        assert_eq!(state.records.len(), 1);
        assert_eq!(state.unseen_count(), 1);
        state.toggle_popover();
        assert!(state.popover_open);
        assert_eq!(state.unseen_count(), 0);
        let answer = browser_control_record_answer(&state.surface_labels(), &state.records[0]);
        assert_eq!(answer, "User chose Saved");
        assert_eq!(BrowserControlSurfaceState::record_icon(&state.records[0]), "download");
        state.receive_surface(Some(json!({ "browserId": "b1", "revision": 3 })));
        assert!(state.records.is_empty());
        assert!(!state.popover_open);
    }
}

#[cfg(test)]
mod ui_action_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn queues_and_drains_ui_actions() {
        let _ = browser_control_take_ui();
        browser_control_send_ui(BrowserControlUiAction::TakeOver);
        browser_control_send_ui(BrowserControlUiAction::ToggleRecords);
        browser_control_send_ui(BrowserControlUiAction::Download {
            record_id: "r1".to_string(),
            action: "show".to_string(),
        });
        let actions = browser_control_take_ui();
        assert_eq!(
            actions,
            vec![
                BrowserControlUiAction::TakeOver,
                BrowserControlUiAction::ToggleRecords,
                BrowserControlUiAction::Download {
                    record_id: "r1".to_string(),
                    action: "show".to_string(),
                }
            ]
        );
        assert!(browser_control_take_ui().is_empty());
    }
}

pub trait BrowserControlSurfaceHost {
    fn viewport_size(&self) -> (f64, f64);
    fn download_action(&mut self, browser_id: &str, revision: i64, record_id: &str, action: &str);
    fn take_over(&mut self, browser_id: &str, revision: i64);
    fn restart_blocked_css_animation(&mut self);
}

impl BrowserControlSurfaceState {
    pub fn resize(&mut self, _host: &dyn BrowserControlSurfaceHost) {
        self.pointer = None;
        self.rings.clear();
        self.pressed = false;
    }

    pub fn record_answer(&self, record: &Value) -> String {
        browser_control_record_answer(&self.surface_labels(), record)
    }

    pub fn record_time(record: &Value) -> String {
        let secs = (record.get("settledAt").and_then(Value::as_f64).unwrap_or(0.0) as i64).div_euclid(1000);
        let tod = secs.rem_euclid(86_400);
        format!(
            "{:02}:{:02}:{:02}",
            tod / 3600,
            (tod % 3600) / 60,
            tod % 60
        )
    }

    pub fn download_action(
        &self,
        host: &mut dyn BrowserControlSurfaceHost,
        record_id: &str,
        action: &str,
    ) {
        if let Some(ref surface) = self.surface {
            let bid = surface
                .get("browserId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rev = surface.get("revision").and_then(Value::as_i64).unwrap_or(0);
            host.download_action(bid, rev, record_id, action);
        }
    }

    pub fn restart_blocked_animation(&self, host: &mut dyn BrowserControlSurfaceHost) {
        if self.blocked {
            host.restart_blocked_css_animation();
        }
    }

    pub fn block_scroll(
        &mut self,
        host: &mut dyn BrowserControlSurfaceHost,
        inside_popover: bool,
        inside_toolbar: bool,
        now_ms: f64,
    ) -> bool {
        if inside_popover {
            return false;
        }
        if !inside_toolbar {
            self.restart_blocked_animation(host);
            self.blocked = true;
            self.blocked_until = now_ms + 1000.0;
        }
        true
    }

    pub fn on_keydown(
        &mut self,
        host: &mut dyn BrowserControlSurfaceHost,
        key: &str,
        inside_toolbar: bool,
        now_ms: f64,
    ) -> bool {
        if key == "Escape" && self.popover_open {
            self.popover_open = false;
            return true;
        }
        if !inside_toolbar {
            self.restart_blocked_animation(host);
            self.blocked = true;
            self.blocked_until = now_ms + 1000.0;
        }
        false
    }

    pub fn clear_activity(&mut self) {
        self.activity = None;
    }

    pub fn reset_activity(&mut self) {
        self.clear_activity();
        self.scans.clear();
    }

    pub fn clear_target(&mut self) {
        if let Some(ref mut act) = self.activity {
            act.rect = None;
        }
    }

    pub fn hide_edge_while_resizing(&mut self, now_ms: f64) {
        self.resizing = true;
        self.resizing_until = now_ms + 150.0;
    }

    pub fn take_over(&self, host: &mut dyn BrowserControlSurfaceHost) {
        if let Some(ref surface) = self.surface {
            let bid = surface
                .get("browserId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rev = surface.get("revision").and_then(Value::as_i64).unwrap_or(0);
            host.take_over(bid, rev);
        }
    }
}
