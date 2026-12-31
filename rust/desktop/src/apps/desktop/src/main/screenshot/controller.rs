//! Port of `apps/desktop/src/main/screenshot/controller.ts` (934 lines).
//!
//! The Electron-bound effects (BrowserWindow, ipcMain, protocol, screen,
//! timers, clipboard, dialogs, shortcuts) sit behind [`ScreenshotHost`]; this
//! module owns the capture-session state machine, the frame-to-display
//! matching, the output-payload validation and the guidance decisions.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::transcript::src::projector::wireProjector::wire_js_number_to_string;
use crate::prelude::*;
use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/controller.ts";
pub const TS_LINES: usize = 934;

pub const TS_FUNCTIONS: &[&str] = &["matchFramesToDisplays", "setScreenshotLocale", "cancelScreenshotCapture", "shutdownScreenshot", "captureScreenshot", "noteHotkeyTrigger", "initScreenshot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DisplayLike", "interface"),
    ("FrameSourceLike", "interface"),
    ("RegionRect", "interface"),
    ("ScreenshotCaptureResult", "type"),
    ("Locale", "type"),
    ("matchFramesToDisplays", "function"),
    ("setScreenshotLocale", "function"),
    ("cancelScreenshotCapture", "function"),
    ("shutdownScreenshot", "function"),
    ("captureScreenshot", "function"),
    ("noteHotkeyTrigger", "function"),
    ("initScreenshot", "function"),
];

pub const SCREEN_CAPTURE_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
pub const CAPTURE_TIMEOUT_MS: u64 = 60_000;
pub const READY_TIMEOUT_MS: u64 = 10_000;
pub const WARMUP_DELAY_MS: u64 = 1_500;
pub const COMPLETE_AFTER_REPLY_MS: u64 = 40;
pub const SCREEN_ACCESS_CHECK_TIMEOUT_MS: u64 = 15_000;
pub const PRESENT_RETRY_MS: u64 = 16;
pub const PRESENT_RETRY_LIMIT: usize = 250;
pub const MAX_OUTPUT_COMMENT_UNITS: usize = 20_000;
pub const MAX_OUTPUT_EDGE: f64 = 50_000.0;
pub const MIN_PNG_BYTES: usize = 8;
pub const MAX_PNG_BYTES: usize = 256 * 1024 * 1024;
pub const PNG_SIGNATURE: [u8; 4] = [0x89, 0x50, 0x4e, 0x47];
pub const SCREEN_CAPTURE_PERMISSION_DENIED: &str = "screen-capture-permission-denied";
pub const SHOT_EDIT_COMMANDS: &[&str] = &["selectAll", "cut", "copy", "paste", "undo", "redo"];

pub const FRAME_TINTS: [([u8; 3], [u8; 3]); 4] = [
    ([30, 41, 59], [88, 101, 129]),
    ([44, 30, 59], [96, 70, 120]),
    ([30, 59, 52], [70, 110, 96]),
    ([59, 48, 30], [120, 100, 70]),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    #[default]
    En,
    Zh,
}

impl Locale {
    pub fn as_str(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Zh => "zh",
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        if tag.trim().to_lowercase().starts_with("zh") {
            Locale::Zh
        } else {
            Locale::En
        }
    }
}

pub const LOCALE_VALUES: &[&str] = &["en", "zh"];

pub fn guidance_locale(locale: Locale) -> ScreenshotGuidanceLocale {
    match locale {
        Locale::En => ScreenshotGuidanceLocale::En,
        Locale::Zh => ScreenshotGuidanceLocale::Zh,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RegionRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RegionRect {
    pub fn to_value(self) -> Value {
        json!({ "x": self.x, "y": self.y, "width": self.width, "height": self.height })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayLike {
    pub id: f64,
    pub bounds: RegionRect,
    pub scaleFactor: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSize {
    pub width: f64,
    pub height: f64,
}

impl FrameSize {
    pub fn to_value(self) -> Value {
        json!({ "width": self.width, "height": self.height })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameSourceLike {
    pub display_id: String,
    pub thumbnailSize: FrameSize,
    pub thumbnailEmpty: bool,
}

pub trait FrameSource {
    fn display_id(&self) -> &str;
    fn thumbnail_size(&self) -> FrameSize;
    fn thumbnail_empty(&self) -> bool;
}

impl FrameSource for FrameSourceLike {
    fn display_id(&self) -> &str {
        &self.display_id
    }

    fn thumbnail_size(&self) -> FrameSize {
        self.thumbnailSize
    }

    fn thumbnail_empty(&self) -> bool {
        self.thumbnailEmpty
    }
}

pub trait DisplayItem {
    fn display_id(&self) -> f64;
}

impl DisplayItem for DisplayLike {
    fn display_id(&self) -> f64 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchedFrame<D, T> {
    pub display: D,
    pub source: T,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameMatch<D, T> {
    pub matched: Vec<MatchedFrame<D, T>>,
    pub skipped: Vec<D>,
}

/// JavaScript `String(number)` for display ids (`Number::toString`, with the
/// non-finite spellings JSON omits).
pub fn display_key(id: f64) -> String {
    if id.is_nan() {
        return "NaN".to_string();
    }
    if id.is_infinite() {
        return if id > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    wire_js_number_to_string(id)
}

/// `matchFramesToDisplays`: map frames by display id, apply the single-display
/// empty-id fallback to the first display, then split matched/skipped.
pub fn match_frames_to_displays<T: FrameSource + Clone, D: DisplayItem + Clone>(
    sources: &[T],
    displays: &[D],
) -> FrameMatch<D, T> {
    let mut by_display_id: HashMap<String, T> = HashMap::new();
    for source in sources {
        by_display_id.insert(source.display_id().to_string(), source.clone());
    }
    let fallback = find_single_display_source_fallback(sources, displays.len(), |source| source.display_id().to_string());
    if let Some(fallback) = fallback {
        if !fallback.thumbnail_empty() {
            if let Some(first) = displays.first() {
                by_display_id.insert(display_key(first.display_id()), fallback.clone());
            }
        }
    }
    let mut matched: Vec<MatchedFrame<D, T>> = Vec::new();
    let mut skipped: Vec<D> = Vec::new();
    for display in displays {
        match by_display_id.get(&display_key(display.display_id())) {
            None => skipped.push(display.clone()),
            Some(source) if source.thumbnail_empty() => skipped.push(display.clone()),
            Some(source) => matched.push(MatchedFrame { display: display.clone(), source: source.clone() }),
        }
    }
    FrameMatch { matched, skipped }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowCandidate {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WindowCandidate {
    pub fn to_value(&self) -> Value {
        json!({ "id": self.id, "x": self.x, "y": self.y, "width": self.width, "height": self.height })
    }
}

/// `fakeCandidatesByDisplay`: two deterministic rounded rectangles per display.
pub fn fake_candidates_by_display(displays: &[DisplayLike]) -> HashMap<String, Vec<WindowCandidate>> {
    displays
        .iter()
        .map(|display| {
            let key = display_key(display.id);
            (
                key.clone(),
                vec![
                    WindowCandidate {
                        id: format!("fake-{key}-1"),
                        x: js_round(display.bounds.width * 0.08),
                        y: js_round(display.bounds.height * 0.09),
                        width: js_round(display.bounds.width * 0.58),
                        height: js_round(display.bounds.height * 0.64),
                    },
                    WindowCandidate {
                        id: format!("fake-{key}-2"),
                        x: js_round(display.bounds.width * 0.42),
                        y: js_round(display.bounds.height * 0.22),
                        width: js_round(display.bounds.width * 0.48),
                        height: js_round(display.bounds.height * 0.56),
                    },
                ],
            )
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenshotCaptureResult {
    Ok { pngBytes: Vec<u8>, comment: String, captureId: String },
    Completed { action: ScreenshotOutputAction },
    Cancelled,
    Denied,
    Error { reason: String, captureId: Option<String> },
}

impl ScreenshotCaptureResult {
    pub fn status_str(&self) -> &'static str {
        match self {
            ScreenshotCaptureResult::Ok { .. } => "ok",
            ScreenshotCaptureResult::Completed { .. } => "completed",
            ScreenshotCaptureResult::Cancelled => "cancelled",
            ScreenshotCaptureResult::Denied => "denied",
            ScreenshotCaptureResult::Error { .. } => "error",
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, ScreenshotCaptureResult::Ok { .. })
    }

    pub fn is_error(&self) -> bool {
        matches!(self, ScreenshotCaptureResult::Error { .. })
    }

    /// Renderer-facing JSON shape of the TS union.
    pub fn to_value(&self) -> Value {
        match self {
            ScreenshotCaptureResult::Ok { pngBytes, comment, captureId } => {
                json!({ "status": "ok", "pngBytes": pngBytes, "comment": comment, "captureId": captureId })
            }
            ScreenshotCaptureResult::Completed { action } => json!({ "status": "completed", "action": action.as_str() }),
            ScreenshotCaptureResult::Cancelled => json!({ "status": "cancelled" }),
            ScreenshotCaptureResult::Denied => json!({ "status": "denied" }),
            ScreenshotCaptureResult::Error { reason, captureId } => match captureId {
                Some(captureId) => json!({ "status": "error", "reason": reason, "captureId": captureId }),
                None => json!({ "status": "error", "reason": reason }),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenshotOutputAction {
    #[default]
    Add,
    Copy,
    Save,
    Pin,
}

impl ScreenshotOutputAction {
    pub fn as_str(self) -> &'static str {
        match self {
            ScreenshotOutputAction::Add => "add",
            ScreenshotOutputAction::Copy => "copy",
            ScreenshotOutputAction::Save => "save",
            ScreenshotOutputAction::Pin => "pin",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "add" => Some(ScreenshotOutputAction::Add),
            "copy" => Some(ScreenshotOutputAction::Copy),
            "save" => Some(ScreenshotOutputAction::Save),
            "pin" => Some(ScreenshotOutputAction::Pin),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputPayload {
    pub captureId: String,
    pub action: ScreenshotOutputAction,
    pub displayId: String,
    pub pngBytes: Vec<u8>,
    pub width: f64,
    pub height: f64,
    pub comment: String,
}

fn integer_number(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    if number.is_finite() && number.fract() == 0.0 {
        Some(number)
    } else {
        None
    }
}

fn base64_value(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some((byte - b'A') as u32),
        b'a'..=b'z' => Some((byte - b'a') as u32 + 26),
        b'0'..=b'9' => Some((byte - b'0') as u32 + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Standard-alphabet base64 to bytes; `None` for anything malformed.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut sextets: usize = 0;
    let mut padding: usize = 0;
    for &byte in text.as_bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return None;
        }
        let value = base64_value(byte)?;
        acc = (acc << 6) | value;
        bits += 6;
        sextets += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if padding > 2 || (sextets + padding) % 4 != 0 {
        return None;
    }
    Some(out)
}

/// A byte view over IPC: arrays are Uint8Array contents, strings are base64.
pub fn png_bytes_from_value(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::Array(items) => {
            let mut bytes = Vec::with_capacity(items.len());
            for item in items {
                let number = item.as_f64()?;
                if !number.is_finite() || number.fract() != 0.0 || !(0.0..=255.0).contains(&number) {
                    return None;
                }
                bytes.push(number as u8);
            }
            Some(bytes)
        }
        Value::String(text) => base64_decode(text),
        _ => None,
    }
}

/// `outputPayload`: the renderer answer the main process is willing to take.
pub fn output_payload(value: &Value) -> Option<OutputPayload> {
    let payload = value.as_object()?;
    let captureId = payload.get("captureId")?.as_str()?.to_string();
    let action = ScreenshotOutputAction::parse(payload.get("action")?.as_str()?)?;
    let displayId = payload.get("displayId")?.as_str()?.to_string();
    if displayId.is_empty() {
        return None;
    }
    let comment = payload.get("comment")?.as_str()?.to_string();
    if comment.encode_utf16().count() > MAX_OUTPUT_COMMENT_UNITS {
        return None;
    }
    let width = integer_number(payload.get("width")?)?;
    if !(1.0..=MAX_OUTPUT_EDGE).contains(&width) {
        return None;
    }
    let height = integer_number(payload.get("height")?)?;
    if !(1.0..=MAX_OUTPUT_EDGE).contains(&height) {
        return None;
    }
    let pngBytes = png_bytes_from_value(payload.get("pngBytes")?)?;
    if pngBytes.len() < MIN_PNG_BYTES || pngBytes.len() > MAX_PNG_BYTES {
        return None;
    }
    if pngBytes[0..4] != PNG_SIGNATURE {
        return None;
    }
    Some(OutputPayload { captureId, action, displayId, pngBytes, width, height, comment })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureError {
    pub code: Option<String>,
    pub name: String,
    pub message: String,
}

impl CaptureError {
    pub fn new(name: &str, message: impl Into<String>) -> Self {
        Self { code: None, name: name.to_string(), message: message.into() }
    }

    pub fn with_code(code: &str, name: &str, message: impl Into<String>) -> Self {
        Self { code: Some(code.to_string()), name: name.to_string(), message: message.into() }
    }
}

pub fn truncate_utf16(text: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

/// `captureErrorReason`: `code` (when it is a string) or `name`, a colon, the
/// message flattened to one line, capped at 500 UTF-16 units.
pub fn capture_error_reason(error: Option<&CaptureError>) -> String {
    let Some(error) = error else {
        return "capture-failed:unknown".to_string();
    };
    let code = error.code.clone().unwrap_or_else(|| error.name.clone());
    let text = format!("{code}:{}", error.message);
    let flattened: String = text.chars().map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch }).collect();
    truncate_utf16(&flattened, 500)
}

/// `isPermissionError`.
pub fn is_permission_error(error: Option<&CaptureError>) -> bool {
    error.map(|error| error.code.as_deref() == Some(SCREEN_CAPTURE_PERMISSION_DENIED)).unwrap_or(false)
}

/// JavaScript `String.prototype.trim` (it also strips the BOM).
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
}

/// `URLSearchParams` serialization (application/x-www-form-urlencoded).
pub fn form_urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'-' | b'.' | b'_' => out.push(byte as char),
            b if b.is_ascii_alphanumeric() => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn url_search_params(params: &[(&str, &str)]) -> String {
    params
        .iter()
        .map(|(key, value)| format!("{}={}", form_urlencode(key), form_urlencode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `rendererPageUrl`: the dev server when unpackaged and configured, else the
/// `app://renderer` protocol URL.
pub fn renderer_page_url(
    packaged: bool,
    dev_url: Option<&str>,
    page: &str,
    params: &[(&str, &str)],
) -> Result<String, String> {
    let query = url_search_params(params);
    if !packaged {
        if let Some(dev) = dev_url {
            if !js_trim(dev).is_empty() {
                let base = url::Url::parse(dev).map_err(|error| error.to_string())?;
                let page_url = base.join(&format!("{page}/index.html")).map_err(|error| error.to_string())?;
                return Ok(format!("{page_url}?{query}"));
            }
        }
    }
    Ok(format!("app://renderer/{page}/index.html?{query}"))
}

/// POSIX `path.basename` (the exe name is only based on darwin).
pub fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(index) => &trimmed[index + 1..],
        None => trimmed,
    }
}

/// POSIX `path.dirname`.
pub fn dirname(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        None => ".".to_string(),
        Some(0) => "/".to_string(),
        Some(index) => trimmed[..index].to_string(),
    }
}

/// `Number.parseInt(text, 10)`.
pub fn js_parse_int(text: &str) -> f64 {
    let trimmed = text.trim_start_matches(|ch: char| ch.is_whitespace());
    let mut chars = trimmed.chars().peekable();
    let mut sign = 1.0;
    if let Some(&ch) = chars.peek() {
        if ch == '-' || ch == '+' {
            sign = if ch == '-' { -1.0 } else { 1.0 };
            chars.next();
        }
    }
    let mut digits = String::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            chars.next();
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return f64::NAN;
    }
    sign * digits.parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript `Math.round`: halves round toward +Infinity.
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaAccessStatus(pub String);

impl MediaAccessStatus {
    pub const GRANTED: &'static str = "granted";
    pub const DENIED: &'static str = "denied";
    pub const RESTRICTED: &'static str = "restricted";
    pub const NOT_DETERMINED: &'static str = "not-determined";

    pub fn granted() -> Self {
        Self(Self::GRANTED.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is(&self, value: &str) -> bool {
        self.0 == value
    }
}

impl Default for MediaAccessStatus {
    fn default() -> Self {
        Self::granted()
    }
}

/// `showGuidance`'s app name, which TS spreads into a plain `string` field:
/// the exe basename on a packaged darwin build, else the app name.
pub fn guidance_app_name(platform: &str, packaged: bool, exe_path: Option<&str>, app_name: &str) -> String {
    if platform == "darwin" && packaged {
        exe_path.map(basename).unwrap_or("").to_string()
    } else {
        app_name.to_string()
    }
}

/// `canRequest`: only darwin with an undetermined screen permission.
pub fn guidance_can_request(platform: &str, access: &MediaAccessStatus) -> bool {
    platform == "darwin" && access.is(MediaAccessStatus::NOT_DETERMINED)
}

/// `canRevealApp`: a packaged darwin build.
pub fn guidance_can_reveal_app(platform: &str, packaged: bool) -> bool {
    platform == "darwin" && packaged
}

/// `tccPreflight`: darwin only; a non-granted status opens the guidance.
#[derive(Clone, Debug, PartialEq)]
pub enum TccGate {
    Proceed,
    Show { kind: ScreenshotGuidanceKind, reason: String },
}

pub fn tcc_gate(platform: &str, access: &MediaAccessStatus) -> TccGate {
    if platform != "darwin" {
        return TccGate::Proceed;
    }
    if access.is(MediaAccessStatus::GRANTED) {
        return TccGate::Proceed;
    }
    let kind = if access.is(MediaAccessStatus::RESTRICTED) {
        ScreenshotGuidanceKind::Restricted
    } else {
        ScreenshotGuidanceKind::Permission
    };
    TccGate::Show { kind, reason: format!("screen-access:{}", access.as_str()) }
}

/// `recoverCapture`'s guidance kind.
pub fn recovery_guidance_kind(platform: &str, access: &MediaAccessStatus, permission_denied: bool) -> ScreenshotGuidanceKind {
    let access = if platform == "darwin" { access.clone() } else { MediaAccessStatus::granted() };
    if access.is(MediaAccessStatus::RESTRICTED) {
        ScreenshotGuidanceKind::Restricted
    } else if permission_denied || !access.is(MediaAccessStatus::GRANTED) {
        ScreenshotGuidanceKind::Permission
    } else {
        ScreenshotGuidanceKind::Capture
    }
}

/// `screenshotGuideAction`'s if/else chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuidanceActionStep {
    Ignore,
    CancelSession,
    Continue,
    CheckAccess,
    OpenSettings,
    RevealApp,
    Restart,
}

pub fn guidance_action_step(
    action: &str,
    phase: ScreenshotGuidancePhase,
    can_request: bool,
    can_reveal_app: bool,
    platform: &str,
    kind: ScreenshotGuidanceKind,
) -> GuidanceActionStep {
    if action == "cancel" {
        return GuidanceActionStep::CancelSession;
    }
    if action == "continue" && phase == ScreenshotGuidancePhase::Ready {
        return GuidanceActionStep::Continue;
    }
    if action == "check" || (action == "request" && can_request) {
        return GuidanceActionStep::CheckAccess;
    }
    if action == "settings" && platform == "darwin" && kind != ScreenshotGuidanceKind::Restricted {
        return GuidanceActionStep::OpenSettings;
    }
    if action == "reveal" && can_reveal_app {
        return GuidanceActionStep::RevealApp;
    }
    if action == "restart" && platform == "darwin" && kind != ScreenshotGuidanceKind::Restricted && !can_request {
        return GuidanceActionStep::Restart;
    }
    GuidanceActionStep::Ignore
}

/// `onDisplayMetricsChanged` decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMetricsAction {
    Abort,
    DestroyOverlaysAndRewarm,
    Ignore,
}

pub fn display_metrics_action(metrics: &[String], platform: &str, has_active_session: bool) -> DisplayMetricsAction {
    if metrics.iter().any(|metric| metric == "bounds" || metric == "scaleFactor" || metric == "rotation") {
        return DisplayMetricsAction::Abort;
    }
    if platform == "win32" && !has_active_session && metrics.iter().any(|metric| metric == "workArea") {
        return DisplayMetricsAction::DestroyOverlaysAndRewarm;
    }
    DisplayMetricsAction::Ignore
}

/// `scheduleWarmup`'s timer body guard.
pub fn warmup_should_skip(platform: &str, shutting_down: bool, has_active_session: bool) -> bool {
    shutting_down || has_active_session || platform == "linux"
}

/// `captureScreenshot`'s Wayland guard.
pub fn capture_blocked_reason(
    platform: &str,
    xdg_session_type: Option<&str>,
    wayland_display: Option<&str>,
) -> Option<&'static str> {
    let session = xdg_session_type.map(|value| value.to_lowercase());
    if platform == "linux" && session.as_deref() != Some("x11") && wayland_display.is_some() {
        Some("wayland-unsupported")
    } else {
        None
    }
}

/// The `.then` inside `captureScreenshot`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureReturnEffects {
    pub show_main_window: bool,
    pub hide_app: bool,
    pub disarm_hotkey: bool,
}

pub fn capture_return_effects(
    result: &ScreenshotCaptureResult,
    hotkey_armed: bool,
    main_window_visible_at_trigger: bool,
    platform: &str,
) -> CaptureReturnEffects {
    let mut effects = CaptureReturnEffects {
        show_main_window: result.is_ok(),
        hide_app: false,
        disarm_hotkey: false,
    };
    if hotkey_armed {
        effects.disarm_hotkey = true;
        let is_pin = matches!(result, ScreenshotCaptureResult::Completed { action: ScreenshotOutputAction::Pin });
        if !result.is_ok() && !is_pin && !main_window_visible_at_trigger && platform == "darwin" {
            effects.hide_app = true;
        }
    }
    effects
}

pub fn result_with_capture_id(result: ScreenshotCaptureResult, token: &str) -> ScreenshotCaptureResult {
    match result {
        ScreenshotCaptureResult::Error { reason, .. } => ScreenshotCaptureResult::Error { reason, captureId: Some(token.to_string()) },
        other => other,
    }
}

pub fn capture_phase_message(phase: &str, elapsed_ms: f64, screens: usize) -> String {
    format!("[screenshot] phase={phase} elapsed_ms={} screens={screens}", js_round(elapsed_ms))
}

pub fn capture_failure_message(phase: &str, reason: &str, elapsed_ms: f64) -> String {
    format!("[screenshot] failed phase={phase} reason={reason} elapsed_ms={}", js_round(elapsed_ms))
}

/// `stage === 'frame-decode' || stage === 'editor-init' ? stage : 'overlay-init'`.
pub fn shot_failed_reason(stage: Option<&str>) -> &'static str {
    match stage {
        Some("frame-decode") => "frame-decode",
        Some("editor-init") => "editor-init",
        _ => "overlay-init",
    }
}

/// `IPC.shotCopyColor` validation: uppercase `#RRGGBB`, or `rgba(...)` with
/// 1-3 digit channels <= 255 and a 0/1 alpha.
pub fn shot_copy_color_valid(color: &str) -> bool {
    let bytes = color.as_bytes();
    let hex_valid = bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|byte| byte.is_ascii_digit() || (b'A'..=b'F').contains(byte));
    if hex_valid {
        return true;
    }
    let Some(inner) = color.strip_prefix("rgba(").and_then(|rest| rest.strip_suffix(')')) else {
        return false;
    };
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() != 4 {
        return false;
    }
    let channel = |part: &str| -> Option<u32> {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    for part in &parts[..3] {
        match channel(part) {
            Some(value) if value <= 255 => {}
            _ => return false,
        }
    }
    let alpha = parts[3];
    if alpha == "0" || alpha == "1" {
        return true;
    }
    if let Some(frac) = alpha.strip_prefix("0.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|byte| byte.is_ascii_digit());
    }
    if let Some(frac) = alpha.strip_prefix("1.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|byte| byte == b'0');
    }
    false
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyInput {
    pub r#type: String,
    pub key: String,
    pub is_composing: bool,
}

/// `onInput`: only a non-composing Escape key-down is consumed.
pub fn escape_pressed(input: &KeyInput) -> bool {
    input.r#type == "keyDown" && input.key == "Escape" && !input.is_composing
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameFormat {
    #[default]
    Png,
    Bmp,
}

impl FrameFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            FrameFormat::Png => "png",
            FrameFormat::Bmp => "bmp",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub data: Vec<u8>,
    pub format: FrameFormat,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl ShotResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| *key == name).map(|(_, value)| value.as_str())
    }

    pub fn is_not_found(&self) -> bool {
        self.status == 404
    }
}

/// `/\.(?:png|bmp)$/` stripped once.
pub fn strip_frame_extension(name: &str) -> &str {
    if let Some(stripped) = name.strip_suffix(".png") {
        stripped
    } else if let Some(stripped) = name.strip_suffix(".bmp") {
        stripped
    } else {
        name
    }
}

/// The `protocol.handle('shot', ...)` routing.
pub fn shot_protocol_response(
    url: &str,
    active: Option<&CaptureSession>,
    pinned: impl Fn(&str) -> Option<Vec<u8>>,
) -> ShotResponse {
    let not_found = ShotResponse { status: 404, headers: Vec::new(), body: b"not found".to_vec() };
    let Ok(parsed) = url::Url::parse(url) else {
        return not_found;
    };
    if parsed.host_str() == Some("frame") {
        if let Some(session) = active {
            let parts: Vec<&str> = parsed.path().split('/').filter(|part| !part.is_empty()).collect();
            if parts.len() == 2 && parts[0] == session.token {
                let name = parts[1];
                if let Some(frame) = session.frames.get(strip_frame_extension(name)) {
                    if name.ends_with(&format!(".{}", frame.format.as_str())) {
                        let format = frame.format.as_str();
                        return ShotResponse {
                            status: 200,
                            headers: vec![
                                ("content-type", format!("image/{format}")),
                                ("cache-control", "no-store".to_string()),
                                ("access-control-allow-origin", "*".to_string()),
                            ],
                            body: frame.data.clone(),
                        };
                    }
                }
            }
        }
    }
    if parsed.host_str() == Some("pin") {
        let path = parsed.path();
        let token = path.strip_prefix('/').unwrap_or(path);
        let token = token.strip_suffix(".png").unwrap_or(token);
        if let Some(frame) = pinned(token) {
            return ShotResponse {
                status: 200,
                headers: vec![
                    ("content-type", "image/png".to_string()),
                    ("cache-control", "no-store".to_string()),
                    ("access-control-allow-origin", "*".to_string()),
                ],
                body: frame,
            };
        }
    }
    not_found
}

fn write_u32_le(frame: &mut [u8], offset: usize, value: u32) {
    frame[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_i32_le(frame: &mut [u8], offset: usize, value: i32) {
    frame[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u16_le(frame: &mut [u8], offset: usize, value: u16) {
    frame[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn valid_frame_size(width: f64, height: f64, byte_len: usize) -> bool {
    let safe = |number: f64| number.is_finite() && number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0;
    if !safe(width) || !safe(height) || width < 1.0 || height < 1.0 || width > 0x7fffffff as f64 || height > 0x7fffffff as f64 {
        return false;
    }
    if width * height * 4.0 != byte_len as f64 {
        return false;
    }
    (byte_len as f64) <= 0xffffffffu64 as f64 - 122.0
}

/// `screenshotBitmapFrame`: a 122-byte BITMAPV4HEADER in front of the BGRA
/// bitmap, with the colour channels un-premultiplied.
pub fn screenshot_bitmap_frame(bitmap: &[u8], width: f64, height: f64) -> Result<Vec<u8>, CaptureError> {
    if !valid_frame_size(width, height, bitmap.len()) {
        return Err(CaptureError::new("Error", "invalid-screenshot-bitmap"));
    }
    let width_u = width as u32;
    let height_u = height as u32;
    let mut frame = vec![0u8; 122 + bitmap.len()];
    frame[0] = b'B';
    frame[1] = b'M';
    let frame_len = frame.len() as u32;
    write_u32_le(&mut frame, 2, frame_len);
    write_u32_le(&mut frame, 10, 122);
    write_u32_le(&mut frame, 14, 108);
    write_i32_le(&mut frame, 18, width_u as i32);
    write_i32_le(&mut frame, 22, -(height_u as i32));
    write_u16_le(&mut frame, 26, 1);
    write_u16_le(&mut frame, 28, 32);
    write_u32_le(&mut frame, 30, 3);
    write_u32_le(&mut frame, 34, bitmap.len() as u32);
    write_u32_le(&mut frame, 54, 0x00ff0000);
    write_u32_le(&mut frame, 58, 0x0000ff00);
    write_u32_le(&mut frame, 62, 0x000000ff);
    write_u32_le(&mut frame, 66, 0xff000000);
    write_u32_le(&mut frame, 70, 0x73524742);
    frame[122..].copy_from_slice(bitmap);
    let mut offset = 122;
    while offset < frame.len() {
        let alpha = frame[offset + 3];
        if alpha != 255 {
            let factor = if alpha == 0 { 0.0 } else { 255.0 / alpha as f64 };
            for channel in 0..3 {
                frame[offset + channel] = 255.0f64.min(js_round(frame[offset + channel] as f64 * factor)) as u8;
            }
        }
        offset += 4;
    }
    Ok(frame)
}

/// `screenshotRgbaFrame`: same header with RGBA channel masks and no
/// un-premultiply pass.
pub fn screenshot_rgba_frame(rgba: &[u8], width: f64, height: f64) -> Result<Vec<u8>, CaptureError> {
    if !valid_frame_size(width, height, rgba.len()) {
        return Err(CaptureError::new("Error", "invalid-screenshot-bitmap"));
    }
    let width_u = width as u32;
    let height_u = height as u32;
    let mut frame = vec![0u8; 122 + rgba.len()];
    frame[0] = b'B';
    frame[1] = b'M';
    let frame_len = frame.len() as u32;
    write_u32_le(&mut frame, 2, frame_len);
    write_u32_le(&mut frame, 10, 122);
    write_u32_le(&mut frame, 14, 108);
    write_i32_le(&mut frame, 18, width_u as i32);
    write_i32_le(&mut frame, 22, -(height_u as i32));
    write_u16_le(&mut frame, 26, 1);
    write_u16_le(&mut frame, 28, 32);
    write_u32_le(&mut frame, 30, 3);
    write_u32_le(&mut frame, 34, rgba.len() as u32);
    write_u32_le(&mut frame, 54, 0x000000ff);
    write_u32_le(&mut frame, 58, 0x0000ff00);
    write_u32_le(&mut frame, 62, 0x00ff0000);
    write_u32_le(&mut frame, 66, 0xff000000);
    write_u32_le(&mut frame, 70, 0x73524742);
    frame[122..].copy_from_slice(rgba);
    Ok(frame)
}

// ---------------------------------------------------------------------------
// Session state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayContext {
    pub captureId: String,
    pub displayId: String,
    pub locale: Locale,
    pub frameUrl: String,
    pub sourceSize: FrameSize,
    pub displaySize: FrameSize,
    pub windows: Vec<WindowCandidate>,
    pub pointer: Option<(f64, f64)>,
}

impl OverlayContext {
    pub fn to_value(&self) -> Value {
        json!({
            "captureId": self.captureId,
            "displayId": self.displayId,
            "locale": self.locale.as_str(),
            "frameUrl": self.frameUrl,
            "sourceSize": self.sourceSize.to_value(),
            "displaySize": self.displaySize.to_value(),
            "windows": self.windows.iter().map(WindowCandidate::to_value).collect::<Vec<_>>(),
            "pointer": self.pointer.map(|(x, y)| json!({ "x": x, "y": y })),
        })
    }
}

pub fn guidance_to_value(guidance: Option<&ScreenshotGuidance>) -> Value {
    match guidance {
        None => Value::Null,
        Some(guidance) => json!({
            "captureId": guidance.capture_id,
            "locale": guidance.locale.as_str(),
            "platform": guidance.platform,
            "appName": guidance.app_name,
            "kind": guidance.kind.as_str(),
            "phase": guidance.phase.as_str(),
            "canRequest": guidance.can_request,
            "canRevealApp": guidance.can_reveal_app,
            "settingsOpened": guidance.settings_opened,
            "notice": guidance.notice.as_str(),
            "reason": guidance.reason,
        }),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuidancePurpose {
    Preflight,
    Recovery,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureSession {
    pub seq: u64,
    pub token: String,
    pub windows: Vec<u64>,
    pub frames: HashMap<String, Frame>,
    pub displays: HashMap<String, DisplayLike>,
    pub contexts: HashMap<u64, OverlayContext>,
    pub readyContents: HashSet<u64>,
    pub selectionContentsId: Option<u64>,
    pub startedAt: f64,
    pub phase: String,
    pub shown: bool,
    pub presenting: bool,
    pub presented: bool,
    pub settled: bool,
    pub result: Option<ScreenshotCaptureResult>,
    pub captureTimer: Option<u64>,
    pub readyTimer: Option<u64>,
    pub hasReleaseEscape: bool,
    pub escapeRegistered: bool,
    pub guidance: Option<ScreenshotGuidance>,
    pub guidanceSeq: u64,
    pub guidancePurpose: GuidancePurpose,
    pub hasResolveGuidance: bool,
    pub hasCleanupGuidance: bool,
    pub presentRetries: usize,
}

impl CaptureSession {
    pub fn new(seq: u64, token: String, started_at: f64) -> Self {
        Self {
            seq,
            token,
            windows: Vec::new(),
            frames: HashMap::new(),
            displays: HashMap::new(),
            contexts: HashMap::new(),
            readyContents: HashSet::new(),
            selectionContentsId: None,
            startedAt: started_at,
            phase: "starting".to_string(),
            shown: false,
            presenting: false,
            presented: false,
            settled: false,
            result: None,
            captureTimer: None,
            readyTimer: None,
            hasReleaseEscape: false,
            escapeRegistered: false,
            guidance: None,
            guidanceSeq: 0,
            guidancePurpose: GuidancePurpose::Preflight,
            hasResolveGuidance: false,
            hasCleanupGuidance: false,
            presentRetries: 0,
        }
    }

    pub fn elapsed(&self, now_ms: f64) -> f64 {
        now_ms - self.startedAt
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayEntry {
    pub displayId: String,
    pub window: u64,
    pub nativeId: Option<String>,
    pub nativeReady: bool,
    pub loaded: bool,
    pub painted: bool,
    pub placementPending: bool,
    pub monitor: Option<RegionRect>,
}

/// A captured frame with its origin metadata (`FrameSourceLike` + bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapturedSource {
    pub display_id: String,
    pub thumbnailSize: FrameSize,
    pub thumbnailEmpty: bool,
    pub data: Vec<u8>,
    pub format: FrameFormat,
}

impl FrameSource for CapturedSource {
    fn display_id(&self) -> &str {
        &self.display_id
    }

    fn thumbnail_size(&self) -> FrameSize {
        self.thumbnailSize
    }

    fn thumbnail_empty(&self) -> bool {
        self.thumbnailEmpty
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeScreenshotFrame {
    pub displayId: String,
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamFrame {
    pub width: f64,
    pub height: f64,
    pub data: Vec<u8>,
}

/// A `desktopCapturer` source: the raw thumbnail pieces so the controller keeps
/// the format decision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopSource {
    pub display_id: String,
    pub size: FrameSize,
    pub empty: bool,
    pub bitmap: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayPlacement {
    pub id: Option<String>,
    pub monitor: Option<RegionRect>,
    pub pending: bool,
}

impl OverlayPlacement {
    pub fn immediate(id: Option<String>) -> Self {
        Self { id, monitor: None, pending: false }
    }

    pub fn pending() -> Self {
        Self { id: None, monitor: None, pending: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayMonitors {
    Ready(HashMap<String, RegionRect>),
    Pending,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerKind {
    Capture,
    Ready,
    Warmup,
    CompleteAfterReply,
    PresentRetry,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenEventPayload {
    DisplayAdded,
    DisplayRemoved,
    DisplayMetricsChanged(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentCheck {
    Empty,
    Transparent,
    Opaque,
}

// ---------------------------------------------------------------------------
// Host boundary
// ---------------------------------------------------------------------------

/// Every Electron/OS effect the controller performs. The real host binds these
/// to Electron; tests bind them to a fake.
pub trait ScreenshotHost {
    fn platform(&self) -> String;
    fn now_ms(&self) -> f64;
    fn os_release(&self) -> String;
    fn app_name(&self) -> String;
    fn app_exe_path(&self) -> Option<String>;
    fn app_is_packaged(&self) -> bool;
    fn renderer_dev_url(&self) -> Option<String>;
    fn media_access_status(&self) -> MediaAccessStatus;
    fn get_all_displays(&self) -> Vec<DisplayLike>;
    fn cursor_point(&self) -> (f64, f64);
    fn display_nearest_point(&self, point: (f64, f64)) -> DisplayLike;
    fn capture_native_frames(&self, mode: &str) -> Result<Vec<NativeScreenshotFrame>, CaptureError>;
    fn desktop_capturer_sources(&self, size: FrameSize) -> Result<Vec<DesktopSource>, CaptureError>;
    fn grab_stream_frames(&self, display_ids: &[String]) -> Option<Vec<(String, StreamFrame)>>;
    fn reset_capture_streams_for_display_change(&self);
    fn shutdown_capture_streams(&self);
    fn configure_overlay(&self, window: u64, display: &DisplayLike) -> OverlayPlacement;
    fn list_screenshot_windows(
        &self,
        displays: &[DisplayLike],
        excluded_window_ids: &[String],
        monitors: &HashMap<String, RegionRect>,
    ) -> Result<HashMap<String, Vec<WindowCandidate>>, CaptureError>;
    fn create_overlay_window(&self, display: &DisplayLike) -> Result<u64, CaptureError>;
    fn set_overlay_bounds(&self, window: u64, bounds: RegionRect);
    fn load_overlay(&self, window: u64, url: &str) -> Result<(), CaptureError>;
    fn window_destroyed(&self, window: u64) -> bool;
    fn destroy_window(&self, window: u64);
    fn hide_window(&self, window: u64);
    fn show_window(&self, window: u64);
    fn show_inactive(&self, window: u64);
    fn focus_window(&self, window: u64);
    fn move_top(&self, window: u64);
    fn window_contents_id(&self, window: u64) -> u64;
    fn capture_page_state(&self, window: u64) -> Option<PresentCheck>;
    fn send_to_contents(&self, contents: u64, channel: &str, args: &[Value]);
    fn focused_contents(&self) -> Option<u64>;
    fn on_contents_input(&self, contents: u64, handler: Box<dyn FnMut(&KeyInput) -> bool>);
    fn off_contents_input(&self, contents: u64);
    fn escape_shortcut_registered(&self) -> bool;
    fn register_escape_shortcut(&self) -> bool;
    fn unregister_escape_shortcut(&self);
    fn set_timer(&self, delay_ms: u64, kind: TimerKind) -> u64;
    fn clear_timer(&self, id: u64);
    fn main_window_contents(&self) -> Option<u64>;
    fn main_window_exists(&self) -> bool;
    fn show_main_window(&self);
    fn mark_quitting(&self);
    fn relaunch_desktop(&self);
    fn quit_app(&self);
    fn hide_app(&self);
    fn should_block_quit(&self) -> bool;
    fn open_external(&self, url: &str) -> Result<(), CaptureError>;
    fn show_item_in_folder(&self, path: &str);
    fn write_clipboard_text(&self, text: &str) -> Result<(), CaptureError>;
    fn copy_screenshot(&self, png: &[u8]) -> Result<(), CaptureError>;
    fn save_screenshot(&self, png: &[u8], parent: Option<u64>) -> Result<SaveOutcome, CaptureError>;
    fn create_pinned_screenshot(&self, png: &[u8], width: f64, height: f64, locale: Locale) -> Result<u64, CaptureError>;
    fn decode_image(&self, png: &[u8]) -> Option<(u32, u32)>;
    fn pinned_screenshot_buffer(&self, token: &str) -> Option<Vec<u8>>;
    fn init_pinned_screenshot_ipc(&self);
    fn register_shot_protocol(&self);
    fn gradient_frame_png(&self, width: f64, height: f64, top: [u8; 3], bottom: [u8; 3]) -> Vec<u8>;
    fn log(&self, level: &str, message: &str);
}

#[derive(Default)]
pub struct DesktopScreenshotHost;

impl ScreenshotHost for DesktopScreenshotHost {
    fn platform(&self) -> String { std::env::consts::OS.to_string() }
    fn now_ms(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn os_release(&self) -> String { String::new() }
    fn app_name(&self) -> String { "Kimi".to_string() }
    fn app_exe_path(&self) -> Option<String> {
        std::env::current_exe().ok().map(|p| p.to_string_lossy().to_string())
    }
    fn app_is_packaged(&self) -> bool { !cfg!(debug_assertions) }
    fn renderer_dev_url(&self) -> Option<String> {
        std::env::var("KIMI_RENDERER_URL").ok().filter(|s| !s.is_empty())
    }
    fn media_access_status(&self) -> MediaAccessStatus { MediaAccessStatus("unknown".to_string()) }
    fn get_all_displays(&self) -> Vec<DisplayLike> { Vec::new() }
    fn cursor_point(&self) -> (f64, f64) { (0.0, 0.0) }
    fn display_nearest_point(&self, _point: (f64, f64)) -> DisplayLike {
        DisplayLike {
            id: 0.0,
            bounds: RegionRect { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 },
            scaleFactor: 1.0,
        }
    }
    fn capture_native_frames(&self, _mode: &str) -> Result<Vec<NativeScreenshotFrame>, CaptureError> { Ok(Vec::new()) }
    fn desktop_capturer_sources(&self, _size: FrameSize) -> Result<Vec<DesktopSource>, CaptureError> { Ok(Vec::new()) }
    fn grab_stream_frames(&self, _display_ids: &[String]) -> Option<Vec<(String, StreamFrame)>> { None }
    fn reset_capture_streams_for_display_change(&self) {}
    fn shutdown_capture_streams(&self) {}
    fn configure_overlay(&self, _window: u64, _display: &DisplayLike) -> OverlayPlacement {
        OverlayPlacement::immediate(None)
    }
    fn list_screenshot_windows(
        &self,
        _displays: &[DisplayLike],
        _excluded_window_ids: &[String],
        _monitors: &HashMap<String, RegionRect>,
    ) -> Result<HashMap<String, Vec<WindowCandidate>>, CaptureError> {
        Ok(HashMap::new())
    }
    fn create_overlay_window(&self, _display: &DisplayLike) -> Result<u64, CaptureError> {
        Err(CaptureError::new("Error", "screenshot overlay window requires native host"))
    }
    fn set_overlay_bounds(&self, _window: u64, _bounds: RegionRect) {}
    fn load_overlay(&self, _window: u64, _url: &str) -> Result<(), CaptureError> { Ok(()) }
    fn window_destroyed(&self, _window: u64) -> bool { true }
    fn destroy_window(&self, _window: u64) {}
    fn hide_window(&self, _window: u64) {}
    fn show_window(&self, _window: u64) {}
    fn show_inactive(&self, _window: u64) {}
    fn focus_window(&self, _window: u64) {}
    fn move_top(&self, _window: u64) {}
    fn window_contents_id(&self, _window: u64) -> u64 { 0 }
    fn capture_page_state(&self, _window: u64) -> Option<PresentCheck> { None }
    fn send_to_contents(&self, _contents: u64, _channel: &str, _args: &[Value]) {}
    fn focused_contents(&self) -> Option<u64> { None }
    fn on_contents_input(&self, _contents: u64, _handler: Box<dyn FnMut(&KeyInput) -> bool>) {}
    fn off_contents_input(&self, _contents: u64) {}
    fn escape_shortcut_registered(&self) -> bool { false }
    fn register_escape_shortcut(&self) -> bool { false }
    fn unregister_escape_shortcut(&self) {}
    fn set_timer(&self, _delay_ms: u64, _kind: TimerKind) -> u64 { 0 }
    fn clear_timer(&self, _id: u64) {}
    fn main_window_contents(&self) -> Option<u64> { None }
    fn main_window_exists(&self) -> bool { false }
    fn show_main_window(&self) {}
    fn mark_quitting(&self) {}
    fn relaunch_desktop(&self) {}
    fn quit_app(&self) {}
    fn hide_app(&self) {}
    fn should_block_quit(&self) -> bool { false }
    fn open_external(&self, _url: &str) -> Result<(), CaptureError> { Ok(()) }
    fn show_item_in_folder(&self, _path: &str) {}
    fn write_clipboard_text(&self, _text: &str) -> Result<(), CaptureError> { Ok(()) }
    fn copy_screenshot(&self, _png: &[u8]) -> Result<(), CaptureError> { Ok(()) }
    fn save_screenshot(&self, _png: &[u8], _parent: Option<u64>) -> Result<SaveOutcome, CaptureError> {
        Ok(SaveOutcome::Cancelled)
    }
    fn create_pinned_screenshot(&self, _png: &[u8], _width: f64, _height: f64, _locale: Locale) -> Result<u64, CaptureError> {
        Err(CaptureError::new("Error", "pinned screenshot window requires native host"))
    }
    fn decode_image(&self, png: &[u8]) -> Option<(u32, u32)> {
        if png.len() >= 24 && &png[0..8] == b"\x89PNG\r\n\x1a\n" {
            Some((
                u32::from_be_bytes([png[16], png[17], png[18], png[19]]),
                u32::from_be_bytes([png[20], png[21], png[22], png[23]]),
            ))
        } else {
            None
        }
    }
    fn pinned_screenshot_buffer(&self, _token: &str) -> Option<Vec<u8>> { None }
    fn init_pinned_screenshot_ipc(&self) {}
    fn register_shot_protocol(&self) {}
    fn gradient_frame_png(&self, _width: f64, _height: f64, _top: [u8; 3], _bottom: [u8; 3]) -> Vec<u8> { Vec::new() }
    fn log(&self, level: &str, message: &str) {
        if level.eq_ignore_ascii_case("warn") || level.eq_ignore_ascii_case("error") {
            crate::apps::desktop::src::main::diagnostics::log::warn(message);
        } else {
            crate::apps::desktop::src::main::diagnostics::log::log_info(message);
        }
    }
}

// ---------------------------------------------------------------------------
// Controller
// ---------------------------------------------------------------------------

pub struct ScreenshotController {
    pub locale: Locale,
    pub active: Option<CaptureSession>,
    current_seq: Option<u64>,
    next_seq: u64,
    pub overlays: HashMap<String, OverlayEntry>,
    pub hotkey_focus_return_armed: bool,
    pub main_window_visible_at_trigger: bool,
    pub warmup_timer: Option<u64>,
    pub shutting_down: bool,
    pub last_result: Option<ScreenshotCaptureResult>,
    pub settled_count: usize,
    pub screen_events: std::rc::Rc<std::cell::RefCell<Vec<ScreenEventPayload>>>,
    host: Box<dyn ScreenshotHost>,
}

impl ScreenshotController {
    pub fn new(host: Box<dyn ScreenshotHost>) -> Self {
        Self {
            locale: Locale::En,
            active: None,
            current_seq: None,
            next_seq: 1,
            overlays: HashMap::new(),
            hotkey_focus_return_armed: false,
            main_window_visible_at_trigger: true,
            warmup_timer: None,
            shutting_down: false,
            last_result: None,
            settled_count: 0,
            screen_events: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            host,
        }
    }

    pub fn host(&self) -> &dyn ScreenshotHost {
        self.host.as_ref()
    }

    pub fn host_mut(&mut self) -> &mut dyn ScreenshotHost {
        self.host.as_mut()
    }

    fn platform(&self) -> String {
        self.host.platform()
    }

    pub fn set_screenshot_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    pub fn note_hotkey_trigger(&mut self, main_window_visible: bool) {
        self.hotkey_focus_return_armed = true;
        self.main_window_visible_at_trigger = main_window_visible;
    }

    pub fn create_session(&mut self, token: String) -> CaptureSession {
        let seq = self.next_seq;
        self.next_seq += 1;
        CaptureSession::new(seq, token, self.host.now_ms())
    }

    /// `isCurrent`: the same session object, not settled.
    pub fn is_current(&self, session: &CaptureSession) -> bool {
        self.current_seq == Some(session.seq) && !session.settled
    }

    fn take_active(&mut self) -> Option<CaptureSession> {
        self.active.take()
    }

    fn put_back(&mut self, session: CaptureSession) {
        if !session.settled && self.current_seq == Some(session.seq) {
            self.active = Some(session);
        }
    }

    /// Run `f` against the active session without holding a borrow of it.
    pub fn with_active<R>(&mut self, f: impl FnOnce(&mut Self, &mut CaptureSession) -> R) -> Option<R> {
        let mut session = self.take_active()?;
        let result = f(self, &mut session);
        self.put_back(session);
        Some(result)
    }

    pub fn capture_phase(&self, session: &mut CaptureSession, phase: &str) {
        session.phase = phase.to_string();
        let elapsed = session.elapsed(self.host.now_ms());
        self.host.log("info", &capture_phase_message(phase, elapsed, session.windows.len()));
    }

    pub fn release_startup_escape(&self, session: &mut CaptureSession) {
        if session.hasReleaseEscape {
            if session.escapeRegistered {
                self.host.unregister_escape_shortcut();
            }
            if let Some(contents) = self.host.focused_contents() {
                self.host.off_contents_input(contents);
            }
            session.hasReleaseEscape = false;
            session.escapeRegistered = false;
        }
    }

    /// `settle`: one result per session, timers cleared, overlays hidden
    /// (darwin, non-error) or destroyed, state dropped and the result recorded.
    pub fn settle(&mut self, session: &mut CaptureSession, result: ScreenshotCaptureResult) -> bool {
        if session.settled {
            return false;
        }
        session.settled = true;
        self.close_guidance(session, false);
        self.release_startup_escape(session);
        if let Some(timer) = session.captureTimer.take() {
            self.host.clear_timer(timer);
        }
        if let Some(timer) = session.readyTimer.take() {
            self.host.clear_timer(timer);
        }
        if let ScreenshotCaptureResult::Error { reason, .. } = &result {
            let elapsed = session.elapsed(self.host.now_ms());
            self.host.log("warn", &capture_failure_message(&session.phase, reason, elapsed));
        } else {
            self.capture_phase(session, result.status_str());
        }
        let darwin = self.platform() == "darwin";
        let windows = session.windows.clone();
        for window in &windows {
            if !self.host.window_destroyed(*window) {
                if result.is_error() || !darwin {
                    self.host.destroy_window(*window);
                } else {
                    self.host.hide_window(*window);
                }
            }
        }
        for window in &windows {
            if !self.host.window_destroyed(*window) {
                let contents = self.host.window_contents_id(*window);
                self.host.send_to_contents(contents, SHOTSETCONTEXT, &[Value::Null]);
            }
        }
        session.windows.clear();
        session.frames.clear();
        session.contexts.clear();
        session.readyContents.clear();
        if self.current_seq == Some(session.seq) {
            self.current_seq = None;
            self.active = None;
        }
        session.result = Some(result.clone());
        self.last_result = Some(result);
        self.settled_count += 1;
        if self.platform() == "win32" && !self.shutting_down {
            self.schedule_warmup();
        }
        true
    }

    /// `completeAfterReply`: settle after 40 ms when the session is still current.
    pub fn complete_after_reply(&self, _session: &CaptureSession, _result: ScreenshotCaptureResult) -> u64 {
        self.host.set_timer(COMPLETE_AFTER_REPLY_MS, TimerKind::CompleteAfterReply)
    }

    /// The timer body of `completeAfterReply`.
    pub fn fire_complete_after_reply(&mut self, session: &mut CaptureSession, result: ScreenshotCaptureResult) {
        if self.is_current(session) {
            self.settle(session, result);
        }
    }

    pub fn abort_on_display_change(&mut self) {
        if self.active.is_some() {
            self.host.log("info", "[screenshot] cancelled reason=display-changed");
            if let Some(mut session) = self.take_active() {
                self.settle(&mut session, ScreenshotCaptureResult::Cancelled);
            }
        }
        let windows: Vec<u64> = self.overlays.values().map(|entry| entry.window).collect();
        for window in windows {
            if !self.host.window_destroyed(window) {
                self.host.destroy_window(window);
            }
        }
        self.host.reset_capture_streams_for_display_change();
        self.schedule_warmup();
    }

    pub fn on_display_metrics_changed(&mut self, metrics: &[String]) {
        match display_metrics_action(metrics, &self.platform(), self.active.is_some()) {
            DisplayMetricsAction::Abort => self.abort_on_display_change(),
            DisplayMetricsAction::DestroyOverlaysAndRewarm => {
                let windows: Vec<u64> = self.overlays.values().map(|entry| entry.window).collect();
                for window in windows {
                    if !self.host.window_destroyed(window) {
                        self.host.destroy_window(window);
                    }
                }
                self.schedule_warmup();
            }
            DisplayMetricsAction::Ignore => {}
        }
    }

    pub fn schedule_warmup(&mut self) {
        if let Some(timer) = self.warmup_timer.take() {
            self.host.clear_timer(timer);
        }
        self.warmup_timer = Some(self.host.set_timer(WARMUP_DELAY_MS, TimerKind::Warmup));
    }

    /// The warmup timer body.
    pub fn fire_warmup(&mut self) {
        self.warmup_timer = None;
        if warmup_should_skip(&self.platform(), self.shutting_down, self.active.is_some()) {
            return;
        }
        for display in self.host.get_all_displays() {
            match self.get_overlay_window(&display) {
                Ok(_) => {}
                Err(error) => {
                    let message = format!(
                        "[screenshot] warmup failed reason=overlay-create-failed:{}",
                        capture_error_reason(Some(&error))
                    );
                    self.host.log("warn", &message);
                }
            }
        }
    }

    pub fn publish_guidance(&self, session: &CaptureSession) {
        if self.host.main_window_exists() {
            if let Some(contents) = self.host.main_window_contents() {
                self.host.send_to_contents(contents, SCREENSHOTGUIDECHANGED, &[guidance_to_value(session.guidance.as_ref())]);
            }
        }
    }

    pub fn close_guidance(&mut self, session: &mut CaptureSession, retry: bool) {
        session.hasCleanupGuidance = false;
        if session.guidance.take().is_some() {
            self.publish_guidance(session);
        }
        session.hasResolveGuidance = false;
        let _ = retry;
    }

    /// The probe choice for `checkGuidance` (`darwin` >= 23 uses the native path).
    pub fn guidance_probe_native(&self, release_text: &str) -> bool {
        self.platform() == "darwin" && js_parse_int(release_text) >= 23.0
    }

    /// `checkGuidance` after the probe (and its timeout race) produced a result.
    pub fn check_guidance(&mut self, session: &mut CaptureSession, probe_result: Result<bool, CaptureError>) {
        let Some(guide) = session.guidance.clone() else {
            return;
        };
        if guide.phase == ScreenshotGuidancePhase::Checking || guide.kind == ScreenshotGuidanceKind::Restricted {
            return;
        }
        let guide_seq = session.guidanceSeq;
        if let Some(current) = session.guidance.as_mut() {
            current.phase = ScreenshotGuidancePhase::Checking;
            current.notice = ScreenshotGuidanceNotice::None;
            current.can_request = false;
        }
        self.publish_guidance(session);
        let still_same = |controller: &Self, session: &CaptureSession| {
            controller.is_current(session) && session.guidanceSeq == guide_seq && session.guidance.is_some()
        };
        match probe_result {
            Ok(true) => {
                if !still_same(self, session) {
                    return;
                }
                if let Some(current) = session.guidance.as_mut() {
                    current.phase = ScreenshotGuidancePhase::Ready;
                    current.reason = String::new();
                }
            }
            Ok(false) => {
                if !still_same(self, session) {
                    return;
                }
                if let Some(current) = session.guidance.as_mut() {
                    current.phase = ScreenshotGuidancePhase::Idle;
                    current.notice = ScreenshotGuidanceNotice::NotReady;
                    current.reason = "no-screen-frames".to_string();
                }
                self.host.log("warn", "[screenshot] access check failed reason=no-screen-frames");
            }
            Err(error) => {
                if !still_same(self, session) {
                    return;
                }
                let reason = capture_error_reason(Some(&error));
                if let Some(current) = session.guidance.as_mut() {
                    current.phase = ScreenshotGuidancePhase::Idle;
                    current.notice = ScreenshotGuidanceNotice::NotReady;
                    current.reason = reason.clone();
                    if is_permission_error(Some(&error)) {
                        current.kind = ScreenshotGuidanceKind::Permission;
                    }
                }
                self.host.log("warn", &format!("[screenshot] access check failed reason={reason}"));
            }
        }
        if still_same(self, session) {
            self.publish_guidance(session);
        }
    }

    /// `showGuidance`: build the guide, clear the startup Escape and capture
    /// timer, publish it. The boolean the TS promise resolves with arrives via
    /// `resolve_guidance`.
    pub fn show_guidance(
        &mut self,
        session: &mut CaptureSession,
        kind: ScreenshotGuidanceKind,
        reason: &str,
        purpose: GuidancePurpose,
    ) {
        self.release_startup_escape(session);
        if let Some(timer) = session.captureTimer.take() {
            self.host.clear_timer(timer);
        }
        let platform = self.platform();
        let access = self.host.media_access_status();
        session.guidanceSeq += 1;
        session.guidancePurpose = purpose;
        session.guidance = Some(ScreenshotGuidance {
            capture_id: session.token.clone(),
            locale: guidance_locale(self.locale),
            platform: platform.clone(),
            app_name: guidance_app_name(&platform, self.host.app_is_packaged(), self.host.app_exe_path().as_deref(), &self.host.app_name()),
            kind,
            phase: ScreenshotGuidancePhase::Idle,
            can_request: guidance_can_request(&platform, &access),
            can_reveal_app: guidance_can_reveal_app(&platform, self.host.app_is_packaged()),
            settings_opened: false,
            notice: ScreenshotGuidanceNotice::None,
            reason: reason.to_string(),
        });
        session.hasResolveGuidance = true;
        self.host.show_main_window();
        self.publish_guidance(session);
    }

    /// `closeGuidance(...)` then the `showGuidance` continuation: retry re-runs
    /// the capture, otherwise the session settles cancelled.
    pub fn resolve_guidance(&mut self, session: &mut CaptureSession, retry: bool) {
        let purpose = session.guidancePurpose;
        self.close_guidance(session, retry);
        if retry {
            if self.is_current(session) {
                match purpose {
                    GuidancePurpose::Preflight => self.run_capture(session, false, true),
                    GuidancePurpose::Recovery => self.run_capture(session, false, true),
                }
            }
        } else if self.is_current(session) {
            self.settle(session, ScreenshotCaptureResult::Cancelled);
        }
    }

    /// `recoverCapture`: pick the guidance kind and open it.
    pub fn recover_capture(&mut self, session: &mut CaptureSession, reason: &str, permission_denied: bool) {
        self.host.log("warn", &format!("[screenshot] capture recovery reason={reason}"));
        let access = if self.platform() == "darwin" { self.host.media_access_status() } else { MediaAccessStatus::granted() };
        let kind = recovery_guidance_kind(&self.platform(), &access, permission_denied);
        self.show_guidance(session, kind, reason, GuidancePurpose::Recovery);
    }

    pub fn overlay_painted(&mut self, display_id: &str) {
        if let Some(entry) = self.overlays.get_mut(display_id) {
            entry.painted = true;
        }
        if let Some(mut session) = self.take_active() {
            self.show_overlays(&mut session);
            self.put_back(session);
        }
    }

    pub fn overlay_native_ready(&mut self, display_id: &str, id: Option<String>, monitor: Option<RegionRect>) {
        if let Some(entry) = self.overlays.get_mut(display_id) {
            entry.nativeId = id;
            entry.monitor = monitor;
            entry.nativeReady = true;
            entry.placementPending = false;
        }
        if let Some(mut session) = self.take_active() {
            self.show_overlays(&mut session);
            self.put_back(session);
        }
    }

    pub fn overlay_loaded(&mut self, display_id: &str) {
        if let Some(entry) = self.overlays.get_mut(display_id) {
            entry.loaded = true;
        }
    }

    /// `showOverlays`: only when every overlay is loaded, painted (off win32)
    /// and native-ready; the darwin/win32 presentation check runs once more
    /// before showing.
    pub fn show_overlays(&mut self, session: &mut CaptureSession) {
        if !self.is_current(session) || session.shown || session.windows.is_empty() {
            return;
        }
        if session.readyContents.len() != session.windows.len() {
            return;
        }
        let platform = self.platform();
        let contexts: Vec<OverlayContext> = session
            .windows
            .iter()
            .filter_map(|window| session.contexts.get(&self.host.window_contents_id(*window)).cloned())
            .collect();
        if platform != "win32" {
            for context in &contexts {
                let painted = self.overlays.get(&context.displayId).map(|entry| entry.painted).unwrap_or(false);
                if !painted {
                    return;
                }
            }
        }
        for context in &contexts {
            let native_ready = self.overlays.get(&context.displayId).map(|entry| entry.nativeReady).unwrap_or(false);
            if !native_ready {
                return;
            }
        }
        if (platform == "darwin" || platform == "win32") && !session.presented {
            if session.presenting {
                return;
            }
            session.presenting = true;
            let windows = session.windows.clone();
            let darwin = platform == "darwin";
            for window in windows {
                if !self.is_current(session) || self.host.window_destroyed(window) {
                    session.presenting = false;
                    return;
                }
                match self.host.capture_page_state(window) {
                    None | Some(PresentCheck::Empty) => {
                        self.settle(session, ScreenshotCaptureResult::Error { reason: "overlay-paint-failed".to_string(), captureId: None });
                        return;
                    }
                    Some(PresentCheck::Transparent) if darwin => {
                        // The TS retries the capture after a 16 ms sleep; the retry
                        // timer re-enters showOverlays (presentRetries caps it).
                        session.presentRetries += 1;
                        if session.presentRetries > PRESENT_RETRY_LIMIT {
                            self.settle(session, ScreenshotCaptureResult::Error { reason: "overlay-paint-failed".to_string(), captureId: None });
                            return;
                        }
                        session.presenting = false;
                        let _ = self.host.set_timer(PRESENT_RETRY_MS, TimerKind::PresentRetry);
                        return;
                    }
                    Some(_) => {}
                }
            }
            session.presented = true;
            session.presenting = false;
            self.show_overlays(session);
            return;
        }
        session.shown = true;
        if let Some(timer) = session.readyTimer.take() {
            self.host.clear_timer(timer);
        }
        let cursor = self.host.cursor_point();
        let cursor_display = display_key(self.host.display_nearest_point(cursor).id);
        let first = session
            .windows
            .iter()
            .find(|window| {
                session
                    .contexts
                    .get(&self.host.window_contents_id(**window))
                    .map(|context| context.displayId == cursor_display)
                    .unwrap_or(false)
            })
            .copied()
            .or_else(|| session.windows.first().copied());
        let windows = session.windows.clone();
        for window in &windows {
            if Some(*window) != first && !self.host.window_destroyed(*window) {
                self.host.show_inactive(*window);
            }
        }
        if let Some(first) = first {
            if !self.host.window_destroyed(first) {
                self.host.show_window(first);
                self.host.focus_window(first);
            }
        }
        if platform == "win32" {
            for window in &windows {
                if !self.host.window_destroyed(*window) {
                    self.host.move_top(*window);
                }
            }
        }
        self.release_startup_escape(session);
        self.capture_phase(session, "visible");
    }

    /// `getOverlayWindow`: reuse a live cached window, else create, place and
    /// load a new overlay.
    pub fn get_overlay_window(&mut self, display: &DisplayLike) -> Result<u64, CaptureError> {
        let display_id = display_key(display.id);
        if let Some(cached) = self.overlays.get(&display_id) {
            if !self.host.window_destroyed(cached.window) {
                return Ok(cached.window);
            }
        }
        let window = self.host.create_overlay_window(display)?;
        if self.platform() == "win32" {
            self.host.set_overlay_bounds(window, display.bounds);
        }
        let placement = self.host.configure_overlay(window, display);
        let entry = OverlayEntry {
            displayId: display_id.clone(),
            window,
            nativeId: placement.id,
            nativeReady: !placement.pending,
            loaded: false,
            painted: false,
            placementPending: placement.pending,
            monitor: placement.monitor,
        };
        self.overlays.insert(display_id.clone(), entry);
        let params = [("display", display_id.as_str())];
        let url = renderer_page_url(self.host.app_is_packaged(), self.host.renderer_dev_url().as_deref(), "screenshot", &params)
            .map_err(|error| CaptureError::new("Error", error))?;
        self.host.load_overlay(window, &url)?;
        Ok(window)
    }

    /// `overlayMonitors`: every placement resolved (`Ready`), still resolving
    /// (`Pending`) or one rejected (`Failed`).
    pub fn overlay_monitors(&self, displays: &[DisplayLike]) -> OverlayMonitors {
        let mut monitors = HashMap::new();
        for display in displays {
            let key = display_key(display.id);
            if let Some(entry) = self.overlays.get(&key) {
                if entry.placementPending {
                    return OverlayMonitors::Pending;
                }
                if let Some(monitor) = entry.monitor {
                    monitors.insert(key, monitor);
                }
            }
        }
        OverlayMonitors::Ready(monitors)
    }

    pub fn fail_overlay(&mut self, window: u64, reason: &str) {
        if self.host.window_destroyed(window) {
            return;
        }
        let in_session = self.active.as_ref().map(|session| session.windows.contains(&window)).unwrap_or(false);
        if in_session {
            if let Some(mut session) = self.take_active() {
                self.settle(&mut session, ScreenshotCaptureResult::Error { reason: reason.to_string(), captureId: None });
            }
        } else {
            self.host.log("warn", &format!("[screenshot] warmup failed reason={reason}"));
        }
        if !self.host.window_destroyed(window) {
            self.host.destroy_window(window);
        }
    }
}

impl ScreenshotController {
    /// `runCapture`: preflight, startup Escape, then the sources → frames →
    /// contexts pipeline.
    pub fn run_capture(&mut self, session: &mut CaptureSession, fake_frame: bool, access_checked: bool) {
        if !fake_frame && !access_checked {
            match tcc_gate(&self.platform(), &self.host.media_access_status()) {
                TccGate::Proceed => {}
                TccGate::Show { kind, reason } => {
                    self.show_guidance(session, kind, &reason, GuidancePurpose::Preflight);
                    return;
                }
            }
        }
        let contents = self.host.focused_contents();
        if let Some(contents) = contents {
            self.host.on_contents_input(contents, Box::new(|input: &KeyInput| escape_pressed(input)));
        }
        let escape_registered = !self.host.escape_shortcut_registered() && self.host.register_escape_shortcut();
        session.hasReleaseEscape = true;
        session.escapeRegistered = escape_registered;
        if !escape_registered {
            self.host.log("warn", "[screenshot] startup Escape shortcut is unavailable");
        }
        session.captureTimer = Some(self.host.set_timer(CAPTURE_TIMEOUT_MS, TimerKind::Capture));
        let displays = self.host.get_all_displays();
        if displays.is_empty() {
            self.settle(session, ScreenshotCaptureResult::Error { reason: "no-displays".to_string(), captureId: None });
            return;
        }
        let mut windows = Vec::new();
        for display in &displays {
            match self.get_overlay_window(display) {
                Ok(window) => windows.push(window),
                Err(error) => {
                    self.settle(session, ScreenshotCaptureResult::Error { reason: capture_error_reason(Some(&error)), captureId: None });
                    return;
                }
            }
        }
        session.windows = windows;
        let candidates = self.collect_candidates(&displays, fake_frame);
        self.capture_phase(session, "capturing");
        let mut sources: Vec<CapturedSource> = Vec::new();
        if !fake_frame {
            match self.collect_sources(session, &displays) {
                Ok(Some(list)) => sources = list,
                Ok(None) => return,
                Err(error) => {
                    let reason = capture_error_reason(Some(&error));
                    let denied = is_permission_error(Some(&error));
                    let recoverable = !matches!(error.name.as_str(), "Current" | "NotCurrent");
                    if recoverable {
                        self.recover_capture(session, &reason, denied);
                    }
                    return;
                }
            }
        }
        self.capture_phase(session, "captured");
        if let Some(timer) = session.captureTimer.take() {
            self.host.clear_timer(timer);
        }
        let result: FrameMatch<DisplayLike, CapturedSource> = if fake_frame {
            let fake_sources = self.fake_frame_sources(&displays);
            match_frames_to_displays(&fake_sources, &displays)
        } else {
            match_frames_to_displays(&sources, &displays)
        };
        if result.matched.is_empty() {
            self.recover_capture(session, "no-screen-frames", false);
            return;
        }
        if !result.skipped.is_empty() {
            self.settle(session, ScreenshotCaptureResult::Error { reason: "missing-display-frames".to_string(), captureId: None });
            return;
        }
        if !self.is_current(session) {
            return;
        }
        session.readyTimer = Some(self.host.set_timer(READY_TIMEOUT_MS, TimerKind::Ready));
        let cursor = self.host.cursor_point();
        let cursor_display = display_key(self.host.display_nearest_point(cursor).id);
        for matched in &result.matched {
            let display = &matched.display;
            let display_id = display_key(display.id);
            let frame = if fake_frame {
                let tint = FRAME_TINTS[session.frames.len() % FRAME_TINTS.len()];
                Frame {
                    data: self.host.gradient_frame_png(matched.source.thumbnailSize.width, matched.source.thumbnailSize.height, tint.0, tint.1),
                    format: FrameFormat::Png,
                }
            } else {
                match sources.iter().find(|item| item.display_id == matched.source.display_id) {
                    None => continue,
                    Some(raw) => Frame { data: raw.data.clone(), format: raw.format },
                }
            };
            session.frames.insert(display_id.clone(), frame.clone());
            session.displays.insert(display_id.clone(), display.clone());
            let window = match self.get_overlay_window(display) {
                Ok(window) => window,
                Err(error) => {
                    self.settle(session, ScreenshotCaptureResult::Error { reason: capture_error_reason(Some(&error)), captureId: None });
                    return;
                }
            };
            let monitor = self.overlays.get(&display_id).and_then(|entry| entry.monitor);
            let display_size = match monitor {
                None => FrameSize { width: display.bounds.width, height: display.bounds.height },
                Some(monitor) => FrameSize { width: monitor.width / display.scaleFactor, height: monitor.height / display.scaleFactor },
            };
            let pointer = if display_id == cursor_display {
                Some((cursor.0 - display.bounds.x, cursor.1 - display.bounds.y))
            } else {
                None
            };
            let contents = self.host.window_contents_id(window);
            session.contexts.insert(
                contents,
                OverlayContext {
                    captureId: session.token.clone(),
                    displayId: display_id,
                    locale: self.locale,
                    frameUrl: format!("shot://frame/{}/{}.{}", session.token, display_key(display.id), frame.format.as_str()),
                    sourceSize: matched.source.thumbnailSize,
                    displaySize: display_size,
                    windows: Vec::new(),
                    pointer,
                },
            );
        }
        if session.windows.is_empty() {
            self.settle(session, ScreenshotCaptureResult::Error { reason: "no-overlay-windows".to_string(), captureId: None });
            return;
        }
        self.capture_phase(session, "frames-encoded");
        let contexts: Vec<(u64, OverlayContext)> = session.contexts.iter().map(|(id, context)| (*id, context.clone())).collect();
        for (id, context) in contexts {
            let loaded = self.overlays.get(&context.displayId).map(|entry| entry.loaded).unwrap_or(false);
            if loaded {
                self.host.send_to_contents(id, SHOTSETCONTEXT, &[context.to_value()]);
            }
        }
        let display_ids: Vec<(u64, String)> = session.contexts.iter().map(|(contents, context)| (*contents, context.displayId.clone())).collect();
        for (contents, display_id) in display_ids {
            let windows = candidates.get(&display_id).cloned().unwrap_or_default();
            if let Some(context) = session.contexts.get_mut(&contents) {
                context.windows = windows.clone();
            }
            let loaded = self.overlays.get(&display_id).map(|entry| entry.loaded).unwrap_or(false);
            if loaded {
                let values: Vec<Value> = windows.iter().map(WindowCandidate::to_value).collect();
                self.host.send_to_contents(contents, SHOTWINDOWCANDIDATES, &[json!(session.token.clone()), json!(values)]);
            }
        }
    }

    /// The `candidatePromise` input: fake rectangles, or the native window list
    /// against the placed monitors (`empty` when placement failed).
    fn collect_candidates(&self, displays: &[DisplayLike], fake_frame: bool) -> HashMap<String, Vec<WindowCandidate>> {
        if fake_frame {
            return fake_candidates_by_display(displays);
        }
        match self.overlay_monitors(displays) {
            OverlayMonitors::Failed | OverlayMonitors::Pending => HashMap::new(),
            OverlayMonitors::Ready(monitors) => {
                let excluded: Vec<String> = self.overlays.values().filter_map(|entry| entry.nativeId.clone()).collect();
                match self.host.list_screenshot_windows(displays, &excluded, &monitors) {
                    Ok(candidates) => candidates,
                    Err(error) => {
                        self.host.log("warn", &format!("[screenshot] window detection unavailable: {}", capture_error_reason(Some(&error))));
                        HashMap::new()
                    }
                }
            }
        }
    }

    /// Capture the screen sources: native frames on darwin ≥ 23, else the
    /// warmed capture streams, else `desktopCapturer` at the monitor max edge.
    /// `Ok(None)` means the session is no longer current.
    fn collect_sources(&mut self, session: &mut CaptureSession, displays: &[DisplayLike]) -> Result<Option<Vec<CapturedSource>>, CaptureError> {
        let release_text = self.host.os_release();
        if self.guidance_probe_native(&release_text) {
            let frames = self.host.capture_native_frames("all-shadows")?;
            return Ok(Some(
                frames
                    .into_iter()
                    .map(|frame| CapturedSource {
                        display_id: frame.displayId,
                        thumbnailSize: FrameSize { width: frame.width, height: frame.height },
                        thumbnailEmpty: frame.png.is_empty(),
                        data: frame.png,
                        format: FrameFormat::Png,
                    })
                    .collect(),
            ));
        }
        let display_ids: Vec<String> = displays.iter().map(|display| display_key(display.id)).collect();
        if let Some(streamed) = self.host.grab_stream_frames(&display_ids) {
            if !self.is_current(session) {
                return Ok(None);
            }
            self.capture_phase(session, "sources-ready");
            return Ok(Some(
                streamed
                    .into_iter()
                    .map(|(display_id, frame)| CapturedSource {
                        display_id,
                        thumbnailSize: FrameSize { width: frame.width, height: frame.height },
                        thumbnailEmpty: false,
                        data: screenshot_rgba_frame(&frame.data, frame.width, frame.height).unwrap_or_default(),
                        format: FrameFormat::Bmp,
                    })
                    .collect(),
            ));
        }
        if !self.is_current(session) {
            return Ok(None);
        }
        let monitors = match self.overlay_monitors(displays) {
            OverlayMonitors::Failed | OverlayMonitors::Pending => {
                return Err(CaptureError::new("Error", "overlay-native-setup-failed"))
            }
            OverlayMonitors::Ready(monitors) => monitors,
        };
        if !self.is_current(session) {
            return Ok(None);
        }
        let max_edge = displays
            .iter()
            .map(|display| match monitors.get(&display_key(display.id)) {
                None => js_round(js_round(display.bounds.width.max(display.bounds.height)) * display.scaleFactor),
                Some(monitor) => monitor.width.max(monitor.height),
            })
            .fold(f64::NEG_INFINITY, f64::max);
        let captured = self.host.desktop_capturer_sources(FrameSize { width: max_edge, height: max_edge })?;
        if !self.is_current(session) {
            return Ok(None);
        }
        self.capture_phase(session, "sources-ready");
        let platform = self.platform();
        Ok(Some(
            captured
                .into_iter()
                .map(|source| {
                    let format = if platform == "win32" && !source.empty { FrameFormat::Bmp } else { FrameFormat::Png };
                    let data = match format {
                        FrameFormat::Bmp => screenshot_bitmap_frame(source.bitmap.as_deref().unwrap_or(&[]), source.size.width, source.size.height).unwrap_or_default(),
                        FrameFormat::Png => source.png.clone().unwrap_or_default(),
                    };
                    CapturedSource {
                        display_id: source.display_id,
                        thumbnailSize: source.size,
                        thumbnailEmpty: source.empty,
                        data,
                        format,
                    }
                })
                .collect(),
        ))
    }

    /// The fake-frame sources: one non-empty entry per display, sized from its
    /// monitor (or the scaled bounds), matching `fakeFrame`'s `matched` list.
    fn fake_frame_sources(&self, displays: &[DisplayLike]) -> Vec<CapturedSource> {
        displays
            .iter()
            .map(|display| {
                let monitor = self.overlays.get(&display_key(display.id)).and_then(|entry| entry.monitor);
                let size = match monitor {
                    None => FrameSize {
                        width: js_round(display.bounds.width * display.scaleFactor),
                        height: js_round(display.bounds.height * display.scaleFactor),
                    },
                    Some(monitor) => FrameSize { width: monitor.width, height: monitor.height },
                };
                CapturedSource {
                    display_id: display_key(display.id),
                    thumbnailSize: size,
                    thumbnailEmpty: false,
                    data: Vec::new(),
                    format: FrameFormat::Png,
                }
            })
            .collect()
    }

    /// `senderSession`: the active, unsettled session whose token matches and
    /// whose context set owns the sender.
    pub fn sender_session(&self, sender_contents: u64, capture_id: Option<&str>) -> Option<&CaptureSession> {
        let session = self.active.as_ref()?;
        if session.settled {
            return None;
        }
        if Some(session.token.as_str()) != capture_id {
            return None;
        }
        if session.contexts.contains_key(&sender_contents) {
            Some(session)
        } else {
            None
        }
    }

    /// `onShotAction`: validate the payload, session and display, check the
    /// decoded image size, then dispatch by action.
    pub fn on_shot_action(&mut self, sender_contents: u64, value: &Value) -> ShotActionReply {
        let payload = output_payload(value);
        let session_valid = self.sender_session(sender_contents, payload.as_ref().map(|payload| payload.captureId.as_str())).is_some();
        let Some(payload) = payload else {
            return ShotActionReply::Error { reason: "invalid-output".to_string() };
        };
        if !session_valid {
            return ShotActionReply::Error { reason: "invalid-output".to_string() };
        }
        let display_matches = self
            .active
            .as_ref()
            .and_then(|session| session.contexts.get(&sender_contents))
            .map(|context| context.displayId == payload.displayId)
            .unwrap_or(false);
        if !display_matches {
            return ShotActionReply::Error { reason: "invalid-output".to_string() };
        }
        let image = self.host.decode_image(&payload.pngBytes);
        let image_matches = match image {
            None | Some((0, _)) | Some((_, 0)) => false,
            Some((width, height)) => width as f64 == payload.width && height as f64 == payload.height,
        };
        if !image_matches {
            return ShotActionReply::Error { reason: "invalid-output-image".to_string() };
        }
        let token = self.active.as_ref().map(|session| session.token.clone()).unwrap_or_default();
        match payload.action {
            ScreenshotOutputAction::Add => match self.host.copy_screenshot(&payload.pngBytes) {
                Ok(()) => {
                    if let Some(session) = &self.active {
                        let result = ScreenshotCaptureResult::Ok {
                            pngBytes: payload.pngBytes.clone(),
                            comment: payload.comment.clone(),
                            captureId: session.token.clone(),
                        };
                        self.complete_after_reply(session, result);
                    }
                    ShotActionReply::Ok
                }
                Err(error) => ShotActionReply::Error { reason: error.message },
            },
            ScreenshotOutputAction::Copy => match self.host.copy_screenshot(&payload.pngBytes) {
                Ok(()) => self.finish_shot_action(token, payload.action),
                Err(error) => ShotActionReply::Error { reason: error.message },
            },
            ScreenshotOutputAction::Save => match self.host.save_screenshot(&payload.pngBytes, Some(sender_contents)) {
                Ok(SaveOutcome::Saved) => self.finish_shot_action(token, payload.action),
                Ok(SaveOutcome::Cancelled) => ShotActionReply::Cancelled,
                Err(error) => ShotActionReply::Error { reason: error.message },
            },
            ScreenshotOutputAction::Pin => match self.host.create_pinned_screenshot(&payload.pngBytes, payload.width, payload.height, self.locale) {
                Ok(_pin) => {
                    if self.active.is_none() {
                        ShotActionReply::Cancelled
                    } else {
                        self.finish_shot_action(token, payload.action)
                    }
                }
                Err(error) => ShotActionReply::Error { reason: error.message },
            },
        }
    }

    fn finish_shot_action(&self, token: String, action: ScreenshotOutputAction) -> ShotActionReply {
        let _ = token;
        if let Some(session) = &self.active {
            self.complete_after_reply(session, ScreenshotCaptureResult::Completed { action });
        }
        ShotActionReply::Ok
    }

    /// `IPC.shotCopyColor`: session + colour check, then the clipboard write.
    pub fn on_shot_copy_color(&mut self, sender_contents: u64, capture_id: Option<&str>, color: Option<&str>) -> bool {
        if self.sender_session(sender_contents, capture_id).is_none() {
            return false;
        }
        let Some(color) = color else {
            return false;
        };
        if !shot_copy_color_valid(color) {
            return false;
        }
        self.host.write_clipboard_text(color).is_ok()
    }

    /// `IPC.shotEditText`: the six commands are forwarded to the sender.
    pub fn on_shot_edit_text(&self, sender_contents: u64, capture_id: Option<&str>, command: Option<&str>) -> Option<&'static str> {
        if self.sender_session(sender_contents, capture_id).is_none() {
            return None;
        }
        let command = command?;
        SHOT_EDIT_COMMANDS.iter().find(|item| **item == command).copied()
    }

    /// `IPC.shotReady`: register the overlay and try to show.
    pub fn on_shot_ready(&mut self, sender_contents: u64, capture_id: Option<&str>) {
        let valid = self.sender_session(sender_contents, capture_id).is_some();
        if !valid {
            return;
        }
        if let Some(mut session) = self.take_active() {
            session.readyContents.insert(sender_contents);
            self.capture_phase(&mut session, "frame-ready");
            self.show_overlays(&mut session);
            self.put_back(session);
        }
    }

    /// `IPC.shotFailed`: map the stage and settle.
    pub fn on_shot_failed(&mut self, sender_contents: u64, capture_id: Option<&str>, stage: Option<&str>) {
        if self.sender_session(sender_contents, capture_id).is_none() {
            return;
        }
        let reason = shot_failed_reason(stage);
        if let Some(mut session) = self.take_active() {
            self.settle(&mut session, ScreenshotCaptureResult::Error { reason: reason.to_string(), captureId: None });
        }
    }

    /// `IPC.shotCancel`.
    pub fn on_shot_cancel(&mut self, sender_contents: u64, capture_id: Option<&str>) {
        if self.sender_session(sender_contents, capture_id).is_some() {
            if let Some(mut session) = self.take_active() {
                self.settle(&mut session, ScreenshotCaptureResult::Cancelled);
            }
        }
    }

    /// `IPC.shotBandStart`: record the selection owner and clear every other
    /// overlay's selection (`win.webContents !== event.sender`).
    pub fn on_shot_band_start(&mut self, sender_contents: u64, capture_id: Option<&str>) {
        let valid = self.sender_session(sender_contents, capture_id).is_some();
        if !valid {
            return;
        }
        if let Some(mut session) = self.take_active() {
            session.selectionContentsId = Some(sender_contents);
            let windows = session.windows.clone();
            for window in windows {
                if self.host.window_destroyed(window) {
                    continue;
                }
                let contents = self.host.window_contents_id(window);
                if contents == sender_contents {
                    continue;
                }
                self.host.send_to_contents(contents, SHOTCLEARSELECTION, &[json!(session.token.clone())]);
            }
            self.put_back(session);
        }
    }

    /// `IPC.shotBandEnd`: only the selection owner ends it; every overlay is
    /// then told previews are enabled again.
    pub fn on_shot_band_end(&mut self, sender_contents: u64, capture_id: Option<&str>) {
        let owns_selection = self
            .sender_session(sender_contents, capture_id)
            .map(|session| session.selectionContentsId == Some(sender_contents))
            .unwrap_or(false);
        if !owns_selection {
            return;
        }
        if let Some(mut session) = self.take_active() {
            session.selectionContentsId = None;
            let windows = session.windows.clone();
            for window in windows {
                if !self.host.window_destroyed(window) {
                    let contents = self.host.window_contents_id(window);
                    self.host.send_to_contents(contents, SHOTPREVIEWENABLED, &[json!(session.token.clone())]);
                }
            }
            self.put_back(session);
        }
    }

    /// `IPC.shotPointerEnter`: no selection in progress; other overlays get a
    /// pointer-leave and the sender focuses.
    pub fn on_shot_pointer_enter(&mut self, sender_contents: u64, capture_id: Option<&str>) {
        let allowed = self
            .sender_session(sender_contents, capture_id)
            .map(|session| session.selectionContentsId.is_none())
            .unwrap_or(false);
        if !allowed {
            return;
        }
        let (token, windows) = match self.active.as_ref() {
            Some(session) => (session.token.clone(), session.windows.clone()),
            None => return,
        };
        for window in windows.clone() {
            if self.host.window_destroyed(window) {
                continue;
            }
            let contents = self.host.window_contents_id(window);
            if contents != sender_contents {
                self.host.send_to_contents(contents, SHOTPOINTERLEAVE, &[json!(token.clone())]);
            }
        }
        let target = windows.iter().copied().find(|window| !self.host.window_destroyed(*window) && self.host.window_contents_id(*window) == sender_contents);
        if let Some(target) = target {
            self.host.focus_window(target);
        }
    }

    /// `IPC.shotLoaded`: mark the overlay loaded, log the phase and push the
    /// context when one exists.
    pub fn on_shot_loaded(&mut self, sender_contents: u64) {
        let entry = self.overlays.values().find(|entry| self.host.window_contents_id(entry.window) == sender_contents);
        if entry.is_none() {
            return;
        }
        let display_id = entry.map(|entry| entry.displayId.clone()).unwrap_or_default();
        if let Some(entry) = self.overlays.get_mut(&display_id) {
            entry.loaded = true;
        }
        if let Some(mut session) = self.take_active() {
            self.capture_phase(&mut session, "overlay-loaded");
            if let Some(context) = session.contexts.get(&sender_contents).cloned() {
                self.host.send_to_contents(sender_contents, SHOTSETCONTEXT, &[context.to_value()]);
            }
            self.put_back(session);
        }
    }

    /// `IPC.screenshotGuideGet`: only the main window sees the guidance.
    pub fn on_guide_get(&self, sender_contents: u64) -> Value {
        let is_main = self.host.main_window_contents() == Some(sender_contents);
        if !is_main {
            return Value::Null;
        }
        guidance_to_value(self.active.as_ref().and_then(|session| session.guidance.as_ref()))
    }

    /// `IPC.screenshotGuideAction`.
    pub fn on_guide_action(&mut self, sender_contents: u64, token: &str, action: &str) {
        let Some(session) = self.active.as_ref() else {
            return;
        };
        let is_main = self.host.main_window_contents() == Some(sender_contents);
        if !is_main || session.token != token || session.guidance.is_none() {
            return;
        }
        let guide = session.guidance.clone().unwrap();
        let platform = self.platform();
        let step = guidance_action_step(
            action,
            guide.phase,
            guide.can_request,
            guide.can_reveal_app,
            &platform,
            guide.kind,
        );
        match step {
            GuidanceActionStep::Ignore => {}
            GuidanceActionStep::CancelSession => {
                if let Some(mut session) = self.take_active() {
                    self.settle(&mut session, ScreenshotCaptureResult::Cancelled);
                }
            }
            GuidanceActionStep::Continue => {
                if let Some(mut session) = self.take_active() {
                    self.close_guidance(&mut session, true);
                    self.put_back(session);
                }
            }
            GuidanceActionStep::CheckAccess => {
                if let Some(mut session) = self.take_active() {
                    let probe = self.probe_access(&platform);
                    self.check_guidance(&mut session, probe);
                    self.put_back(session);
                }
            }
            GuidanceActionStep::OpenSettings => {
                if let Some(mut session) = self.take_active() {
                    if let Some(current) = session.guidance.as_mut() {
                        current.settings_opened = true;
                        current.notice = ScreenshotGuidanceNotice::None;
                    }
                    self.publish_guidance(&session);
                    if let Err(_error) = self.host.open_external(SCREEN_CAPTURE_SETTINGS_URL) {
                        let same = self.is_current(&session) && session.guidance.is_some();
                        if !same {
                            return;
                        }
                        if let Some(current) = session.guidance.as_mut() {
                            current.notice = ScreenshotGuidanceNotice::SettingsFailed;
                        }
                        self.publish_guidance(&session);
                    }
                    self.put_back(session);
                }
            }
            GuidanceActionStep::RevealApp => {
                let depth3 = self
                    .host
                    .app_exe_path()
                    .map(|exe| dirname(&dirname(&dirname(&exe))))
                    .unwrap_or_default();
                self.host.show_item_in_folder(&depth3);
            }
            GuidanceActionStep::Restart => {
                if let Some(mut session) = self.take_active() {
                    self.settle(&mut session, ScreenshotCaptureResult::Cancelled);
                }
                if self.host.should_block_quit() {
                    return;
                }
                self.host.mark_quitting();
                self.host.relaunch_desktop();
                self.host.quit_app();
            }
        }
    }

    /// The access probe (`checkGuidance`/`check` action): native frames on
    /// darwin ≥ 23, else 16×16 screen sources.
    pub fn probe_access(&self, platform: &str) -> Result<bool, CaptureError> {
        if platform == "darwin" && js_parse_int(&self.host.os_release()) >= 23.0 {
            let frames = self.host.capture_native_frames("all-shadows")?;
            return Ok(frames.iter().any(|frame| !frame.png.is_empty() && frame.width > 0.0 && frame.height > 0.0));
        }
        let sources = self.host.desktop_capturer_sources(FrameSize { width: 16.0, height: 16.0 })?;
        Ok(sources.iter().any(|source| !source.empty))
    }

    /// `captureScreenshot`: reuse an active session (focusing shown overlays),
    /// else start one.
    pub fn capture_screenshot(&mut self, fake_frame_env: bool, xdg_session_type: Option<&str>, wayland_display: Option<&str>) -> CaptureEntry {
        if let Some(reason) = capture_blocked_reason(&self.platform(), xdg_session_type, wayland_display) {
            return CaptureEntry::Blocked { reason };
        }
        if let Some(session) = &self.active {
            if session.guidance.is_some() {
                self.host.show_main_window();
            }
            let shown = session.shown;
            let windows = session.windows.clone();
            if shown {
                for window in windows {
                    if !self.host.window_destroyed(window) {
                        self.host.focus_window(window);
                    }
                }
            }
            return CaptureEntry::Reused { token: session.token.clone() };
        }
        let token = random_hex16();
        let mut session = self.create_session(token.clone());
        self.current_seq = Some(session.seq);
        self.active = Some(session.clone());
        self.run_capture(&mut session, fake_frame_env, false);
        if !session.settled && self.current_seq == Some(session.seq) {
            self.active = Some(session);
        }
        CaptureEntry::Started { token }
    }

    /// The `.then` of `captureScreenshot`: show the main window on success and
    /// apply the hotkey focus-return effects.
    pub fn finish_capture_return(&mut self, result: &ScreenshotCaptureResult, token: &str, platform: &str) -> (ScreenshotCaptureResult, CaptureReturnEffects) {
        if result.is_ok() {
            self.host.show_main_window();
        }
        let effects = capture_return_effects(result, self.hotkey_focus_return_armed, self.main_window_visible_at_trigger, platform);
        if self.hotkey_focus_return_armed {
            self.hotkey_focus_return_armed = false;
        }
        if effects.hide_app {
            self.host.hide_app();
        }
        let final_result = if result.is_error() { result_with_capture_id(result.clone(), token) } else { result.clone() };
        (final_result, effects)
    }

    pub fn cancel_screenshot_capture(&mut self) {
        if self.active.is_some() {
            if let Some(mut session) = self.take_active() {
                self.settle(&mut session, ScreenshotCaptureResult::Cancelled);
            }
        }
    }

    pub fn shutdown_screenshot(&mut self) {
        self.shutting_down = true;
        if let Some(timer) = self.warmup_timer.take() {
            self.host.clear_timer(timer);
        }
        self.cancel_screenshot_capture();
        self.host.shutdown_capture_streams();
        let windows: Vec<u64> = self.overlays.values().map(|entry| entry.window).collect();
        for window in windows {
            if !self.host.window_destroyed(window) {
                self.host.destroy_window(window);
            }
        }
    }

    /// `initScreenshot`: the pin IPC, the `shot` protocol, the screen listeners
    /// and the first warmup.
    pub fn init_screenshot(&mut self) {
        self.host.init_pinned_screenshot_ipc();
        self.host.register_shot_protocol();
        let events = self.screen_events.clone();
        self.host.log("info", &format!("[screenshot] screen listeners {}", events.borrow().len()));
        self.schedule_warmup();
    }
}

/// The synchronous answer of `IPC.shotAction`.
#[derive(Clone, Debug, PartialEq)]
pub enum ShotActionReply {
    Ok,
    Cancelled,
    Error { reason: String },
}

impl ShotActionReply {
    pub fn to_value(&self) -> Value {
        match self {
            ShotActionReply::Ok => json!({ "status": "ok" }),
            ShotActionReply::Cancelled => json!({ "status": "cancelled" }),
            ShotActionReply::Error { reason } => json!({ "status": "error", "reason": reason }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CaptureEntry {
    Blocked { reason: &'static str },
    Reused { token: String },
    Started { token: String },
}

/// `tccPreflight(session)`: on macOS checks screen-capture permission and
/// returns whether guidance must be shown (`None` means proceed).
pub fn tcc_preflight(platform: &str, access: &str) -> Option<(&'static str, String)> {
    if platform != "darwin" || access == "granted" {
        return None;
    }
    let kind = if access == "restricted" { "restricted" } else { "permission" };
    Some((kind, format!("screen-access:{access}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn display(id: f64) -> DisplayLike {
        DisplayLike { id, bounds: RegionRect { x: 0.0, y: 0.0, width: 100.0, height: 80.0 }, scaleFactor: 2.0 }
    }

    fn source(display_id: &str, empty: bool) -> FrameSourceLike {
        FrameSourceLike { display_id: display_id.to_string(), thumbnailSize: FrameSize { width: 10.0, height: 20.0 }, thumbnailEmpty: empty }
    }

    fn png_bytes() -> Vec<u8> {
        vec![0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4]
    }

    fn valid_payload() -> Value {
        json!({
            "captureId": "c1",
            "action": "copy",
            "displayId": "d1",
            "pngBytes": png_bytes(),
            "width": 10,
            "height": 20,
            "comment": "ok",
        })
    }

    #[derive(Default)]
    struct FakeState {
        logs: Vec<(String, String)>,
        sent: Vec<(u64, String, Vec<Value>)>,
        destroyed: Vec<u64>,
        hidden: Vec<u64>,
        shown: Vec<u64>,
        focused: Vec<u64>,
        timers: Vec<(u64, u64, TimerKind)>,
        copy_calls: usize,
    }

    struct FakeHost {
        platform_tag: String,
        state: Rc<RefCell<FakeState>>,
        displays: Vec<DisplayLike>,
        contents_by_window: HashMap<u64, u64>,
    }

    impl FakeHost {
        fn new(platform_tag: &str) -> Self {
            Self {
                platform_tag: platform_tag.to_string(),
                state: Rc::new(RefCell::new(FakeState::default())),
                displays: Vec::new(),
                contents_by_window: HashMap::new(),
            }
        }

        fn state(&self) -> Rc<RefCell<FakeState>> {
            self.state.clone()
        }
    }

    impl ScreenshotHost for FakeHost {
        fn platform(&self) -> String {
            self.platform_tag.clone()
        }
        fn now_ms(&self) -> f64 {
            1_000.0
        }
        fn os_release(&self) -> String {
            "22.6.0".to_string()
        }
        fn app_name(&self) -> String {
            "Kimi Code".to_string()
        }
        fn app_exe_path(&self) -> Option<String> {
            Some("/Applications/Kimi.app/Contents/MacOS/Kimi".to_string())
        }
        fn app_is_packaged(&self) -> bool {
            true
        }
        fn renderer_dev_url(&self) -> Option<String> {
            None
        }
        fn media_access_status(&self) -> MediaAccessStatus {
            MediaAccessStatus::granted()
        }
        fn get_all_displays(&self) -> Vec<DisplayLike> {
            self.displays.clone()
        }
        fn cursor_point(&self) -> (f64, f64) {
            (5.0, 5.0)
        }
        fn display_nearest_point(&self, _point: (f64, f64)) -> DisplayLike {
            self.displays.first().cloned().unwrap_or_default()
        }
        fn capture_native_frames(&self, _mode: &str) -> Result<Vec<NativeScreenshotFrame>, CaptureError> {
            Ok(Vec::new())
        }
        fn desktop_capturer_sources(&self, _size: FrameSize) -> Result<Vec<DesktopSource>, CaptureError> {
            Ok(Vec::new())
        }
        fn grab_stream_frames(&self, _display_ids: &[String]) -> Option<Vec<(String, StreamFrame)>> {
            None
        }
        fn reset_capture_streams_for_display_change(&self) {}
        fn shutdown_capture_streams(&self) {}
        fn configure_overlay(&self, _window: u64, _display: &DisplayLike) -> OverlayPlacement {
            OverlayPlacement::immediate(Some("n1".to_string()))
        }
        fn list_screenshot_windows(
            &self,
            _displays: &[DisplayLike],
            _excluded_window_ids: &[String],
            _monitors: &HashMap<String, RegionRect>,
        ) -> Result<HashMap<String, Vec<WindowCandidate>>, CaptureError> {
            Ok(HashMap::new())
        }
        fn create_overlay_window(&self, _display: &DisplayLike) -> Result<u64, CaptureError> {
            Ok(7)
        }
        fn set_overlay_bounds(&self, _window: u64, _bounds: RegionRect) {}
        fn load_overlay(&self, _window: u64, _url: &str) -> Result<(), CaptureError> {
            Ok(())
        }
        fn window_destroyed(&self, _window: u64) -> bool {
            false
        }
        fn destroy_window(&self, window: u64) {
            self.state.borrow_mut().destroyed.push(window);
        }
        fn hide_window(&self, window: u64) {
            self.state.borrow_mut().hidden.push(window);
        }
        fn show_window(&self, window: u64) {
            self.state.borrow_mut().shown.push(window);
        }
        fn show_inactive(&self, _window: u64) {}
        fn focus_window(&self, window: u64) {
            self.state.borrow_mut().focused.push(window);
        }
        fn move_top(&self, _window: u64) {}
        fn window_contents_id(&self, window: u64) -> u64 {
            self.contents_by_window.get(&window).copied().unwrap_or(window * 10)
        }
        fn capture_page_state(&self, _window: u64) -> Option<PresentCheck> {
            Some(PresentCheck::Opaque)
        }
        fn send_to_contents(&self, contents: u64, channel: &str, args: &[Value]) {
            self.state.borrow_mut().sent.push((contents, channel.to_string(), args.to_vec()));
        }
        fn focused_contents(&self) -> Option<u64> {
            None
        }
        fn on_contents_input(&self, _contents: u64, _handler: Box<dyn FnMut(&KeyInput) -> bool>) {}
        fn off_contents_input(&self, _contents: u64) {}
        fn escape_shortcut_registered(&self) -> bool {
            false
        }
        fn register_escape_shortcut(&self) -> bool {
            true
        }
        fn unregister_escape_shortcut(&self) {}
        fn set_timer(&self, delay_ms: u64, kind: TimerKind) -> u64 {
            let mut state = self.state.borrow_mut();
            let id = state.timers.len() as u64 + 1;
            state.timers.push((id, delay_ms, kind));
            id
        }
        fn clear_timer(&self, _id: u64) {}
        fn main_window_contents(&self) -> Option<u64> {
            Some(99)
        }
        fn main_window_exists(&self) -> bool {
            true
        }
        fn show_main_window(&self) {}
        fn mark_quitting(&self) {}
        fn relaunch_desktop(&self) {}
        fn quit_app(&self) {}
        fn hide_app(&self) {}
        fn should_block_quit(&self) -> bool {
            false
        }
        fn open_external(&self, _url: &str) -> Result<(), CaptureError> {
            Ok(())
        }
        fn show_item_in_folder(&self, _path: &str) {}
        fn write_clipboard_text(&self, _text: &str) -> Result<(), CaptureError> {
            Ok(())
        }
        fn copy_screenshot(&self, _png: &[u8]) -> Result<(), CaptureError> {
            self.state.borrow_mut().copy_calls += 1;
            Ok(())
        }
        fn save_screenshot(&self, _png: &[u8], _parent: Option<u64>) -> Result<SaveOutcome, CaptureError> {
            Ok(SaveOutcome::Saved)
        }
        fn create_pinned_screenshot(&self, _png: &[u8], _width: f64, _height: f64, _locale: Locale) -> Result<u64, CaptureError> {
            Ok(3)
        }
        fn decode_image(&self, _png: &[u8]) -> Option<(u32, u32)> {
            Some((10, 20))
        }
        fn pinned_screenshot_buffer(&self, _token: &str) -> Option<Vec<u8>> {
            None
        }
        fn init_pinned_screenshot_ipc(&self) {}
        fn register_shot_protocol(&self) {}
        fn gradient_frame_png(&self, _width: f64, _height: f64, _top: [u8; 3], _bottom: [u8; 3]) -> Vec<u8> {
            vec![1, 2]
        }
        fn log(&self, level: &str, message: &str) {
            self.state.borrow_mut().logs.push((level.to_string(), message.to_string()));
        }
    }

    #[core::prelude::v1::test]
    fn matches_frames_by_display_id_skipping_empty_thumbnails() {
        let displays = vec![display(1.0), display(2.0)];
        let sources = vec![source("1", false), source("2", true)];
        let result = match_frames_to_displays(&sources, &displays);
        assert_eq!(result.matched.len(), 1);
        assert_eq!(result.matched[0].display.id, 1.0);
        assert_eq!(result.skipped, vec![display(2.0)]);
    }

    #[core::prelude::v1::test]
    fn matches_single_display_fallback_only_for_empty_id() {
        let displays = vec![display(4.0)];
        let fallback = match_frames_to_displays(&[source("", false)], &displays);
        assert_eq!(fallback.matched.len(), 1);
        assert_eq!(fallback.matched[0].display.id, 4.0);
        let no_fallback = match_frames_to_displays(&[source("9", false)], &displays);
        assert_eq!(no_fallback.matched.len(), 0);
        assert_eq!(no_fallback.skipped.len(), 1);
        let two_displays = vec![display(4.0), display(5.0)];
        let no_display_fallback = match_frames_to_displays(&[source("", false)], &two_displays);
        assert_eq!(no_display_fallback.matched.len(), 0);
        let empty_thumbnail = match_frames_to_displays(&[source("", true)], &displays);
        assert_eq!(empty_thumbnail.matched.len(), 0);
    }

    #[core::prelude::v1::test]
    fn formats_display_keys_like_javascript() {
        assert_eq!(display_key(1.0), "1");
        assert_eq!(display_key(12.0), "12");
        assert_eq!(display_key(0.5), "0.5");
        assert_eq!(display_key(f64::NAN), "NaN");
        assert_eq!(display_key(f64::INFINITY), "Infinity");
        assert_eq!(display_key(-1.0), "-1");
    }

    #[core::prelude::v1::test]
    fn fake_candidates_round_like_javascript() {
        let displays = vec![DisplayLike { id: 1.0, bounds: RegionRect { x: 0.0, y: 0.0, width: 101.0, height: 80.0 }, scaleFactor: 1.0 }];
        let map = fake_candidates_by_display(&displays);
        let entries = &map["1"];
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "fake-1-1");
        assert_eq!(entries[0].x, 8.0);
        assert_eq!(entries[0].y, 7.0);
        assert_eq!(entries[0].width, 59.0);
        assert_eq!(entries[1].x, 42.0);
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
    }

    #[core::prelude::v1::test]
    fn validates_output_payloads() {
        let payload = output_payload(&valid_payload()).expect("valid payload");
        assert_eq!(payload.captureId, "c1");
        assert_eq!(payload.action, ScreenshotOutputAction::Copy);
        assert_eq!(payload.pngBytes, png_bytes());
        assert_eq!(output_payload(&json!(null)), None);
        let mut bad = valid_payload();
        bad["captureId"] = json!(1);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["action"] = json!("delete");
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["displayId"] = json!("");
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["comment"] = json!("x".repeat(20_001));
        assert_eq!(output_payload(&bad), None);
        let mut edge = valid_payload();
        edge["comment"] = json!("x".repeat(20_000));
        assert!(output_payload(&edge).is_some());
        let mut bad = valid_payload();
        bad["width"] = json!(1.5);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["width"] = json!(50_001);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["height"] = json!(0);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["pngBytes"] = json!([0x89, 0x50, 0x4e]);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["pngBytes"] = json!([0x00, 0x50, 0x4e, 0x47, 1, 2, 3, 4]);
        assert_eq!(output_payload(&bad), None);
        let mut bad = valid_payload();
        bad["pngBytes"] = json!([0x89, 0x50, 0x4e, 0x47, 256, 2, 3, 4]);
        assert_eq!(output_payload(&bad), None);
        let mut encoded = valid_payload();
        encoded["pngBytes"] = json!("iVBORwECAwQ=");
        assert_eq!(output_payload(&encoded).map(|payload| payload.pngBytes), Some(png_bytes()));
    }

    #[core::prelude::v1::test]
    fn decodes_base64_leniently_and_rejects_malformed_text() {
        assert_eq!(base64_decode(""), Some(vec![]));
        assert_eq!(base64_decode("AA=="), Some(vec![0]));
        assert_eq!(base64_decode("AAE="), Some(vec![0, 1]));
        assert_eq!(base64_decode("AAEC"), Some(vec![0, 1, 2]));
        assert_eq!(base64_decode("iVBORwECAwQ="), Some(png_bytes()));
        assert_eq!(base64_decode("AAA"), None);
        assert_eq!(base64_decode("!!!"), None);
        assert_eq!(base64_decode("A A = ="), Some(vec![0]));
        assert_eq!(base64_decode("A==="), None);
        assert_eq!(base64_decode("AA==A"), None);
    }

    #[core::prelude::v1::test]
    fn reasons_survive_code_name_and_flattening() {
        assert_eq!(capture_error_reason(None), "capture-failed:unknown");
        assert_eq!(capture_error_reason(Some(&CaptureError::new("TypeError", "boom"))), "TypeError:boom");
        assert_eq!(
            capture_error_reason(Some(&CaptureError::with_code("EPERM", "Error", "line1\nline2\rline3"))),
            "EPERM:line1 line2 line3"
        );
        let long = capture_error_reason(Some(&CaptureError::new("E", "x".repeat(600))));
        assert_eq!(long.encode_utf16().count(), 500);
        let astral = capture_error_reason(Some(&CaptureError::new("E", "😀".repeat(300))));
        assert_eq!(astral.encode_utf16().count(), 500);
        assert!(is_permission_error(Some(&CaptureError::with_code(SCREEN_CAPTURE_PERMISSION_DENIED, "Error", "no"))));
        assert!(!is_permission_error(Some(&CaptureError::new("Error", "no"))));
        assert!(!is_permission_error(None));
    }

    #[core::prelude::v1::test]
    fn builds_renderer_page_urls() {
        assert_eq!(renderer_page_url(true, Some("http://localhost:5173"), "screenshot", &[("display", "1")]).unwrap(), "app://renderer/screenshot/index.html?display=1");
        assert_eq!(renderer_page_url(true, None, "pin", &[("src", "shot://pin/a.png"), ("locale", "zh")]).unwrap(), "app://renderer/pin/index.html?src=shot%3A%2F%2Fpin%2Fa.png&locale=zh");
        assert_eq!(renderer_page_url(false, Some("  "), "screenshot", &[]).unwrap(), "app://renderer/screenshot/index.html?");
        assert_eq!(renderer_page_url(false, Some("http://dev:5173/"), "screenshot", &[("display", "2")]).unwrap(), "http://dev:5173/screenshot/index.html?display=2");
        assert!(renderer_page_url(false, Some("not a url"), "screenshot", &[]).is_err());
        assert_eq!(form_urlencode("a b*c-d.e_f~g"), "a+b%2Ac-d.e_f%7Eg");
    }

    #[core::prelude::v1::test]
    fn posix_path_and_parse_helpers() {
        assert_eq!(basename("/Applications/Kimi.app/Contents/MacOS/Kimi"), "Kimi");
        assert_eq!(basename("Kimi"), "Kimi");
        assert_eq!(dirname("/Applications/Kimi.app/Contents/MacOS/Kimi"), "/Applications/Kimi.app/Contents/MacOS");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("a"), ".");
        assert_eq!(dirname("/"), "/");
        assert_eq!(js_parse_int(" 23.4.0"), 23.0);
        assert_eq!(js_parse_int("-15zz"), -15.0);
        assert!(js_parse_int("abc").is_nan());
        assert!(js_parse_int("x").is_nan());
        assert_eq!(js_trim("\u{feff} hi \u{feff}"), "hi");
    }

    #[core::prelude::v1::test]
    fn gates_tcc_and_recovery_guidance() {
        assert_eq!(tcc_gate("win32", &MediaAccessStatus::granted()), TccGate::Proceed);
        assert_eq!(tcc_gate("darwin", &MediaAccessStatus::granted()), TccGate::Proceed);
        assert_eq!(
            tcc_gate("darwin", &MediaAccessStatus("denied".into())),
            TccGate::Show { kind: ScreenshotGuidanceKind::Permission, reason: "screen-access:denied".to_string() }
        );
        assert_eq!(
            tcc_gate("darwin", &MediaAccessStatus("restricted".into())),
            TccGate::Show { kind: ScreenshotGuidanceKind::Restricted, reason: "screen-access:restricted".to_string() }
        );
        assert_eq!(recovery_guidance_kind("win32", &MediaAccessStatus("denied".into()), false), ScreenshotGuidanceKind::Capture);
        assert_eq!(recovery_guidance_kind("darwin", &MediaAccessStatus("denied".into()), false), ScreenshotGuidanceKind::Permission);
        assert_eq!(recovery_guidance_kind("darwin", &MediaAccessStatus::granted(), true), ScreenshotGuidanceKind::Permission);
        assert_eq!(recovery_guidance_kind("darwin", &MediaAccessStatus("restricted".into()), true), ScreenshotGuidanceKind::Restricted);
        assert_eq!(recovery_guidance_kind("darwin", &MediaAccessStatus::granted(), false), ScreenshotGuidanceKind::Capture);
    }

    #[core::prelude::v1::test]
    fn routes_guidance_actions() {
        let step = |action: &str, phase, can_request, can_reveal, platform: &str, kind| {
            guidance_action_step(action, phase, can_request, can_reveal, platform, kind)
        };
        assert_eq!(step("cancel", ScreenshotGuidancePhase::Idle, false, false, "win32", ScreenshotGuidanceKind::Capture), GuidanceActionStep::CancelSession);
        assert_eq!(step("continue", ScreenshotGuidancePhase::Ready, false, false, "win32", ScreenshotGuidanceKind::Capture), GuidanceActionStep::Continue);
        assert_eq!(step("continue", ScreenshotGuidancePhase::Idle, false, false, "win32", ScreenshotGuidanceKind::Capture), GuidanceActionStep::Ignore);
        assert_eq!(step("check", ScreenshotGuidancePhase::Idle, false, false, "win32", ScreenshotGuidanceKind::Capture), GuidanceActionStep::CheckAccess);
        assert_eq!(step("request", ScreenshotGuidancePhase::Idle, true, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::CheckAccess);
        assert_eq!(step("request", ScreenshotGuidancePhase::Idle, false, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Ignore);
        assert_eq!(step("settings", ScreenshotGuidancePhase::Idle, false, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::OpenSettings);
        assert_eq!(step("settings", ScreenshotGuidancePhase::Idle, false, false, "win32", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Ignore);
        assert_eq!(step("settings", ScreenshotGuidancePhase::Idle, false, false, "darwin", ScreenshotGuidanceKind::Restricted), GuidanceActionStep::Ignore);
        assert_eq!(step("reveal", ScreenshotGuidancePhase::Idle, false, true, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::RevealApp);
        assert_eq!(step("reveal", ScreenshotGuidancePhase::Idle, false, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Ignore);
        assert_eq!(step("restart", ScreenshotGuidancePhase::Idle, false, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Restart);
        assert_eq!(step("restart", ScreenshotGuidancePhase::Idle, true, false, "darwin", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Ignore);
        assert_eq!(step("restart", ScreenshotGuidancePhase::Idle, false, false, "win32", ScreenshotGuidanceKind::Permission), GuidanceActionStep::Ignore);
        assert_eq!(step("nope", ScreenshotGuidancePhase::Ready, true, true, "darwin", ScreenshotGuidanceKind::Capture), GuidanceActionStep::Ignore);
    }

    #[core::prelude::v1::test]
    fn reacts_to_display_metrics_and_platform_guards() {
        let metrics = |values: &[&str]| values.iter().map(|value| value.to_string()).collect::<Vec<_>>();
        assert_eq!(display_metrics_action(&metrics(&["bounds"]), "win32", false), DisplayMetricsAction::Abort);
        assert_eq!(display_metrics_action(&metrics(&["workArea"]), "win32", false), DisplayMetricsAction::DestroyOverlaysAndRewarm);
        assert_eq!(display_metrics_action(&metrics(&["workArea"]), "win32", true), DisplayMetricsAction::Ignore);
        assert_eq!(display_metrics_action(&metrics(&["workArea"]), "darwin", false), DisplayMetricsAction::Ignore);
        assert_eq!(display_metrics_action(&metrics(&["scaleFactor"]), "darwin", true), DisplayMetricsAction::Abort);
        assert_eq!(display_metrics_action(&metrics(&["rotation"]), "linux", false), DisplayMetricsAction::Abort);
        assert!(warmup_should_skip("linux", false, false));
        assert!(warmup_should_skip("win32", true, false));
        assert!(warmup_should_skip("win32", false, true));
        assert!(!warmup_should_skip("win32", false, false));
        assert_eq!(capture_blocked_reason("linux", Some("wayland"), Some(":0")), Some("wayland-unsupported"));
        assert_eq!(capture_blocked_reason("linux", Some("X11"), Some(":0")), None);
        assert_eq!(capture_blocked_reason("linux", None, None), None);
        assert_eq!(capture_blocked_reason("win32", Some("wayland"), Some(":0")), None);
    }

    #[core::prelude::v1::test]
    fn derives_return_effects_and_capture_ids() {
        let cancelled = ScreenshotCaptureResult::Cancelled;
        let effects = capture_return_effects(&cancelled, true, false, "darwin");
        assert_eq!(effects, CaptureReturnEffects { show_main_window: false, hide_app: true, disarm_hotkey: true });
        let pin = ScreenshotCaptureResult::Completed { action: ScreenshotOutputAction::Pin };
        assert!(!capture_return_effects(&pin, true, false, "darwin").hide_app);
        let saved = ScreenshotCaptureResult::Completed { action: ScreenshotOutputAction::Save };
        assert!(capture_return_effects(&saved, true, false, "darwin").hide_app);
        assert!(!capture_return_effects(&saved, true, true, "darwin").hide_app);
        assert!(!capture_return_effects(&saved, true, false, "win32").hide_app);
        assert!(!capture_return_effects(&saved, false, false, "darwin").hide_app);
        let ok = ScreenshotCaptureResult::Ok { pngBytes: vec![], comment: String::new(), captureId: "t".into() };
        let effects = capture_return_effects(&ok, true, false, "darwin");
        assert!(effects.show_main_window);
        assert!(!effects.hide_app);
        assert!(effects.disarm_hotkey);
        let with_id = result_with_capture_id(ScreenshotCaptureResult::Error { reason: "r".into(), captureId: None }, "tok");
        assert_eq!(with_id, ScreenshotCaptureResult::Error { reason: "r".into(), captureId: Some("tok".into()) });
        assert_eq!(result_with_capture_id(ScreenshotCaptureResult::Cancelled, "tok"), ScreenshotCaptureResult::Cancelled);
        assert_eq!(capture_phase_message("visible", 12.6, 2), "[screenshot] phase=visible elapsed_ms=13 screens=2");
        assert_eq!(capture_failure_message("capturing", "boom", 0.4), "[screenshot] failed phase=capturing reason=boom elapsed_ms=0");
    }

    #[core::prelude::v1::test]
    fn classifies_stages_colors_input_and_formats() {
        assert_eq!(shot_failed_reason(Some("frame-decode")), "frame-decode");
        assert_eq!(shot_failed_reason(Some("editor-init")), "editor-init");
        assert_eq!(shot_failed_reason(Some("other")), "overlay-init");
        assert_eq!(shot_failed_reason(None), "overlay-init");
        assert!(shot_copy_color_valid("#0A1B2C"));
        assert!(!shot_copy_color_valid("#0a1b2c"));
        assert!(!shot_copy_color_valid("#0A1B2"));
        assert!(shot_copy_color_valid("rgba(0,12,255,0.5)"));
        assert!(shot_copy_color_valid("rgba(255,255,255,1)"));
        assert!(!shot_copy_color_valid("rgba(256,0,0,1)"));
        assert!(!shot_copy_color_valid("rgba(0,0,0,0.123)"));
        assert!(!shot_copy_color_valid("rgb(0,0,0)"));
        let escape = KeyInput { r#type: "keyDown".into(), key: "Escape".into(), is_composing: false };
        assert!(escape_pressed(&escape));
        assert!(!escape_pressed(&KeyInput { r#type: "keyUp".into(), ..escape.clone() }));
        assert!(!escape_pressed(&KeyInput { key: "Enter".into(), ..escape.clone() }));
        assert!(!escape_pressed(&KeyInput { is_composing: true, ..escape.clone() }));
        let frame = screenshot_bitmap_frame(&[10, 20, 30, 128], 1.0, 1.0).expect("bitmap frame");
        assert_eq!(&frame[0..2], b"BM");
        assert_eq!(frame.len(), 126);
        assert_eq!(u32::from_le_bytes(frame[2..6].try_into().unwrap()), 126);
        assert_eq!(u32::from_le_bytes(frame[18..22].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(frame[22..26].try_into().unwrap()), -1);
        assert_eq!(u32::from_le_bytes(frame[34..38].try_into().unwrap()), 4);
        assert_eq!(&frame[122..], &[20, 40, 60, 128]);
        assert_eq!(screenshot_bitmap_frame(&[0, 0, 0, 0], 1.0, 1.0).unwrap()[122..125], [0, 0, 0]);
        assert_eq!(screenshot_bitmap_frame(&[1, 2, 3], 1.0, 1.0), Err(CaptureError::new("Error", "invalid-screenshot-bitmap")));
        assert_eq!(screenshot_bitmap_frame(&[1, 2, 3, 4], 0.0, 1.0), Err(CaptureError::new("Error", "invalid-screenshot-bitmap")));
        assert_eq!(screenshot_bitmap_frame(&[1, 2, 3, 4], 1.5, 1.0), Err(CaptureError::new("Error", "invalid-screenshot-bitmap")));
        let rgba = screenshot_rgba_frame(&[1, 2, 3, 4], 1.0, 1.0).unwrap();
        assert_eq!(&rgba[122..], &[1, 2, 3, 4]);
        assert_eq!(u32::from_le_bytes(rgba[54..58].try_into().unwrap()), 0x000000ff);
        assert_eq!(u32::from_le_bytes(rgba[62..66].try_into().unwrap()), 0x00ff0000);
    }

    fn session_with_frame() -> CaptureSession {
        let mut session = CaptureSession::new(1, "tok".into(), 0.0);
        session.frames.insert("1.png".trim_end_matches(".png").to_string(), Frame { data: vec![9, 8, 7], format: FrameFormat::Png });
        session
    }

    #[core::prelude::v1::test]
    fn routes_shot_protocol_requests() {
        let session = session_with_frame();
        let pinned = |token: &str| if token == "pin1" { Some(vec![1, 2]) } else { None };
        let frame = shot_protocol_response("shot://frame/tok/1.png", Some(&session), pinned);
        assert_eq!(frame.status, 200);
        assert_eq!(frame.header("content-type"), Some("image/png"));
        assert_eq!(frame.header("cache-control"), Some("no-store"));
        assert_eq!(frame.header("access-control-allow-origin"), Some("*"));
        assert_eq!(frame.body, vec![9, 8, 7]);
        assert!(shot_protocol_response("shot://frame/other/1.png", Some(&session), pinned).is_not_found());
        assert!(shot_protocol_response("shot://frame/tok/1.bmp", Some(&session), pinned).is_not_found());
        assert!(shot_protocol_response("shot://frame/tok/2.png", Some(&session), pinned).is_not_found());
        assert!(shot_protocol_response("shot://frame/tok/1.png", None, pinned).is_not_found());
        let pin = shot_protocol_response("shot://pin/pin1.png", None, pinned);
        assert_eq!(pin.status, 200);
        assert_eq!(pin.header("content-type"), Some("image/png"));
        assert_eq!(pin.body, vec![1, 2]);
        assert!(shot_protocol_response("shot://pin/missing.png", None, pinned).is_not_found());
        assert!(shot_protocol_response("shot://unknown/x", None, pinned).is_not_found());
        assert_eq!(strip_frame_extension("a.png"), "a");
        assert_eq!(strip_frame_extension("a.bmp"), "a");
        assert_eq!(strip_frame_extension("a.jpg"), "a.jpg");
    }

    #[core::prelude::v1::test]
    fn settles_once_and_records_the_result() {
        let host = FakeHost::new("win32");
        let state = host.state();
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("tok".into());
        controller.current_seq = Some(session.seq);
        controller.active = Some(session.clone());
        assert!(controller.is_current(&session));
        assert!(controller.settle(&mut session, ScreenshotCaptureResult::Cancelled));
        assert!(!controller.settle(&mut session, ScreenshotCaptureResult::Cancelled));
        assert!(controller.active.is_none());
        assert_eq!(controller.last_result, Some(ScreenshotCaptureResult::Cancelled));
        assert_eq!(controller.settled_count, 1);
        assert!(!controller.is_current(&session));
        let logs = state.borrow().logs.clone();
        assert!(logs.iter().any(|(level, message)| level == "info" && message.contains("phase=cancelled")));
        assert!(!state.borrow().timers.is_empty());
    }

    #[core::prelude::v1::test]
    fn hides_overlays_on_darwin_but_destroys_elsewhere() {
        for (platform, expect_destroyed) in [("darwin", false), ("win32", true)] {
            let host = FakeHost::new(platform);
            let state = host.state();
            let mut controller = ScreenshotController::new(Box::new(host));
            let mut session = controller.create_session("tok".into());
            session.windows = vec![1, 2];
            controller.current_seq = Some(session.seq);
            controller.active = Some(session.clone());
            controller.settle(&mut session, ScreenshotCaptureResult::Completed { action: ScreenshotOutputAction::Copy });
            let fake = state.borrow();
            if expect_destroyed {
                assert_eq!(fake.destroyed, vec![1, 2]);
                assert!(fake.hidden.is_empty());
            } else {
                assert_eq!(fake.hidden, vec![1, 2]);
                assert!(fake.destroyed.is_empty());
            }
            assert!(fake.sent.iter().any(|(contents, channel, args)| *contents == 10 && channel == SHOTSETCONTEXT && args == &[Value::Null]));
        }
        let host = FakeHost::new("darwin");
        let state = host.state();
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("tok".into());
        session.windows = vec![3];
        controller.current_seq = Some(session.seq);
        controller.settle(&mut session, ScreenshotCaptureResult::Error { reason: "x".into(), captureId: None });
        assert_eq!(state.borrow().destroyed, vec![3]);
    }

    #[core::prelude::v1::test]
    fn shot_action_requires_the_session_display_and_image() {
        let host = FakeHost::new("win32");
        let state = host.state();
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        session.windows = vec![1];
        controller.current_seq = Some(session.seq);
        controller.active = Some(session.clone());
        assert_eq!(controller.on_shot_action(10, &valid_payload()), ShotActionReply::Ok);
        assert_eq!(state.borrow().copy_calls, 1);
        let reply = controller.on_shot_action(10, &valid_payload());
        assert_eq!(reply, ShotActionReply::Ok);
        let mut wrong_display = valid_payload();
        wrong_display["displayId"] = json!("d2");
        assert_eq!(controller.on_shot_action(10, &wrong_display), ShotActionReply::Error { reason: "invalid-output".into() });
        let mut wrong_token = valid_payload();
        wrong_token["captureId"] = json!("other");
        assert_eq!(controller.on_shot_action(10, &wrong_token), ShotActionReply::Error { reason: "invalid-output".into() });
        assert_eq!(controller.on_shot_action(11, &valid_payload()), ShotActionReply::Error { reason: "invalid-output".into() });
        assert_eq!(controller.on_shot_action(10, &json!(null)), ShotActionReply::Error { reason: "invalid-output".into() });
        let mut bad_image = valid_payload();
        bad_image["width"] = json!(11);
        assert_eq!(controller.on_shot_action(10, &bad_image), ShotActionReply::Error { reason: "invalid-output-image".into() });
    }

    #[core::prelude::v1::test]
    fn shot_action_dispatches_each_output_kind() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session);
        let mut add = valid_payload();
        add["action"] = json!("add");
        assert_eq!(controller.on_shot_action(10, &add), ShotActionReply::Ok);
        let mut save = valid_payload();
        save["action"] = json!("save");
        assert_eq!(controller.on_shot_action(10, &save), ShotActionReply::Ok);
        let mut pin = valid_payload();
        pin["action"] = json!("pin");
        assert_eq!(controller.on_shot_action(10, &pin), ShotActionReply::Ok);
    }

    #[core::prelude::v1::test]
    fn color_copy_and_text_edits_check_the_session() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session);
        assert!(controller.on_shot_copy_color(10, Some("c1"), Some("#0A1B2C")));
        assert!(!controller.on_shot_copy_color(10, Some("c1"), Some("#0a1b2c")));
        assert!(!controller.on_shot_copy_color(10, Some("c1"), None));
        assert!(!controller.on_shot_copy_color(10, Some("other"), Some("#0A1B2C")));
        assert!(!controller.on_shot_copy_color(11, Some("c1"), Some("#0A1B2C")));
        assert_eq!(controller.on_shot_edit_text(10, Some("c1"), Some("selectAll")), Some("selectAll"));
        assert_eq!(controller.on_shot_edit_text(10, Some("c1"), Some("save")), None);
        assert_eq!(controller.on_shot_edit_text(10, Some("other"), Some("copy")), None);
        assert_eq!(controller.on_shot_edit_text(10, Some("c1"), None), None);
    }

    #[core::prelude::v1::test]
    fn shot_failed_ready_and_cancel_drive_the_session() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.windows = vec![1];
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session.clone());
        controller.on_shot_ready(10, Some("c1"));
        assert!(controller.active.as_ref().unwrap().readyContents.contains(&10));
        controller.on_shot_failed(10, Some("c1"), Some("frame-decode"));
        assert_eq!(controller.last_result, Some(ScreenshotCaptureResult::Error { reason: "frame-decode".into(), captureId: None }));
        assert!(controller.active.is_none());

        let mut session = controller.create_session("c2".into());
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session);
        controller.on_shot_cancel(10, Some("c2"));
        assert_eq!(controller.last_result, Some(ScreenshotCaptureResult::Cancelled));
        assert!(controller.active.is_none());
    }

    #[core::prelude::v1::test]
    fn band_and_pointer_events_broadcast_to_the_other_overlays() {
        let host = FakeHost::new("win32");
        let state = host.state();
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.windows = vec![1, 2];
        session.contexts.insert(10, OverlayContext { displayId: "d1".into(), ..Default::default() });
        session.contexts.insert(20, OverlayContext { displayId: "d2".into(), ..Default::default() });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session);
        controller.on_shot_band_start(10, Some("c1"));
        {
            let fake = state.borrow();
            let cleared: Vec<Value> = fake.sent.iter().filter(|(_, channel, _)| channel == SHOTCLEARSELECTION).map(|(_, _, args)| args[0].clone()).collect();
            assert_eq!(cleared, vec![json!("c1")]);
        }
        controller.on_shot_band_end(20, Some("c1"));
        assert!(state.borrow().sent.iter().all(|(_, channel, _)| channel != SHOTPREVIEWENABLED));
        controller.on_shot_band_end(10, Some("c1"));
        {
            let fake = state.borrow();
            assert_eq!(fake.sent.iter().filter(|(_, channel, _)| channel == SHOTPREVIEWENABLED).count(), 2);
        }
        controller.on_shot_pointer_enter(20, Some("c1"));
        {
            let fake = state.borrow();
            assert_eq!(fake.sent.iter().filter(|(_, channel, _)| channel == SHOTPOINTERLEAVE).count(), 1);
            assert_eq!(fake.focused, vec![2]);
        }
    }

    #[core::prelude::v1::test]
    fn guide_actions_gate_on_main_window_token_and_phase() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        session.guidance = Some(ScreenshotGuidance {
            capture_id: "c1".into(),
            locale: ScreenshotGuidanceLocale::En,
            platform: "win32".into(),
            app_name: "Kimi".into(),
            kind: ScreenshotGuidanceKind::Capture,
            phase: ScreenshotGuidancePhase::Ready,
            can_request: false,
            can_reveal_app: false,
            settings_opened: false,
            notice: ScreenshotGuidanceNotice::None,
            reason: String::new(),
        });
        controller.current_seq = Some(session.seq);
        controller.active = Some(session.clone());
        assert_eq!(controller.on_guide_get(98), Value::Null);
        assert_eq!(controller.on_guide_get(99), guidance_to_value(session.guidance.as_ref()));
        controller.on_guide_action(98, "c1", "cancel");
        assert!(controller.active.is_some());
        controller.on_guide_action(99, "other", "cancel");
        assert!(controller.active.is_some());
        controller.on_guide_action(99, "c1", "continue");
        assert!(controller.active.as_ref().unwrap().guidance.is_none());
        // Without a guidance the handler returns early, so cancel is ignored.
        controller.on_guide_action(99, "c1", "cancel");
        assert!(controller.active.is_some());
    }

    #[core::prelude::v1::test]
    fn guidance_checks_update_phase_and_notice() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let mut session = controller.create_session("c1".into());
        let guide = ScreenshotGuidance {
            capture_id: "c1".into(),
            locale: ScreenshotGuidanceLocale::En,
            platform: "win32".into(),
            app_name: "Kimi".into(),
            kind: ScreenshotGuidanceKind::Capture,
            phase: ScreenshotGuidancePhase::Idle,
            can_request: true,
            can_reveal_app: false,
            settings_opened: false,
            notice: ScreenshotGuidanceNotice::None,
            reason: String::new(),
        };
        session.guidance = Some(guide.clone());
        controller.current_seq = Some(session.seq);
        controller.active = Some(session.clone());
        controller.check_guidance(&mut session, Ok(true));
        assert_eq!(session.guidance.as_ref().unwrap().phase, ScreenshotGuidancePhase::Ready);
        assert_eq!(session.guidance.as_ref().unwrap().can_request, false);
        session.guidance.as_mut().unwrap().phase = ScreenshotGuidancePhase::Idle;
        controller.check_guidance(&mut session, Ok(false));
        assert_eq!(session.guidance.as_ref().unwrap().notice, ScreenshotGuidanceNotice::NotReady);
        assert_eq!(session.guidance.as_ref().unwrap().reason, "no-screen-frames");
        session.guidance.as_mut().unwrap().phase = ScreenshotGuidancePhase::Idle;
        controller.check_guidance(&mut session, Err(CaptureError::with_code(SCREEN_CAPTURE_PERMISSION_DENIED, "Error", "denied")));
        assert_eq!(session.guidance.as_ref().unwrap().kind, ScreenshotGuidanceKind::Permission);
        assert_eq!(session.guidance.as_ref().unwrap().reason, "screen-capture-permission-denied:denied");
        session.guidance.as_mut().unwrap().kind = ScreenshotGuidanceKind::Restricted;
        session.guidance.as_mut().unwrap().phase = ScreenshotGuidancePhase::Idle;
        controller.check_guidance(&mut session, Ok(true));
        assert_eq!(session.guidance.as_ref().unwrap().phase, ScreenshotGuidancePhase::Idle);
    }

    #[core::prelude::v1::test]
    fn capture_entry_reuses_blocks_and_starts() {
        let mut host = FakeHost::new("linux");
        host.displays = vec![display(1.0)];
        let mut controller = ScreenshotController::new(Box::new(host));
        assert_eq!(controller.capture_screenshot(false, Some("wayland"), Some(":0")), CaptureEntry::Blocked { reason: "wayland-unsupported" });
        let token = match controller.capture_screenshot(false, Some("x11"), Some(":0")) {
            CaptureEntry::Started { token } => token,
            other => panic!("expected a start: {other:?}"),
        };
        assert!(controller.active.is_some());
        assert_eq!(controller.capture_screenshot(false, Some("x11"), Some(":0")), CaptureEntry::Reused { token });
    }

    #[core::prelude::v1::test]
    fn cancel_and_shutdown_settle_and_clean_up() {
        let host = FakeHost::new("win32");
        let mut controller = ScreenshotController::new(Box::new(host));
        let session = controller.create_session("c1".into());
        controller.current_seq = Some(session.seq);
        controller.active = Some(session);
        controller.shutdown_screenshot();
        assert!(controller.shutting_down);
        assert!(controller.active.is_none());
        assert_eq!(controller.last_result, Some(ScreenshotCaptureResult::Cancelled));
        controller.cancel_screenshot_capture();
        assert_eq!(controller.settled_count, 1);
    }
}
