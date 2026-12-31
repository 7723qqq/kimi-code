// Full port of apps/desktop/src/shared/browser-annotation.ts (+ browser-validator.ts + browser-schema.ts).
// TypeBox schemas are re-expressed as Rust structs + hand-written validators.
// Not compiled, not tested.

use serde_json::{json, Value};

// ---------- browser-schema.ts ----------
pub fn is_browser_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '_' || c == '-')
}

pub fn is_browser_nonnegative_number(value: f64) -> bool { value >= 0.0 && value.is_finite() }
pub fn is_browser_request_id(value: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&value)
}

// ---------- browser-validator.ts (re-expressed) ----------
pub fn browser_validator_schema_check(validator: &str, value: &Value) -> bool {
    match validator {
        "context" => browser_validators::context(value),
        "referenceId" => value.as_str().map(browser_validators::reference_id).unwrap_or(false),
        "retainedAssets" => browser_validators::retained_assets(value),
        "completion" => browser_validators::completion(value),
        "marker" => browser_validators::marker(value),
        "captureAction" => value.as_str().map(browser_validators::capture_action).unwrap_or(false),
        "pick" => browser_validators::pick(value),
        "BrowserAnnotationPickOptionsSchema" => browser_validators::browser_annotation_pick_options_schema(value),
        _ => false,
    }
}

// ---------- browser-annotation.ts ----------
const CONTEXT_TARGET_ID_RE: &str = r"^[A-Za-z0-9_-]{1,128}$";

fn is_context_target_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_style_value(value: &str) -> bool { value.encode_utf16().count() <= 512 }

// BrowserCapture / BrowserCaptureRect from @moonshot-ai/app-core/browser-reference (assumed shapes)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserCaptureRect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

#[derive(Clone, Debug, Default)]
pub struct BrowserCapture { /* opaque */ }

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPickOptions {
    pub border_color: String,
    pub ancestor_color: String,
    pub fill_color: String,
    pub border_radius: String,
    pub transition_duration: String,
    pub transition_timing: String,
    pub label_color: String,
    pub label_font: String,
    pub label_font_size: String,
    pub label_padding: String,
    pub label_gap: String,
    pub label_max_width: String,
    pub region_label: String,
    pub hint_label: Option<String>,
    pub modifier_key: Option<String>,
    pub context_target_id: Option<String>,
    pub ordinal: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPickResult {
    pub capture: BrowserCapture,
    pub anchor: Option<BrowserCaptureRect>,
    pub asset_id: Option<String>,
    pub thumbnail: Option<String>,
    pub size: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationAsset {
    pub data: String,
    pub mime_type: String, // 'image/png'
    pub name: String,
    pub size: i64,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationLocation {
    pub located: bool,
    pub browser_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPickRequest {
    pub browser_id: String,
    pub options: BrowserAnnotationPickOptions,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationContextRequest {
    pub browser_id: String,
    pub target_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAnnotationCaptureAction { Prepare, Commit, Cancel }

// ---------- validators ----------
pub fn check_browser_annotation_pick_options(value: &Value) -> bool {
    let obj = match value.as_object() { Some(o) => o, None => return false };
    // required style fields
    for key in ["borderColor","ancestorColor","fillColor","borderRadius","transitionDuration","transitionTiming","labelColor","labelFont","labelFontSize","labelPadding","labelGap","labelMaxWidth","regionLabel"] {
        match obj.get(key) { Some(Value::String(s)) if is_style_value(s) => {}, _ => return false }
    }
    if let Some(v) = obj.get("hintLabel") {
        if !v.is_null() && !(v.is_string() && is_style_value(v.as_str().unwrap())) { return false; }
    }
    if let Some(v) = obj.get("modifierKey") {
        if !v.is_null() && !matches!(v.as_str(), Some("Meta") | Some("Alt")) { return false; }
    }
    if let Some(v) = obj.get("contextTargetId") {
        if !v.is_null() && !(v.is_string() && is_context_target_id(v.as_str().unwrap())) { return false; }
    }
    if let Some(v) = obj.get("ordinal") {
        if !v.is_null() {
            match v.as_i64() { Some(n) if (1..=1_000_000).contains(&n) => {}, _ => return false }
        }
    }
    true
}

pub fn parse_browser_annotation_pick_options(value: &Value) -> Option<BrowserAnnotationPickOptions> {
    if !check_browser_annotation_pick_options(value) { return None; }
    let obj = value.as_object().unwrap();
    let get = |k: &str| obj.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    Some(BrowserAnnotationPickOptions {
        border_color: get("borderColor"),
        ancestor_color: get("ancestorColor"),
        fill_color: get("fillColor"),
        border_radius: get("borderRadius"),
        transition_duration: get("transitionDuration"),
        transition_timing: get("transitionTiming"),
        label_color: get("labelColor"),
        label_font: get("labelFont"),
        label_font_size: get("labelFontSize"),
        label_padding: get("labelPadding"),
        label_gap: get("labelGap"),
        label_max_width: get("labelMaxWidth"),
        region_label: get("regionLabel"),
        hint_label: obj.get("hintLabel").and_then(|v| v.as_str()).map(|s| s.to_string()),
        modifier_key: obj.get("modifierKey").and_then(|v| v.as_str()).map(|s| s.to_string()),
        context_target_id: obj.get("contextTargetId").and_then(|v| v.as_str()).map(|s| s.to_string()),
        ordinal: obj.get("ordinal").and_then(|v| v.as_i64()),
    })
}

pub fn as_browser_annotation_pick_options(value: &Value) -> Option<BrowserAnnotationPickOptions> {
    parse_browser_annotation_pick_options(value)
}

pub fn check_browser_annotation_pick_request(value: &Value) -> bool {
    let obj = match value.as_object() { Some(o) => o, None => return false };
    match obj.get("browserId") { Some(Value::String(s)) if is_browser_id(s) => {}, _ => return false }
    match obj.get("options") { Some(v) => check_browser_annotation_pick_options(v), _ => false }
}

pub fn as_browser_annotation_pick_request(value: &Value) -> Option<BrowserAnnotationPickRequest> {
    if !check_browser_annotation_pick_request(value) { return None; }
    let obj = value.as_object().unwrap();
    let browser_id = obj.get("browserId").unwrap().as_str().unwrap().to_string();
    let options = parse_browser_annotation_pick_options(obj.get("options").unwrap())?;
    Some(BrowserAnnotationPickRequest { browser_id, options })
}

/// `asBrowserAnnotationPickOptions` as the JSON the bridge sends.
pub fn browser_annotation_pick_options_to_value(options: &BrowserAnnotationPickOptions) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("borderColor".into(), json!(options.border_color));
    out.insert("ancestorColor".into(), json!(options.ancestor_color));
    out.insert("fillColor".into(), json!(options.fill_color));
    out.insert("borderRadius".into(), json!(options.border_radius));
    out.insert("transitionDuration".into(), json!(options.transition_duration));
    out.insert("transitionTiming".into(), json!(options.transition_timing));
    out.insert("labelColor".into(), json!(options.label_color));
    out.insert("labelFont".into(), json!(options.label_font));
    out.insert("labelFontSize".into(), json!(options.label_font_size));
    out.insert("labelPadding".into(), json!(options.label_padding));
    out.insert("labelGap".into(), json!(options.label_gap));
    out.insert("labelMaxWidth".into(), json!(options.label_max_width));
    out.insert("regionLabel".into(), json!(options.region_label));
    if let Some(hint_label) = &options.hint_label {
        out.insert("hintLabel".into(), json!(hint_label));
    }
    if let Some(modifier_key) = &options.modifier_key {
        out.insert("modifierKey".into(), json!(modifier_key));
    }
    if let Some(context_target_id) = &options.context_target_id {
        out.insert("contextTargetId".into(), json!(context_target_id));
    }
    if let Some(ordinal) = options.ordinal {
        out.insert("ordinal".into(), json!(ordinal));
    }
    Value::Object(out)
}

/// `asBrowserAnnotationPickRequest` as the JSON the bridge sends.
pub fn as_browser_annotation_pick_request_value(value: &Value) -> Option<Value> {
    let request = as_browser_annotation_pick_request(value)?;
    Some(json!({
        "browserId": request.browser_id,
        "options": browser_annotation_pick_options_to_value(&request.options),
    }))
}

// ---------- browserAnnotationCrop ----------
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserAnnotationCropResult {
    pub crop: BrowserCaptureRect,
    pub pixels: BrowserCaptureRect,
}

pub fn browser_annotation_crop(
    bounds: BrowserCaptureRect,
    viewport_width: f64,
    viewport_height: f64,
    image_width: f64,
    image_height: f64,
) -> Option<BrowserAnnotationCropResult> {
    if ![
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        viewport_width,
        viewport_height,
        image_width,
        image_height,
    ]
    .iter()
    .all(|v| v.is_finite())
    {
        return None;
    }
    if viewport_width <= 0.0
        || viewport_height <= 0.0
        || image_width <= 0.0
        || image_height <= 0.0
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return None;
    }
    let x = bounds.x.max(0.0);
    let y = bounds.y.max(0.0);
    let right = viewport_width.min(bounds.x + bounds.width);
    let bottom = viewport_height.min(bounds.y + bounds.height);
    if right <= x || bottom <= y {
        return None;
    }
    let pixel_x = (x * image_width / viewport_width).floor();
    let pixel_y = (y * image_height / viewport_height).floor();
    let pixel_right = image_width.min((right * image_width / viewport_width).ceil());
    let pixel_bottom = image_height.min((bottom * image_height / viewport_height).ceil());
    Some(BrowserAnnotationCropResult {
        crop: BrowserCaptureRect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        },
        pixels: BrowserCaptureRect {
            x: pixel_x,
            y: pixel_y,
            width: pixel_right - pixel_x,
            height: pixel_bottom - pixel_y,
        },
    })
}

// ---------- browserValidators object (as functions) ----------
pub mod browser_validators {
    use crate::prelude::*;
    pub fn context(value: &Value) -> bool {
        let obj = match value.as_object() {
            Some(o) => o,
            None => return false,
        };
        let browser_id = obj.get("browserId").and_then(|v| v.as_str());
        let target_id = obj.get("targetId").and_then(|v| v.as_str());
        matches!(browser_id, Some(b) if super::is_browser_id(b))
            && matches!(target_id, Some(t) if super::is_context_target_id(t))
    }
    pub fn reference_id(value: &str) -> bool {
        !value.is_empty() && value.len() <= 128
            && value.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }
    pub fn retained_assets(value: &Value) -> bool {
        value.as_array().map(|a| a.len() <= 100000 && a.iter().all(|v| v.as_str().map(reference_id).unwrap_or(false))).unwrap_or(false)
    }
    pub fn completion(value: &Value) -> bool {
        let obj = match value.as_object() { Some(o) => o, None => return false };
        let id = obj.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if !reference_id(id) { return false; }
        matches!(obj.get("action").and_then(|v| v.as_str()), Some("prepare") | Some("commit") | Some("cancel"))
    }
    pub fn marker(value: &Value) -> bool {
        let obj = match value.as_object() { Some(o) => o, None => return false };
        let id = obj.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if !reference_id(id) { return false; }
        match obj.get("ordinal").and_then(|v| v.as_i64()) { Some(n) if (1..=1_000_000).contains(&n) => {}, _ => return false }
        match obj.get("locate").and_then(|v| v.as_bool()) { Some(_) => {}, _ => return false }
        true
    }
    pub fn capture_action(value: &str) -> bool {
        matches!(value, "prepare" | "commit" | "cancel")
    }
    pub fn pick(value: &Value) -> bool { super::check_browser_annotation_pick_request(value) }
    pub fn browser_annotation_pick_options_schema(value: &Value) -> bool { super::check_browser_annotation_pick_options(value) }
}

pub fn is_browser_annotation_capture_action(value: &str) -> bool {
    browser_validators::capture_action(value)
}
