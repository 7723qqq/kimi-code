//! Port of `apps/desktop/src/main/browser/browser-overlay-preload.ts` (62 lines).
//!
//! The TS preload exposes one `contextBridge` object (`kimiBrowserOverlay`)
//! whose methods forward validated payloads to `ipcRenderer` and wrap incoming
//! channels with payload validators. Rust keeps the bridge as
//! [`BrowserOverlayPreload`] over the injectable [`BrowserOverlayIpc`] surface.
//!
//! The validators the preload reads from `shared/browser-overlay.ts` that the
//! Rust twin of that module does not have yet (`isBrowserOverlayConfig`,
//! `isBrowserOverlayShown`, `asModelSelectMenuPayload`) are implemented here
//! exactly as the TS TypeBox schemas define them, together with the exact
//! request parsers for the payloads the bridge sends or forwards where the
//! existing helper is lenient (see each function's doc comment).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Map;

use crate::apps::desktop::src::main::ipc::handlers::browserIpc::{
    as_browser_overlay_dialog_request, is_browser_overlay_id, parse_browser_overlay_form_action,
};
use crate::apps::desktop::src::shared::browser_overlay::is_browser_request_id as is_overlay_request_id;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-overlay-preload.ts";
pub const TS_LINES: usize = 62;

pub const TS_FUNCTIONS: &[&str] = &["onValidated"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

/// `contextBridge.exposeInMainWorld('kimiBrowserOverlay', bridge)`.
pub const BRIDGE_KEY: &str = "kimiBrowserOverlay";

pub const CH_READY: &str = "kimi:browser-overlay-ready";
pub const CH_RENDERED: &str = "kimi:browser-overlay-rendered";
pub const CH_HIDDEN: &str = "kimi:browser-overlay-hidden";
pub const CH_FORM_ACTION: &str = "kimi:browser-overlay-form-action";
pub const CH_ACTIVATE: &str = "kimi:browser-overlay-activate";
pub const CH_DISMISS: &str = "kimi:browser-overlay-dismiss";
pub const CH_FOCUS: &str = "kimi:browser-overlay-focus";
pub const CH_HOST_CONFIRM_REQUEST: &str = "kimi:browser-overlay-host-confirm-request";
pub const CH_CONFIG: &str = "kimi:browser-overlay-config";
pub const CH_SHOWN: &str = "kimi:browser-overlay-shown";
pub const CH_HIDE: &str = "kimi:browser-overlay-hide";
pub const CH_DISMISS_REQUEST: &str = "kimi:browser-overlay-dismiss-request";
pub const CH_HOST_CONFIRM_RESULT: &str = "kimi:browser-overlay-host-confirm-result";

pub const BROWSER_OVERLAY_PLACEMENTS: [&str; 4] = ["bottom-start", "bottom-end", "top-start", "top-end"];

// ---------------------------------------------------------------------------
// Electron surface.
// ---------------------------------------------------------------------------

/// The `ipcRenderer` surface: `send`, `on` (returning a subscription token for
/// the TS `removeListener` closure) and `removeListener`.
pub trait BrowserOverlayIpc {
    fn send(&mut self, channel: &str, payload: Option<Value>);
    fn subscribe(&mut self, channel: &str, listener: Box<dyn Fn(&Value) + Send>) -> u64;
    fn unsubscribe(&mut self, channel: &str, id: u64);
}

/// The `BrowserOverlayRendererBridge` object exposed to the overlay renderer
/// (the 13 methods of the TS `bridge` object).
pub trait BrowserOverlayRendererBridge {
    fn ready(&mut self);
    fn rendered(&mut self, payload: &Value);
    fn hidden(&mut self, payload: &Value);
    fn submit_form(&mut self, payload: &Value);
    fn activate(&mut self, payload: &Value);
    fn dismiss(&mut self, payload: &Value);
    fn focus(&mut self);
    fn request_host_confirm(&mut self, payload: &Value);
    fn on_config(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_shown(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_hide(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_dismiss_request(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
    fn on_host_confirm_result(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64;
}

/// `onValidated`: subscribe, run `cb` with the original payload only when
/// `validate` accepts it, and hand back the subscription token.
fn on_validated<I: BrowserOverlayIpc>(
    ipc: &mut I,
    channel: &str,
    validate: fn(&Value) -> bool,
    cb: Box<dyn Fn(&Value) + Send>,
) -> u64 {
    ipc.subscribe(
        channel,
        Box::new(move |payload| {
            if validate(payload) {
                cb(payload);
            }
        }),
    )
}

pub struct BrowserOverlayPreload<'a, I: BrowserOverlayIpc> {
    ipc: &'a mut I,
}

impl<'a, I: BrowserOverlayIpc> BrowserOverlayPreload<'a, I> {
    pub fn new(ipc: &'a mut I) -> Self {
        Self { ipc }
    }
}

impl<'a, I: BrowserOverlayIpc> BrowserOverlayRendererBridge for BrowserOverlayPreload<'a, I> {
    fn ready(&mut self) {
        self.ipc.send(CH_READY, None);
    }

    fn rendered(&mut self, payload: &Value) {
        if let Some(request) = as_rendered(payload) {
            self.ipc.send(CH_RENDERED, Some(request));
        }
    }

    fn hidden(&mut self, payload: &Value) {
        if let Some(request) = as_browser_overlay_visibility_request(payload) {
            self.ipc.send(CH_HIDDEN, Some(request));
        }
    }

    fn submit_form(&mut self, payload: &Value) {
        if let Some(request) = as_form_action(payload) {
            self.ipc.send(CH_FORM_ACTION, Some(request));
        }
    }

    fn activate(&mut self, payload: &Value) {
        if let Some(request) = as_activate(payload) {
            self.ipc.send(CH_ACTIVATE, Some(request));
        }
    }

    fn dismiss(&mut self, payload: &Value) {
        if let Some(request) = as_dismiss(payload) {
            self.ipc.send(CH_DISMISS, Some(request));
        }
    }

    fn focus(&mut self) {
        self.ipc.send(CH_FOCUS, None);
    }

    fn request_host_confirm(&mut self, payload: &Value) {
        if let Some(request) = as_browser_overlay_visibility_request(payload) {
            self.ipc.send(CH_HOST_CONFIRM_REQUEST, Some(request));
        }
    }

    fn on_config(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        self.ipc.subscribe(
            CH_CONFIG,
            Box::new(move |payload| {
                if is_browser_overlay_config(payload) {
                    cb(payload);
                }
            }),
        )
    }

    fn on_shown(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        on_validated(&mut *self.ipc, CH_SHOWN, is_browser_overlay_shown, cb)
    }

    fn on_hide(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        on_validated(
            &mut *self.ipc,
            CH_HIDE,
            |value| as_browser_overlay_visibility_request(value).is_some(),
            cb,
        )
    }

    fn on_dismiss_request(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        on_validated(&mut *self.ipc, CH_DISMISS_REQUEST, |value| as_dismiss(value).is_some(), cb)
    }

    fn on_host_confirm_result(&mut self, cb: Box<dyn Fn(&Value) + Send>) -> u64 {
        on_validated(
            &mut *self.ipc,
            CH_HOST_CONFIRM_RESULT,
            |value| as_host_confirm_result(value).is_some(),
            cb,
        )
    }
}

/// `contextBridge.exposeInMainWorld(BRIDGE_KEY, bridge)`.
pub fn expose_browser_overlay<'a, I: BrowserOverlayIpc>(
    ipc: &'a mut I,
    mut expose: impl FnMut(&str, &mut BrowserOverlayPreload<'a, I>),
) {
    let mut bridge = BrowserOverlayPreload::new(ipc);
    expose(BRIDGE_KEY, &mut bridge);
}

// ---------------------------------------------------------------------------
// Schema facts shared by the validators (`shared/browser-overlay.ts`).
// ---------------------------------------------------------------------------

fn is_text_len(value: &Value, min: usize, max: usize) -> bool {
    value
        .as_str()
        .map(|text| (min..=max).contains(&text.encode_utf16().count()))
        .unwrap_or(false)
}

fn is_ascii_code(text: &str, max: usize, allowed: impl Fn(char) -> bool) -> bool {
    (1..=max).contains(&text.encode_utf16().count()) && text.chars().all(allowed)
}

/// `IconName`: 1..=64 of `[A-Za-z0-9:_.-]`.
fn is_icon_name(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| is_ascii_code(text, 64, |ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '.' | '-')))
        .unwrap_or(false)
}

/// `Type.Number`: a JSON number (serde never carries NaN or infinities).
fn is_finite_number(value: &Value) -> bool {
    value.as_f64().map(f64::is_finite).unwrap_or(false)
}

fn is_number_min(value: &Value, min: f64) -> bool {
    value.as_f64().map(|number| number.is_finite() && number >= min).unwrap_or(false)
}

fn is_number_in(value: &Value, min: f64, max: f64) -> bool {
    value
        .as_f64()
        .map(|number| number.is_finite() && number >= min && number <= max)
        .unwrap_or(false)
}

/// `Type.Integer` semantics (`Number.isInteger`) with a lower bound.
fn is_integer_min(value: &Value, min: f64) -> bool {
    value
        .as_f64()
        .map(|number| number.is_finite() && number.fract() == 0.0 && number >= min)
        .unwrap_or(false)
}

fn is_integer_in(value: &Value, min: f64, max: f64) -> bool {
    value
        .as_f64()
        .map(|number| number.is_finite() && number.fract() == 0.0 && number >= min && number <= max)
        .unwrap_or(false)
}

fn field_id(record: &Map<String, Value>, key: &str) -> bool {
    record.get(key).map(is_browser_overlay_id).unwrap_or(false)
}

fn field_icon(record: &Map<String, Value>, key: &str) -> bool {
    match record.get(key) {
        None => true,
        Some(value) => is_icon_name(value),
    }
}

/// `Label`: 1..=256.
fn field_label(record: &Map<String, Value>, key: &str) -> bool {
    record.get(key).map(|value| is_text_len(value, 1, 256)).unwrap_or(false)
}

/// A required string of at most `max` UTF-16 units (no minimum).
fn field_str_max(record: &Map<String, Value>, key: &str, max: usize) -> bool {
    record.get(key).map(|value| is_text_len(value, 0, max)).unwrap_or(false)
}

fn field_opt_str_max(record: &Map<String, Value>, key: &str, max: usize) -> bool {
    match record.get(key) {
        None => true,
        Some(value) => is_text_len(value, 0, max),
    }
}

fn field_flag(record: &Map<String, Value>, key: &str) -> bool {
    match record.get(key) {
        None => true,
        Some(value) => value.is_boolean(),
    }
}

fn field_opt_enum(record: &Map<String, Value>, key: &str, allowed: &[&str]) -> bool {
    match record.get(key) {
        None => true,
        Some(value) => value.as_str().map(|text| allowed.contains(&text)).unwrap_or(false),
    }
}

/// An optional key: absent passes, present must satisfy `check`.
fn optional_field(record: &Map<String, Value>, key: &str, check: impl Fn(&Value) -> bool) -> bool {
    match record.get(key) {
        None => true,
        Some(value) => check(value),
    }
}

fn keys_within(record: &Map<String, Value>, allowed: &[&str]) -> bool {
    record.keys().all(|key| allowed.contains(&key.as_str()))
}

/// `TextRange = { start: Integer(0..); end: Integer(0..) }`,
/// `additionalProperties: false`.
fn is_text_range(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    record.len() == 2
        && ["start", "end"]
            .iter()
            .all(|key| record.get(*key).map(|item| is_integer_min(item, 0.0)).unwrap_or(false))
}

// ---------------------------------------------------------------------------
// Menu items and menu config (`MenuItem`, `MenuFields`, `MenuConfig`).
// ---------------------------------------------------------------------------

/// `ItemAction = { id: Id; label: Label; icon: IconName; keepOpen?: boolean }`.
fn is_item_action(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    field_id(record, "id")
        && field_label(record, "label")
        && record.get("icon").map(is_icon_name).unwrap_or(false)
        && field_flag(record, "keepOpen")
}

/// One branch of the `MenuItem` union (the branches are selected by `kind`).
fn is_menu_item(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    match record.get("kind").and_then(Value::as_str) {
        Some("separator") => true,
        Some("section" | "note") => {
            field_id(record, "id")
                && field_str_max(record, "label", 1024)
                && match record.get("size") {
                    None => true,
                    Some(size) => size.as_str() == Some("xs"),
                }
        }
        Some("choices") => {
            if !field_id(record, "id") || !field_str_max(record, "label", 1024) || !field_icon(record, "icon") {
                return false;
            }
            if !record.get("value").map(Value::is_string).unwrap_or(false) {
                return false;
            }
            let Some(options) = record.get("options").and_then(Value::as_array) else {
                return false;
            };
            if options.is_empty() || options.len() > 8 {
                return false;
            }
            for option in options {
                let Some(option) = option.as_object() else {
                    return false;
                };
                if !field_id(option, "id") || !field_str_max(option, "label", 256) {
                    return false;
                }
            }
            if !field_flag(record, "disabled") {
                return false;
            }
            match record.get("notice") {
                None => true,
                Some(notice) => {
                    let Some(notice) = notice.as_object() else {
                        return false;
                    };
                    field_str_max(notice, "message", 256)
                        && field_str_max(notice, "linkLabel", 64)
                        && field_id(notice, "action")
                }
            }
        }
        Some("zoom") => {
            field_id(record, "id")
                && field_label(record, "label")
                && field_icon(record, "icon")
                && field_label(record, "value")
                && field_id(record, "decreaseAction")
                && field_label(record, "decreaseLabel")
                && field_id(record, "increaseAction")
                && field_label(record, "increaseLabel")
                && field_id(record, "resetAction")
                && field_label(record, "resetLabel")
                && field_flag(record, "decreaseDisabled")
                && field_flag(record, "increaseDisabled")
                && field_flag(record, "resetDisabled")
        }
        Some("item") => {
            if !field_id(record, "id") || !field_label(record, "label") || !field_icon(record, "icon") {
                return false;
            }
            if !optional_field(record, "favicon", Value::is_string) {
                return false;
            }
            if !optional_field(record, "shortcut", |shortcut| {
                shortcut
                    .as_array()
                    .map(|list| list.len() <= 8 && list.iter().all(|item| is_text_len(item, 1, 24)))
                    .unwrap_or(false)
            }) {
                return false;
            }
            for key in ["disabled", "selected", "danger", "starred", "keepOpen"] {
                if !field_flag(record, key) {
                    return false;
                }
            }
            for key in ["labelRanges", "descriptionRanges"] {
                if !optional_field(record, key, |ranges| {
                    ranges
                        .as_array()
                        .map(|list| list.len() <= 64 && list.iter().all(is_text_range))
                        .unwrap_or(false)
                }) {
                    return false;
                }
            }
            if !optional_field(record, "metrics", |metrics| {
                metrics
                    .as_array()
                    .map(|list| {
                        list.len() <= 4
                            && list.iter().all(|metric| {
                                metric
                                    .as_object()
                                    .map(|metric| field_label(metric, "label") && field_label(metric, "value"))
                                    .unwrap_or(false)
                            })
                    })
                    .unwrap_or(false)
            }) {
                return false;
            }
            if !field_opt_str_max(record, "description", 1024) || !field_opt_str_max(record, "detail", 1024) {
                return false;
            }
            if !optional_field(record, "tone", |tone| matches!(tone.as_str(), Some("warning" | "danger"))) {
                return false;
            }
            if !optional_field(record, "actions", |actions| {
                actions
                    .as_array()
                    .map(|list| list.len() <= 4 && list.iter().all(is_item_action))
                    .unwrap_or(false)
            }) {
                return false;
            }
            match record.get("progress") {
                None => true,
                Some(progress) => {
                    let Some(progress) = progress.as_object() else {
                        return false;
                    };
                    field_label(progress, "label")
                        && optional_field(progress, "value", |value| is_number_in(value, 0.0, 1.0))
                        && field_flag(progress, "paused")
                }
            }
        }
        _ => false,
    }
}

/// `MenuConfig.Check`: `MenuFields` plus `kind: 'menu'`, `requestId`,
/// `width` (minimum 1, overriding the `MenuFields` minimum 180) and
/// `minWidth` (minimum 1).
pub fn is_browser_overlay_menu_config(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if record.get("kind").and_then(Value::as_str) != Some("menu") {
        return false;
    }
    if !record.get("requestId").map(is_overlay_request_id).unwrap_or(false) {
        return false;
    }
    if !field_id(record, "menuId") {
        return false;
    }
    if !record.get("anchor").map(|anchor| as_browser_bounds(anchor).is_some()).unwrap_or(false) {
        return false;
    }
    if !field_opt_enum(record, "placement", &BROWSER_OVERLAY_PLACEMENTS)
        || !field_opt_enum(record, "initialFocus", &["none", "first-item"])
    {
        return false;
    }
    if !optional_field(record, "offset", |offset| is_number_in(offset, -16.0, 32.0)) {
        return false;
    }
    if !optional_field(record, "width", |width| is_number_min(width, 1.0)) {
        return false;
    }
    if !optional_field(record, "minWidth", |width| is_number_min(width, 1.0)) {
        return false;
    }
    if !optional_field(record, "maxHeight", |height| is_integer_in(height, 1.0, 4096.0)) {
        return false;
    }
    for key in ["autoWidth", "preserveFocus", "submitOnCtrlEnter"] {
        if !field_flag(record, key) {
            return false;
        }
    }
    if !record
        .get("items")
        .and_then(Value::as_array)
        .map(|list| list.len() <= 2048 && list.iter().all(is_menu_item))
        .unwrap_or(false)
    {
        return false;
    }
    if !optional_field(record, "footerStart", |start| is_integer_min(start, 0.0)) {
        return false;
    }
    // `modelMenu` is `Type.Optional(Type.Unknown())`.
    field_opt_str_max(record, "query", 1024)
}

// ---------------------------------------------------------------------------
// Dialog config (`DialogFields`, `DialogInput`, `asBrowserOverlayDialogConfig`).
// ---------------------------------------------------------------------------

/// Every key of `DialogInput` (`DialogFields` plus `kind` and `requestId`),
/// which is `additionalProperties: false`.
const DIALOG_INPUT_KEYS: [&str; 25] = [
    "preserveFocus",
    "dismissible",
    "dialogId",
    "title",
    "message",
    "confirmLabel",
    "cancelLabel",
    "closeLabel",
    "variant",
    "loading",
    "initialFocus",
    "anchor",
    "boundary",
    "annotation",
    "placementSource",
    "viewport",
    "input",
    "checkbox",
    "preview",
    "auxiliary",
    "agent",
    "singleAction",
    "files",
    "kind",
    "requestId",
];

/// `DialogBounds = Object({ x, y, width, height: Number(0..32768) })`.
fn is_dialog_bounds(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    ["x", "y", "width", "height"]
        .iter()
        .all(|key| record.get(*key).map(|item| is_number_in(item, 0.0, 32768.0)).unwrap_or(false))
}

/// `preview.src`: `^data:image/(?:png|jpeg|webp);base64,[A-Za-z0-9+/=]+$`.
fn is_preview_src(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    if text.encode_utf16().count() > 4 * 1024 * 1024 {
        return false;
    }
    let Some(rest) = text.strip_prefix("data:image/") else {
        return false;
    };
    let Some(rest) = ["png", "jpeg", "webp"]
        .iter()
        .find_map(|kind| rest.strip_prefix(kind))
    else {
        return false;
    };
    let Some(data) = rest.strip_prefix(";base64,") else {
        return false;
    };
    !data.is_empty() && data.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '='))
}

/// `DialogInput.Check`: `DialogFields` with `kind` and `requestId` as unknowns,
/// `additionalProperties: false`.
fn is_dialog_input(record: &Map<String, Value>) -> bool {
    if !keys_within(record, &DIALOG_INPUT_KEYS) {
        return false;
    }
    if !field_id(record, "dialogId") || !field_label(record, "title") || !field_opt_str_max(record, "message", 4096) {
        return false;
    }
    for key in ["confirmLabel", "cancelLabel", "closeLabel"] {
        if !record.get(key).map(|value| is_text_len(value, 1, 128)).unwrap_or(false) {
            return false;
        }
    }
    if !field_opt_enum(record, "variant", &["primary", "danger"])
        || !field_opt_enum(record, "initialFocus", &["confirm", "cancel"])
        || !field_opt_enum(record, "placementSource", &["page", "anchor"])
    {
        return false;
    }
    for key in ["preserveFocus", "dismissible", "loading", "singleAction"] {
        if !field_flag(record, key) {
            return false;
        }
    }
    for key in ["anchor", "boundary"] {
        if !optional_field(record, key, is_dialog_bounds) {
            return false;
        }
    }
    if !optional_field(record, "annotation", |annotation| {
        parse_browser_annotation_details(annotation).is_some()
    }) {
        return false;
    }
    if !optional_field(record, "viewport", |viewport| {
        viewport.as_object().map(|viewport| {
            viewport.len() == 2
                && ["width", "height"]
                    .iter()
                    .all(|key| viewport.get(*key).map(|item| is_number_in(item, 1.0, 16384.0)).unwrap_or(false))
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "input", |input| {
        input.as_object().map(|input| {
            field_str_max(input, "label", 256)
                && field_str_max(input, "value", 10000)
                && field_opt_str_max(input, "placeholder", 256)
                && field_flag(input, "readOnly")
                && field_flag(input, "singleLine")
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "checkbox", |checkbox| {
        checkbox.as_object().map(|checkbox| {
            field_str_max(checkbox, "label", 256)
                && checkbox.get("checked").map(Value::is_boolean).unwrap_or(false)
                && field_flag(checkbox, "disabled")
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "preview", |preview| {
        preview.as_object().map(|preview| {
            preview.get("src").map(is_preview_src).unwrap_or(false)
                && preview.get("alt").map(|alt| is_text_len(alt, 0, 1024)).unwrap_or(false)
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "auxiliary", |auxiliary| {
        auxiliary.as_object().map(|auxiliary| {
            field_str_max(auxiliary, "label", 256) && field_flag(auxiliary, "disabled")
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "agent", |agent| {
        agent.as_object().map(|agent| {
            keys_within(agent, &["label", "hint", "chosen"])
                && field_id(agent, "label")
                && agent.get("hint").map(|hint| is_text_len(hint, 0, 512)).unwrap_or(false)
                && field_flag(agent, "chosen")
        }).unwrap_or(false)
    }) {
        return false;
    }
    optional_field(record, "files", |files| {
        files
            .as_array()
            .map(|list| list.len() <= 32 && list.iter().all(|file| is_text_len(file, 0, 4096)))
            .unwrap_or(false)
    })
}

/// `asBrowserOverlayDialogConfig`: `DialogKind.Check`, then the visibility
/// request and the normalized dialog request.
pub fn as_browser_overlay_dialog_config(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if record.get("kind").and_then(Value::as_str) != Some("dialog") {
        return None;
    }
    let visibility = as_browser_overlay_visibility_request(value)?;
    if !is_dialog_input(record) {
        return None;
    }
    let dialog = as_browser_overlay_dialog_request(value)?;
    let mut out = dialog.as_object()?.clone();
    out.insert("kind".into(), json!("dialog"));
    out.insert("requestId".into(), visibility.get("requestId")?.clone());
    Some(Value::Object(out))
}

/// `isBrowserOverlayConfig`.
pub fn is_browser_overlay_config(value: &Value) -> bool {
    if is_browser_overlay_menu_config(value) {
        let Some(record) = value.as_object() else {
            return false;
        };
        return match record.get("modelMenu") {
            None => record
                .get("items")
                .and_then(Value::as_array)
                .map(|items| !items.is_empty())
                .unwrap_or(false),
            Some(model_menu) => as_model_select_menu_payload(model_menu).is_some(),
        };
    }
    as_browser_overlay_dialog_config(value).is_some()
}

/// `isBrowserOverlayShown`.
pub fn is_browser_overlay_shown(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if !record.get("requestId").map(is_overlay_request_id).unwrap_or(false) {
        return false;
    }
    if !field_opt_enum(record, "placement", &BROWSER_OVERLAY_PLACEMENTS) {
        return false;
    }
    if !optional_field(record, "menuOffset", |offset| {
        offset.as_object().map(|offset| {
            offset.len() == 2 && ["x", "y"].iter().all(|key| offset.get(*key).map(is_finite_number).unwrap_or(false))
        }).unwrap_or(false)
    }) {
        return false;
    }
    if !optional_field(record, "menuBottom", is_finite_number) {
        return false;
    }
    optional_field(record, "menuFrame", |frame| {
        frame.as_object().map(|frame| {
            frame.len() == 4
                && ["x", "y", "viewportWidth", "viewportHeight"]
                    .iter()
                    .all(|key| frame.get(*key).map(is_finite_number).unwrap_or(false))
        }).unwrap_or(false)
    })
}

// ---------------------------------------------------------------------------
// Exact request parsers for the bridge payloads.
//
// `apps/desktop/src/shared/browser-overlay.ts` defines these as TypeBox
// schemas; the Rust twin of that module has lenient versions of some of them,
// so the preload validates against the exact schema here before delegating to
// the shared normalizer.
// ---------------------------------------------------------------------------

/// `ModelSelectMenuAction` union, `additionalProperties: false` per branch.
pub fn is_model_select_menu_action(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    match record.get("type").and_then(Value::as_str) {
        Some("select-model") => {
            keys_within(record, &["type", "modelId", "effort", "fromSearch"])
                && record.get("modelId").map(|item| is_text_len(item, 1, 512)).unwrap_or(false)
                && match record.get("effort") {
                    None => true,
                    Some(effort) => is_text_len(effort, 0, 32),
                }
                && field_flag(record, "fromSearch")
        }
        Some("select-effort") => {
            keys_within(record, &["type", "effort"])
                && record.get("effort").map(|item| is_text_len(item, 1, 32)).unwrap_or(false)
        }
        Some("select-provider") => {
            keys_within(record, &["type", "providerId"])
                && record.get("providerId").map(|item| is_text_len(item, 1, 256)).unwrap_or(false)
        }
        Some("select-option") => {
            keys_within(record, &["type", "optionId"])
                && record.get("optionId").map(|item| is_text_len(item, 1, 256)).unwrap_or(false)
        }
        Some("set-default-model") => {
            keys_within(record, &["type", "modelId"])
                && record.get("modelId").map(|item| is_text_len(item, 1, 512)).unwrap_or(false)
        }
        _ => false,
    }
}

/// `Rendered = Object({ requestId: BrowserRequestIdSchema,
/// ...Viewport.properties })`, then `{ requestId, width: ceil, height: ceil }`.
pub fn as_rendered(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_overlay_request_id(request_id) {
        return None;
    }
    let width = viewport_number(record, "width")?;
    let height = viewport_number(record, "height")?;
    Some(json!({ "requestId": request_id, "width": width.ceil(), "height": height.ceil() }))
}

/// `Viewport` member: `Number({ minimum: 1, maximum: 16384 })`.
fn viewport_number(record: &Map<String, Value>, key: &str) -> Option<f64> {
    let number = record.get(key)?.as_f64().filter(|number| number.is_finite())?;
    (1.0..=16384.0).contains(&number).then_some(number)
}

/// `FormAction = Object({ action, value, checked?, requestId })`: `value` is
/// required (it is not optional in `DialogActionFields`).
///
/// The Rust twin's `parse_browser_overlay_form_action` treats `value` as
/// optional, so the required key is enforced here before delegating.
pub fn as_form_action(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !record.get("value").map(Value::is_string).unwrap_or(false) {
        return None;
    }
    parse_browser_overlay_form_action(value)
}

/// `Activate = Object({ requestId, itemId: Id, modelAction?: ModelSelectMenuAction },
/// { additionalProperties: false })`.
pub fn as_activate(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !keys_within(record, &["requestId", "itemId", "modelAction"]) {
        return None;
    }
    let request_id = record.get("requestId")?;
    if !is_overlay_request_id(request_id) {
        return None;
    }
    let item_id = record.get("itemId")?;
    if !is_browser_overlay_id(item_id) {
        return None;
    }
    let mut out = Map::new();
    out.insert("requestId".into(), request_id.clone());
    out.insert("itemId".into(), item_id.clone());
    if let Some(model_action) = record.get("modelAction") {
        if !is_model_select_menu_action(model_action) {
            return None;
        }
        out.insert("modelAction".into(), model_action.clone());
    }
    Some(Value::Object(out))
}

/// `Dismiss = Object({ requestId, reason: Enum(['dismiss', 'escape']) },
/// { additionalProperties: false })`.
pub fn as_dismiss(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !keys_within(record, &["requestId", "reason"]) {
        return None;
    }
    let request_id = record.get("requestId")?;
    if !is_overlay_request_id(request_id) {
        return None;
    }
    let reason = record.get("reason")?.as_str()?;
    if reason != "dismiss" && reason != "escape" {
        return None;
    }
    Some(json!({ "requestId": request_id, "reason": reason }))
}

/// `HostConfirmResult = Object({ requestId, confirmed: boolean },
/// { additionalProperties: false })`.
pub fn as_host_confirm_result(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !keys_within(record, &["requestId", "confirmed"]) {
        return None;
    }
    let request_id = record.get("requestId")?;
    if !is_overlay_request_id(request_id) {
        return None;
    }
    let confirmed = record.get("confirmed")?.as_bool()?;
    Some(json!({ "requestId": request_id, "confirmed": confirmed }))
}

// ---------------------------------------------------------------------------
// asModelSelectMenuPayload (`shared/browser-overlay-model.ts`).
// ---------------------------------------------------------------------------

fn field_text_len(record: &Map<String, Value>, key: &str, min: usize, max: usize) -> bool {
    record.get(key).map(|value| is_text_len(value, min, max)).unwrap_or(false)
}

/// `Type.Array(Type.String({ maxLength: item_max }), { maxItems: array_max })`.
fn string_array(value: &Value, item_max: usize, array_max: usize) -> bool {
    value
        .as_array()
        .map(|list| list.len() <= array_max && list.iter().all(|item| is_text_len(item, 0, item_max)))
        .unwrap_or(false)
}

fn is_menu_model(value: &Value) -> bool {
    const KEYS: [&str; 8] = [
        "id",
        "provider",
        "model",
        "displayName",
        "maxContextSize",
        "capabilities",
        "supportEfforts",
        "defaultEffort",
    ];
    let Some(record) = value.as_object() else {
        return false;
    };
    keys_within(record, &KEYS)
        && field_text_len(record, "id", 1, 512)
        && field_text_len(record, "provider", 1, 256)
        && field_text_len(record, "model", 1, 512)
        && field_opt_str_max(record, "displayName", 512)
        && record.get("maxContextSize").map(|item| is_number_min(item, 0.0)).unwrap_or(false)
        && match record.get("capabilities") {
            None => true,
            Some(item) => string_array(item, 64, 32),
        }
        && match record.get("supportEfforts") {
            None => true,
            Some(item) => string_array(item, 32, 16),
        }
        && field_opt_str_max(record, "defaultEffort", 32)
}

fn menu_model_array(value: &Value, max: usize) -> bool {
    value
        .as_array()
        .map(|list| list.len() <= max && list.iter().all(is_menu_model))
        .unwrap_or(false)
}

fn is_menu_provider(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    keys_within(record, &["id", "label"]) && field_text_len(record, "id", 1, 256) && field_str_max(record, "label", 256)
}

fn is_menu_option(value: &Value) -> bool {
    const KEYS: [&str; 7] = ["id", "label", "description", "value", "selected", "disabled", "placement"];
    let Some(record) = value.as_object() else {
        return false;
    };
    keys_within(record, &KEYS)
        && field_text_len(record, "id", 1, 256)
        && field_str_max(record, "label", 512)
        && field_opt_str_max(record, "description", 512)
        && field_opt_str_max(record, "value", 256)
        && field_flag(record, "selected")
        && field_flag(record, "disabled")
        && matches!(record.get("placement").and_then(Value::as_str), Some("top" | "actions"))
}

/// `asModelSelectMenuPayload`: `ModelSelectMenuPayloadSchema.Parse` picks the
/// declared keys in schema order.
pub fn as_model_select_menu_payload(value: &Value) -> Option<Value> {
    const KEYS: [&str; 11] = [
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
    let record = value.as_object()?;
    if !keys_within(record, &KEYS) {
        return None;
    }
    if !menu_model_array(record.get("models")?, 2048)
        || !menu_model_array(record.get("recentModels")?, 3)
        || !menu_model_array(record.get("providerModels")?, 2048)
    {
        return None;
    }
    let providers = record.get("providers")?.as_array()?;
    if providers.len() > 256 || !providers.iter().all(is_menu_provider) {
        return None;
    }
    if !is_text_len(record.get("activeProvider")?, 0, 256)
        || !is_text_len(record.get("activeProviderLabel")?, 0, 256)
    {
        return None;
    }
    if !field_opt_str_max(record, "currentModelId", 512)
        || !field_opt_str_max(record, "currentEffort", 32)
        || !field_opt_str_max(record, "defaultModelId", 512)
    {
        return None;
    }
    if !optional_field(record, "effortDescriptions", |descriptions| {
        descriptions
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .all(|(key, item)| (1..=32).contains(&key.encode_utf16().count()) && is_text_len(item, 0, 1024))
            })
            .unwrap_or(false)
    }) {
        return None;
    }
    if !optional_field(record, "options", |options| {
        options
            .as_array()
            .map(|list| list.len() <= 32 && list.iter().all(is_menu_option))
            .unwrap_or(false)
    }) {
        return None;
    }
    let mut out = Map::new();
    for key in KEYS {
        if let Some(item) = record.get(key) {
            out.insert(key.to_string(), item.clone());
        }
    }
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct IpcInner {
        sent: Vec<(String, Option<Value>)>,
        listeners: Vec<(String, u64, Arc<Mutex<Box<dyn Fn(&Value) + Send>>>)>,
        next: u64,
    }
    #[derive(Clone, Default)]
    struct Ipc(Arc<Mutex<IpcInner>>);
    impl BrowserOverlayIpc for Ipc {
        fn send(&mut self, channel: &str, payload: Option<Value>) {
            self.0.lock().unwrap().sent.push((channel.to_string(), payload));
        }
        fn subscribe(&mut self, channel: &str, listener: Box<dyn Fn(&Value) + Send>) -> u64 {
            let mut guard = self.0.lock().unwrap();
            guard.next += 1;
            let id = guard.next;
            guard.listeners.push((channel.to_string(), id, Arc::new(Mutex::new(listener))));
            id
        }
        fn unsubscribe(&mut self, channel: &str, id: u64) {
            self.0.lock().unwrap().listeners.retain(|(c, i, _)| !(c == channel && *i == id));
        }
    }

    fn dispatch(ipc: &Ipc, channel: &str, payload: &Value) {
        let listeners: Vec<_> = ipc
            .0
            .lock()
            .unwrap()
            .listeners
            .iter()
            .filter(|(c, _, _)| c == channel)
            .map(|(_, _, listener)| listener.clone())
            .collect();
        for listener in listeners {
            let guard = listener.lock().unwrap();
            guard(payload);
        }
    }

    fn sent(ipc: &Ipc) -> Vec<(String, Option<Value>)> {
        ipc.0.lock().unwrap().sent.clone()
    }

    #[core::prelude::v1::test]
    fn sends_only_validated_payloads() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        {
            let mut bridge = BrowserOverlayPreload::new(&mut handle);
            let bridge = &mut bridge;
            bridge.ready();
            bridge.focus();
            bridge.rendered(&json!({ "requestId": 4, "width": 10.2, "height": 20 }));
            bridge.rendered(&json!({ "requestId": 0, "width": 1, "height": 1 }));
            bridge.rendered(&json!({ "requestId": 4, "width": 0.5, "height": 1 }));
            bridge.rendered(&json!({ "requestId": 4, "width": 1, "height": 20000 }));
            bridge.hidden(&json!({ "requestId": 2, "extra": true }));
            bridge.hidden(&json!({ "requestId": 2.5 }));
            bridge.submit_form(&json!({ "requestId": 1, "action": "confirm", "value": "hi", "checked": true }));
            bridge.submit_form(&json!({ "requestId": 1, "action": "confirm" }));
            bridge.submit_form(&json!({ "requestId": 1, "action": "other", "value": "" }));
            bridge.activate(&json!({ "requestId": 5, "itemId": "a" }));
            bridge.activate(&json!({ "requestId": 5, "itemId": "bad id" }));
            bridge.activate(&json!({ "requestId": 5 }));
            bridge.dismiss(&json!({ "requestId": 2, "reason": "escape" }));
            bridge.dismiss(&json!({ "requestId": 2, "reason": "other" }));
            bridge.request_host_confirm(&json!({ "requestId": 3 }));
            bridge.request_host_confirm(&json!({}));
        }
        let sent = sent(&ipc);
        let channels: Vec<&str> = sent.iter().map(|(channel, _)| channel.as_str()).collect();
        assert_eq!(
            channels,
            vec![
                CH_READY,
                CH_FOCUS,
                CH_RENDERED,
                CH_HIDDEN,
                CH_FORM_ACTION,
                CH_ACTIVATE,
                CH_DISMISS,
                CH_HOST_CONFIRM_REQUEST,
            ]
        );
        assert_eq!(sent[0].1, None);
        assert_eq!(sent[1].1, None);
        assert_eq!(sent[2].1, Some(json!({ "requestId": 4, "width": 11.0, "height": 20.0 })));
        assert_eq!(sent[3].1, Some(json!({ "requestId": 2 })));
        assert_eq!(
            sent[4].1,
            Some(json!({ "requestId": 1, "action": "confirm", "value": "hi", "checked": true }))
        );
        assert_eq!(sent[5].1, Some(json!({ "requestId": 5, "itemId": "a" })));
        assert_eq!(sent[6].1, Some(json!({ "requestId": 2, "reason": "escape" })));
        assert_eq!(sent[7].1, Some(json!({ "requestId": 3 })));
    }

    #[core::prelude::v1::test]
    fn normalizes_geometry_and_strips_unrelated_form_fields() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        {
            let mut bridge = BrowserOverlayPreload::new(&mut handle);
            let bridge = &mut bridge;
            bridge.rendered(&json!({ "requestId": 3, "width": 220.2, "height": 160.1, "extra": true }));
            bridge.rendered(&json!({ "requestId": 3, "width": -1, "height": 160 }));
            bridge.rendered(&Value::Null);
            bridge.submit_form(&json!({ "requestId": 3, "action": "confirm", "value": "", "checked": false, "extra": true }));
        }
        assert_eq!(
            sent(&ipc),
            vec![
                (CH_RENDERED.to_string(), Some(json!({ "requestId": 3, "width": 221.0, "height": 161.0 }))),
                (
                    CH_FORM_ACTION.to_string(),
                    Some(json!({ "requestId": 3, "action": "confirm", "value": "", "checked": false }))
                ),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn config_listener_accepts_dialogs_and_rejects_malformed() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        let hits = Arc::new(Mutex::new(Vec::<Value>::new()));
        let recorder = hits.clone();
        {
            let mut bridge = BrowserOverlayPreload::new(&mut handle);
            bridge.on_config(Box::new(move |value| recorder.lock().unwrap().push(value.clone())));
        }
        let dialog = json!({
            "kind": "dialog", "requestId": 2, "dialogId": "global-confirm",
            "title": "Clear browsing data", "message": "Cookies will be deleted.",
            "checkbox": { "label": "Include screenshot", "checked": false },
            "confirmLabel": "Clear", "cancelLabel": "Cancel", "closeLabel": "Close",
            "variant": "danger", "viewport": { "width": 1200, "height": 800 }
        });
        dispatch(&ipc, CH_CONFIG, &dialog);
        for invalid in [
            json!({ "kind": "dialog", "requestId": 2, "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C", "action": "rm -rf" }),
            json!({ "kind": "dialog", "requestId": 2, "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C", "variant": "unknown" }),
            json!({ "kind": "dialog", "requestId": 2, "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C", "checkbox": { "label": "L", "checked": "false" } }),
            json!({ "kind": "dialog", "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C" }),
            json!({ "kind": "dialog", "requestId": 2, "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C", "viewport": { "width": 0, "height": 800 } }),
            json!({ "kind": "dialog", "requestId": 2, "dialogId": "d", "title": "T", "confirmLabel": "C", "cancelLabel": "C", "closeLabel": "C", "annotation": { "bad": true } }),
        ] {
            dispatch(&ipc, CH_CONFIG, &invalid);
        }
        assert_eq!(hits.lock().unwrap().as_slice(), &[dialog]);
    }

    #[core::prelude::v1::test]
    fn config_listener_filters_menu_configs() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        let hits = Arc::new(Mutex::new(Vec::<Value>::new()));
        let recorder = hits.clone();
        {
            let mut bridge = BrowserOverlayPreload::new(&mut handle);
            bridge.on_config(Box::new(move |value| recorder.lock().unwrap().push(value.clone())));
        }
        let menu = json!({
            "kind": "menu", "requestId": 1, "menuId": "m1",
            "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [{ "kind": "item", "id": "i1", "label": "Open" }]
        });
        let empty_menu = json!({
            "kind": "menu", "requestId": 1, "menuId": "m1",
            "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 }, "items": []
        });
        dispatch(&ipc, CH_CONFIG, &menu);
        dispatch(&ipc, CH_CONFIG, &empty_menu);
        dispatch(&ipc, CH_CONFIG, &json!({ "kind": "menu" }));
        assert_eq!(hits.lock().unwrap().as_slice(), &[menu]);
    }

    #[core::prelude::v1::test]
    fn preserves_host_layout_dimensions_while_validating_menu_fields() {
        let base = json!({
            "kind": "menu", "requestId": 1, "menuId": "layout",
            "anchor": { "x": 0, "y": 0, "width": 28, "height": 28 },
            "items": [{ "kind": "item", "id": "open", "label": "Open", "disabled": false }]
        });
        for width in [1, 1200] {
            let mut layout = base.clone();
            layout["width"] = json!(width);
            layout["minWidth"] = json!(1);
            layout["maxHeight"] = json!(300);
            layout["autoWidth"] = json!(true);
            assert!(is_browser_overlay_config(&layout));
        }
        for invalid in [
            json!({ "kind": "unknown", "requestId": 1, "menuId": "layout", "anchor": { "x": 0, "y": 0, "width": 28, "height": 28 }, "items": [] }),
            json!({ "kind": "menu", "requestId": 1, "menuId": "layout", "anchor": { "x": 0, "y": 0, "width": 28, "height": 28 }, "items": [], "maxHeight": -1 }),
            json!({ "kind": "menu", "requestId": 1, "menuId": "layout", "anchor": { "x": 0, "y": 0, "width": 28, "height": 28 }, "items": [{ "kind": "item", "id": "open", "label": "Open", "disabled": "false" }] }),
            json!({ "kind": "menu", "requestId": 1, "menuId": "layout", "anchor": { "x": 0, "y": 0, "width": 28, "height": 28 }, "items": [{ "kind": "item", "id": "open", "label": "x".repeat(257) }] }),
        ] {
            assert!(!is_browser_overlay_config(&invalid));
        }
    }

    #[core::prelude::v1::test]
    fn menu_config_covers_every_item_branch() {
        let valid = json!({
            "kind": "menu", "requestId": 1, "menuId": "m1",
            "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "items": [
                { "kind": "separator" },
                { "kind": "section", "id": "s1", "label": "Section", "size": "xs" },
                { "kind": "note", "id": "n1", "label": "Note" },
                {
                    "kind": "choices", "id": "c1", "label": "Choice", "value": "a",
                    "options": [{ "id": "a", "label": "A" }],
                    "notice": { "message": "m", "linkLabel": "l", "action": "n1" }
                },
                {
                    "kind": "zoom", "id": "z1", "label": "Zoom", "value": "100%",
                    "decreaseAction": "z-out", "decreaseLabel": "Out",
                    "increaseAction": "z-in", "increaseLabel": "In",
                    "resetAction": "z-reset", "resetLabel": "Reset"
                },
                {
                    "kind": "item", "id": "i1", "label": "Item", "favicon": "https://example.test/f.ico",
                    "shortcut": ["Ctrl", "K"], "actions": [{ "id": "a1", "label": "Act", "icon": "check" }],
                    "progress": { "label": "p", "value": 0.5, "paused": true },
                    "labelRanges": [{ "start": 0, "end": 2 }]
                }
            ]
        });
        assert!(is_browser_overlay_config(&valid));
        let mut bad_item = valid.clone();
        bad_item["items"][5]["label"] = json!("");
        assert!(!is_browser_overlay_menu_config(&bad_item));
        let mut bad_anchor = valid.clone();
        bad_anchor["anchor"]["x"] = json!(-1);
        assert!(!is_browser_overlay_menu_config(&bad_anchor));
        let mut bad_range = valid.clone();
        bad_range["items"][5]["labelRanges"][0]["extra"] = json!(1);
        assert!(!is_browser_overlay_menu_config(&bad_range));
        let mut bad_icon = valid.clone();
        bad_icon["items"][5]["actions"][0]["icon"] = json!("bad icon");
        assert!(!is_browser_overlay_menu_config(&bad_icon));
        let mut too_many_items = valid.clone();
        too_many_items["items"] = Value::Array((0..2049).map(|_| json!({ "kind": "separator" })).collect());
        assert!(!is_browser_overlay_menu_config(&too_many_items));
        let mut bad_options = valid.clone();
        bad_options["items"][3]["options"] = json!([]);
        assert!(!is_browser_overlay_menu_config(&bad_options));
        // `MenuConfig.Check` (TypeBox) accepts any string `value`; the choice
        // must be one of the options only in `asBrowserOverlayMenuRequest`.
        let mut unknown_value = valid.clone();
        unknown_value["items"][3]["value"] = json!("b");
        assert!(is_browser_overlay_menu_config(&unknown_value));
        let mut empty_value = valid.clone();
        empty_value["items"][3]["value"] = json!("");
        assert!(is_browser_overlay_menu_config(&empty_value));
    }

    #[core::prelude::v1::test]
    fn config_check_requires_items_or_a_valid_model_menu() {
        let base = json!({
            "kind": "menu", "requestId": 1, "menuId": "m1",
            "anchor": { "x": 0, "y": 0, "width": 10, "height": 10 }, "items": []
        });
        assert!(!is_browser_overlay_config(&base));
        let mut model_menu = base.clone();
        model_menu["modelMenu"] = json!({
            "models": [], "recentModels": [], "providerModels": [], "providers": [],
            "activeProvider": "", "activeProviderLabel": ""
        });
        assert!(is_browser_overlay_config(&model_menu));
        model_menu["modelMenu"]["models"] = json!([{ "id": "m", "provider": "p", "model": "k2", "maxContextSize": 0 }]);
        assert!(is_browser_overlay_config(&model_menu));
        model_menu["modelMenu"]["models"] = json!([{ "id": "m", "provider": "p", "model": "k2", "maxContextSize": 0, "extra": 1 }]);
        assert!(!is_browser_overlay_config(&model_menu));
    }

    #[core::prelude::v1::test]
    fn model_menu_payload_picks_schema_keys() {
        let payload = json!({
            "models": [], "recentModels": [], "providerModels": [],
            "providers": [{ "id": "p1", "label": "Provider" }],
            "activeProvider": "p1", "activeProviderLabel": "Provider",
            "currentModelId": "m1",
            "effortDescriptions": { "high": "More effort" },
            "options": [{ "id": "o1", "label": "Option", "placement": "top" }],
            "ignored": true
        });
        assert!(as_model_select_menu_payload(&payload).is_none());
        let mut clean = payload.clone();
        clean.as_object_mut().unwrap().remove("ignored");
        let parsed = as_model_select_menu_payload(&clean).unwrap();
        assert_eq!(parsed["currentModelId"], json!("m1"));
        assert_eq!(parsed["effortDescriptions"]["high"], json!("More effort"));
        assert_eq!(parsed.as_object().unwrap().len(), 9);
        let mut bad_placement = clean.clone();
        bad_placement["options"][0]["placement"] = json!("bottom");
        assert!(as_model_select_menu_payload(&bad_placement).is_none());
        let mut bad_provider = clean;
        bad_provider["providers"][0]["extra"] = json!(1);
        assert!(as_model_select_menu_payload(&bad_provider).is_none());
    }

    #[core::prelude::v1::test]
    fn validates_shown_and_hide_lifecycle_pushes() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let record = |name: &'static str, sink: &Arc<Mutex<Vec<(String, Value)>>>| {
            let sink = sink.clone();
            Box::new(move |value: &Value| sink.lock().unwrap().push((name.to_string(), value.clone())))
                as Box<dyn Fn(&Value) + Send>
        };
        let ids = {
            let mut bridge = BrowserOverlayPreload::new(&mut handle);
            let bridge = &mut bridge;
            (
                bridge.on_shown(record("shown", &seen)),
                bridge.on_hide(record("hide", &seen)),
                bridge.on_dismiss_request(record("dismiss", &seen)),
                bridge.on_host_confirm_result(record("confirm", &seen)),
            )
        };
        dispatch(&ipc, CH_SHOWN, &json!({ "requestId": 1, "placement": "bottom-end" }));
        dispatch(&ipc, CH_SHOWN, &json!({ "requestId": 2 }));
        dispatch(&ipc, CH_SHOWN, &json!({ "requestId": 1, "placement": "sideways" }));
        dispatch(&ipc, CH_SHOWN, &json!({ "requestId": 1, "menuOffset": { "x": 1 } }));
        dispatch(&ipc, CH_HIDE, &json!({ "requestId": 1 }));
        dispatch(&ipc, CH_HIDE, &json!({ "requestId": 0 }));
        dispatch(&ipc, CH_DISMISS_REQUEST, &json!({ "requestId": 1, "reason": "dismiss" }));
        dispatch(&ipc, CH_DISMISS_REQUEST, &json!({ "requestId": 0, "reason": "dismiss" }));
        dispatch(&ipc, CH_DISMISS_REQUEST, &json!({ "requestId": 1, "reason": "bogus" }));
        dispatch(&ipc, CH_DISMISS_REQUEST, &json!({ "requestId": 1, "reason": "dismiss", "extra": 1 }));
        dispatch(&ipc, CH_HOST_CONFIRM_RESULT, &json!({ "requestId": 1, "confirmed": false }));
        dispatch(&ipc, CH_HOST_CONFIRM_RESULT, &json!({ "requestId": 1, "confirmed": "no" }));
        let seen = seen.lock().unwrap();
        let names: Vec<&str> = seen.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["shown", "shown", "hide", "dismiss", "confirm"]);
        assert_eq!(seen[1].1, json!({ "requestId": 2 }));
        assert_eq!(seen[3].1, json!({ "requestId": 1, "reason": "dismiss" }));
        assert_eq!(seen[4].1, json!({ "requestId": 1, "confirmed": false }));
        drop(seen);
        handle.unsubscribe(CH_SHOWN, ids.0);
        handle.unsubscribe(CH_HIDE, ids.1);
        handle.unsubscribe(CH_DISMISS_REQUEST, ids.2);
        handle.unsubscribe(CH_HOST_CONFIRM_RESULT, ids.3);
        assert!(ipc.0.lock().unwrap().listeners.is_empty());
    }

    #[core::prelude::v1::test]
    fn exposes_bridge_under_the_kimi_key() {
        let ipc = Ipc::default();
        let mut handle = ipc.clone();
        let mut keys = Vec::new();
        expose_browser_overlay(&mut handle, |key, bridge| {
            keys.push(key.to_string());
            bridge.ready();
        });
        assert_eq!(keys, vec![BRIDGE_KEY.to_string()]);
        assert_eq!(sent(&ipc), vec![(CH_READY.to_string(), None)]);
    }
}
