//! Browser overlay model: entries, dialog config, layout and hit-testing
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const BROWSER_OVERLAY_GUTTER: f32 = 12.0;
pub const BROWSER_OVERLAY_VIEWPORT_MARGIN: f32 = 8.0;
pub const BROWSER_OVERLAY_PROVISIONAL_HEIGHT: f32 = 720.0;
pub const BROWSER_ZOOM_STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayActionButton {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub keep_open: bool,
}

#[derive(Clone, Debug)]
pub enum BrowserOverlayEntryData {
    Separator,
    Section {
    id: String,
    label: String,
    },
    Note {
    id: String,
    label: String,
    },
    Choices {
    id: String,
    label: String,
    icon: String,
    value: String,
    options: Vec<(String, String)>,
    disabled: bool,
    notice: Option<(String, String, String)>,
    },
    Zoom {
    id: String,
    label: String,
    icon: String,
    value: String,
    decrease_action: String,
    decrease_label: String,
    increase_action: String,
    increase_label: String,
    reset_action: String,
    reset_label: String,
    decrease_disabled: bool,
    increase_disabled: bool,
    reset_disabled: bool,
    },
    Item {
    id: String,
    label: String,
    icon: String,
    favicon: Option<String>,
    shortcut: Vec<String>,
    disabled: bool,
    selected: Option<bool>,
    danger: bool,
    starred: bool,
    keep_open: bool,
    label_ranges: Vec<(usize, usize)>,
    description_ranges: Vec<(usize, usize)>,
    metrics: Vec<(String, String)>,
    description: Option<String>,
    detail: Option<String>,
    tone: Option<String>,
    actions: Vec<BrowserOverlayActionButton>,
    progress: Option<(String, Option<f64>, bool)>,
    },
}

pub fn browser_overlay_item(id: &str, label: &str, icon: &str) -> BrowserOverlayEntryData {
    BrowserOverlayEntryData::Item {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        favicon: None,
        shortcut: Vec::new(),
        disabled: false,
        selected: None,
        danger: false,
        starred: false,
        keep_open: false,
        label_ranges: Vec::new(),
        description_ranges: Vec::new(),
        metrics: Vec::new(),
        description: None,
        detail: None,
        tone: None,
        actions: Vec::new(),
        progress: None,
    }
}

#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayAgentMark {
    pub label: String,
    pub hint: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayDialogInputData {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub read_only: bool,
    pub single_line: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserOverlayDialogData {
    pub dialog_id: String,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub close_label: String,
    pub variant_primary: bool,
    pub dismissible: bool,
    pub single_action: bool,
    pub loading: bool,
    pub preserve_focus: bool,
    pub agent: Option<BrowserOverlayAgentMark>,
    pub input: Option<BrowserOverlayDialogInputData>,
    pub checkbox: Option<(String, bool, bool)>,
    pub auxiliary: Option<(String, bool)>,
    pub files: Vec<String>,
    pub page_dialog_id: Option<String>,
    pub agent_choice: Option<bool>,
    pub annotation: Option<BrowserCaptureData>,
}

#[derive(Clone, Debug)]
pub enum BrowserOverlayConfigData {
    Menu {
    menu_id: String,
    anchor: (f32, f32, f32, f32),
    placement: String,
    offset: f32,
    width: f32,
    max_height: Option<f32>,
    auto_width: bool,
    preserve_focus: bool,
    initial_focus_first: bool,
    items: Vec<BrowserOverlayEntryData>,
    footer_start: Option<usize>,
    query: String,
    },
    Dialog(BrowserOverlayDialogData),
}

impl BrowserOverlayConfigData {
    fn dialog_id(&self) -> Option<&str> {
        match self {
            BrowserOverlayConfigData::Dialog(d) => Some(d.dialog_id.as_str()),
            _ => None,
        }
    }
    fn menu_id(&self) -> Option<&str> {
        match self {
            BrowserOverlayConfigData::Menu { menu_id, .. } => Some(menu_id.as_str()),
            _ => None,
        }
    }
    pub fn identity(&self) -> String {
        match self {
            BrowserOverlayConfigData::Menu { menu_id, .. } => format!("menu:{menu_id}"),
            BrowserOverlayConfigData::Dialog(d) => format!("dialog:{}", d.dialog_id),
        }
    }
}

#[derive(Clone, Debug)]
pub enum BrowserOverlayActionMsg {
    MenuItem {
    menu_id: String,
    item_id: String,
    keep_open: bool,
    },
    DialogAction {
    dialog_id: String,
    action: String,
    value: Option<String>,
    checked: Option<bool>,
    },
    Dismiss {
    reason: String,
    value: Option<String>,
    },
}

pub static BROWSER_OVERLAY_SENDER: OnceLock<Sender<BrowserOverlayActionMsg>> = OnceLock::new();
pub static BROWSER_DIALOG_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn browser_overlay_send(msg: BrowserOverlayActionMsg) {
    if let Some(tx) = BROWSER_OVERLAY_SENDER.get() {
        let _ = tx.send(msg);
    }
}

pub struct BrowserOverlayRegistry {
    pub current: Option<(u64, BrowserOverlayConfigData)>,
    pub next_request_id: u64,
    pub scheme: String,
    pub locale: Locale,
}

pub fn browser_overlay_state() -> &'static Arc<std::sync::Mutex<BrowserOverlayRegistry>> {
    static STATE: OnceLock<Arc<std::sync::Mutex<BrowserOverlayRegistry>>> = OnceLock::new();
    STATE.get_or_init(|| {
        Arc::new(std::sync::Mutex::new(BrowserOverlayRegistry {
            current: None,
            next_request_id: 0,
            scheme: "system".to_string(),
            locale: Locale::En,
        }))
    })
}

pub fn browser_overlay_current() -> Option<(u64, BrowserOverlayConfigData)> {
    browser_overlay_state()
        .lock()
        .ok()
        .and_then(|g| g.current.clone())
}

pub fn browser_overlay_set(cfg: BrowserOverlayConfigData, scheme: String, locale: Locale) -> u64 {
    let identity = cfg.identity();
    let mut g = match browser_overlay_state().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    g.scheme = scheme;
    g.locale = locale;
    let request_id = match &g.current {
        Some((id, cur)) if cur.identity() == identity => *id,
        _ => {
            g.next_request_id += 1;
            g.next_request_id
        }
    };
    g.current = Some((request_id, cfg));
    request_id
}

pub fn browser_overlay_clear(request_id: u64) {
    if let Ok(mut g) = browser_overlay_state().lock() {
        if let Some((id, _)) = &g.current {
            if *id == request_id {
                g.current = None;
            }
        }
    }
}

pub fn browser_overlay_theme() -> (String, Locale) {
    match browser_overlay_state().lock() {
        Ok(g) => (g.scheme.clone(), g.locale),
        Err(_) => ("system".to_string(), Locale::En),
    }
}

#[derive(Clone, Debug)]
pub struct PendingPageDialog {
    pub dialog_id: String,
    pub tab_id: String,
    pub kind: String,
    pub origin: String,
    pub message: String,
    pub default_value: Option<String>,
    pub accept: Option<Vec<String>>,
    pub multiple: Option<bool>,
    pub files: Option<Vec<String>>,
    pub target: Option<String>,
    pub repeat: Option<String>,
    pub opened_at_ms: i64,
    pub user_only: bool,
    pub agent_choice: Option<bool>,
    pub linger_until: Option<std::time::Instant>,
}

pub fn browser_dialog_inbox() -> &'static Arc<std::sync::Mutex<Vec<PendingPageDialog>>> {
    static INBOX: OnceLock<Arc<std::sync::Mutex<Vec<PendingPageDialog>>>> = OnceLock::new();
    INBOX.get_or_init(|| Arc::new(std::sync::Mutex::new(Vec::new())))
}

pub fn browser_beforeunload_armed() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static ARMED: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    ARMED.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

pub fn browser_unload_pending_tabs() -> &'static Arc<std::sync::Mutex<std::collections::HashSet<String>>> {
    static PENDING: OnceLock<Arc<std::sync::Mutex<std::collections::HashSet<String>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())))
}

pub fn browser_unload_grants() -> &'static Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> {
    static GRANTS: OnceLock<
        Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    > = OnceLock::new();
    GRANTS.get_or_init(|| Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())))
}

pub fn browser_clip_text(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_string()
    }
}

pub fn browser_page_origin_of(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        let authority = rest.split('/').next().unwrap_or("");
        return format!("{}://{}", &url[..pos], authority);
    }
    match url.split(':').next() {
        Some(scheme) if !scheme.is_empty() => format!("{scheme}//"),
        _ => String::new(),
    }
}

pub fn browser_overlay_layout(
    content_w: f32,
    content_h: f32,
    anchor: (f32, f32, f32, f32),
    placement: &str,
    offset: f32,
    card_w: f32,
    card_h: f32,
    allow_flip: bool,
) -> ((f32, f32, f32, f32), String) {
    let margin = BROWSER_OVERLAY_VIEWPORT_MARGIN.max(BROWSER_OVERLAY_GUTTER);
    let placement = if placement.is_empty() {
        "bottom-end"
    } else {
        placement
    };
    let end_aligned = placement.ends_with("-end");
    let prefers_bottom = placement.starts_with("bottom-");
    let mut resolved = placement.to_string();
    let mut card_x = if end_aligned {
        anchor.0 + anchor.2 - card_w
    } else {
        anchor.0
    };
    let below_y = anchor.1 + anchor.3 + offset;
    let above_y = anchor.1 - card_h - offset;
    let mut card_y = if prefers_bottom { below_y } else { above_y };
    let preferred_fits = card_y >= margin && card_y + card_h <= content_h - margin;
    if allow_flip && !preferred_fits {
        let alternate_y = if prefers_bottom { above_y } else { below_y };
        let alternate_fits =
            alternate_y >= margin && alternate_y + card_h <= content_h - margin;
        if alternate_fits {
            card_y = alternate_y;
            resolved = format!(
                "{}-{}",
                if prefers_bottom { "top" } else { "bottom" },
                if end_aligned { "end" } else { "start" }
            );
        }
    }
    card_x = card_x
        .clamp(margin, (content_w - margin - card_w).max(margin));
    card_y = card_y
        .clamp(margin, (content_h - margin - card_h).max(margin));
    let x = (card_x - BROWSER_OVERLAY_GUTTER).max(0.0);
    let y = (card_y - BROWSER_OVERLAY_GUTTER).max(0.0);
    let w = (content_w - x).min(card_w + BROWSER_OVERLAY_GUTTER * 2.0);
    let h = (content_h - y).min(card_h + BROWSER_OVERLAY_GUTTER * 2.0);
    (((x, y, w.max(1.0), h.max(1.0))), resolved)
}

pub fn browser_overlay_text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if (c as u32) > 0xFF { 12.5 } else { 6.8 })
        .sum()
}

pub fn browser_overlay_entry_height(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 9.0,
        BrowserOverlayEntryData::Section { .. } => 26.0,
        BrowserOverlayEntryData::Note { label, .. } => {
            let lines = ((label.chars().count() as f32 / 34.0).ceil()).max(1.0);
            lines * 17.0 + 10.0
        }
        BrowserOverlayEntryData::Choices { .. } => 40.0,
        BrowserOverlayEntryData::Zoom { .. } => 36.0,
        BrowserOverlayEntryData::Item {
            description,
            progress,
            ..
        } => {
            if description.is_some() || progress.is_some() {
                46.0
            } else {
                32.0
            }
        }
    }
}

pub fn browser_overlay_entry_text_width(entry: &BrowserOverlayEntryData) -> f32 {
    match entry {
        BrowserOverlayEntryData::Separator => 0.0,
        BrowserOverlayEntryData::Section { label, .. } | BrowserOverlayEntryData::Note { label, .. } => {
            browser_overlay_text_width(label)
        }
        BrowserOverlayEntryData::Choices {
            label, options, ..
        } => {
            browser_overlay_text_width(label)
                + options
                    .iter()
                    .map(|(_, l)| browser_overlay_text_width(l) + 18.0)
                    .sum::<f32>()
                + 96.0
        }
        BrowserOverlayEntryData::Zoom {
            label, value, ..
        } => browser_overlay_text_width(label) + browser_overlay_text_width(value) + 150.0,
        BrowserOverlayEntryData::Item {
            label,
            description,
            detail,
            shortcut,
            ..
        } => {
            let mut w = browser_overlay_text_width(label) + 64.0;
            if let Some(d) = description {
                w = w.max(browser_overlay_text_width(d) + 64.0);
            }
            if let Some(d) = detail {
                w += browser_overlay_text_width(d) + 12.0;
            }
            if !shortcut.is_empty() {
                w += shortcut.iter().map(|s| browser_overlay_text_width(s) + 14.0).sum::<f32>();
            }
            w
        }
    }
}

pub fn browser_overlay_menu_estimate(
    items: &[BrowserOverlayEntryData],
    requested_width: f32,
    auto_width: bool,
    max_height: Option<f32>,
    content_w: f32,
    content_h: f32,
) -> (f32, f32) {
    let max_w = (content_w - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0);
    let content_est = items
        .iter()
        .map(browser_overlay_entry_text_width)
        .fold(0.0f32, f32::max);
    let card_w = if auto_width {
        content_est.clamp(180.0f32.min(max_w), requested_width.min(max_w).max(1.0))
    } else {
        requested_width.min(max_w).max(1.0)
    };
    let mut card_h: f32 = items.iter().map(browser_overlay_entry_height).sum::<f32>() + 8.0;
    let cap = max_height
        .unwrap_or(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min(BROWSER_OVERLAY_PROVISIONAL_HEIGHT)
        .min((content_h - BROWSER_OVERLAY_GUTTER * 2.0).max(1.0));
    card_h = card_h.min(cap.max(1.0));
    (card_w, card_h.max(36.0))
}

pub fn browser_overlay_dialog_estimate(d: &BrowserOverlayDialogData, avail_w: f32) -> (f32, f32) {
    let card_w = 440.0f32.min((avail_w - 24.0).max(260.0));
    let msg_lines = ((d.message.chars().count() as f32 / 42.0).ceil()).max(if d.message.is_empty() { 0.0 } else { 1.0 });
    let mut h = 54.0 + msg_lines * 20.0;
    if d.agent.is_some() {
        h += 26.0;
    }
    if let Some(input) = &d.input {
        h += if input.single_line { 46.0 } else { 84.0 };
        if !input.label.is_empty() && !input.single_line {
            h += 20.0;
        }
    }
    if d.checkbox.is_some() {
        h += 30.0;
    }
    if !d.files.is_empty() {
        h += (d.files.len() as f32 * 18.0 + 16.0).min(150.0);
    }
    if d.annotation.is_some() {
        h += 320.0;
    }
    h += 62.0;
    (card_w, h)
}

pub fn browser_overlay_icon_glyph(icon: &str) -> &'static str {
    match icon {
        "search" | "zoom-scan" => "🔍",
        "printer" => "⎙",
        "device-desktop" => "🖥",
        "eye" => "👁",
        "screenshot" => "📷",
        "download" => "⬇",
        "history" => "🕐",
        "trash" => "🗑",
        "settings" => "⚙",
        "globe" => "🌐",
        "file-text" => "📄",
        "pointer" => "☝",
        "minus" => "−",
        "plus" => "+",
        "refresh" => "⟳",
        "close" => "✕",
        "check" => "✓",
        "star" => "★",
        "robot" => "🤖",
        "alert-triangle" => "⚠",
        "external-link" => "↗",
        _ => "",
    }
}

pub fn browser_overlay_enabled_indices(items: &[BrowserOverlayEntryData]) -> Vec<usize> {
    let mut out = Vec::new();
    for (ix, entry) in items.iter().enumerate() {
        let enabled = match entry {
            BrowserOverlayEntryData::Item { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Choices { disabled, .. } => !*disabled,
            BrowserOverlayEntryData::Zoom {
                decrease_disabled,
                increase_disabled,
                reset_disabled,
                ..
            } => !(*decrease_disabled && *increase_disabled && *reset_disabled),
            _ => false,
        };
        if enabled {
            out.push(ix);
        }
    }
    out
}

pub const BROWSER_PAGE_DIALOG_INIT_SCRIPT: &str = r#"(function(){
try{
function post(o){try{if(window.ipc&&window.ipc.postMessage){window.ipc.postMessage(JSON.stringify(o));}}catch(e){}}
function pageOrigin(){try{var o=location.origin;if(o&&o!=="null")return o;return location.protocol+"//";}catch(e){return "";}}
function clip(s,n){s=String(s==null?"":s);return s.length>n?s.slice(0,n):s;}
function notify(kind,message,defaultValue){
var d={kimiPageDialog:true,kind:kind,origin:pageOrigin(),message:clip(message,4096)};
if(defaultValue!=null)d.defaultValue=clip(defaultValue,10000);
post(d);
}
window.alert=function(m){notify("alert",m==null?"":m,null);};
window.confirm=function(m){notify("confirm",m==null?"":m,null);return false;};
window.prompt=function(m,v){notify("prompt",m==null?"":m,v==null?"":String(v));return null;};
try{
var origAdd=window.addEventListener;
window.addEventListener=function(type,listener,options){
if(type==="beforeunload"){try{post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}catch(e){}}
return origAdd.call(window,type,listener,options);
};
}catch(e){}
if(window.onbeforeunload!=null){post({kimiPageDialog:true,kind:"beforeunload-armed",armed:true});}
}catch(e){}
})()"#;
pub fn is_browser_request_id(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.is_finite() && number.fract() == 0.0 && number >= 1.0 && number <= 9_007_199_254_740_991.0)
}

fn is_valid_overlay_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn is_valid_model_action(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let Some(action_type) = obj.get("type").and_then(Value::as_str) else {
        return false;
    };
    match action_type {
        "select-model" => {
            if !obj.keys().all(|k| matches!(k.as_str(), "type" | "modelId" | "effort" | "fromSearch")) {
                return false;
            }
            let Some(model_id) = obj.get("modelId").and_then(Value::as_str) else {
                return false;
            };
            if model_id.is_empty() || model_id.encode_utf16().count() > 512 {
                return false;
            }
            if let Some(effort) = obj.get("effort") {
                if !effort.as_str().is_some_and(|s| s.encode_utf16().count() <= 32) {
                    return false;
                }
            }
            if let Some(from_search) = obj.get("fromSearch") {
                if !from_search.is_boolean() {
                    return false;
                }
            }
            true
        }
        "select-effort" => {
            if !obj.keys().all(|k| matches!(k.as_str(), "type" | "effort")) {
                return false;
            }
            obj.get("effort")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 32)
        }
        "select-provider" => {
            if !obj.keys().all(|k| matches!(k.as_str(), "type" | "providerId")) {
                return false;
            }
            obj.get("providerId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 256)
        }
        "select-option" => {
            if !obj.keys().all(|k| matches!(k.as_str(), "type" | "optionId")) {
                return false;
            }
            obj.get("optionId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 256)
        }
        "set-default-model" => {
            if !obj.keys().all(|k| matches!(k.as_str(), "type" | "modelId")) {
                return false;
            }
            obj.get("modelId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 512)
        }
        _ => false,
    }
}

pub fn as_browser_overlay_visibility_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_browser_request_id(request_id) {
        return None;
    }
    Some(json!({ "requestId": request_id }))
}

pub fn as_browser_overlay_dismiss_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !record.keys().all(|k| matches!(k.as_str(), "requestId" | "reason")) {
        return None;
    }
    let base = as_browser_overlay_visibility_request(value)?;
    let reason = record.get("reason")?.as_str()?;
    if reason != "dismiss" && reason != "escape" {
        return None;
    }
    Some(json!({ "requestId": base["requestId"], "reason": reason }))
}

pub fn is_browser_overlay_dismiss_request(value: &Value) -> bool {
    as_browser_overlay_dismiss_request(value).is_some()
}

pub fn as_browser_overlay_host_confirm_result(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !record.keys().all(|k| matches!(k.as_str(), "requestId" | "confirmed")) {
        return None;
    }
    let base = as_browser_overlay_visibility_request(value)?;
    let confirmed = record.get("confirmed")?.as_bool()?;
    Some(json!({ "requestId": base["requestId"], "confirmed": confirmed }))
}

pub fn as_browser_overlay_rendered(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_browser_request_id(request_id) {
        return None;
    }
    let width = record
        .get("width")?
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 1.0 && *n <= 16384.0)?;
    let height = record
        .get("height")?
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 1.0 && *n <= 16384.0)?;
    Some(json!({ "requestId": request_id, "width": width.ceil(), "height": height.ceil() }))
}

pub fn as_browser_overlay_activate_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    if !record.keys().all(|k| matches!(k.as_str(), "requestId" | "itemId" | "modelAction")) {
        return None;
    }
    let base = as_browser_overlay_visibility_request(value)?;
    let item_id = record.get("itemId")?.as_str()?;
    if !is_valid_overlay_id(item_id) {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("requestId".into(), base["requestId"].clone());
    out.insert("itemId".into(), json!(item_id));
    if let Some(model_action) = record.get("modelAction") {
        if !is_valid_model_action(model_action) {
            return None;
        }
        out.insert("modelAction".into(), model_action.clone());
    }
    Some(Value::Object(out))
}

const BROWSER_OVERLAY_CLOSE_REASONS: [&str; 9] = [
    "action",
    "dismiss",
    "escape",
    "replaced",
    "window-blur",
    "window-move",
    "window-resize",
    "host-closed",
    "programmatic",
];
const BROWSER_OVERLAY_DIALOG_ACTIONS: [&str; 3] = ["confirm", "cancel", "auxiliary"];
const BROWSER_OVERLAY_TEXT_MAX: usize = 10_000;
const BROWSER_OVERLAY_ITEMS_MAX: usize = 2048;

/// `Action = { menuId, itemId, keepOpen?, modelAction? }`.
pub fn is_browser_overlay_action(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(menu_id) = record.get("menuId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(menu_id) {
        return false;
    }
    let Some(item_id) = record.get("itemId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(item_id) {
        return false;
    }
    if let Some(keep_open) = record.get("keepOpen") {
        if !keep_open.is_boolean() {
            return false;
        }
    }
    if let Some(model_action) = record.get("modelAction") {
        if !is_valid_model_action(model_action) {
            return false;
        }
    }
    true
}

/// `Closed = { menuId, reason: CloseReason }`.
pub fn is_browser_overlay_closed(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(menu_id) = record.get("menuId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(menu_id) {
        return false;
    }
    record
        .get("reason")
        .and_then(Value::as_str)
        .map(|reason| BROWSER_OVERLAY_CLOSE_REASONS.contains(&reason))
        .unwrap_or(false)
}

/// `DialogAction = { dialogId, action, value?, checked? }`.
pub fn is_browser_overlay_dialog_action(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(dialog_id) = record.get("dialogId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(dialog_id) {
        return false;
    }
    if !record
        .get("action")
        .and_then(Value::as_str)
        .map(|action| BROWSER_OVERLAY_DIALOG_ACTIONS.contains(&action))
        .unwrap_or(false)
    {
        return false;
    }
    if let Some(value) = record.get("value") {
        let Some(text) = value.as_str() else {
            return false;
        };
        if text.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
            return false;
        }
    }
    if let Some(checked) = record.get("checked") {
        if !checked.is_boolean() {
            return false;
        }
    }
    true
}

/// `DialogClosed = { dialogId, reason: CloseReason }`.
pub fn is_browser_overlay_dialog_closed(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(dialog_id) = record.get("dialogId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(dialog_id) {
        return false;
    }
    record
        .get("reason")
        .and_then(Value::as_str)
        .map(|reason| BROWSER_OVERLAY_CLOSE_REASONS.contains(&reason))
        .unwrap_or(false)
}

/// `HostConfirm = Object({ requestId, open }, { additionalProperties: false })`.
pub fn is_browser_overlay_host_confirm(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if !record.keys().all(|key| matches!(key.as_str(), "requestId" | "open")) {
        return false;
    }
    if !record.get("requestId").map(is_browser_request_id).unwrap_or(false) {
        return false;
    }
    record.get("open").map(Value::is_boolean).unwrap_or(false)
}

/// `isBrowserOverlayMenuOpenInput`.
/// `asBrowserOverlayAnchor`: the rounded bounds or null.
pub fn as_browser_overlay_anchor(value: &Value) -> Option<Value> {
    as_browser_bounds(value).map(|bounds| browser_bounds_to_json(&bounds))
}

pub fn as_browser_overlay_menu_id(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    is_valid_overlay_id(text).then(|| text.to_string())
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn as_menu_item(value: &Value) -> Option<Value> {
    if !is_valid_overlay_menu_item(value) {
        return None;
    }
    let mut item = value.as_object()?.clone();
    match item.get("kind").and_then(Value::as_str)? {
        "choices" => {
            let options = item.get("options")?.as_array()?;
            let mut normalized = Vec::with_capacity(options.len());
            let mut option_ids = std::collections::HashSet::new();
            for option in options {
                let opt = option.as_object()?;
                let id = opt.get("id")?.as_str()?.to_string();
                let label = opt.get("label")?.as_str()?.to_string();
                if !option_ids.insert(id.clone()) {
                    return None;
                }
                normalized.push(json!({ "id": id, "label": label }));
            }
            let selected = item.get("value")?.as_str()?;
            if !selected.is_empty() && !option_ids.contains(selected) {
                return None;
            }
            item.insert("options".into(), Value::Array(normalized));
            if item.get("disabled").and_then(Value::as_bool) != Some(true) {
                item.remove("disabled");
            }
            if let Some(notice) = item.get("notice").and_then(Value::as_object) {
                item.insert(
                    "notice".into(),
                    json!({
                        "message": notice.get("message")?,
                        "linkLabel": notice.get("linkLabel")?,
                        "action": notice.get("action")?,
                    }),
                );
            }
        }
        "zoom" => {
            for flag in ["decreaseDisabled", "increaseDisabled", "resetDisabled"] {
                if item.get(flag).and_then(Value::as_bool) != Some(true) {
                    item.remove(flag);
                }
            }
        }
        "item" => {
            if let Some(favicon) = item.get("favicon") {
                if crate::apps::desktop::src::shared::browser::as_browser_favicon(favicon).is_none() {
                    return None;
                }
            }
            for flag in ["disabled", "danger", "starred", "keepOpen"] {
                if item.get(flag).and_then(Value::as_bool) != Some(true) {
                    item.remove(flag);
                }
            }
            if let Some(actions) = item.get("actions").and_then(Value::as_array) {
                let mut normalized = Vec::with_capacity(actions.len());
                for action in actions {
                    let act = action.as_object()?;
                    let mut entry = serde_json::Map::new();
                    entry.insert("id".into(), act.get("id")?.clone());
                    entry.insert("label".into(), act.get("label")?.clone());
                    entry.insert("icon".into(), act.get("icon")?.clone());
                    if act.get("keepOpen").and_then(Value::as_bool) == Some(true) {
                        entry.insert("keepOpen".into(), json!(true));
                    }
                    normalized.push(Value::Object(entry));
                }
                item.insert("actions".into(), Value::Array(normalized));
            }
            if let Some(progress) = item.get("progress").and_then(Value::as_object) {
                let mut entry = serde_json::Map::new();
                entry.insert("label".into(), progress.get("label")?.clone());
                if let Some(val) = progress.get("value") {
                    entry.insert("value".into(), val.clone());
                }
                if progress.get("paused").and_then(Value::as_bool) == Some(true) {
                    entry.insert("paused".into(), json!(true));
                }
                item.insert("progress".into(), Value::Object(entry));
            }
        }
        _ => {}
    }
    Some(Value::Object(item))
}

pub fn as_browser_overlay_menu_request(value: &Value) -> Option<Value> {
    if !is_record(value) {
        return None;
    }
    let obj = value.as_object()?;
    let menu_id = as_browser_overlay_menu_id(obj.get("menuId")?)?;
    let anchor = as_browser_bounds(obj.get("anchor")?)?;
    let raw_items = obj.get("items")?.as_array()?;
    if raw_items.len() > BROWSER_OVERLAY_ITEMS_MAX {
        return None;
    }
    let preserve_focus = obj.get("preserveFocus").and_then(Value::as_bool) == Some(true);
    let width = match obj.get("width") {
        Some(v) => {
            let w = v.as_f64()?;
            if !w.is_finite() {
                return None;
            }
            let cap = 640.0_f64.max(if preserve_focus { anchor.width.ceil() } else { 0.0 });
            if w > cap {
                return None;
            }
            w.round()
        }
        None => 220.0,
    };
    let footer_start = match obj.get("footerStart") {
        Some(v) => {
            let n = v.as_u64()? as usize;
            if n > raw_items.len() {
                return None;
            }
            Some(n)
        }
        None => None,
    };
    let model_menu = match obj.get("modelMenu") {
        Some(v) => Some(crate::apps::desktop::src::shared::browser_overlay_model::as_model_select_menu_payload(v)?),
        None => None,
    };
    let mut items = Vec::with_capacity(raw_items.len());
    let mut ids = std::collections::HashSet::new();
    for raw in raw_items {
        let item = as_menu_item(raw)?;
        let map = item.as_object()?;
        let kind = map.get("kind").and_then(Value::as_str)?;
        if kind != "separator" {
            let mut item_ids: Vec<String> = Vec::new();
            match kind {
                "zoom" => {
                    for key in ["id", "decreaseAction", "increaseAction", "resetAction"] {
                        item_ids.push(map.get(key)?.as_str()?.to_string());
                    }
                }
                "choices" => {
                    item_ids.push(map.get("id")?.as_str()?.to_string());
                    if let Some(opts) = map.get("options").and_then(Value::as_array) {
                        for opt in opts {
                            item_ids.push(opt.get("id")?.as_str()?.to_string());
                        }
                    }
                    if let Some(action) = map.get("notice").and_then(|n| n.get("action")).and_then(Value::as_str) {
                        item_ids.push(action.to_string());
                    }
                }
                "item" => {
                    item_ids.push(map.get("id")?.as_str()?.to_string());
                    if let Some(actions) = map.get("actions").and_then(Value::as_array) {
                        for act in actions {
                            item_ids.push(act.get("id")?.as_str()?.to_string());
                        }
                    }
                }
                _ => {
                    item_ids.push(map.get("id")?.as_str()?.to_string());
                }
            }
            let unique_count = item_ids.iter().collect::<std::collections::HashSet<_>>().len();
            if unique_count != item_ids.len() {
                return None;
            }
            if item_ids.iter().any(|id| ids.contains(id)) {
                return None;
            }
            for id in item_ids {
                ids.insert(id);
            }
        }
        items.push(item);
    }
    if model_menu.is_none()
        && items
            .iter()
            .all(|item| item.get("kind").and_then(Value::as_str) == Some("separator"))
    {
        return None;
    }
    let placement = match obj.get("placement") {
        Some(p) => {
            if !is_valid_overlay_placement(p) {
                return None;
            }
            p.as_str()?.to_string()
        }
        None => "bottom-end".to_string(),
    };
    let offset = match obj.get("offset") {
        Some(v) => {
            let n = v.as_f64()?;
            if !n.is_finite() {
                return None;
            }
            n.round()
        }
        None => 4.0,
    };
    let mut out = serde_json::Map::new();
    out.insert("menuId".into(), json!(menu_id));
    out.insert("anchor".into(), browser_bounds_to_json(&anchor));
    out.insert("items".into(), Value::Array(items));
    out.insert("placement".into(), json!(placement));
    out.insert("offset".into(), json!(offset));
    out.insert("width".into(), json!(width));
    if let Some(mm) = model_menu {
        out.insert("modelMenu".into(), mm);
    }
    if let Some(mh) = obj.get("maxHeight") {
        out.insert("maxHeight".into(), mh.clone());
    }
    if obj.get("refresh").and_then(Value::as_bool) == Some(true) {
        out.insert("refresh".into(), json!(true));
    }
    if let Some(initial_focus) = obj.get("initialFocus") {
        out.insert("initialFocus".into(), initial_focus.clone());
    }
    if obj.get("autoWidth").and_then(Value::as_bool) == Some(true) {
        out.insert("autoWidth".into(), json!(true));
    }
    if preserve_focus {
        out.insert("preserveFocus".into(), json!(true));
    }
    if obj.get("submitOnCtrlEnter").and_then(Value::as_bool) == Some(true) {
        out.insert("submitOnCtrlEnter".into(), json!(true));
    }
    if let Some(fs) = footer_start {
        out.insert("footerStart".into(), json!(fs));
    }
    if let Some(q) = obj.get("query").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        out.insert("query".into(), json!(q));
    }
    Some(Value::Object(out))
}

pub fn is_browser_overlay_menu_open_input(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(menu_id) = record.get("menuId").and_then(Value::as_str) else {
        return false;
    };
    if !is_valid_overlay_id(menu_id) {
        return false;
    }
    if record.get("anchor").map(|anchor| as_browser_bounds(anchor).is_none()).unwrap_or(true) {
        return false;
    }
    let Some(items) = record.get("items").and_then(Value::as_array) else {
        return false;
    };
    if items.len() > BROWSER_OVERLAY_ITEMS_MAX {
        return false;
    }
    if let Some(model_menu) = record.get("modelMenu") {
        let Some(model_menu) = model_menu.as_object() else {
            return false;
        };
        return model_menu.get("models").map(Value::is_array).unwrap_or(false);
    }
    !items.is_empty()
}

/// `asBrowserOverlayFormAction` (`FormAction.Parse`): `value` is required.
pub fn as_browser_overlay_form_action(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let request_id = record.get("requestId")?;
    if !is_browser_request_id(request_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_OVERLAY_DIALOG_ACTIONS.contains(&action) {
        return None;
    }
    let text = record.get("value")?.as_str()?;
    if text.encode_utf16().count() > BROWSER_OVERLAY_TEXT_MAX {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("requestId".into(), request_id.clone());
    out.insert("action".into(), json!(action));
    out.insert("value".into(), json!(text));
    if let Some(checked) = record.get("checked") {
        let checked = checked.as_bool()?;
        out.insert("checked".into(), json!(checked));
    }
    Some(Value::Object(out))
}

#[cfg(test)]
mod overlay_validator_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_request_ids_and_overlay_messages() {
        assert!(is_browser_request_id(&json!(1)));
        assert!(!is_browser_request_id(&json!(0)));
        assert!(!is_browser_request_id(&json!(1.5)));
        assert!(!is_browser_request_id(&json!("1")));
        assert_eq!(as_browser_overlay_visibility_request(&json!({ "requestId": 3, "extra": true })), Some(json!({ "requestId": 3 })));
        assert_eq!(as_browser_overlay_visibility_request(&json!({ "requestId": 0 })), None);
        assert_eq!(
            as_browser_overlay_dismiss_request(&json!({ "requestId": 2, "reason": "escape" })),
            Some(json!({ "requestId": 2, "reason": "escape" }))
        );
        assert_eq!(as_browser_overlay_dismiss_request(&json!({ "requestId": 2, "reason": "escape", "extra": true })), None);
        assert_eq!(as_browser_overlay_dismiss_request(&json!({ "requestId": 2, "reason": "other" })), None);
        assert!(is_browser_overlay_dismiss_request(&json!({ "requestId": 2, "reason": "dismiss" })));
        assert_eq!(
            as_browser_overlay_host_confirm_result(&json!({ "requestId": 1, "confirmed": true })),
            Some(json!({ "requestId": 1, "confirmed": true }))
        );
        assert_eq!(as_browser_overlay_host_confirm_result(&json!({ "requestId": 1, "confirmed": true, "extra": 1 })), None);
        assert_eq!(as_browser_overlay_host_confirm_result(&json!({ "requestId": 1 })), None);
        assert_eq!(
            as_browser_overlay_rendered(&json!({ "requestId": 4, "width": 10.2, "height": 20 })),
            Some(json!({ "requestId": 4, "width": 11.0, "height": 20.0 }))
        );
        assert_eq!(as_browser_overlay_rendered(&json!({ "requestId": 4, "width": 0, "height": 20 })), None);
        assert_eq!(as_browser_overlay_rendered(&json!({ "requestId": 4, "width": 10, "height": 20000 })), None);
        // `Rendered` allows unknown top-level properties; `Parse` keeps only its keys.
        assert_eq!(
            as_browser_overlay_rendered(&json!({ "requestId": 4, "width": 10, "height": 20, "extra": true })),
            Some(json!({ "requestId": 4, "width": 10.0, "height": 20.0 }))
        );
        assert_eq!(as_browser_overlay_rendered(&json!({ "requestId": 4 })), None);
        assert_eq!(
            as_browser_overlay_activate_request(&json!({ "requestId": 5, "itemId": "a", "modelAction": { "type": "select-effort", "effort": "high" } })),
            Some(json!({ "requestId": 5, "itemId": "a", "modelAction": { "type": "select-effort", "effort": "high" } }))
        );
        assert_eq!(as_browser_overlay_activate_request(&json!({ "requestId": 5, "itemId": "bad id!" })), None);
        assert_eq!(as_browser_overlay_activate_request(&json!({ "requestId": 5, "itemId": "a", "modelAction": { "kind": "pick" } })), None);
        assert_eq!(as_browser_overlay_activate_request(&json!({ "requestId": 5, "itemId": "a", "extra": true })), None);
    }

    #[core::prelude::v1::test]
    fn validates_shown_dialog_and_config_payloads() {
        assert!(is_browser_overlay_shown(&json!({
            "requestId": 1,
            "placement": "bottom-end",
            "menuOffset": { "x": 1, "y": 2 },
            "menuBottom": 100,
            "menuFrame": { "x": 0, "y": 0, "viewportWidth": 800, "viewportHeight": 600 }
        })));
        assert!(!is_browser_overlay_shown(&json!({
            "requestId": 1,
            "menuOffset": { "x": 1, "y": 2, "z": 3 }
        })));
        assert!(!is_browser_overlay_shown(&json!({ "requestId": 0 })));

        let dialog = json!({
            "kind": "dialog",
            "requestId": 7,
            "dialogId": "dlg-1",
            "title": "Confirm",
            "confirmLabel": "OK",
            "cancelLabel": "Cancel",
            "closeLabel": "Close",
            "variant": "primary",
            "files": ["/tmp/a.png"]
        });
        assert!(as_browser_overlay_dialog_config(&dialog).is_some());
        assert!(is_browser_overlay_config(&dialog));

        let mut bad_dialog = dialog.clone();
        bad_dialog.as_object_mut().unwrap().insert("extra".into(), json!(true));
        assert!(as_browser_overlay_dialog_config(&bad_dialog).is_none());

        let menu = json!({
            "kind": "menu",
            "requestId": 8,
            "menuId": "m-1",
            "anchor": { "x": 10, "y": 20, "width": 100, "height": 30 },
            "items": [{ "kind": "item", "id": "i1", "label": "Open" }]
        });
        assert!(is_browser_overlay_config(&menu));
        let mut empty_menu = menu.clone();
        empty_menu["items"] = json!([]);
        assert!(!is_browser_overlay_config(&empty_menu));
    }
}

fn is_valid_overlay_placement(value: &Value) -> bool {
    matches!(
        value.as_str(),
        Some("bottom-start" | "bottom-end" | "top-start" | "top-end")
    )
}

fn is_finite_num(value: &Value) -> bool {
    value.as_f64().is_some_and(f64::is_finite)
}

fn is_overlay_str_len(value: &Value, min: usize, max: usize) -> bool {
    value
        .as_str()
        .is_some_and(|s| {
            let n = s.encode_utf16().count();
            n >= min && n <= max
        })
}

fn is_overlay_icon_name(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        let n = s.encode_utf16().count();
        (1..=64).contains(&n)
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
    })
}

fn is_overlay_dialog_bounds(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    ["x", "y", "width", "height"].iter().all(|k| {
        obj.get(*k)
            .and_then(Value::as_f64)
            .is_some_and(|n| n.is_finite() && (0.0..=32768.0).contains(&n))
    })
}

fn is_overlay_viewport(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !obj.keys().all(|k| matches!(k.as_str(), "width" | "height")) {
        return false;
    }
    ["width", "height"].iter().all(|k| {
        obj.get(*k)
            .and_then(Value::as_f64)
            .is_some_and(|n| n.is_finite() && (1.0..=16384.0).contains(&n))
    })
}

fn is_valid_overlay_menu_item(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    match obj.get("kind").and_then(Value::as_str) {
        Some("separator") => true,
        Some("section" | "note") => {
            obj.get("id").and_then(Value::as_str).is_some_and(is_valid_overlay_id)
                && obj.get("label").is_some_and(|v| is_overlay_str_len(v, 0, 1024))
                && obj.get("size").map_or(true, |v| v.as_str() == Some("xs"))
        }
        Some("choices") => {
            obj.get("id").and_then(Value::as_str).is_some_and(is_valid_overlay_id)
                && obj.get("label").is_some_and(|v| is_overlay_str_len(v, 0, 1024))
                && obj.get("icon").map_or(true, is_overlay_icon_name)
                && obj.get("value").is_some_and(Value::is_string)
                && obj.get("options").and_then(Value::as_array).is_some_and(|opts| {
                    (1..=8).contains(&opts.len())
                        && opts.iter().all(|o| {
                            o.as_object().is_some_and(|m| {
                                m.get("id").and_then(Value::as_str).is_some_and(is_valid_overlay_id)
                                    && m.get("label").is_some_and(|v| is_overlay_str_len(v, 0, 256))
                            })
                        })
                })
        }
        Some("zoom") => {
            ["id", "decreaseAction", "increaseAction", "resetAction"]
                .iter()
                .all(|k| obj.get(*k).and_then(Value::as_str).is_some_and(is_valid_overlay_id))
                && ["label", "value", "decreaseLabel", "increaseLabel", "resetLabel"]
                    .iter()
                    .all(|k| obj.get(*k).is_some_and(|v| is_overlay_str_len(v, 1, 256)))
        }
        Some("item") => {
            obj.get("id").and_then(Value::as_str).is_some_and(is_valid_overlay_id)
                && obj.get("label").is_some_and(|v| is_overlay_str_len(v, 1, 256))
                && obj.get("icon").map_or(true, is_overlay_icon_name)
                && obj.get("favicon").map_or(true, Value::is_string)
                && obj.get("description").map_or(true, |v| is_overlay_str_len(v, 0, 1024))
                && obj.get("detail").map_or(true, |v| is_overlay_str_len(v, 0, 1024))
                && obj.get("tone").map_or(true, |v| matches!(v.as_str(), Some("warning" | "danger")))
        }
        _ => false,
    }
}

/// TS `isBrowserOverlayShown`.
pub fn is_browser_overlay_shown(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !obj.get("requestId").is_some_and(is_browser_request_id) {
        return false;
    }
    if let Some(p) = obj.get("placement") {
        if !is_valid_overlay_placement(p) {
            return false;
        }
    }
    if let Some(off) = obj.get("menuOffset") {
        let Some(m) = off.as_object() else { return false; };
        if !m.keys().all(|k| matches!(k.as_str(), "x" | "y"))
            || !m.get("x").is_some_and(is_finite_num)
            || !m.get("y").is_some_and(is_finite_num)
        {
            return false;
        }
    }
    if let Some(b) = obj.get("menuBottom") {
        if !is_finite_num(b) {
            return false;
        }
    }
    if let Some(frame) = obj.get("menuFrame") {
        let Some(m) = frame.as_object() else { return false; };
        if !m.keys().all(|k| matches!(k.as_str(), "x" | "y" | "viewportWidth" | "viewportHeight"))
            || !["x", "y", "viewportWidth", "viewportHeight"]
                .iter()
                .all(|k| m.get(*k).is_some_and(is_finite_num))
        {
            return false;
        }
    }
    true
}

/// TS `asBrowserOverlayDialogRequest` (validates `DialogInput` fields strictly).
pub fn as_browser_overlay_dialog_request(value: &Value) -> Option<Value> {
    const ALLOWED: &[&str] = &[
        "preserveFocus", "dismissible", "dialogId", "title", "message",
        "confirmLabel", "cancelLabel", "closeLabel", "variant", "loading",
        "initialFocus", "anchor", "boundary", "annotation", "placementSource",
        "viewport", "input", "checkbox", "preview", "auxiliary", "agent",
        "singleAction", "files", "kind", "requestId",
    ];
    let obj = value.as_object()?;
    if !obj.keys().all(|k| ALLOWED.contains(&k.as_str())) {
        return None;
    }
    if !obj.get("dialogId")?.as_str().is_some_and(is_valid_overlay_id) {
        return None;
    }
    if !is_overlay_str_len(obj.get("title")?, 1, 256)
        || !is_overlay_str_len(obj.get("confirmLabel")?, 1, 128)
        || !is_overlay_str_len(obj.get("cancelLabel")?, 1, 128)
        || !is_overlay_str_len(obj.get("closeLabel")?, 1, 128)
    {
        return None;
    }
    if let Some(msg) = obj.get("message") {
        if !is_overlay_str_len(msg, 0, 4096) { return None; }
    }
    if let Some(v) = obj.get("variant") {
        if !matches!(v.as_str(), Some("primary" | "danger")) { return None; }
    }
    if let Some(v) = obj.get("initialFocus") {
        if !matches!(v.as_str(), Some("confirm" | "cancel")) { return None; }
    }
    if let Some(v) = obj.get("placementSource") {
        if !matches!(v.as_str(), Some("page" | "anchor")) { return None; }
    }
    if let Some(v) = obj.get("anchor") {
        if !is_overlay_dialog_bounds(v) { return None; }
    }
    if let Some(v) = obj.get("boundary") {
        if !is_overlay_dialog_bounds(v) { return None; }
    }
    if let Some(v) = obj.get("viewport") {
        if !is_overlay_viewport(v) { return None; }
    }
    if let Some(files) = obj.get("files") {
        let arr = files.as_array()?;
        if arr.len() > 32 || !arr.iter().all(|f| is_overlay_str_len(f, 0, 4096)) {
            return None;
        }
    }
    if let Some(ann) = obj.get("annotation") {
        crate::apps::desktop::src::shared::browser_annotation_details::parse_browser_annotation_details(ann)?;
    }
    let mut out = obj.clone();
    out.remove("kind");
    out.remove("requestId");
    let variant = if obj.get("variant").and_then(Value::as_str) == Some("primary") {
        "primary"
    } else {
        "danger"
    };
    out.insert("variant".into(), json!(variant));
    Some(Value::Object(out))
}

/// TS `asBrowserOverlayDialogConfig`.
pub fn as_browser_overlay_dialog_config(value: &Value) -> Option<Value> {
    let obj = value.as_object()?;
    if obj.get("kind").and_then(Value::as_str) != Some("dialog") {
        return None;
    }
    let vis = as_browser_overlay_visibility_request(value)?;
    let mut dialog = as_browser_overlay_dialog_request(value)?;
    let map = dialog.as_object_mut()?;
    map.insert("kind".into(), json!("dialog"));
    map.insert("requestId".into(), vis["requestId"].clone());
    Some(dialog)
}

/// TS `isBrowserOverlayConfig`.
pub fn is_browser_overlay_config(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if obj.get("kind").and_then(Value::as_str) == Some("menu") {
        if !obj.get("requestId").is_some_and(is_browser_request_id) {
            return false;
        }
        if !obj.get("menuId").and_then(Value::as_str).is_some_and(is_valid_overlay_id) {
            return false;
        }
        if obj
            .get("anchor")
            .and_then(crate::apps::desktop::src::shared::browser_bounds::as_browser_bounds)
            .is_none()
        {
            return false;
        }
        let Some(items) = obj.get("items").and_then(Value::as_array) else {
            return false;
        };
        if items.len() > 2048 || !items.iter().all(is_valid_overlay_menu_item) {
            return false;
        }
        if let Some(model_menu) = obj.get("modelMenu") {
            return crate::apps::desktop::src::shared::browser_overlay_model::as_model_select_menu_payload(model_menu).is_some();
        }
        return !items.is_empty();
    }
    as_browser_overlay_dialog_config(value).is_some()
}

