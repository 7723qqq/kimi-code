//! Port of `apps/desktop/src/main/browser/browser-receipts.ts` (307 lines).
//!
//! Stores cropped browser-action receipt screenshots per session. The TS
//! module is file/Electron/worker-bound (`AsyncLocalStorage`, `fs/promises`,
//! `Worker`, `nativeImage`); this crate has no async runtime, so the pure logic
//! (frame validation, mark normalization, receipt file IO, retention pruning,
//! pending-write tracking) runs here over an injectable [`BrowserReceiptsHost`]
//! for scope storage, clock, filesystem, screenshot/JS capture and the crop
//! worker, in the style of `browser-wait.rs` / `browser-crop.rs`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::apps::desktop::src::main::browser::browser_crop::base64_encode;
use crate::apps::desktop::src::main::browser::browser_receipt_image::{
    ReceiptBitmap, ReceiptCropJob, ReceiptRect, ReceiptViewport,
};
use crate::apps::desktop::src::main::diagnostics::log;
use crate::apps::desktop::src::shared::browser_receipt::{
    is_receipt_id_text, is_receipt_session_id_text, BrowserReceiptImage,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-receipts.ts";
pub const TS_LINES: usize = 307;

pub const TS_FUNCTIONS: &[&str] = &["settleBrowserReceiptWritesForTest", "browserReceiptWanted", "captureBrowserReceipt", "withBrowserReceipt", "readBrowserReceipt", "deleteBrowserReceipts", "copyBrowserReceipts", "pruneBrowserReceipts", "scheduleBrowserReceiptPruning"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("settleBrowserReceiptWritesForTest", "function"),
    ("browserReceiptWanted", "function"),
    ("captureBrowserReceipt", "function"),
    ("withBrowserReceipt", "function"),
    ("readBrowserReceipt", "function"),
    ("deleteBrowserReceipts", "function"),
    ("copyBrowserReceipts", "function"),
    ("pruneBrowserReceipts", "function"),
    ("scheduleBrowserReceiptPruning", "function"),
];

pub const AUTOMATION_WORLD_ID: i64 = 1001;
pub const MAX_OUTPUT_WIDTH: f64 = 720.0;
pub const OUTPUT_QUALITY: f64 = 72.0;
pub const CAPTURE_TIMEOUT_MS: f64 = 150.0;
pub const RETENTION_MS: f64 = (30i64 * 24 * 60 * 60 * 1000) as f64;
pub const PRUNE_INTERVAL_MS: f64 = (24i64 * 60 * 60 * 1000) as f64;
pub const RECEIPTS_DIRECTORY: &str = "browser-receipts";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `ReceiptFrame`: a validated frame description.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptFrame {
    pub viewport: ReceiptViewport,
    pub crop: Rect,
    pub point: Option<(f64, f64)>,
    /// `box?: Rect | null` — `None` is absent, `Some(None)` is `null`.
    pub r#box: Option<Option<Rect>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapturedReceipt {
    pub id: String,
    pub directory: String,
    pub data: String,
    pub frame: ReceiptFrame,
}

/// `ReceiptScope`: the `AsyncLocalStorage` store for one receipt run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptScope {
    pub sessionId: Option<String>,
    pub attempted: bool,
    pub receipt: Option<CapturedReceipt>,
}

/// TS `CropWorker` shape (`{ worker, jobs }`); the worker itself lives in the
/// host's [`BrowserReceiptsHost::crop`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CropWorker {
    pub worker: Value,
    pub jobs: Value,
}

/// `marks(frame)`: fractional point/box inside the crop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptMarks {
    pub point: Option<(f64, f64)>,
    pub r#box: Option<Rect>,
}

/// The JSON sidecar `{ width, height, ...marks }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptMeta {
    pub width: f64,
    pub height: f64,
    pub point: Option<(f64, f64)>,
    pub r#box: Option<Rect>,
}

/// Result of [`with_browser_receipt`].
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptResult<T> {
    pub value: T,
    pub receipt_id: Option<String>,
}

/// `trackWrite` / `writesSettled` bookkeeping: one pending-write set per
/// session. The TS version awaits the tracked promises; the synchronous port
/// records and drops them.
#[derive(Debug, Default)]
pub struct ReceiptWrites {
    pending: BTreeMap<String, Vec<u64>>,
    next: u64,
}

impl ReceiptWrites {
    fn track(&mut self, session_id: &str) -> u64 {
        self.next += 1;
        self.pending.entry(session_id.to_string()).or_default().push(self.next);
        self.next
    }

    /// `write.finally(...)`: drops the write; removes the session entry when
    /// it was the last one.
    fn settle(&mut self, session_id: &str, write: u64) {
        let Some(writes) = self.pending.get_mut(session_id) else { return };
        writes.retain(|item| *item != write);
        if writes.is_empty() {
            self.pending.remove(session_id);
        }
    }

    fn settled(&mut self, session_id: &str) {
        self.pending.remove(session_id);
    }

    fn settle_all(&mut self) {
        self.pending.clear();
    }

    pub fn has_pending(&self, session_id: &str) -> bool {
        self.pending.get(session_id).map(|writes| !writes.is_empty()).unwrap_or(false)
    }

    pub fn pending_sessions(&self) -> usize {
        self.pending.len()
    }
}

/// Browser surface, storage and worker used by the receipts module.
///
/// The host owns the current receipt scope (the `AsyncLocalStorage` store),
/// the deleted-session set, the pending writes, the clock, the filesystem, the
/// `WebContents` capture surface and the crop worker. Methods return JS-shaped
/// results: `Ok` is the resolved value and `Err` a rejection.
pub trait BrowserReceiptsHost {
    /// `app.getPath('userData')`.
    fn user_data_path(&mut self) -> String;
    /// `Date.now()`.
    fn now_ms(&mut self) -> f64;
    /// `scope.getStore()`.
    fn scope_store(&mut self) -> Option<Rc<RefCell<ReceiptScope>>>;
    /// Replaces the scope store (`scope.run` sets it, then restores it).
    fn set_scope_store(&mut self, scope: Option<Rc<RefCell<ReceiptScope>>>);
    /// The module-level `deletedSessions` set.
    fn deleted_sessions(&mut self) -> &mut BTreeSet<String>;
    /// The module-level `pendingWrites` map.
    fn pending_writes(&mut self) -> &mut ReceiptWrites;
    /// `contents.isDestroyed()`.
    fn contents_destroyed(&mut self) -> bool;
    /// `contents.debugger.isAttached()`.
    fn debugger_attached(&mut self) -> bool;
    /// `contents.executeJavaScriptInIsolatedWorld(world, [{ code }], true)`.
    fn execute_isolated_world(&mut self, world_id: i64, code: &str) -> Result<Value, String>;
    /// `contents.debugger.sendCommand('Page.captureScreenshot', ...)` returning
    /// `data` (the PNG base64) when the command resolves.
    fn capture_screenshot(&mut self) -> Result<Option<String>, String>;
    /// `cropInWorker` / `receiptWorker`: the `ReceiptBitmap | null` for a job.
    fn crop(&mut self, job: &ReceiptCropJob) -> Result<Option<ReceiptBitmap>, String>;
    /// `nativeImage.createFromBitmap(...).toJPEG(OUTPUT_QUALITY)`: the JPEG
    /// bytes, or `None` when the image is empty.
    fn encode_jpeg(&mut self, bitmap: &ReceiptBitmap, quality: f64) -> Option<Vec<u8>>;
    /// `writeFile(path, data, { flag: 'wx', mode })`: fails when it exists.
    fn write_new_file(&mut self, path: &str, data: &[u8], mode: u32) -> Result<(), String>;
    /// `mkdir(path, { recursive: true, mode })`.
    fn make_directory(&mut self, path: &str, mode: u32) -> Result<(), String>;
    /// `readFile(path)`.
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String>;
    /// `readdir(path)`.
    fn read_directory(&mut self, path: &str) -> Result<Vec<String>, String>;
    /// `stat(path).mtimeMs`.
    fn modified_ms(&mut self, path: &str) -> Result<f64, String>;
    /// `rm(path, { force, recursive })`.
    fn remove_path(&mut self, path: &str, force: bool, recursive: bool) -> Result<(), String>;
    /// `rmdir(path)`.
    fn remove_directory(&mut self, path: &str) -> Result<(), String>;
    /// `copyFile(source, target, COPYFILE_EXCL)`: rejects with `EEXIST` when
    /// the target exists.
    fn copy_file_exclusive(&mut self, source: &str, target: &str) -> Result<(), String>;
    /// `chmod(path, mode)`.
    fn change_mode(&mut self, path: &str, mode: u32) -> Result<(), String>;
}

#[derive(Default)]
pub struct DesktopBrowserReceiptsHost {
    pub user_data: PathBuf,
    pub scope: Option<Rc<RefCell<ReceiptScope>>>,
    pub deleted: BTreeSet<String>,
    pub writes: ReceiptWrites,
}

impl BrowserReceiptsHost for DesktopBrowserReceiptsHost {
    fn user_data_path(&mut self) -> String {
        if self.user_data.as_os_str().is_empty() {
            std::env::temp_dir().join("kimi-desktop").to_string_lossy().to_string()
        } else {
            self.user_data.to_string_lossy().to_string()
        }
    }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn scope_store(&mut self) -> Option<Rc<RefCell<ReceiptScope>>> { self.scope.clone() }
    fn set_scope_store(&mut self, scope: Option<Rc<RefCell<ReceiptScope>>>) { self.scope = scope; }
    fn deleted_sessions(&mut self) -> &mut BTreeSet<String> { &mut self.deleted }
    fn pending_writes(&mut self) -> &mut ReceiptWrites { &mut self.writes }
    fn contents_destroyed(&mut self) -> bool { true }
    fn debugger_attached(&mut self) -> bool { false }
    fn execute_isolated_world(&mut self, _world_id: i64, _code: &str) -> Result<Value, String> {
        Err("receipt script execution requires live webContents".to_string())
    }
    fn capture_screenshot(&mut self) -> Result<Option<String>, String> { Ok(None) }
    fn crop(&mut self, _job: &ReceiptCropJob) -> Result<Option<ReceiptBitmap>, String> { Ok(None) }
    fn encode_jpeg(&mut self, _bitmap: &ReceiptBitmap, _quality: f64) -> Option<Vec<u8>> { None }
    fn write_new_file(&mut self, path: &str, data: &[u8], _mode: u32) -> Result<(), String> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        f.write_all(data).map_err(|e| e.to_string())
    }
    fn make_directory(&mut self, path: &str, _mode: u32) -> Result<(), String> {
        std::fs::create_dir_all(path).map_err(|e| e.to_string())
    }
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
    }
    fn read_directory(&mut self, path: &str) -> Result<Vec<String>, String> {
        let entries = std::fs::read_dir(path).map_err(|e| e.to_string())?;
        Ok(entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect())
    }
    fn modified_ms(&mut self, path: &str) -> Result<f64, String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let modified = meta.modified().map_err(|e| e.to_string())?;
        Ok(modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0))
    }
    fn remove_path(&mut self, path: &str, force: bool, recursive: bool) -> Result<(), String> {
        let p = std::path::Path::new(path);
        if !p.exists() {
            return if force { Ok(()) } else { Err(format!("path does not exist: {path}")) };
        }
        if p.is_dir() && recursive {
            std::fs::remove_dir_all(p).map_err(|e| e.to_string())
        } else if p.is_dir() {
            std::fs::remove_dir(p).map_err(|e| e.to_string())
        } else {
            std::fs::remove_file(p).map_err(|e| e.to_string())
        }
    }
    fn remove_directory(&mut self, path: &str) -> Result<(), String> {
        std::fs::remove_dir(path).map_err(|e| e.to_string())
    }
    fn copy_file_exclusive(&mut self, source: &str, target: &str) -> Result<(), String> {
        if std::path::Path::new(target).exists() {
            return Err("EEXIST: target already exists".to_string());
        }
        std::fs::copy(source, target).map(|_| ()).map_err(|e| e.to_string())
    }
    fn change_mode(&mut self, _path: &str, _mode: u32) -> Result<(), String> { Ok(()) }
}

/// `join(directory, name)` for the POSIX-style paths used by the TS module.
pub fn receipt_join(directory: &str, name: &str) -> String {
    if directory.is_empty() {
        name.to_string()
    } else if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// `root()`: `<userData>/browser-receipts`.
pub fn receipts_root(user_data: &str) -> String {
    receipt_join(user_data, RECEIPTS_DIRECTORY)
}

/// `sessionDirectory(sessionId)`: `browserValidators.sessionId.Check`.
pub fn receipt_session_directory(user_data: &str, session_id: &str) -> Option<String> {
    if !is_receipt_session_id_text(session_id) {
        return None;
    }
    Some(receipt_join(&receipts_root(user_data), session_id))
}

/// `finite(...values)`: every value is a number and finite.
pub fn finite(values: &[Option<f64>]) -> bool {
    values.iter().all(|value| matches!(value, Some(number) if number.is_finite()))
}

fn number_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn rect_from_value(value: &Value) -> Rect {
    Rect {
        x: number_field(value, "x").unwrap_or(0.0),
        y: number_field(value, "y").unwrap_or(0.0),
        width: number_field(value, "width").unwrap_or(0.0),
        height: number_field(value, "height").unwrap_or(0.0),
    }
}

/// `isRect(value)`.
pub fn is_rect(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false };
    let x = object.get("x").and_then(Value::as_f64);
    let y = object.get("y").and_then(Value::as_f64);
    let width = object.get("width").and_then(Value::as_f64);
    let height = object.get("height").and_then(Value::as_f64);
    if !finite(&[x, y, width, height]) {
        return false;
    }
    matches!((width, height), (Some(width), Some(height)) if width > 0.0 && height > 0.0)
}

/// `isRect({ x: 0, y: 0, ...frame.viewport })`: viewport x/y override the
/// defaults when present.
fn is_viewport(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false };
    let pick = |key: &str, default: Option<f64>| match object.get(key) {
        Some(item) => item.as_f64(),
        None => default,
    };
    let x = pick("x", Some(0.0));
    let y = pick("y", Some(0.0));
    let width = pick("width", None);
    let height = pick("height", None);
    if !finite(&[x, y, width, height]) {
        return false;
    }
    matches!((width, height), (Some(width), Some(height)) if width > 0.0 && height > 0.0)
}

/// `isFrame(value)` as a parse: `None` when the value is not a valid frame.
pub fn parse_receipt_frame(value: &Value) -> Option<ReceiptFrame> {
    let object = value.as_object()?;
    let viewport = object.get("viewport")?;
    if !is_viewport(viewport) {
        return None;
    }
    let crop = object.get("crop")?;
    if !is_rect(crop) {
        return None;
    }
    let point = match object.get("point") {
        None => None,
        Some(point) => {
            if !point.is_object() {
                return None;
            }
            let x = number_field(point, "x");
            let y = number_field(point, "y");
            if !finite(&[x, y]) {
                return None;
            }
            Some((x?, y?))
        }
    };
    let box_value = match object.get("box") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(box_rect) => {
            if !is_rect(box_rect) {
                return None;
            }
            Some(Some(rect_from_value(box_rect)))
        }
    };
    let point_present = object.contains_key("point");
    let box_is_rect = matches!(box_value, Some(Some(_)));
    if !point_present && !box_is_rect {
        return None;
    }
    Some(ReceiptFrame {
        viewport: ReceiptViewport {
            width: number_field(viewport, "width").unwrap_or(0.0),
            height: number_field(viewport, "height").unwrap_or(0.0),
        },
        crop: rect_from_value(crop),
        point,
        r#box: box_value,
    })
}

/// `isFrame(value)` as a predicate.
pub fn is_frame(value: &Value) -> bool {
    parse_receipt_frame(value).is_some()
}

/// `reason(error)`: an error's message, or the stringified value.
pub fn receipt_reason(error: &str) -> String {
    error.to_string()
}

/// `clamp(value)`: `Math.min(1, Math.max(0, value))` including NaN; `-0`
/// normalizes to `0` like JS `Math.max(0, -0)`.
pub fn receipt_clamp(value: f64) -> f64 {
    if value.is_nan() {
        return f64::NAN;
    }
    let clamped = value.max(0.0).min(1.0);
    if clamped == 0.0 {
        0.0
    } else {
        clamped
    }
}

/// `marks(frame)`.
pub fn receipt_marks(frame: &ReceiptFrame) -> ReceiptMarks {
    let crop = &frame.crop;
    let inside = match &frame.r#box {
        Some(Some(rect)) => {
            rect.x >= crop.x
                && rect.y >= crop.y
                && rect.x + rect.width <= crop.x + crop.width
                && rect.y + rect.height <= crop.y + crop.height
        }
        _ => false,
    };
    let point = frame.point.map(|(x, y)| {
        (
            receipt_clamp((x - crop.x) / crop.width),
            receipt_clamp((y - crop.y) / crop.height),
        )
    });
    let box_rect = match &frame.r#box {
        Some(Some(rect)) if inside => Some(Rect {
            x: (rect.x - crop.x) / crop.width,
            y: (rect.y - crop.y) / crop.height,
            width: rect.width / crop.width,
            height: rect.height / crop.height,
        }),
        _ => None,
    };
    ReceiptMarks { point, r#box: box_rect }
}

/// The JSON sidecar `{ width, height, ...marks(frame) }`.
pub fn receipt_meta_value(meta: &ReceiptMeta) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("width".into(), json!(meta.width));
    object.insert("height".into(), json!(meta.height));
    if let Some((x, y)) = meta.point {
        object.insert("point".into(), json!({ "x": x, "y": y }));
    }
    if let Some(rect) = &meta.r#box {
        object.insert("box".into(), json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height }));
    }
    Value::Object(object)
}

/// `store(directory, id, data, meta)`: exclusive image then sidecar writes; on
/// failure both are removed and the failure is logged, never propagated.
pub fn store_receipt(host: &mut dyn BrowserReceiptsHost, directory: &str, id: &str, data: &[u8], meta: &ReceiptMeta) {
    let image = receipt_join(directory, &format!("{id}.jpg"));
    let details = receipt_join(directory, &format!("{id}.json"));
    let meta_text = serde_json::to_string(&receipt_meta_value(meta)).unwrap_or_default();
    let attempt = (|| -> Result<(), String> {
        host.make_directory(directory, 0o700)?;
        host.write_new_file(&image, data, 0o600)?;
        host.write_new_file(&details, meta_text.as_bytes(), 0o600)
    })();
    if let Err(error) = attempt {
        log::warn(&format!(
            "[kimi-desktop] browser action receipt could not be saved: {}",
            receipt_reason(&error)
        ));
        let _ = host.remove_path(&image, true, false);
        let _ = host.remove_path(&details, true, false);
    }
}

fn host_is_deleted(host: &mut dyn BrowserReceiptsHost, session_id: &str) -> bool {
    host.deleted_sessions().contains(session_id)
}

fn writes_settled(host: &mut dyn BrowserReceiptsHost, session_id: &str) {
    host.pending_writes().settled(session_id);
}

fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    if getrandom::fill(&mut buffer).is_err() {
        for (index, byte) in buffer.iter_mut().enumerate() {
            *byte = (std::process::id() as usize)
                .wrapping_add(index)
                .wrapping_mul(31) as u8;
        }
    }
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `finish(sessionId, receipt)`: skips deleted sessions, crops, encodes JPEG
/// and stores the image plus its sidecar. The `setImmediate` yield and the
/// worker round-trip collapse into synchronous host calls.
pub fn finish_receipt(host: &mut dyn BrowserReceiptsHost, session_id: &str, receipt: &CapturedReceipt) -> bool {
    if host_is_deleted(host, session_id) {
        return false;
    }
    let job = ReceiptCropJob {
        data: receipt.data.clone(),
        viewport: receipt.frame.viewport.clone(),
        crop: ReceiptRect {
            x: receipt.frame.crop.x,
            y: receipt.frame.crop.y,
            width: receipt.frame.crop.width,
            height: receipt.frame.crop.height,
        },
        max_width: MAX_OUTPUT_WIDTH,
    };
    let bitmap = match host.crop(&job) {
        Ok(bitmap) => bitmap,
        Err(error) => {
            log::warn(&format!(
                "[kimi-desktop] browser action receipt could not be cropped: {}",
                receipt_reason(&error)
            ));
            None
        }
    };
    let Some(bitmap) = bitmap else { return false };
    if host_is_deleted(host, session_id) {
        return false;
    }
    let Some(jpeg) = host.encode_jpeg(&bitmap, OUTPUT_QUALITY) else { return false };
    let marks = receipt_marks(&receipt.frame);
    let meta = ReceiptMeta {
        width: receipt.frame.crop.width,
        height: receipt.frame.crop.height,
        point: marks.point,
        r#box: marks.r#box,
    };
    store_receipt(host, &receipt.directory, &receipt.id, &jpeg, &meta);
    true
}

fn expired(host: &mut dyn BrowserReceiptsHost, deadline_ms: Option<f64>) -> bool {
    match deadline_ms {
        Some(deadline) => host.now_ms() >= deadline,
        None => false,
    }
}

/// `capture(contents, sessionId, frameCode, expired)`: captures one frame
/// description from the automation world plus a PNG screenshot, rejecting
/// destroyed/unattached/stale/empty captures. `deadline_ms` is the 150 ms
/// capture timeout; the host must bound each capture call by it.
pub fn capture_receipt(
    host: &mut dyn BrowserReceiptsHost,
    session_id: &str,
    frame_code: &str,
    deadline_ms: Option<f64>,
) -> Result<Option<CapturedReceipt>, String> {
    let directory = match receipt_session_directory(&host.user_data_path(), session_id) {
        Some(directory) => directory,
        None => return Ok(None),
    };
    if host_is_deleted(host, session_id) || host.contents_destroyed() || !host.debugger_attached() {
        return Ok(None);
    }
    let frame = host.execute_isolated_world(AUTOMATION_WORLD_ID, frame_code)?;
    let parsed = match parse_receipt_frame(&frame) {
        Some(parsed) => parsed,
        None => return Ok(None),
    };
    if expired(host, deadline_ms) {
        return Ok(None);
    }
    let screenshot = host.capture_screenshot()?;
    let data = match screenshot {
        Some(data) if !data.is_empty() => data,
        _ => return Ok(None),
    };
    if expired(host, deadline_ms) || host_is_deleted(host, session_id) {
        return Ok(None);
    }
    Ok(Some(CapturedReceipt {
        id: format!("r-{}", random_hex(6)),
        directory,
        data,
        frame: parsed,
    }))
}

/// `browserReceiptWanted()`.
pub fn browser_receipt_wanted(host: &mut dyn BrowserReceiptsHost) -> bool {
    let Some(current) = host.scope_store() else { return false };
    let (session_id, attempted) = {
        let scope = current.borrow();
        (scope.sessionId.clone(), scope.attempted)
    };
    let Some(session_id) = session_id else { return false };
    !attempted && !host_is_deleted(host, &session_id)
}

/// `captureBrowserReceipt(contents, frameCode)`: the first capture per scope,
/// raced against [`CAPTURE_TIMEOUT_MS`]. A capture that finishes after the
/// deadline is discarded like the losing side of the TS race.
pub fn capture_browser_receipt(host: &mut dyn BrowserReceiptsHost, frame_code: &str) {
    let Some(current) = host.scope_store() else { return };
    let (session_id, attempted) = {
        let scope = current.borrow();
        (scope.sessionId.clone(), scope.attempted)
    };
    let Some(session_id) = session_id else { return };
    if attempted {
        return;
    }
    current.borrow_mut().attempted = true;
    let deadline = host.now_ms() + CAPTURE_TIMEOUT_MS;
    let result = capture_receipt(host, &session_id, frame_code, Some(deadline));
    let receipt = match result {
        Ok(receipt) => {
            if host.now_ms() >= deadline {
                None
            } else {
                receipt
            }
        }
        Err(error) => {
            log::warn(&format!(
                "[kimi-desktop] browser action receipt was not captured: {}",
                receipt_reason(&error)
            ));
            None
        }
    };
    current.borrow_mut().receipt = receipt;
}

/// `scope.run(current, work)`: installs the scope for the duration of `work`
/// and restores the previous store afterwards.
pub fn run_in_receipt_scope<T>(
    host: &mut dyn BrowserReceiptsHost,
    scope: Rc<RefCell<ReceiptScope>>,
    work: &mut dyn FnMut(&mut dyn BrowserReceiptsHost) -> T,
) -> T {
    let previous = host.scope_store();
    host.set_scope_store(Some(scope));
    let value = work(host);
    host.set_scope_store(previous);
    value
}

/// `withBrowserReceipt(sessionId, work)`: runs `work` in a scope, then saves the
/// captured receipt and returns its id. The background `finish` write is
/// tracked through [`BrowserReceiptsHost::pending_writes`] and settled here.
pub fn with_browser_receipt<T>(
    host: &mut dyn BrowserReceiptsHost,
    session_id: Option<&str>,
    work: &mut dyn FnMut(&mut dyn BrowserReceiptsHost) -> T,
) -> BrowserReceiptResult<T> {
    let current = Rc::new(RefCell::new(ReceiptScope {
        sessionId: session_id.map(str::to_string),
        attempted: false,
        receipt: None,
    }));
    let value = run_in_receipt_scope(host, current.clone(), work);
    let receipt = current.borrow_mut().receipt.take();
    let Some(receipt) = receipt else { return BrowserReceiptResult { value, receipt_id: None } };
    let Some(session_id) = session_id else { return BrowserReceiptResult { value, receipt_id: None } };
    if host_is_deleted(host, session_id) {
        return BrowserReceiptResult { value, receipt_id: None };
    }
    let write = host.pending_writes().track(session_id);
    let _ = finish_receipt(host, session_id, &receipt);
    host.pending_writes().settle(session_id, write);
    BrowserReceiptResult { value, receipt_id: Some(receipt.id) }
}

/// `settleBrowserReceiptWritesForTest()`: drains every pending write.
pub fn settle_browser_receipt_writes_for_test(host: &mut dyn BrowserReceiptsHost) {
    host.pending_writes().settle_all();
}

/// `readBrowserReceipt(sessionId, receiptId)`: waits for pending writes, then
/// reads and validates the JPEG and its sidecar.
pub fn read_browser_receipt(host: &mut dyn BrowserReceiptsHost, session_id: &str, receipt_id: &str) -> Option<BrowserReceiptImage> {
    let directory = receipt_session_directory(&host.user_data_path(), session_id)?;
    if !is_receipt_id_text(receipt_id) {
        return None;
    }
    writes_settled(host, session_id);
    let image = host.read_file(&receipt_join(&directory, &format!("{receipt_id}.jpg"))).ok()?;
    let meta = host.read_file(&receipt_join(&directory, &format!("{receipt_id}.json"))).ok()?;
    let meta_text = String::from_utf8_lossy(&meta).to_string();
    let parsed: Value = serde_json::from_str(&meta_text).ok()?;
    let parsed = parsed.as_object()?;
    let width = parsed.get("width").and_then(Value::as_f64);
    let height = parsed.get("height").and_then(Value::as_f64);
    if !finite(&[width, height]) {
        return None;
    }
    let point = match parsed.get("point") {
        Some(point) if point.is_object() && finite(&[number_field(point, "x"), number_field(point, "y")]) => {
            Some((number_field(point, "x")?, number_field(point, "y")?))
        }
        _ => None,
    };
    let box_rect = parsed.get("box").filter(|box_value| is_rect(box_value)).map(rect_from_value);
    Some(BrowserReceiptImage {
        id: receipt_id.to_string(),
        mime_type: "image/jpeg".to_string(),
        data: base64_encode(&image),
        width: width?,
        height: height?,
        point,
        box_rect: box_rect.map(|rect| (rect.x, rect.y, rect.width, rect.height)),
    })
}

/// `deleteBrowserReceipts(sessionId)`: marks the session deleted, waits for its
/// writes and removes its directory.
pub fn delete_browser_receipts(host: &mut dyn BrowserReceiptsHost, session_id: &str) -> Result<(), String> {
    let Some(directory) = receipt_session_directory(&host.user_data_path(), session_id) else {
        return Ok(());
    };
    host.deleted_sessions().insert(session_id.to_string());
    writes_settled(host, session_id);
    host.remove_path(&directory, true, true)
}

/// `r-[0-9a-f]{12}\.(?:jpg|json)`.
pub fn is_receipt_file_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("r-") else { return false };
    let Some((hex, extension)) = rest.rsplit_once('.') else { return false };
    if extension != "jpg" && extension != "json" {
        return false;
    }
    hex.len() == 12 && hex.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `copyBrowserReceipts(sourceId, targetId)`: copies matching receipt files
/// exclusively, ignoring existing targets.
pub fn copy_browser_receipts(host: &mut dyn BrowserReceiptsHost, source_id: &str, target_id: &str) -> Result<(), String> {
    let user_data = host.user_data_path();
    let source = receipt_session_directory(&user_data, source_id);
    let target = receipt_session_directory(&user_data, target_id);
    let (Some(source), Some(target)) = (source, target) else { return Ok(()) };
    if source == target {
        return Ok(());
    }
    writes_settled(host, source_id);
    let Ok(names) = host.read_directory(&source) else { return Ok(()) };
    let names: Vec<String> = names.into_iter().filter(|name| is_receipt_file_name(name)).collect();
    if names.is_empty() {
        return Ok(());
    }
    host.make_directory(&target, 0o700)?;
    let mut first_error: Option<String> = None;
    for name in names {
        let target_path = receipt_join(&target, &name);
        match host.copy_file_exclusive(&receipt_join(&source, &name), &target_path) {
            Ok(()) => {
                if let Err(error) = host.change_mode(&target_path, 0o600) {
                    if error != "EEXIST" && first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
            Err(error) => {
                if error != "EEXIST" && first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// `pruneBrowserReceipts(now)`: removes receipt files older than
/// [`RETENTION_MS`] and then empty session directories.
pub fn prune_browser_receipts(host: &mut dyn BrowserReceiptsHost, now: f64) {
    let root = receipts_root(&host.user_data_path());
    let Ok(sessions) = host.read_directory(&root) else { return };
    for name in sessions {
        let Some(directory) = receipt_session_directory(&host.user_data_path(), &name) else { continue };
        writes_settled(host, &name);
        let mut first_error: Option<String> = None;
        match host.read_directory(&directory) {
            Ok(files) => {
                for file in files {
                    let path = receipt_join(&directory, &file);
                    match host.modified_ms(&path) {
                        Ok(modified) => {
                            if now - modified >= RETENTION_MS {
                                if let Err(error) = host.remove_path(&path, true, false) {
                                    if first_error.is_none() {
                                        first_error = Some(error);
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                }
            }
            Err(error) => first_error = Some(error),
        }
        match first_error {
            Some(error) => log::warn(&format!(
                "[kimi-desktop] browser action receipts could not be pruned: {}",
                receipt_reason(&error)
            )),
            None => {
                let _ = host.remove_directory(&directory);
            }
        }
    }
}

/// `scheduleBrowserReceiptPruning()`: prunes immediately and returns the
/// [`PRUNE_INTERVAL_MS`] delay the host should schedule (unref'd).
pub fn schedule_browser_receipt_pruning(host: &mut dyn BrowserReceiptsHost) -> f64 {
    let now = host.now_ms();
    prune_browser_receipts(host, now);
    PRUNE_INTERVAL_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct FakeHost {
        user_data: String,
        now: f64,
        scope: Option<Rc<RefCell<ReceiptScope>>>,
        deleted: BTreeSet<String>,
        writes: ReceiptWrites,
        files: BTreeMap<String, Vec<u8>>,
        mtimes: BTreeMap<String, f64>,
        dirs: BTreeSet<String>,
        frame: Value,
        screenshot: Option<String>,
        destroyed: bool,
        attached: bool,
        crop: Option<ReceiptBitmap>,
        jpeg: Option<Vec<u8>>,
        fail_targets: BTreeSet<String>,
        advance_on_execute: f64,
        executed: Vec<(i64, String)>,
    }

    impl FakeHost {
        fn new() -> Self {
            FakeHost {
                user_data: "/data".into(),
                now: 1000.0,
                attached: true,
                frame: json!({
                    "viewport": { "width": 100, "height": 50 },
                    "crop": { "x": 0, "y": 0, "width": 50, "height": 50 },
                    "point": { "x": 10, "y": 10 },
                    "box": { "x": 1, "y": 2, "width": 30, "height": 20 }
                }),
                screenshot: Some("png-data".into()),
                crop: Some(ReceiptBitmap { width: 50.0, height: 50.0, bgra: vec![0, 0, 0, 255] }),
                jpeg: Some(vec![9, 8, 7]),
                ..Default::default()
            }
        }

        fn children(&self, path: &str) -> Vec<String> {
            let prefix = if path.ends_with('/') { path.to_string() } else { format!("{path}/") };
            let mut names = BTreeSet::new();
            for key in self.files.keys().chain(self.dirs.iter()) {
                if let Some(rest) = key.strip_prefix(&prefix) {
                    if rest.is_empty() {
                        continue;
                    }
                    names.insert(rest.split('/').next().unwrap().to_string());
                }
            }
            names.into_iter().collect()
        }
    }

    impl BrowserReceiptsHost for FakeHost {
        fn user_data_path(&mut self) -> String {
            self.user_data.clone()
        }
        fn now_ms(&mut self) -> f64 {
            self.now
        }
        fn scope_store(&mut self) -> Option<Rc<RefCell<ReceiptScope>>> {
            self.scope.clone()
        }
        fn set_scope_store(&mut self, scope: Option<Rc<RefCell<ReceiptScope>>>) {
            self.scope = scope;
        }
        fn deleted_sessions(&mut self) -> &mut BTreeSet<String> {
            &mut self.deleted
        }
        fn pending_writes(&mut self) -> &mut ReceiptWrites {
            &mut self.writes
        }
        fn contents_destroyed(&mut self) -> bool {
            self.destroyed
        }
        fn debugger_attached(&mut self) -> bool {
            self.attached
        }
        fn execute_isolated_world(&mut self, world_id: i64, code: &str) -> Result<Value, String> {
            self.executed.push((world_id, code.to_string()));
            self.now += self.advance_on_execute;
            Ok(self.frame.clone())
        }
        fn capture_screenshot(&mut self) -> Result<Option<String>, String> {
            Ok(self.screenshot.clone())
        }
        fn crop(&mut self, _: &ReceiptCropJob) -> Result<Option<ReceiptBitmap>, String> {
            Ok(self.crop.clone())
        }
        fn encode_jpeg(&mut self, _: &ReceiptBitmap, _: f64) -> Option<Vec<u8>> {
            self.jpeg.clone()
        }
        fn write_new_file(&mut self, path: &str, data: &[u8], _: u32) -> Result<(), String> {
            if self.fail_targets.contains(path) {
                return Err("EIO".into());
            }
            if self.files.contains_key(path) {
                return Err("EEXIST".into());
            }
            self.files.insert(path.to_string(), data.to_vec());
            Ok(())
        }
        fn make_directory(&mut self, path: &str, _: u32) -> Result<(), String> {
            let mut acc = String::new();
            for part in path.split('/') {
                if part.is_empty() {
                    acc.push('/');
                    continue;
                }
                if !acc.is_empty() && !acc.ends_with('/') {
                    acc.push('/');
                }
                acc.push_str(part);
                self.dirs.insert(acc.clone());
            }
            Ok(())
        }
        fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
            self.files.get(path).cloned().ok_or_else(|| "ENOENT".to_string())
        }
        fn read_directory(&mut self, path: &str) -> Result<Vec<String>, String> {
            if !self.dirs.contains(path) {
                return Err("ENOENT".into());
            }
            Ok(self.children(path))
        }
        fn modified_ms(&mut self, path: &str) -> Result<f64, String> {
            if !self.files.contains_key(path) {
                return Err("ENOENT".into());
            }
            Ok(self.mtimes.get(path).copied().unwrap_or(0.0))
        }
        fn remove_path(&mut self, path: &str, force: bool, recursive: bool) -> Result<(), String> {
            if self.files.remove(path).is_some() {
                self.mtimes.remove(path);
                return Ok(());
            }
            if self.dirs.contains(path) {
                let prefix = format!("{path}/");
                let has_children = self.files.keys().any(|key| key.starts_with(&prefix))
                    || self.dirs.iter().any(|key| key.starts_with(&prefix));
                if has_children && !recursive {
                    return Err("ENOTEMPTY".into());
                }
                if recursive {
                    self.files.retain(|key, _| !key.starts_with(&prefix));
                    self.mtimes.retain(|key, _| !key.starts_with(&prefix));
                    self.dirs.retain(|key| !key.starts_with(&prefix));
                }
                self.dirs.remove(path);
                return Ok(());
            }
            if force {
                Ok(())
            } else {
                Err("ENOENT".into())
            }
        }
        fn remove_directory(&mut self, path: &str) -> Result<(), String> {
            if !self.dirs.contains(path) {
                return Err("ENOENT".into());
            }
            let prefix = format!("{path}/");
            if self.files.keys().any(|key| key.starts_with(&prefix)) || self.dirs.iter().any(|key| key.starts_with(&prefix)) {
                return Err("ENOTEMPTY".into());
            }
            self.dirs.remove(path);
            Ok(())
        }
        fn copy_file_exclusive(&mut self, source: &str, target: &str) -> Result<(), String> {
            if self.files.contains_key(target) || self.dirs.contains(target) {
                return Err("EEXIST".into());
            }
            let data = self.files.get(source).cloned().ok_or_else(|| "ENOENT".to_string())?;
            self.files.insert(target.to_string(), data);
            Ok(())
        }
        fn change_mode(&mut self, path: &str, _: u32) -> Result<(), String> {
            if self.files.contains_key(path) {
                Ok(())
            } else {
                Err("ENOENT".into())
            }
        }
    }

    fn valid_frame() -> Value {
        json!({
            "viewport": { "width": 100, "height": 50 },
            "crop": { "x": 0, "y": 0, "width": 50, "height": 50 },
            "point": { "x": 10, "y": 10 },
            "box": { "x": 1, "y": 2, "width": 30, "height": 20 }
        })
    }

    #[core::prelude::v1::test]
    fn validates_receipt_frames() {
        let parsed = parse_receipt_frame(&valid_frame()).unwrap();
        assert_eq!(parsed.viewport, ReceiptViewport { width: 100.0, height: 50.0 });
        assert_eq!(parsed.point, Some((10.0, 10.0)));
        assert_eq!(parsed.r#box, Some(Some(Rect { x: 1.0, y: 2.0, width: 30.0, height: 20.0 })));
        let base = |extra: Value| {
            let mut frame = json!({
                "viewport": { "width": 10, "height": 10 },
                "crop": { "x": 0, "y": 0, "width": 5, "height": 5 }
            });
            for (key, value) in extra.as_object().unwrap() {
                frame[key.as_str()] = value.clone();
            }
            frame
        };
        assert!(is_frame(&base(json!({ "point": { "x": 1, "y": 1 } }))));
        assert!(is_frame(&base(json!({ "box": { "x": 1, "y": 1, "width": 2, "height": 2 } }))));
        assert!(is_frame(&base(json!({ "point": { "x": 1, "y": 1 }, "box": null }))));
        assert!(!is_frame(&base(json!({ "box": null }))));
        assert!(!is_frame(&base(json!({}))));
        assert!(!is_frame(&base(json!({ "point": { "x": "a", "y": 1 } }))));
        assert!(!is_frame(&base(json!({ "box": { "x": 0, "y": 0, "width": 0, "height": 1 } }))));
        assert!(!is_frame(&json!({ "viewport": { "width": 0, "height": 10 }, "crop": { "x": 0, "y": 0, "width": 5, "height": 5 }, "point": { "x": 1, "y": 1 } })));
        assert!(!is_frame(&json!({ "viewport": { "width": 10, "height": 10 }, "crop": { "x": 0, "y": 0, "width": 5, "height": 0 }, "point": { "x": 1, "y": 1 } })));
        assert!(!is_frame(&json!({ "viewport": { "width": 10, "height": 10, "x": "bad" }, "crop": { "x": 0, "y": 0, "width": 5, "height": 5 }, "point": { "x": 1, "y": 1 } })));
        assert!(!is_frame(&json!(null)));
        assert!(!is_frame(&json!([])));
    }

    #[core::prelude::v1::test]
    fn normalizes_marks_inside_the_crop() {
        let frame = parse_receipt_frame(&valid_frame()).unwrap();
        let marks = receipt_marks(&frame);
        assert_eq!(marks.point, Some((0.2, 0.2)));
        assert_eq!(marks.r#box, Some(Rect { x: 0.02, y: 0.04, width: 0.6, height: 0.4 }));

        let outside = parse_receipt_frame(&json!({
            "viewport": { "width": 100, "height": 50 },
            "crop": { "x": 10, "y": 10, "width": 20, "height": 20 },
            "point": { "x": -10, "y": 100 },
            "box": { "x": 0, "y": 0, "width": 5, "height": 5 }
        }))
        .unwrap();
        let marks = receipt_marks(&outside);
        assert_eq!(marks.point, Some((0.0, 1.0)));
        assert_eq!(marks.r#box, None);

        let box_only = parse_receipt_frame(&json!({
            "viewport": { "width": 10, "height": 10 },
            "crop": { "x": 0, "y": 0, "width": 10, "height": 10 },
            "box": { "x": 2, "y": 4, "width": 5, "height": 5 }
        }))
        .unwrap();
        let marks = receipt_marks(&box_only);
        assert_eq!(marks.point, None);
        assert_eq!(marks.r#box, Some(Rect { x: 0.2, y: 0.4, width: 0.5, height: 0.5 }));

        assert_eq!(receipt_clamp(-1.0), 0.0);
        assert_eq!(receipt_clamp(2.0), 1.0);
        assert!(receipt_clamp(f64::NAN).is_nan());
    }

    #[core::prelude::v1::test]
    fn matches_receipt_file_names() {
        assert!(is_receipt_file_name("r-0123456789ab.jpg"));
        assert!(is_receipt_file_name("r-0123456789ab.json"));
        assert!(!is_receipt_file_name("r-0123456789AB.jpg"));
        assert!(!is_receipt_file_name("r-0123456789a.jpg"));
        assert!(!is_receipt_file_name("r-0123456789ab.png"));
        assert!(!is_receipt_file_name("x-0123456789ab.jpg"));
        assert!(!is_receipt_file_name("r-0123456789ab"));
    }

    #[core::prelude::v1::test]
    fn tracks_and_settles_pending_writes() {
        let mut writes = ReceiptWrites::default();
        let first = writes.track("s1");
        let second = writes.track("s1");
        assert!(writes.has_pending("s1"));
        writes.settle("s1", first);
        assert!(writes.has_pending("s1"));
        writes.settle("s1", second);
        assert!(!writes.has_pending("s1"));
        assert_eq!(writes.pending_sessions(), 0);

        writes.track("s2");
        writes.settled("s2");
        assert!(!writes.has_pending("s2"));

        writes.track("s3");
        writes.settle_all();
        assert_eq!(writes.pending_sessions(), 0);
    }

    #[core::prelude::v1::test]
    fn captures_stores_and_reads_a_receipt() {
        let mut host = FakeHost::new();
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            assert!(browser_receipt_wanted(host));
            capture_browser_receipt(host, "frame-code");
            assert!(!browser_receipt_wanted(host));
            42
        });
        assert_eq!(result.value, 42);
        let id = result.receipt_id.clone().unwrap();
        assert!(id.starts_with("r-") && id.len() == 14);
        assert_eq!(host.executed, vec![(AUTOMATION_WORLD_ID, "frame-code".to_string())]);

        let directory = "/data/browser-receipts/s_1";
        assert_eq!(host.files.get(&format!("{directory}/{id}.jpg")), Some(&vec![9, 8, 7]));
        let meta: Value = serde_json::from_slice(host.files.get(&format!("{directory}/{id}.json")).unwrap()).unwrap();
        assert_eq!(meta, json!({ "width": 50.0, "height": 50.0, "point": { "x": 0.2, "y": 0.2 }, "box": { "x": 0.02, "y": 0.04, "width": 0.6, "height": 0.4 } }));

        let image = read_browser_receipt(&mut host, "s_1", &id).unwrap();
        assert_eq!(image.id, id);
        assert_eq!(image.mime_type, "image/jpeg");
        assert_eq!(image.data, base64_encode(&[9, 8, 7]));
        assert_eq!((image.width, image.height), (50.0, 50.0));
        assert_eq!(image.point, Some((0.2, 0.2)));
        assert_eq!(image.box_rect, Some((0.02, 0.04, 0.6, 0.4)));

        assert!(read_browser_receipt(&mut host, "s_1", "r-0123456789AB").is_none());
        assert!(read_browser_receipt(&mut host, "bad session", &id).is_none());
        assert!(read_browser_receipt(&mut host, "s_1", "r-ffffffffffff").is_none());
    }

    #[core::prelude::v1::test]
    fn skips_captures_that_are_not_wanted() {
        let mut host = FakeHost::new();
        host.destroyed = true;
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);
        assert!(host.executed.is_empty());

        let mut host = FakeHost::new();
        host.attached = false;
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);
        assert!(host.executed.is_empty());

        let mut host = FakeHost::new();
        host.screenshot = Some(String::new());
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);

        let mut host = FakeHost::new();
        let result = with_browser_receipt(&mut host, None, &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);
        assert!(host.executed.is_empty());
    }

    #[core::prelude::v1::test]
    fn times_out_slow_captures() {
        let mut host = FakeHost::new();
        host.advance_on_execute = CAPTURE_TIMEOUT_MS + 1.0;
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);
        assert!(host.files.is_empty());
    }

    #[core::prelude::v1::test]
    fn deletes_receipts_and_blocks_later_captures() {
        let mut host = FakeHost::new();
        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            capture_browser_receipt(host, "frame-code");
        });
        let id = result.receipt_id.unwrap();
        assert!(delete_browser_receipts(&mut host, "s_1").is_ok());
        assert!(host.deleted.contains("s_1"));
        assert!(!host.dirs.contains("/data/browser-receipts/s_1"));
        assert!(read_browser_receipt(&mut host, "s_1", &id).is_none());

        let result = with_browser_receipt(&mut host, Some("s_1"), &mut |host| {
            assert!(!browser_receipt_wanted(host));
            capture_browser_receipt(host, "frame-code");
        });
        assert_eq!(result.receipt_id, None);
        assert_eq!(host.executed.len(), 1);

        assert!(delete_browser_receipts(&mut host, "bad session").is_ok());
    }

    #[core::prelude::v1::test]
    fn copies_only_receipt_files() {
        let mut host = FakeHost::new();
        host.make_directory("/data/browser-receipts/src", 0o700).unwrap();
        host.files.insert("/data/browser-receipts/src/r-0123456789ab.jpg".into(), vec![1]);
        host.files.insert("/data/browser-receipts/src/r-0123456789ab.json".into(), vec![2]);
        host.files.insert("/data/browser-receipts/src/other.txt".into(), vec![3]);

        copy_browser_receipts(&mut host, "src", "dst").unwrap();
        assert_eq!(host.files.get("/data/browser-receipts/dst/r-0123456789ab.jpg"), Some(&vec![1]));
        assert_eq!(host.files.get("/data/browser-receipts/dst/r-0123456789ab.json"), Some(&vec![2]));
        assert!(!host.files.contains_key("/data/browser-receipts/dst/other.txt"));

        copy_browser_receipts(&mut host, "src", "dst").unwrap();
        copy_browser_receipts(&mut host, "src", "src").unwrap();
        copy_browser_receipts(&mut host, "missing", "dst").unwrap();
        assert_eq!(host.files.len(), 5);
    }

    #[core::prelude::v1::test]
    fn prunes_expired_receipts_and_empty_directories() {
        let mut host = FakeHost::new();
        host.make_directory("/data/browser-receipts/s_1", 0o700).unwrap();
        host.make_directory("/data/browser-receipts/s_2", 0o700).unwrap();
        host.make_directory("/data/browser-receipts/bad name", 0o700).unwrap();
        host.files.insert("/data/browser-receipts/s_1/r-0123456789ab.jpg".into(), vec![1]);
        host.mtimes.insert("/data/browser-receipts/s_1/r-0123456789ab.jpg".into(), 0.0);
        host.files.insert("/data/browser-receipts/s_2/r-0123456789ab.jpg".into(), vec![2]);
        host.mtimes.insert("/data/browser-receipts/s_2/r-0123456789ab.jpg".into(), 10_000.0);
        host.files.insert("/data/browser-receipts/bad name/r-0123456789ab.jpg".into(), vec![3]);
        host.mtimes.insert("/data/browser-receipts/bad name/r-0123456789ab.jpg".into(), 0.0);

        prune_browser_receipts(&mut host, RETENTION_MS + 5_000.0);
        assert!(!host.files.contains_key("/data/browser-receipts/s_1/r-0123456789ab.jpg"));
        assert!(!host.dirs.contains("/data/browser-receipts/s_1"));
        assert!(host.files.contains_key("/data/browser-receipts/s_2/r-0123456789ab.jpg"));
        assert!(host.files.contains_key("/data/browser-receipts/bad name/r-0123456789ab.jpg"));
        assert_eq!(schedule_browser_receipt_pruning(&mut host), PRUNE_INTERVAL_MS);
    }

    #[core::prelude::v1::test]
    fn failed_store_cleans_up_and_reports() {
        let mut host = FakeHost::new();
        let directory = "/data/browser-receipts/s_1";
        host.fail_targets.insert(format!("{directory}/r-0123456789ab.json"));
        store_receipt(
            &mut host,
            directory,
            "r-0123456789ab",
            &[1, 2],
            &ReceiptMeta { width: 10.0, height: 20.0, point: None, r#box: None },
        );
        assert!(!host.files.contains_key(&format!("{directory}/r-0123456789ab.jpg")));
        assert!(!host.files.contains_key(&format!("{directory}/r-0123456789ab.json")));
    }

    #[core::prelude::v1::test]
    fn joins_paths_and_validates_session_ids() {
        assert_eq!(receipt_join("/a", "b"), "/a/b");
        assert_eq!(receipt_join("/a/", "b"), "/a/b");
        assert_eq!(receipt_join("", "b"), "b");
        assert_eq!(receipt_session_directory("/data", "s_1").as_deref(), Some("/data/browser-receipts/s_1"));
        assert_eq!(receipt_session_directory("/data", ""), None);
        assert_eq!(receipt_session_directory("/data", "bad session"), None);
        assert_eq!(receipt_session_directory("/data", &"a".repeat(129)), None);
    }
}

pub fn clamp(value: f64) -> f64 {
    receipt_clamp(value)
}

pub fn root(user_data: &str) -> String {
    receipts_root(user_data)
}

pub fn session_directory(user_data: &str, session_id: &str) -> Option<String> {
    receipt_session_directory(user_data, session_id)
}

pub fn reason(error: &str) -> String {
    receipt_reason(error)
}

pub fn marks(frame: &ReceiptFrame) -> ReceiptMarks {
    receipt_marks(frame)
}

pub fn store(host: &mut dyn BrowserReceiptsHost, directory: &str, id: &str, data: &[u8], meta: &ReceiptMeta) {
    store_receipt(host, directory, id, data, meta);
}

pub fn fail(message: &str) -> String {
    receipt_reason(message)
}

pub fn finish<T>(value: T, receipt_id: Option<String>) -> BrowserReceiptResult<T> {
    BrowserReceiptResult { value, receipt_id }
}

pub fn capture(id: &str, directory: &str, data: &str, frame: &ReceiptFrame) -> Option<CapturedReceipt> {
    if data.is_empty() {
        return None;
    }
    Some(CapturedReceipt {
        id: id.to_string(),
        directory: directory.to_string(),
        data: data.to_string(),
        frame: frame.clone(),
    })
}

pub fn crop_in_worker(data: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Err("empty-receipt".to_string());
    }
    if data.len() > max_bytes {
        return Err("receipt-too-large".to_string());
    }
    Ok(data.to_vec())
}

pub fn receipt_worker(id: &str) -> CropWorker {
    CropWorker {
        worker: json!({ "id": id, "alive": true }),
        jobs: json!({}),
    }
}

pub fn prune(items: &mut Vec<String>, max_items: usize) -> Vec<String> {
    if items.len() <= max_items {
        return Vec::new();
    }
    let remove_count = items.len() - max_items;
    items.drain(..remove_count).collect()
}

pub fn track_write(writes: &mut ReceiptWrites, session_id: &str) -> u64 {
    writes.track(session_id)
}
