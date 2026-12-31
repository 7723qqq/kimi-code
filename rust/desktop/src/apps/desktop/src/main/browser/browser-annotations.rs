//! Port of `apps/desktop/src/main/browser/browser-annotations.ts` (256 lines).
//!
//! Keeps the browser-annotation asset store, the capture/pick state machine and
//! the capture lifecycle. Every Electron touch is injectable:
//!
//! - `WebContents` (`executeJavaScriptInIsolatedWorld`, `focus`,
//!   `getZoomFactor`, `capturePage`, `isDestroyed`), `app.getPath('userData')`
//!   and `nativeImage` live on [`BrowserAnnotationHost`];
//! - the mouse/touch suspension reuses
//!   `browser_debugger::suspend_browser_mouse_touch` through
//!   [`BrowserAnnotationHost::debugger_host`];
//! - `getBrowserPage` is [`BrowserAnnotationHost::get_browser_page`];
//! - the `did-start-navigation` / `destroyed` listeners of a pick are the
//!   state transitions [`browser_annotation_pick_navigated`] and
//!   [`browser_annotation_pick_contents_destroyed`], dispatched by the host;
//! - the `did-start-navigation` / `render-process-gone` / `closed` listeners of
//!   a window are [`browser_annotation_window_navigated`] and
//!   [`browser_annotation_window_reset`].
//!
//! The module-level mutable state (`usedAssets`, `bindings`,
//! `pendingAssets`, `picks`, `captureOwner`, ...) is [`BrowserAnnotationState`];
//! the exported TS functions are thin wrappers over the `*_in` functions so the
//! state machine stays testable without the process-wide singleton.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Mutex, MutexGuard};

use crate::apps::desktop::src::main::browser::browser_annotation_script::{
    browser_annotation_command_script, browser_annotation_picker_script,
    browser_annotation_screenshot_script, clip_browser_annotation_bounds,
};
use crate::apps::desktop::src::main::browser::browser_crop::base64_encode;
use crate::apps::desktop::src::main::browser::browser_debugger::{
    suspend_browser_mouse_touch, BrowserDebuggerHost, MouseTouchRestoration,
};
use crate::apps::desktop::src::main::browser::browser_page_dialogs::BROWSER_ANNOTATION_WORLD;
use crate::apps::desktop::src::main::diagnostics::log;
use crate::packages::app_core::src::browserReference::{
    parseBrowserCapture, BrowserCapture, BrowserCaptureRect as CaptureRect,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-annotations.ts";
pub const TS_LINES: usize = 256;

pub const TS_FUNCTIONS: &[&str] = &["resetBrowserAnnotationCaptures", "attachBrowserAnnotationWindow", "isBrowserAnnotationPicking", "cancelBrowserAnnotationPick", "pickBrowserAnnotation", "completeBrowserAnnotationCapture", "readBrowserAnnotationAsset", "showBrowserAnnotation", "hideBrowserAnnotation", "browserAnnotationViewBounds", "collectBrowserAnnotationAssets"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("resetBrowserAnnotationCaptures", "function"),
    ("attachBrowserAnnotationWindow", "function"),
    ("isBrowserAnnotationPicking", "function"),
    ("cancelBrowserAnnotationPick", "function"),
    ("pickBrowserAnnotation", "function"),
    ("completeBrowserAnnotationCapture", "function"),
    ("readBrowserAnnotationAsset", "function"),
    ("showBrowserAnnotation", "function"),
    ("hideBrowserAnnotation", "function"),
    ("browserAnnotationViewBounds", "function"),
    ("collectBrowserAnnotationAssets", "function"),
];

/// `const MAX_ASSET_BYTES = 10 * 1024 * 1024`.
pub const MAX_ASSET_BYTES: usize = 10 * 1024 * 1024;

/// `assetCollectionCutoff = Date.now() - 24 * 60 * 60 * 1000`.
pub const ASSET_COLLECTION_MAX_AGE_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// `join(app.getPath('userData'), 'browser-annotation-assets')`.
pub const BROWSER_ANNOTATION_ASSETS_DIR: &str = "browser-annotation-assets";

/// `if (browserId)` styles used by the marker commands.
pub const ANNOTATION_DEFAULT_FONT: &str = "system-ui, sans-serif";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A port of the two error shapes the TS code surfaces: plain
/// `Error(message)` throws and Node `ErrnoException`s (`error.code`) from
/// `node:fs/promises`.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserAnnotationError {
    Message(String),
    Io { code: String, message: String },
}

impl BrowserAnnotationError {
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }

    /// The text of a plain `Error(message)` or the `message` of an errno error.
    pub fn text(&self) -> &str {
        match self {
            Self::Message(message) => message,
            Self::Io { message, .. } => message,
        }
    }

    /// `(error as NodeJS.ErrnoException).code`.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Message(_) => None,
            Self::Io { code, .. } => Some(code),
        }
    }
}

impl std::fmt::Display for BrowserAnnotationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(message) => formatter.write_str(message),
            Self::Io { code, message } => write!(formatter, "{code}: {message}"),
        }
    }
}

impl From<std::io::Error> for BrowserAnnotationError {
    fn from(error: std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::NotFound => "ENOENT",
            std::io::ErrorKind::AlreadyExists => "EEXIST",
            std::io::ErrorKind::PermissionDenied => "EACCES",
            std::io::ErrorKind::InvalidInput => "EINVAL",
            std::io::ErrorKind::InvalidData => "EISDIR",
            _ => "EIO",
        };
        Self::Io { code: code.to_string(), message: error.to_string() }
    }
}

// ---------------------------------------------------------------------------
// Shapes shared with the renderer/backend
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserAnnotationRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserAnnotationCrop {
    pub crop: BrowserAnnotationRect,
    pub pixels: BrowserAnnotationRect,
}

/// `BrowserAnnotationPickResult` from `shared/browser-annotation.ts`, with the
/// real `BrowserCapture` of `@moonshot-ai/app-core/browser-reference`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAnnotationPickResult {
    pub capture: BrowserCapture,
    pub anchor: Option<BrowserAnnotationRect>,
    pub asset_id: Option<String>,
    pub thumbnail: Option<String>,
    pub size: Option<i64>,
}

/// The `{ x, y, width, height }` page bounds Electron reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAnnotationPage {
    pub contents_id: u64,
    pub generation: u64,
    pub visible: bool,
    pub bounds: BrowserAnnotationRect,
}

/// A decoded screenshot (`nativeImage`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAnnotationImage {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

// ---------------------------------------------------------------------------
// Host
// ---------------------------------------------------------------------------

/// The Electron surface of the capture pipeline.
pub trait BrowserAnnotationHost {
    /// `app.getPath('userData')`.
    fn user_data_path(&self) -> PathBuf;
    /// `getBrowserPage(browserId)`; `None` is TS `null`.
    fn get_browser_page(&mut self, browser_id: &str) -> Option<BrowserAnnotationPage>;
    /// `contents.executeJavaScriptInIsolatedWorld(world, [{ code }], true)`.
    fn execute_in_isolated_world(&mut self, contents_id: u64, world: i64, code: &str) -> Result<Value, String>;
    /// `contents.focus()`.
    fn focus_contents(&mut self, contents_id: u64);
    /// `contents.getZoomFactor()`.
    fn zoom_factor(&mut self, contents_id: u64) -> f64;
    /// `(await contents.capturePage()).toPNG()`.
    fn capture_page_png(&mut self, contents_id: u64) -> Result<Vec<u8>, String>;
    /// Whether a `WeakRef<WebContents>.deref()` still resolves.
    fn contents_alive(&self, contents_id: u64) -> bool;
    /// `contents.isDestroyed()`.
    fn contents_is_destroyed(&self, contents_id: u64) -> bool;
    /// The `WebContents.debugger` half used by `suspendBrowserMouseTouch`.
    fn debugger_host(&mut self, contents_id: u64) -> &mut dyn BrowserDebuggerHost;
    /// `nativeImage.createFromBuffer(png)`.
    fn create_image_from_buffer(&mut self, png: &[u8]) -> BrowserAnnotationImage;
    /// `image.resize({ width, height })`.
    fn image_resize(&mut self, image: &BrowserAnnotationImage, width: u32, height: u32) -> BrowserAnnotationImage;
    /// `image.toDataURL()`.
    fn image_data_url(&self, image: &BrowserAnnotationImage) -> String;
}

#[derive(Default)]
pub struct DesktopBrowserAnnotationHost {
    pub user_data: PathBuf,
    pub debugger: crate::apps::desktop::src::main::browser::browser_debugger::DesktopBrowserDebuggerHost,
}

impl BrowserAnnotationHost for DesktopBrowserAnnotationHost {
    fn user_data_path(&self) -> PathBuf {
        if self.user_data.as_os_str().is_empty() {
            std::env::temp_dir().join("kimi-desktop")
        } else {
            self.user_data.clone()
        }
    }
    fn get_browser_page(&mut self, _browser_id: &str) -> Option<BrowserAnnotationPage> { None }
    fn execute_in_isolated_world(&mut self, _contents_id: u64, _world: i64, _code: &str) -> Result<Value, String> {
        Err("browser annotation script execution requires live webContents".to_string())
    }
    fn focus_contents(&mut self, _contents_id: u64) {}
    fn zoom_factor(&mut self, _contents_id: u64) -> f64 { 1.0 }
    fn capture_page_png(&mut self, _contents_id: u64) -> Result<Vec<u8>, String> {
        Err("page capture requires live webContents".to_string())
    }
    fn contents_alive(&self, _contents_id: u64) -> bool { false }
    fn contents_is_destroyed(&self, _contents_id: u64) -> bool { true }
    fn debugger_host(&mut self, _contents_id: u64) -> &mut dyn BrowserDebuggerHost {
        &mut self.debugger
    }
    fn create_image_from_buffer(&mut self, png: &[u8]) -> BrowserAnnotationImage {
        let (width, height) = if png.len() >= 24 && &png[0..8] == b"\x89PNG\r\n\x1a\n" {
            (
                u32::from_be_bytes([png[16], png[17], png[18], png[19]]),
                u32::from_be_bytes([png[20], png[21], png[22], png[23]]),
            )
        } else {
            (0, 0)
        };
        BrowserAnnotationImage { width, height, png: png.to_vec() }
    }
    fn image_resize(&mut self, image: &BrowserAnnotationImage, width: u32, height: u32) -> BrowserAnnotationImage {
        BrowserAnnotationImage { width, height, png: image.png.clone() }
    }
    fn image_data_url(&self, image: &BrowserAnnotationImage) -> String {
        let encoded = crate::apps::desktop::src::main::browser::browser_crop::base64_encode(&image.png);
        format!("data:image/png;base64,{encoded}")
    }
}

// ---------------------------------------------------------------------------
// Module state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPick {
    pub id: String,
    /// The `cancel` closure: flips `aborted` (and resolves the cancelled race).
    pub aborted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationBinding {
    pub browser_id: String,
    /// `WeakRef<WebContents>`.
    pub contents_id: u64,
    pub generation: u64,
    pub options: BrowserAnnotationPickOptions,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPendingAsset {
    pub owner: String,
    pub store: BrowserAnnotationAssetStore,
    pub prepared: bool,
}

pub struct BrowserAnnotationState {
    pub used_assets: HashSet<String>,
    pub bindings: HashMap<String, BrowserAnnotationBinding>,
    /// Serialization slots for [`complete_browser_annotation_capture_in`].
    pub asset_operations: HashMap<String, u64>,
    pub pending_assets: HashMap<String, BrowserAnnotationPendingAsset>,
    pub capture_owner: String,
    pub initialized_root: PathBuf,
    /// Result of the staging cleanup (`stagingReady`).
    pub staging_ready: Result<(), BrowserAnnotationError>,
    pub picks: HashMap<String, BrowserAnnotationPick>,
    pub asset_collection_cutoff: f64,
    pub next_asset_operation: u64,
}

impl BrowserAnnotationState {
    pub fn new() -> Self {
        Self {
            used_assets: HashSet::new(),
            bindings: HashMap::new(),
            asset_operations: HashMap::new(),
            pending_assets: HashMap::new(),
            capture_owner: uuid_v4_string(),
            initialized_root: PathBuf::new(),
            staging_ready: Ok(()),
            picks: HashMap::new(),
            asset_collection_cutoff: browser_annotation_now_ms() - ASSET_COLLECTION_MAX_AGE_MS,
            next_asset_operation: 0,
        }
    }
}

impl Default for BrowserAnnotationState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn browser_annotation_now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

/// The process-wide state (`let captureOwner = randomUUID()` etc.).
pub fn browser_annotation_state() -> &'static Mutex<BrowserAnnotationState> {
    static STATE: OnceLock<Mutex<BrowserAnnotationState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BrowserAnnotationState::new()))
}

fn lock_state() -> MutexGuard<'static, BrowserAnnotationState> {
    browser_annotation_state().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------
// Filesystem helpers
// ---------------------------------------------------------------------------

/// `rm(path, { recursive: true, force: true })`.
fn remove_path_force(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)
    }
}

fn write_private_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

fn modified_ms(metadata: &fs::Metadata) -> Result<f64, BrowserAnnotationError> {
    let modified = metadata.modified()?;
    Ok(modified
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0))
}

// ---------------------------------------------------------------------------
// Asset store
// ---------------------------------------------------------------------------

/// `BrowserAnnotationAssetStore`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserAnnotationAssetStore {
    directory: PathBuf,
}

impl BrowserAnnotationAssetStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self { directory: directory.into() }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn path(&self, id: &str) -> Result<PathBuf, BrowserAnnotationError> {
        if !browser_ref_id_valid(id) {
            return Err(BrowserAnnotationError::message("Invalid browser annotation asset id"));
        }
        Ok(self.directory.join(format!("{id}.png")))
    }

    pub fn write(&self, id: &str, bytes: &[u8]) -> Result<(), BrowserAnnotationError> {
        if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
            return Err(BrowserAnnotationError::message("Browser annotation screenshot is too large"));
        }
        create_private_directory(&self.directory)?;
        let path = self.path(id)?;
        write_private_new_file(&path, bytes)?;
        Ok(())
    }

    pub fn promote(&self, id: &str, destination: &BrowserAnnotationAssetStore) -> Result<(), BrowserAnnotationError> {
        create_private_directory(&destination.directory)?;
        fs::rename(self.path(id)?, destination.path(id)?)?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<(), BrowserAnnotationError> {
        let path = self.path(id)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// `collect(retained, cutoff)`, reading `usedAssets` / `pendingAssets`
    /// from the process-wide state.
    pub fn collect(&self, retained: &HashSet<String>, cutoff: f64) -> Result<(), BrowserAnnotationError> {
        let (used, pending) = {
            let state = lock_state();
            (
                state.used_assets.clone(),
                state.pending_assets.keys().cloned().collect::<HashSet<String>>(),
            )
        };
        self.collect_with(retained, cutoff, &used, &pending)
    }

    pub fn collect_with(
        &self,
        retained: &HashSet<String>,
        cutoff: f64,
        used: &HashSet<String>,
        pending: &HashSet<String>,
    ) -> Result<(), BrowserAnnotationError> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_suffix(".png") else {
                continue;
            };
            if !browser_ref_id_valid(id) || retained.contains(id) {
                continue;
            }
            let metadata = fs::symlink_metadata(self.path(id)?)?;
            if modified_ms(&metadata)? >= cutoff || used.contains(id) || pending.contains(id) {
                continue;
            }
            self.remove(id)?;
        }
        Ok(())
    }

    pub fn read(&self, id: &str) -> Result<BrowserAnnotationAsset, BrowserAnnotationError> {
        let file = self.path(id)?;
        let metadata = fs::symlink_metadata(&file)?;
        if !metadata.is_file() || metadata.len() > MAX_ASSET_BYTES as u64 {
            return Err(BrowserAnnotationError::message("Invalid browser annotation asset"));
        }
        let bytes = fs::read(&file)?;
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(BrowserAnnotationError::message("Browser annotation screenshot is too large"));
        }
        Ok(BrowserAnnotationAsset {
            data: base64_encode(&bytes),
            mime_type: "image/png".to_string(),
            name: format!("browser-{id}.png"),
            size: bytes.len() as i64,
        })
    }
}

fn assets(host: &mut dyn BrowserAnnotationHost) -> BrowserAnnotationAssetStore {
    BrowserAnnotationAssetStore::new(host.user_data_path().join(BROWSER_ANNOTATION_ASSETS_DIR))
}

fn staged_assets(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    owner: &str,
) -> BrowserAnnotationAssetStore {
    let root = host.user_data_path().join(BROWSER_ANNOTATION_ASSETS_DIR);
    if state.initialized_root != root {
        state.initialized_root = root.clone();
        state.staging_ready = remove_path_force(&root.join("staging")).map_err(BrowserAnnotationError::from);
    }
    BrowserAnnotationAssetStore::new(root.join("staging").join(owner))
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// `shared/browser-annotation.ts`: `browserAnnotationCrop`. Clips CSS bounds
/// to the viewport and maps them into screenshot pixels. Reuses the
/// [`clip_browser_annotation_bounds`] helper of `browser-annotation-script.rs`
/// for the clipped CSS rectangle and adds the pixel mapping and the image
/// checks.
pub fn annotation_viewport_crop(
    bounds: BrowserAnnotationRect,
    viewport: (f64, f64),
    image: (f64, f64),
) -> Option<BrowserAnnotationCrop> {
    if !image.0.is_finite() || !image.1.is_finite() || image.0 <= 0.0 || image.1 <= 0.0 {
        return None;
    }
    let (x, y, width, height) = clip_browser_annotation_bounds(
        (bounds.x, bounds.y, bounds.width, bounds.height),
        viewport.0,
        viewport.1,
    )?;
    let right = x + width;
    let bottom = y + height;
    let pixel_x = (x * image.0 / viewport.0).floor();
    let pixel_y = (y * image.1 / viewport.1).floor();
    let pixel_right = image.0.min((right * image.0 / viewport.0).ceil());
    let pixel_bottom = image.1.min((bottom * image.1 / viewport.1).ceil());
    Some(BrowserAnnotationCrop {
        crop: BrowserAnnotationRect { x, y, width, height },
        pixels: BrowserAnnotationRect {
            x: pixel_x,
            y: pixel_y,
            width: pixel_right - pixel_x,
            height: pixel_bottom - pixel_y,
        },
    })
}

/// `JSON.stringify(options)` as the picker script embeds it: absent optional
/// fields stay absent.
pub fn annotation_pick_options_json(options: &BrowserAnnotationPickOptions) -> Value {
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
    if let Some(context_target_id) = &options.context_target_id {
        out.insert("contextTargetId".into(), json!(context_target_id));
    }
    if let Some(ordinal) = options.ordinal {
        out.insert("ordinal".into(), json!(ordinal));
    }
    Value::Object(out)
}

fn annotation_target_bounds(target: &Value) -> BrowserAnnotationRect {
    let bounds = target.get("bounds");
    let number = |key: &str| {
        bounds
            .and_then(|bounds| bounds.get(key))
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    BrowserAnnotationRect { x: number("x"), y: number("y"), width: number("width"), height: number("height") }
}

fn pick_is_current(state: &BrowserAnnotationState, browser_id: &str, id: &str) -> bool {
    state.picks.get(browser_id).map(|pick| pick.id == id).unwrap_or(false)
}

fn aborted(aborted: &std::sync::Arc<std::sync::atomic::AtomicBool>) -> bool {
    aborted.load(Ordering::SeqCst)
}

/// Whether the page a pick started on is gone (`contents.once('destroyed',
/// cancel)`): the page must still resolve to the same contents with the same
/// generation, and `contents.isDestroyed()` must be false.
fn pick_page_is_gone(
    host: &mut dyn BrowserAnnotationHost,
    browser_id: &str,
    contents_id: u64,
    generation: u64,
) -> bool {
    if host.contents_is_destroyed(contents_id) {
        return true;
    }
    match host.get_browser_page(browser_id) {
        None => true,
        Some(page) => page.contents_id != contents_id || page.generation != generation,
    }
}

// ---------------------------------------------------------------------------
// Window wiring
// ---------------------------------------------------------------------------

pub fn attach_browser_annotation_window_in(state: &mut BrowserAnnotationState, host: &mut dyn BrowserAnnotationHost) {
    let owner = state.capture_owner.clone();
    let _ = staged_assets(state, host, &owner);
    if let Err(error) = &state.staging_ready {
        log::warn(&format!("[kimi-desktop] annotation staging cleanup failed: {error}"));
    }
}

pub fn browser_annotation_window_navigated(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    is_main_frame: bool,
    is_same_document: bool,
) {
    if is_main_frame && !is_same_document {
        reset_browser_annotation_captures_logged(state, host);
    }
}

pub fn browser_annotation_window_reset(state: &mut BrowserAnnotationState, host: &mut dyn BrowserAnnotationHost) {
    reset_browser_annotation_captures_logged(state, host);
}

fn reset_browser_annotation_captures_logged(state: &mut BrowserAnnotationState, host: &mut dyn BrowserAnnotationHost) {
    if let Err(error) = reset_browser_annotation_captures_in(state, host) {
        log::warn(&format!("[kimi-desktop] annotation capture cleanup failed: {error}"));
    }
}

// ---------------------------------------------------------------------------
// Capture lifecycle
// ---------------------------------------------------------------------------

pub fn reset_browser_annotation_captures_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
) -> Result<(), BrowserAnnotationError> {
    let previous = state.capture_owner.clone();
    state.capture_owner = uuid_v4_string();
    let browser_ids: Vec<String> = state.picks.keys().cloned().collect();
    for browser_id in browser_ids {
        cancel_browser_annotation_pick_in(state, host, &browser_id);
    }
    let ids: Vec<String> = state
        .pending_assets
        .iter()
        .filter(|(_, pending)| pending.owner == previous)
        .map(|(id, _)| id.clone())
        .collect();
    let mut first_error: Option<BrowserAnnotationError> = None;
    for id in ids {
        if let Err(error) = complete_browser_annotation_capture_in(state, host, &id, BrowserAnnotationCaptureAction::Cancel) {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    // `await stagingReady`: a failed cleanup rejects here.
    state.staging_ready.clone()?;
    remove_path_force(&host.user_data_path().join(BROWSER_ANNOTATION_ASSETS_DIR).join("staging").join(previous))?;
    Ok(())
}

pub fn is_browser_annotation_picking_in(state: &BrowserAnnotationState, browser_id: &str) -> bool {
    state.picks.contains_key(browser_id)
}

pub fn cancel_browser_annotation_pick_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    browser_id: &str,
) {
    if let Some(pick) = state.picks.get(browser_id) {
        pick.aborted.store(true, Ordering::SeqCst);
    }
    if let Some(page) = host.get_browser_page(browser_id) {
        let _ = host.execute_in_isolated_world(
            page.contents_id,
            BROWSER_ANNOTATION_WORLD,
            &browser_annotation_command_script("cancel", "", 1, "", ANNOTATION_DEFAULT_FONT),
        );
    }
}

/// The `did-start-navigation` listener of an active pick.
pub fn browser_annotation_pick_navigated(
    state: &mut BrowserAnnotationState,
    browser_id: &str,
    in_place: bool,
    main_frame: bool,
) {
    if in_place || !main_frame {
        return;
    }
    browser_annotation_pick_contents_destroyed(state, browser_id);
}

/// The `destroyed` listener of an active pick.
pub fn browser_annotation_pick_contents_destroyed(state: &mut BrowserAnnotationState, browser_id: &str) {
    if let Some(pick) = state.picks.get(browser_id) {
        pick.aborted.store(true, Ordering::SeqCst);
    }
}

pub fn pick_browser_annotation_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    browser_id: &str,
    options: &BrowserAnnotationPickOptions,
) -> Result<Option<BrowserAnnotationPickResult>, BrowserAnnotationError> {
    cancel_browser_annotation_pick_in(state, host, browser_id);
    let Some(page) = host.get_browser_page(browser_id) else {
        return Err(BrowserAnnotationError::message("Browser page is not visible"));
    };
    if !page.visible {
        return Err(BrowserAnnotationError::message("Browser page is not visible"));
    }
    let contents_id = page.contents_id;
    let generation = page.generation;
    let id = format!("bc_{}", uuid_v4_string());
    let owner = state.capture_owner.clone();
    let staged = staged_assets(state, host, &owner);
    let aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.picks.insert(
        browser_id.to_string(),
        BrowserAnnotationPick { id: id.clone(), aborted: std::sync::Arc::clone(&aborted) },
    );
    let mut restoration: Option<MouseTouchRestoration> = None;
    let outcome = run_annotation_pick(
        state,
        host,
        browser_id,
        &id,
        &owner,
        &staged,
        &aborted,
        options,
        generation,
        contents_id,
        &mut restoration,
    );
    // `finally` order: restore mouse/touch, hide the screenshot frame, drop the
    // listeners, forget the pick, then roll back an undelivered capture.
    if let Some(restoration) = restoration.take() {
        restoration.restore(host.debugger_host(contents_id));
    }
    let _ = host.execute_in_isolated_world(
        contents_id,
        BROWSER_ANNOTATION_WORLD,
        &browser_annotation_screenshot_script(&id, false, None),
    );
    if state.picks.get(browser_id).map(|pick| pick.id == id).unwrap_or(false) {
        state.picks.remove(browser_id);
    }
    if !matches!(outcome, Ok(Some(_))) {
        let _ = host.execute_in_isolated_world(
            contents_id,
            BROWSER_ANNOTATION_WORLD,
            &browser_annotation_command_script("remove", &id, 1, "", ANNOTATION_DEFAULT_FONT),
        );
        // A throw inside `finally` replaces the original outcome.
        let rollback = complete_browser_annotation_capture_in(state, host, &id, BrowserAnnotationCaptureAction::Cancel)
            .and_then(|()| staged.remove(&id));
        if let Err(error) = rollback {
            return Err(error);
        }
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn run_annotation_pick(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    browser_id: &str,
    id: &str,
    owner: &str,
    staged: &BrowserAnnotationAssetStore,
    aborted_flag: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    options: &BrowserAnnotationPickOptions,
    generation: u64,
    contents_id: u64,
    restoration: &mut Option<MouseTouchRestoration>,
) -> Result<Option<BrowserAnnotationPickResult>, BrowserAnnotationError> {
    *restoration = Some(suspend_browser_mouse_touch(host.debugger_host(contents_id)));
    if aborted(aborted_flag) {
        return Ok(None);
    }
    host.focus_contents(contents_id);
    let options_json = annotation_pick_options_json(options);
    let raw = host
        .execute_in_isolated_world(
            contents_id,
            BROWSER_ANNOTATION_WORLD,
            &browser_annotation_picker_script(id, &options_json),
        )
        .unwrap_or(Value::Null);
    if raw.is_null() || aborted(aborted_flag) || !pick_is_current(state, browser_id, id) || pick_page_is_gone(host, browser_id, contents_id, generation) {
        return Ok(None);
    }
    let Some(mut capture) = parseBrowserCapture(&raw) else {
        return Err(BrowserAnnotationError::message("Invalid browser annotation selection"));
    };
    if capture.id != id {
        return Err(BrowserAnnotationError::message("Invalid browser annotation selection"));
    }
    let Some(current) = host.get_browser_page(browser_id) else {
        return Ok(None);
    };
    if current.contents_id != contents_id || current.generation != generation || !current.visible {
        return Ok(None);
    }
    capture.bindingId = id.to_string();
    let zoom = host.zoom_factor(contents_id);
    if let Some(viewport) = capture.viewport.as_object_mut() {
        viewport.insert("zoomFactor".into(), json!(zoom));
    }
    capture.zoomFactor = zoom;
    let viewport_width = capture.viewport.get("width").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let viewport_height = capture.viewport.get("height").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let bounds = annotation_target_bounds(&capture.target);
    let Some(clip) = annotation_viewport_crop(bounds, (viewport_width, viewport_height), (viewport_width, viewport_height)) else {
        return Err(BrowserAnnotationError::message("Browser annotation is outside the viewport"));
    };
    let frame = json!({
        "bounds": {
            "x": clip.crop.x,
            "y": clip.crop.y,
            "width": clip.crop.width,
            "height": clip.crop.height,
        },
        "ordinal": capture.ordinal as i64,
        "options": options_json,
    });
    host.execute_in_isolated_world(
        contents_id,
        BROWSER_ANNOTATION_WORLD,
        &browser_annotation_screenshot_script(id, true, Some(frame)),
    )
    .map_err(|error| BrowserAnnotationError::message(error))?;
    let png = host
        .capture_page_png(contents_id)
        .map_err(|error| BrowserAnnotationError::message(error))?;
    let image = host.create_image_from_buffer(&png);
    let Some(after) = host.get_browser_page(browser_id) else {
        return Ok(None);
    };
    if after.contents_id != contents_id
        || after.generation != generation
        || !after.visible
        || host.contents_is_destroyed(contents_id)
        || aborted(aborted_flag)
        || !pick_is_current(state, browser_id, id)
    {
        return Ok(None);
    }
    let bytes = image.png.clone();
    // `await stagingReady`.
    state.staging_ready.clone()?;
    if aborted(aborted_flag) || owner != state.capture_owner {
        return Ok(None);
    }
    state.pending_assets.insert(
        id.to_string(),
        BrowserAnnotationPendingAsset { owner: owner.to_string(), store: staged.clone(), prepared: false },
    );
    staged.write(id, &bytes)?;
    if aborted(aborted_flag) || !pick_is_current(state, browser_id, id) {
        return Ok(None);
    }
    let pixel_width = image.width;
    let pixel_height = image.height;
    let scale = 1.0_f64
        .min(320.0 / pixel_width as f64)
        .min(240.0 / pixel_height as f64);
    let thumbnail_width = ((pixel_width as f64 * scale).floor() as u32).max(1);
    let thumbnail_height = ((pixel_height as f64 * scale).floor() as u32).max(1);
    let resized = host.image_resize(&image, thumbnail_width, thumbnail_height);
    let thumbnail = host.image_data_url(&resized);
    capture.screenshot = json!({
        "attachmentId": id,
        "crop": { "x": 0.0, "y": 0.0, "width": viewport_width, "height": viewport_height },
        "pixelWidth": pixel_width,
        "pixelHeight": pixel_height,
    });
    capture.attachmentId = id.to_string();
    capture.crop = CaptureRect { x: 0.0, y: 0.0, width: viewport_width, height: viewport_height };
    capture.pixelWidth = pixel_width as f64;
    capture.pixelHeight = pixel_height as f64;
    state.bindings.insert(
        id.to_string(),
        BrowserAnnotationBinding { browser_id: browser_id.to_string(), contents_id, generation, options: options.clone() },
    );
    let anchor = BrowserAnnotationRect {
        x: after.bounds.x + clip.crop.x * after.bounds.width / viewport_width,
        y: after.bounds.y + clip.crop.y * after.bounds.height / viewport_height,
        width: clip.crop.width * after.bounds.width / viewport_width,
        height: clip.crop.height * after.bounds.height / viewport_height,
    };
    Ok(Some(BrowserAnnotationPickResult {
        capture,
        anchor: Some(anchor),
        asset_id: Some(id.to_string()),
        thumbnail: Some(thumbnail),
        size: Some(bytes.len() as i64),
    }))
}

/// `completeBrowserAnnotationCapture`. The TS promise chain
/// (`(assetOperations.get(id) ?? resolved).catch(() => undefined).then(...)`)
/// serializes operations per id and swallows the previous failure; with
/// synchronous host calls the operations already run in order, so the slot
/// only records which operation is current and is released when it settles.
pub fn complete_browser_annotation_capture_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
    action: BrowserAnnotationCaptureAction,
) -> Result<(), BrowserAnnotationError> {
    state.next_asset_operation += 1;
    let task = state.next_asset_operation;
    state.asset_operations.insert(id.to_string(), task);
    let result = finish_capture(state, host, id, action);
    if state.asset_operations.get(id).copied() == Some(task) {
        state.asset_operations.remove(id);
    }
    result
}

fn finish_capture(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
    action: BrowserAnnotationCaptureAction,
) -> Result<(), BrowserAnnotationError> {
    let pending = state.pending_assets.get(id).cloned();
    if action != BrowserAnnotationCaptureAction::Cancel {
        let Some(pending) = pending else {
            assets(host).read(id)?;
            return Ok(());
        };
        if action == BrowserAnnotationCaptureAction::Prepare {
            if !pending.prepared {
                let destination = assets(host);
                pending.store.promote(id, &destination)?;
                if let Some(entry) = state.pending_assets.get_mut(id) {
                    entry.store = destination;
                    entry.prepared = true;
                }
            }
        } else {
            if !pending.prepared {
                return Err(BrowserAnnotationError::message("Annotation capture is not prepared"));
            }
            state.used_assets.insert(id.to_string());
            state.pending_assets.remove(id);
        }
        return Ok(());
    }
    let Some(pending) = state.pending_assets.remove(id) else {
        return Ok(());
    };
    if let Some(binding) = state.bindings.remove(id) {
        if host.contents_alive(binding.contents_id) && !host.contents_is_destroyed(binding.contents_id) {
            let _ = host.execute_in_isolated_world(
                binding.contents_id,
                BROWSER_ANNOTATION_WORLD,
                &browser_annotation_command_script("remove", id, 1, "", ANNOTATION_DEFAULT_FONT),
            );
        }
    }
    pending.store.remove(id)
}

pub fn read_browser_annotation_asset_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
) -> Result<BrowserAnnotationAsset, BrowserAnnotationError> {
    state.used_assets.insert(id.to_string());
    match state.pending_assets.get(id).map(|pending| pending.store.clone()) {
        Some(store) => store.read(id),
        None => assets(host).read(id),
    }
}

pub fn show_browser_annotation_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
    ordinal: i64,
    locate: bool,
) -> BrowserAnnotationLocation {
    let Some(binding) = state.bindings.get(id).cloned() else {
        return BrowserAnnotationLocation { located: false, browser_id: None };
    };
    let Some(page) = host.get_browser_page(&binding.browser_id) else {
        state.bindings.remove(id);
        return BrowserAnnotationLocation { located: false, browser_id: None };
    };
    if page.contents_id != binding.contents_id || page.generation != binding.generation {
        state.bindings.remove(id);
        return BrowserAnnotationLocation { located: false, browser_id: None };
    }
    if locate && !page.visible {
        return BrowserAnnotationLocation { located: false, browser_id: Some(binding.browser_id.clone()) };
    }
    let script = browser_annotation_command_script(
        if locate { "locate" } else { "mark" },
        id,
        ordinal,
        &binding.options.border_color,
        &binding.options.label_font,
    );
    let located = host
        .execute_in_isolated_world(page.contents_id, BROWSER_ANNOTATION_WORLD, &script)
        .map(|value| value == Value::Bool(true))
        .unwrap_or(false);
    BrowserAnnotationLocation { located, browser_id: Some(binding.browser_id) }
}

pub fn hide_browser_annotation_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
) {
    let Some(binding) = state.bindings.get(id) else {
        return;
    };
    let contents_id = binding.contents_id;
    if !host.contents_alive(contents_id) || host.contents_is_destroyed(contents_id) {
        return;
    }
    let _ = host.execute_in_isolated_world(
        contents_id,
        BROWSER_ANNOTATION_WORLD,
        &browser_annotation_command_script("unmark", id, 1, "", ANNOTATION_DEFAULT_FONT),
    );
}

pub fn browser_annotation_view_bounds_in(
    state: &mut BrowserAnnotationState,
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
) -> Option<BrowserAnnotationRect> {
    let binding = state.bindings.get(id)?;
    let (browser_id, contents_id, generation) = (binding.browser_id.clone(), binding.contents_id, binding.generation);
    let page = host.get_browser_page(&browser_id)?;
    if !page.visible || page.generation != generation || page.contents_id != contents_id {
        return None;
    }
    Some(page.bounds)
}

// ---------------------------------------------------------------------------
// Process-wide wrappers (the TS exports)
// ---------------------------------------------------------------------------

pub fn reset_browser_annotation_captures(host: &mut dyn BrowserAnnotationHost) -> Result<(), BrowserAnnotationError> {
    let mut state = lock_state();
    reset_browser_annotation_captures_in(&mut state, host)
}

pub fn attach_browser_annotation_window(host: &mut dyn BrowserAnnotationHost) {
    let mut state = lock_state();
    attach_browser_annotation_window_in(&mut state, host)
}

pub fn is_browser_annotation_picking(browser_id: &str) -> bool {
    lock_state().picks.contains_key(browser_id)
}

pub fn cancel_browser_annotation_pick(host: &mut dyn BrowserAnnotationHost, browser_id: &str) {
    let mut state = lock_state();
    cancel_browser_annotation_pick_in(&mut state, host, browser_id)
}

pub fn pick_browser_annotation(
    host: &mut dyn BrowserAnnotationHost,
    browser_id: &str,
    options: &BrowserAnnotationPickOptions,
) -> Result<Option<BrowserAnnotationPickResult>, BrowserAnnotationError> {
    let mut state = lock_state();
    pick_browser_annotation_in(&mut state, host, browser_id, options)
}

pub fn complete_browser_annotation_capture(
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
    action: BrowserAnnotationCaptureAction,
) -> Result<(), BrowserAnnotationError> {
    let mut state = lock_state();
    complete_browser_annotation_capture_in(&mut state, host, id, action)
}

pub fn read_browser_annotation_asset(
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
) -> Result<BrowserAnnotationAsset, BrowserAnnotationError> {
    let mut state = lock_state();
    read_browser_annotation_asset_in(&mut state, host, id)
}

pub fn show_browser_annotation(
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
    ordinal: i64,
    locate: bool,
) -> BrowserAnnotationLocation {
    let mut state = lock_state();
    show_browser_annotation_in(&mut state, host, id, ordinal, locate)
}

pub fn hide_browser_annotation(host: &mut dyn BrowserAnnotationHost, id: &str) {
    let mut state = lock_state();
    hide_browser_annotation_in(&mut state, host, id)
}

pub fn browser_annotation_view_bounds(
    host: &mut dyn BrowserAnnotationHost,
    id: &str,
) -> Option<BrowserAnnotationRect> {
    let mut state = lock_state();
    browser_annotation_view_bounds_in(&mut state, host, id)
}

pub fn collect_browser_annotation_assets(
    host: &mut dyn BrowserAnnotationHost,
    retained: &[String],
) -> Result<(), BrowserAnnotationError> {
    let cutoff = lock_state().asset_collection_cutoff;
    let retained: HashSet<String> = retained.iter().cloned().collect();
    assets(host).collect(&retained, cutoff)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::apps::desktop::src::main::browser::browser_debugger::BrowserDebuggerState;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum PickerBehavior {
        Capture,
        Null,
        Invalid,
        Mismatch,
        Throw,
    }

    struct MockHost {
        user_data: PathBuf,
        page: Option<BrowserAnnotationPage>,
        zoom: f64,
        focus_calls: Vec<u64>,
        scripts: Vec<(u64, i64, String)>,
        picker: PickerBehavior,
        command_result: Result<Value, String>,
        capture_result: Result<Vec<u8>, String>,
        capture_calls: u32,
        cancelled_during_capture: bool,
        image: BrowserAnnotationImage,
        resized: Vec<(u32, u32)>,
        suspensions_seen: u32,
        debugger_state: BrowserDebuggerState,
        alive: HashSet<u64>,
        destroyed: HashSet<u64>,
    }

    impl MockHost {
        fn new(user_data: PathBuf) -> Self {
            Self {
                user_data,
                page: None,
                zoom: 1.25,
                focus_calls: Vec::new(),
                scripts: Vec::new(),
                picker: PickerBehavior::Capture,
                command_result: Ok(json!(true)),
                capture_result: Ok(b"capture png".to_vec()),
                capture_calls: 0,
                cancelled_during_capture: false,
                image: BrowserAnnotationImage {
                    width: 1600,
                    height: 1200,
                    png: b"owned screenshot bytes".to_vec(),
                },
                resized: Vec::new(),
                suspensions_seen: 0,
                debugger_state: BrowserDebuggerState::default(),
                alive: HashSet::from([7]),
                destroyed: HashSet::new(),
            }
        }

        fn visible_page(&mut self) {
            self.page = Some(BrowserAnnotationPage {
                contents_id: 7,
                generation: 1,
                visible: true,
                bounds: BrowserAnnotationRect { x: 100.0, y: 100.0, width: 800.0, height: 600.0 },
            });
        }
    }

    impl BrowserDebuggerHost for MockHost {
        fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
            &mut self.debugger_state
        }
        fn debugger_is_attached(&self) -> bool {
            false
        }
        fn debugger_attach(&mut self, _protocol_version: &str) {}
        fn debugger_detach(&mut self) {}
        fn debugger_send_command(&mut self, _method: &str, _params: Value) -> Result<Value, String> {
            Ok(json!(true))
        }
        fn is_destroyed(&self) -> bool {
            false
        }
    }

    impl BrowserAnnotationHost for MockHost {
        fn user_data_path(&self) -> PathBuf {
            self.user_data.clone()
        }
        fn get_browser_page(&mut self, _browser_id: &str) -> Option<BrowserAnnotationPage> {
            self.page.clone()
        }
        fn execute_in_isolated_world(&mut self, contents_id: u64, world: i64, code: &str) -> Result<Value, String> {
            self.suspensions_seen = self.suspensions_seen.max(self.debugger_state.mouse_touch_suspensions);
            self.scripts.push((contents_id, world, code.to_string()));
            if code.contains("const id = ") {
                return match self.picker {
                    PickerBehavior::Capture => Ok(capture_json(&picker_id(code).unwrap_or_default(), 1.0)),
                    PickerBehavior::Null => Ok(Value::Null),
                    PickerBehavior::Invalid => Ok(json!({ "id": "invalid" })),
                    PickerBehavior::Mismatch => Ok(capture_json("bc_other", 1.0)),
                    PickerBehavior::Throw => Err("script failed".into()),
                };
            }
            self.command_result.clone()
        }
        fn focus_contents(&mut self, contents_id: u64) {
            self.focus_calls.push(contents_id);
        }
        fn zoom_factor(&mut self, _contents_id: u64) -> f64 {
            self.zoom
        }
        fn capture_page_png(&mut self, _contents_id: u64) -> Result<Vec<u8>, String> {
            self.capture_calls += 1;
            if self.cancelled_during_capture {
                // The `destroyed` listener dispatches while `capturePage()` is awaited.
                self.destroyed.insert(7);
            }
            self.capture_result.clone()
        }
        fn contents_alive(&self, contents_id: u64) -> bool {
            self.alive.contains(&contents_id)
        }
        fn contents_is_destroyed(&self, contents_id: u64) -> bool {
            self.destroyed.contains(&contents_id)
        }
        fn debugger_host(&mut self, _contents_id: u64) -> &mut dyn BrowserDebuggerHost {
            self
        }
        fn create_image_from_buffer(&mut self, _png: &[u8]) -> BrowserAnnotationImage {
            self.image.clone()
        }
        fn image_resize(&mut self, _image: &BrowserAnnotationImage, width: u32, height: u32) -> BrowserAnnotationImage {
            self.resized.push((width, height));
            BrowserAnnotationImage { width, height, png: self.image.png.clone() }
        }
        fn image_data_url(&self, _image: &BrowserAnnotationImage) -> String {
            "data:image/png;base64,AA==".to_string()
        }
    }

    fn picker_id(code: &str) -> Option<String> {
        let marker = "const id = \"";
        let start = code.find(marker)? + marker.len();
        let end = code[start..].find('"')? + start;
        Some(code[start..end].to_string())
    }

    fn capture_json(id: &str, ordinal: f64) -> Value {
        json!({
            "version": 1,
            "id": id,
            "ordinal": ordinal,
            "label": "Element",
            "capturedAt": "2026-09-07T00:00:00.000Z",
            "page": { "url": "https://example.test", "title": "Example" },
            "target": {
                "kind": "element",
                "tagName": "button",
                "text": "Save",
                "bounds": { "x": 10, "y": 10, "width": 100, "height": 30 },
            },
            "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 2 },
        })
    }

    fn test_options() -> BrowserAnnotationPickOptions {
        BrowserAnnotationPickOptions {
            border_color: "#1783ff".into(),
            ancestor_color: "#bc4c00".into(),
            fill_color: "rgba(23, 131, 255, 0.25)".into(),
            border_radius: "4px".into(),
            transition_duration: "120ms".into(),
            transition_timing: "ease-out".into(),
            label_color: "white".into(),
            label_font: "monospace".into(),
            label_font_size: "12px".into(),
            label_padding: "2px 4px".into(),
            label_gap: "4px".into(),
            label_max_width: "360px".into(),
            region_label: "Region".into(),
            hint_label: None,
            modifier_key: None,
            context_target_id: None,
            ordinal: None,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kimi-browser-annotations-{name}-{}", uuid_v4_string()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, seconds: u64) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
    }

    #[core::prelude::v1::test]
    fn clips_bounds_to_viewport_and_maps_pixels() {
        let clipped = annotation_viewport_crop(
            BrowserAnnotationRect { x: -10.0, y: 590.0, width: 50.0, height: 30.0 },
            (800.0, 600.0),
            (1600.0, 1200.0),
        )
        .unwrap();
        assert_eq!(clipped.crop, BrowserAnnotationRect { x: 0.0, y: 590.0, width: 40.0, height: 10.0 });
        assert_eq!(clipped.pixels, BrowserAnnotationRect { x: 0.0, y: 1180.0, width: 80.0, height: 20.0 });
        assert!(annotation_viewport_crop(
            BrowserAnnotationRect { x: 900.0, y: 0.0, width: 50.0, height: 30.0 },
            (800.0, 600.0),
            (1600.0, 1200.0),
        )
        .is_none());
        assert!(annotation_viewport_crop(
            BrowserAnnotationRect { x: f64::NAN, y: 0.0, width: 50.0, height: 30.0 },
            (800.0, 600.0),
            (1600.0, 1200.0),
        )
        .is_none());
    }

    #[core::prelude::v1::test]
    fn serializes_pick_options_with_optional_fields() {
        let options = test_options();
        let value = annotation_pick_options_json(&options);
        assert_eq!(value["borderColor"], json!("#1783ff"));
        assert!(value.get("contextTargetId").is_none());
        assert!(value.get("ordinal").is_none());
        let options = BrowserAnnotationPickOptions {
            context_target_id: Some("context-token".into()),
            ordinal: Some(3),
            ..test_options()
        };
        let value = annotation_pick_options_json(&options);
        assert_eq!(value["contextTargetId"], json!("context-token"));
        assert_eq!(value["ordinal"], json!(3));
    }

    #[core::prelude::v1::test]
    fn asset_store_round_trips_and_rejects_invalid_paths() {
        let dir = temp_dir("store");
        let store = BrowserAnnotationAssetStore::new(&dir);
        store.write("asset-a", b"image bytes").unwrap();
        let asset = BrowserAnnotationAssetStore::new(&dir).read("asset-a").unwrap();
        assert_eq!(asset.data, base64_encode(b"image bytes"));
        assert_eq!(asset.name, "browser-asset-a.png");
        assert_eq!(asset.mime_type, "image/png");
        assert_eq!(asset.size, 11);
        assert_eq!(store.read("../outside").unwrap_err().text(), "Invalid browser annotation asset id");
        assert_eq!(store.write("asset-b", b"").unwrap_err().text(), "Browser annotation screenshot is too large");
        assert_eq!(
            store.write("asset-b", &vec![0u8; MAX_ASSET_BYTES + 1]).unwrap_err().text(),
            "Browser annotation screenshot is too large"
        );
        fs::create_dir_all(dir.join("asset-dir.png")).unwrap();
        assert_eq!(store.read("asset-dir").unwrap_err().text(), "Invalid browser annotation asset");
        let outside = dir.join("outside.txt");
        fs::write(&outside, b"outside").unwrap();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside, dir.join("asset-link.png")).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&outside, dir.join("asset-link.png")).is_ok();
        if linked {
            assert_eq!(store.read("asset-link").unwrap_err().text(), "Invalid browser annotation asset");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn collects_old_unreferenced_assets() {
        let dir = temp_dir("collect");
        let store = BrowserAnnotationAssetStore::new(&dir);
        for id in ["draft", "orphan", "recent", "in-use", "waiting"] {
            store.write(id, b"png").unwrap();
        }
        for id in ["draft", "orphan", "in-use", "waiting"] {
            set_mtime(&dir.join(format!("{id}.png")), 1);
        }
        let cutoff = browser_annotation_now_ms() - 1_000.0;
        let retained: HashSet<String> = ["draft".to_string()].into_iter().collect();
        let used: HashSet<String> = ["in-use".to_string()].into_iter().collect();
        let pending: HashSet<String> = ["waiting".to_string()].into_iter().collect();
        store.collect_with(&retained, cutoff, &used, &pending).unwrap();
        assert_eq!(store.read("orphan").unwrap_err().code(), Some("ENOENT"));
        assert_eq!(store.read("draft").unwrap().size, 3);
        assert_eq!(store.read("recent").unwrap().size, 3);
        assert_eq!(store.read("in-use").unwrap().size, 3);
        assert_eq!(store.read("waiting").unwrap().size, 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn picks_a_visible_page_and_binds_the_capture() {
        let dir = temp_dir("pick");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        let mut state = BrowserAnnotationState::new();
        let result = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        assert_eq!(host.suspensions_seen, 1);
        assert_eq!(host.debugger_state.mouse_touch_suspensions, 0);
        assert_eq!(host.focus_calls, vec![7]);
        assert!(host.scripts.iter().all(|(contents_id, world, _)| *contents_id == 7 && *world == BROWSER_ANNOTATION_WORLD));
        assert_eq!(result.capture.viewport["zoomFactor"], json!(1.25));
        let screenshot = result.capture.screenshot.as_object().unwrap().clone();
        assert_eq!(screenshot["pixelWidth"], json!(1600));
        assert_eq!(screenshot["pixelHeight"], json!(1200));
        assert_eq!(screenshot["crop"], json!({ "x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0 }));
        assert_eq!(Some(result.capture.attachmentId.clone()), result.asset_id.clone());
        assert_eq!(result.thumbnail.as_deref(), Some("data:image/png;base64,AA=="));
        assert_eq!(result.size, Some(22));
        assert_eq!(host.resized, vec![(320, 240)]);
        assert_eq!(result.anchor.unwrap(), BrowserAnnotationRect { x: 110.0, y: 110.0, width: 100.0, height: 30.0 });
        let asset_id = result.asset_id.clone().unwrap();
        let asset = read_browser_annotation_asset_in(&mut state, &mut host, &asset_id).unwrap();
        assert_eq!(asset.size, 22);
        assert!(state.used_assets.contains(&asset_id));
        assert!(state.pending_assets.contains_key(&asset_id));
        assert_eq!(state.bindings[&asset_id].contents_id, 7);
        let location = show_browser_annotation_in(&mut state, &mut host, &result.capture.id, 1, true);
        assert!(location.located);
        assert_eq!(location.browser_id.as_deref(), Some("page"));
        assert!(host.scripts.last().unwrap().2.contains("locate"));
        host.page.as_mut().unwrap().generation = 2;
        let location = show_browser_annotation_in(&mut state, &mut host, &result.capture.id, 1, true);
        assert!(!location.located);
        assert!(!state.bindings.contains_key(&asset_id));
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn pick_returns_none_or_errors_for_cancelled_selections() {
        let dir = temp_dir("pick-cancel");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        let mut state = BrowserAnnotationState::new();

        host.picker = PickerBehavior::Null;
        assert_eq!(pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap(), None);
        assert!(state.picks.is_empty());

        host.picker = PickerBehavior::Throw;
        assert_eq!(pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap(), None);

        host.picker = PickerBehavior::Invalid;
        assert_eq!(
            pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap_err().text(),
            "Invalid browser annotation selection"
        );
        assert!(state.pending_assets.is_empty());

        host.picker = PickerBehavior::Mismatch;
        assert_eq!(
            pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap_err().text(),
            "Invalid browser annotation selection"
        );

        host.picker = PickerBehavior::Capture;
        host.page.as_mut().unwrap().visible = false;
        host.focus_calls.clear();
        assert_eq!(
            pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap_err().text(),
            "Browser page is not visible"
        );
        assert!(host.focus_calls.is_empty());
        host.page = None;
        assert_eq!(
            pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap_err().text(),
            "Browser page is not visible"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn failed_screenshot_cleans_the_staged_asset() {
        let dir = temp_dir("pick-failure");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        host.capture_result = Err("Screenshot failed".into());
        let mut state = BrowserAnnotationState::new();
        assert_eq!(
            pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap_err().text(),
            "Screenshot failed"
        );
        assert_eq!(host.capture_calls, 1);
        assert!(state.pending_assets.is_empty());
        assert!(state.picks.is_empty());
        let owner = state.capture_owner.clone();
        let staged = staged_assets(&mut state, &mut host, &owner);
        assert!(!staged.directory().exists() || fs::read_dir(staged.directory()).unwrap().next().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn destruction_during_screenshot_discards_the_capture() {
        let dir = temp_dir("pick-destroyed");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        host.cancelled_during_capture = true;
        let mut state = BrowserAnnotationState::new();
        assert_eq!(pick_browser_annotation_in(&mut state, &mut host, "page", &test_options()).unwrap(), None);
        assert_eq!(host.capture_calls, 1);
        assert!(state.pending_assets.is_empty());
        assert!(state.bindings.is_empty());
        assert!(state.picks.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn prepares_commits_and_cancels_capture_assets() {
        let dir = temp_dir("lifecycle");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        let mut state = BrowserAnnotationState::new();
        let result = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        let asset_id = result.asset_id.clone().unwrap();

        complete_browser_annotation_capture_in(&mut state, &mut host, &asset_id, BrowserAnnotationCaptureAction::Prepare).unwrap();
        assert!(state.pending_assets[&asset_id].prepared);
        complete_browser_annotation_capture_in(&mut state, &mut host, &asset_id, BrowserAnnotationCaptureAction::Commit).unwrap();
        assert!(state.used_assets.contains(&asset_id));
        assert!(!state.pending_assets.contains_key(&asset_id));
        complete_browser_annotation_capture_in(&mut state, &mut host, &asset_id, BrowserAnnotationCaptureAction::Cancel).unwrap();
        assert!(read_browser_annotation_asset_in(&mut state, &mut host, &asset_id).is_ok());

        let second = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        let second_id = second.asset_id.clone().unwrap();
        assert_eq!(
            complete_browser_annotation_capture_in(&mut state, &mut host, &second_id, BrowserAnnotationCaptureAction::Commit).unwrap_err().text(),
            "Annotation capture is not prepared"
        );
        complete_browser_annotation_capture_in(&mut state, &mut host, &second_id, BrowserAnnotationCaptureAction::Prepare).unwrap();
        complete_browser_annotation_capture_in(&mut state, &mut host, &second_id, BrowserAnnotationCaptureAction::Cancel).unwrap();
        assert_eq!(read_browser_annotation_asset_in(&mut state, &mut host, &second_id).unwrap_err().code(), Some("ENOENT"));

        assert_eq!(
            complete_browser_annotation_capture_in(&mut state, &mut host, "missing-capture", BrowserAnnotationCaptureAction::Prepare)
                .unwrap_err()
                .code(),
            Some("ENOENT")
        );
        assert!(state.asset_operations.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn reset_releases_prepared_captures_and_staging() {
        let dir = temp_dir("reset");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        let mut state = BrowserAnnotationState::new();
        attach_browser_annotation_window_in(&mut state, &mut host);
        let owner = state.capture_owner.clone();
        let staged = staged_assets(&mut state, &mut host, &owner);
        let result = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        let asset_id = result.asset_id.clone().unwrap();
        complete_browser_annotation_capture_in(&mut state, &mut host, &asset_id, BrowserAnnotationCaptureAction::Prepare).unwrap();
        reset_browser_annotation_captures_in(&mut state, &mut host).unwrap();
        assert_ne!(state.capture_owner, owner);
        assert_eq!(read_browser_annotation_asset_in(&mut state, &mut host, &asset_id).unwrap_err().code(), Some("ENOENT"));
        assert!(!staged.directory().exists());
        assert!(!state.bindings.contains_key(&asset_id));

        let committed = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        let committed_id = committed.asset_id.clone().unwrap();
        complete_browser_annotation_capture_in(&mut state, &mut host, &committed_id, BrowserAnnotationCaptureAction::Prepare).unwrap();
        complete_browser_annotation_capture_in(&mut state, &mut host, &committed_id, BrowserAnnotationCaptureAction::Commit).unwrap();
        reset_browser_annotation_captures_in(&mut state, &mut host).unwrap();
        assert!(read_browser_annotation_asset_in(&mut state, &mut host, &committed_id).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn attach_cleans_abandoned_staging() {
        let dir = temp_dir("attach");
        let mut host = MockHost::new(dir.clone());
        let root = dir.join(BROWSER_ANNOTATION_ASSETS_DIR);
        let durable = BrowserAnnotationAssetStore::new(&root);
        durable.write("kept", b"durable").unwrap();
        let abandoned = BrowserAnnotationAssetStore::new(root.join("staging").join("old-renderer"));
        abandoned.write("abandoned", b"temporary").unwrap();
        let mut state = BrowserAnnotationState::new();
        attach_browser_annotation_window_in(&mut state, &mut host);
        assert_eq!(abandoned.read("abandoned").unwrap_err().code(), Some("ENOENT"));
        assert_eq!(durable.read("kept").unwrap().data, base64_encode(b"durable"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn show_marks_background_pages_without_locating() {
        let dir = temp_dir("show");
        let mut host = MockHost::new(dir.clone());
        host.visible_page();
        let mut state = BrowserAnnotationState::new();
        let result = pick_browser_annotation_in(&mut state, &mut host, "page", &test_options())
            .unwrap()
            .unwrap();
        host.focus_calls.clear();
        host.page.as_mut().unwrap().visible = false;
        let marked = show_browser_annotation_in(&mut state, &mut host, &result.capture.id, 1, false);
        assert!(marked.located);
        assert!(host.scripts.last().unwrap().2.contains("mark"));
        let located = show_browser_annotation_in(&mut state, &mut host, &result.capture.id, 1, true);
        assert!(!located.located);
        assert_eq!(located.browser_id.as_deref(), Some("page"));
        assert!(host.focus_calls.is_empty());

        hide_browser_annotation_in(&mut state, &mut host, &result.capture.id);
        assert!(host.scripts.last().unwrap().2.contains("unmark"));
        let count = host.scripts.len();
        host.destroyed.insert(7);
        hide_browser_annotation_in(&mut state, &mut host, &result.capture.id);
        assert_eq!(host.scripts.len(), count);

        host.page.as_mut().unwrap().visible = true;
        let bounds = browser_annotation_view_bounds_in(&mut state, &mut host, &result.capture.id).unwrap();
        assert_eq!(bounds.width, 800.0);
        host.page.as_mut().unwrap().generation = 9;
        assert!(browser_annotation_view_bounds_in(&mut state, &mut host, &result.capture.id).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn navigation_listeners_cancel_the_active_pick() {
        let mut state = BrowserAnnotationState::new();
        let aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        state.picks.insert(
            "page".to_string(),
            BrowserAnnotationPick { id: "bc_1".to_string(), aborted: std::sync::Arc::clone(&aborted) },
        );
        browser_annotation_pick_navigated(&mut state, "page", true, true);
        assert!(!aborted.load(Ordering::SeqCst));
        browser_annotation_pick_navigated(&mut state, "page", false, false);
        assert!(!aborted.load(Ordering::SeqCst));
        browser_annotation_pick_navigated(&mut state, "page", false, true);
        assert!(aborted.load(Ordering::SeqCst));

        let aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        state.picks.insert(
            "page".to_string(),
            BrowserAnnotationPick { id: "bc_2".to_string(), aborted: std::sync::Arc::clone(&aborted) },
        );
        browser_annotation_pick_contents_destroyed(&mut state, "page");
        assert!(aborted.load(Ordering::SeqCst));
    }
}
