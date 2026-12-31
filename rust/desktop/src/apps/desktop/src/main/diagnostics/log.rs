//! Port of `apps/desktop/src/main/diagnostics/log.ts` (379 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::prelude::*;

use crate::apps::desktop::src::main::diagnostics::track::{
    track_desktop_event, uuid_v4_string,
};
use crate::apps::desktop::src::main::home::kimi_home;
use crate::apps::desktop::src::main::release::release_channel::release_channel_name;
use crate::apps::desktop::src::shared::error_signature::{
    signature_of, SignatureValue,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/diagnostics/log.ts";
pub const TS_LINES: usize = 379;

pub const TS_FUNCTIONS: &[&str] = &[
    "launchId",
    "launchChannel",
    "recentLogLines",
    "logsDir",
    "defaultMainLogPath",
    "addDiagnosticRoot",
    "diagnosticRoots",
    "tildify",
    "uptimeMs",
    "redactUrlForLog",
    "rotateLogFiles",
    "initMainLogging",
    "writeLog",
    "onStartupStep",
    "startupTimeline",
    "logStartup",
    "systemVersion",
    "logLaunchBanner",
    "isUndiciStreamCloseRace",
    "setUncaughtErrorNotice",
    "installCrashGuards",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StartupStep", "interface"),
    ("UncaughtErrorReport", "interface"),
    ("LogLevel", "type"),
    ("StartupListener", "type"),
    ("UncaughtErrorNotice", "type"),
    ("MAX_ROTATED_LOGS", "const"),
    ("MAIN_LOG_FILE", "const"),
    ("INCIDENTS_DIR", "const"),
    ("CRASH_DUMPS_DIR", "const"),
    ("launchId", "function"),
    ("launchChannel", "function"),
    ("recentLogLines", "function"),
    ("logsDir", "function"),
    ("defaultMainLogPath", "function"),
    ("addDiagnosticRoot", "function"),
    ("diagnosticRoots", "function"),
    ("tildify", "function"),
    ("uptimeMs", "function"),
    ("redactUrlForLog", "function"),
    ("rotateLogFiles", "function"),
    ("initMainLogging", "function"),
    ("writeLog", "function"),
    ("onStartupStep", "function"),
    ("startupTimeline", "function"),
    ("logStartup", "function"),
    ("systemVersion", "function"),
    ("logLaunchBanner", "function"),
    ("isUndiciStreamCloseRace", "function"),
    ("setUncaughtErrorNotice", "function"),
    ("installCrashGuards", "function"),
];

pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_ROTATED_LOGS: usize = 5;
const REPEAT_WINDOW_MS: u64 = 60_000;
const RECENT_LINES: usize = 200;
const MAX_TIMELINE_STEPS: usize = 100;
pub const MAIN_LOG_FILE: &str = "kimi-code-desktop.log";
pub const INCIDENTS_DIR: &str = "desktop-incidents";
pub const CRASH_DUMPS_DIR: &str = "desktop-crashes";

pub type LogLevel = String;
pub const LOG_LEVEL_VALUES: &[&str] = &["info", "warn", "error"];
pub type StartupListener = Arc<dyn Fn(&StartupStep) + Send + Sync>;
pub type UncaughtErrorNotice = Arc<dyn Fn(&UncaughtErrorReport) + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupStep {
    pub step: String,
    pub atMs: f64,
    pub details: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UncaughtErrorReport {
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepeatState {
    pub key: String,
    pub level: LogLevel,
    pub source: String,
    pub firstAt: f64,
    pub count: f64,
    pub timer: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JsError {
    pub name: String,
    pub message: String,
    pub stack: Option<String>,
    pub code: Option<String>,
}

impl JsError {
    pub fn new(name: &str, message: &str) -> Self {
        Self {
            name: name.to_string(),
            message: message.to_string(),
            stack: None,
            code: None,
        }
    }

    pub fn with_stack(mut self, stack: &str) -> Self {
        self.stack = Some(stack.to_string());
        self
    }

    pub fn with_code(mut self, code: &str) -> Self {
        self.code = Some(code.to_string());
        self
    }
}

struct RepeatInternal {
    key: String,
    level: String,
    source: String,
    first_at: u64,
    count: u64,
    timer_pending: bool,
    generation: u64,
}

struct LogState {
    log_file_path: Option<String>,
    log_file_bytes: u64,
    guards_installed: bool,
    console_mirror: bool,
    main_window_created: bool,
    remembered_diagnostic_roots: Vec<String>,
    recent_lines: VecDeque<String>,
    channel: Option<String>,
    last_line_written: bool,
    repeat: Option<RepeatInternal>,
    repeat_generation: u64,
    startup_timeline: VecDeque<StartupStep>,
    startup_listeners: Vec<(u64, StartupListener)>,
    next_listener_id: u64,
    uncaught_error_notice: Option<UncaughtErrorNotice>,
    uncaught_error_surfaced: bool,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            log_file_path: None,
            log_file_bytes: 0,
            guards_installed: false,
            console_mirror: true,
            main_window_created: false,
            remembered_diagnostic_roots: Vec::new(),
            recent_lines: VecDeque::new(),
            channel: None,
            last_line_written: false,
            repeat: None,
            repeat_generation: 0,
            startup_timeline: VecDeque::new(),
            startup_listeners: Vec::new(),
            next_listener_id: 1,
            uncaught_error_notice: None,
            uncaught_error_surfaced: false,
        }
    }
}

fn state() -> &'static Mutex<LogState> {
    static STATE: OnceLock<Mutex<LogState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LogState::default()))
}

fn lock_state() -> std::sync::MutexGuard<'static, LogState> {
    state().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn launch_id_value() -> &'static str {
    static LAUNCH_ID: OnceLock<String> = OnceLock::new();
    LAUNCH_ID.get_or_init(|| {
        let id = uuid_v4_string().replace('-', "");
        id.chars().take(12).collect()
    })
}

pub fn launch_id() -> String {
    launch_id_value().to_string()
}

fn app_version() -> String {
    if crate::release::pr_preview_launcher::child_session().is_some() { return crate::release::pr_preview_launcher::host_identity().0; }
    std::env::var("KIMI_DESKTOP_VERSION")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| crate::app::identity::native_desktop_version().to_string())
}

fn app_is_packaged() -> bool {
    if crate::release::pr_preview_launcher::child_session().is_some() { return crate::release::pr_preview_launcher::host_identity().1; }
    std::env::var("KIMI_DESKTOP_PACKAGED")
        .map(|value| value == "true")
        .unwrap_or(!cfg!(debug_assertions))
}

pub fn launch_channel() -> String {
    let mut guard = lock_state();
    if let Some(channel) = &guard.channel {
        return channel.clone();
    }
    let channel = release_channel_name(&app_version(), app_is_packaged()).to_string();
    guard.channel = Some(channel.clone());
    channel
}

pub fn recent_log_lines() -> Vec<String> {
    lock_state().recent_lines.iter().cloned().collect()
}

pub fn logs_dir() -> String {
    kimi_home().join("logs").to_string_lossy().to_string()
}

pub fn default_main_log_path() -> String {
    kimi_home()
        .join("logs")
        .join(MAIN_LOG_FILE)
        .to_string_lossy()
        .to_string()
}

pub fn add_diagnostic_root(root: &str) {
    let mut guard = lock_state();
    if !guard
        .remembered_diagnostic_roots
        .iter()
        .any(|existing| existing == root)
    {
        guard.remembered_diagnostic_roots.push(root.to_string());
    }
}

pub fn diagnostic_roots() -> Vec<String> {
    let guard = lock_state();
    let mut roots = Vec::new();
    let base = logs_dir();
    roots.push(base);
    for root in &guard.remembered_diagnostic_roots {
        if !roots.iter().any(|existing| existing == root) {
            roots.push(root.clone());
        }
    }
    roots
}

fn home_dir() -> String {
    std::env::var("USERPROFILE")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var("HOME").ok().filter(|value| !value.is_empty()))
        .unwrap_or_default()
}

pub fn tildify(path: &str) -> String {
    let home = home_dir();
    if home.is_empty() || !path.starts_with(&home) {
        return path.to_string();
    }
    let rest = &path[home.len()..];
    if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') {
        format!("~{rest}")
    } else {
        path.to_string()
    }
}

pub fn uptime_ms() -> f64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as f64
}

pub fn redact_url_for_log(raw: &str) -> String {
    if raw.starts_with("data:") {
        return "data:(inline page)".to_string();
    }
    match url::Url::parse(raw) {
        Ok(mut url) => {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => raw
            .split(['?', '#'])
            .next()
            .unwrap_or(raw)
            .to_string(),
    }
}

fn rename_replace(from: &Path, to: &Path) {
    if !from.exists() {
        return;
    }
    let _ = fs::remove_file(to);
    let _ = fs::rename(from, to);
}

pub fn rotate_log_files(path: &str) {
    let base = Path::new(path);
    for index in (1..MAX_ROTATED_LOGS).rev() {
        let from = format!("{path}.{index}");
        let to = format!("{path}.{}", index + 1);
        rename_replace(Path::new(&from), Path::new(&to));
    }
    rename_replace(base, Path::new(&format!("{path}.1")));
}

fn rotate_if_oversized(path: &str) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            rotate_log_files(path);
        }
    }
}

pub fn init_main_logging(path: &str) {
    let mut failed = false;
    let mut parent_string = String::new();
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            parent_string = parent.to_string_lossy().to_string();
            if fs::create_dir_all(parent).is_err() {
                failed = true;
            }
        }
    }
    let mut size = 0u64;
    if !failed {
        rotate_if_oversized(path);
        if let Ok(meta) = fs::metadata(path) {
            size = meta.len();
        }
    }
    {
        let mut guard = lock_state();
        if failed {
            guard.log_file_path = None;
        } else {
            guard.log_file_path = Some(path.to_string());
            guard.log_file_bytes = size;
            if !parent_string.is_empty() {
                if !guard
                    .remembered_diagnostic_roots
                    .iter()
                    .any(|existing| existing == &parent_string)
                {
                    guard
                        .remembered_diagnostic_roots
                        .push(parent_string.clone());
                }
            }
        }
    }
    install_crash_guards();
}

fn format_iso_ms(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let hour = second_of_day / 3600;
    let minute = (second_of_day % 3600) / 60;
    let second = second_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn level_label(level: &str) -> &'static str {
    match level {
        "info" => "INFO",
        "warn" => "WARN",
        "error" => "ERROR",
        _ => "INFO",
    }
}

fn truncate_utf16(text: &str, max_units: usize) -> String {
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

fn rotate_after_growth(path: &str, guard: &mut LogState) {
    let actual = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    if actual > MAX_LOG_BYTES {
        rotate_log_files(path);
        guard.log_file_bytes = 0;
    } else {
        guard.log_file_bytes = actual;
    }
}

fn format_error(error: &str) -> String {
    error.to_string()
}

fn emit_line(guard: &mut LogState, level: &str, source: &str, message: &str) {
    emit_line_locked(guard, level, source, message);
}

fn emit_line_locked(guard: &mut LogState, level: &str, source: &str, message: &str) {
    let timestamp_ms = now_ms() as i64;
    let line = format!(
        "{} {}  [{}] {}\n",
        format_iso_ms(timestamp_ms),
        level_label(level),
        source,
        message
    );
    let recent = if line.encode_utf16().count() > 2000 {
        format!("{}…\n", truncate_utf16(&line, 2000))
    } else {
        line.clone()
    };
    guard.recent_lines.push_back(recent);
    while guard.recent_lines.len() > RECENT_LINES {
        guard.recent_lines.pop_front();
    }
    guard.last_line_written = false;
    if let Some(path) = guard.log_file_path.clone() {
        let written = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if written.is_ok() {
            guard.last_line_written = true;
            guard.log_file_bytes += line.len() as u64;
            if guard.log_file_bytes > MAX_LOG_BYTES {
                rotate_after_growth(&path, guard);
            }
        }
    }
    if !guard.console_mirror {
        return;
    }
    let result = if level == "info" {
        let mut out = std::io::stdout();
        out.write_all(line.as_bytes()).and_then(|_| out.flush())
    } else {
        let mut err = std::io::stderr();
        err.write_all(line.as_bytes()).and_then(|_| err.flush())
    };
    if result.is_err() {
        guard.console_mirror = false;
    }
}

fn flush_repeats_locked(guard: &mut LogState) {
    let Some(repeat) = guard.repeat.as_mut() else {
        return;
    };
    repeat.timer_pending = false;
    if repeat.count == 0 {
        return;
    }
    let count = repeat.count;
    let level = repeat.level.clone();
    let source = repeat.source.clone();
    repeat.count = 0;
    let suffix = if count == 1 { "" } else { "s" };
    let message = format!("previous line repeated {count} more time{suffix}");
    emit_line_locked(guard, &level, &source, &message);
}

pub fn flush_repeats() {
    let mut guard = lock_state();
    let generation = guard
        .repeat
        .as_ref()
        .map(|repeat| repeat.generation)
        .unwrap_or(0);
    flush_repeats_locked(&mut guard);
    if let Some(repeat) = guard.repeat.as_mut() {
        if repeat.count == 0 && !repeat.timer_pending && repeat.generation == generation {
            // keep the repeat window state until the next line or expiry
        }
    }
}

fn schedule_repeat_flush(delay_ms: u64, generation: u64) {
    std::thread::spawn(move || {
        if delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        let mut guard = lock_state();
        let matches = guard
            .repeat
            .as_ref()
            .is_some_and(|repeat| repeat.generation == generation && repeat.timer_pending);
        if matches {
            flush_repeats_locked(&mut guard);
        }
    });
}

fn main_log_source() -> String {
    format!("m{}", std::process::id())
}

pub fn write_log(level: &str, message: &str, source: &str) {
    let mut guard = lock_state();
    let key = format!("{level}\u{0000}{source}\u{0000}{message}");
    let now = now_ms();
    if let Some(repeat) = guard.repeat.as_ref() {
        if repeat.key == key && now.saturating_sub(repeat.first_at) < REPEAT_WINDOW_MS {
            let generation = repeat.generation;
            let first_at = repeat.first_at;
            let timer_pending = repeat.timer_pending;
            let repeat = guard.repeat.as_mut().unwrap();
            repeat.count += 1;
            guard.last_line_written = true;
            if !timer_pending {
                let repeat = guard.repeat.as_mut().unwrap();
                repeat.timer_pending = true;
                let delay = (first_at + REPEAT_WINDOW_MS).saturating_sub(now);
                schedule_repeat_flush(delay, generation);
            }
            return;
        }
    }
    flush_repeats_locked(&mut guard);
    guard.repeat_generation += 1;
    let generation = guard.repeat_generation;
    guard.repeat = Some(RepeatInternal {
        key,
        level: level.to_string(),
        source: source.to_string(),
        first_at: now,
        count: 0,
        timer_pending: false,
        generation,
    });
    emit_line_locked(&mut guard, level, source, message);
}

pub fn warn(message: &str) {
    let source = main_log_source();
    write_log("warn", message, &source);
}

pub fn error(message: &str, error: Option<&str>) {
    let source = main_log_source();
    match error {
        Some(error) => write_log("error", &format!("{message}  {error}"), &source),
        None => write_log("error", message, &source),
    }
}

pub fn log_info(message: &str) {
    let source = main_log_source();
    write_log("info", message, &source);
}

pub fn add_startup_listener(listener: StartupListener) -> u64 {
    let mut guard = lock_state();
    let id = guard.next_listener_id;
    guard.next_listener_id += 1;
    guard.startup_listeners.push((id, listener));
    id
}

pub fn remove_startup_listener(id: u64) {
    let mut guard = lock_state();
    guard.startup_listeners.retain(|(listener_id, _)| *listener_id != id);
}

pub fn on_startup_step<F>(listener: F) -> Box<dyn Fn() + Send + Sync>
where
    F: Fn(&StartupStep) + Send + Sync + 'static,
{
    let id = add_startup_listener(Arc::new(listener));
    Box::new(move || remove_startup_listener(id))
}

pub fn startup_timeline() -> Vec<StartupStep> {
    lock_state().startup_timeline.iter().cloned().collect()
}

pub fn log_startup(step: &str, details: Option<&str>) {
    let entry = StartupStep {
        step: step.to_string(),
        atMs: uptime_ms(),
        details: details.unwrap_or("").to_string(),
    };
    {
        let mut guard = lock_state();
        if step == "window-created" {
            guard.main_window_created = true;
        }
    }
    let detail_suffix = if details.is_some_and(|value| !value.is_empty()) {
        format!(" {}", details.unwrap_or(""))
    } else {
        String::new()
    };
    log_info(&format!(
        "[startup] {} at=+{}ms{}",
        entry.step,
        entry.atMs as i64,
        detail_suffix
    ));
    let listeners: Vec<StartupListener> = {
        let mut guard = lock_state();
        guard.startup_timeline.push_back(entry.clone());
        while guard.startup_timeline.len() > MAX_TIMELINE_STEPS {
            guard.startup_timeline.pop_front();
        }
        guard
            .startup_listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect()
    };
    for listener in listeners {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            listener(&entry);
        }));
        if let Err(payload) = result {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                (*text).to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown".to_string()
            };
            warn(&format!("[startup] listener failed: {message}"));
        }
    }
}

pub fn system_version() -> String {
    std::env::var("KIMI_SYSTEM_VERSION").unwrap_or_default()
}

pub fn log_launch_banner() {
    let version = app_version();
    let channel = launch_channel();
    let launch = launch_id();
    let platform = std::env::consts::OS;
    let os = format!("{platform} {} (kernel {})", system_version(), platform);
    let arch = std::env::consts::ARCH;
    let electron = std::env::var("KIMI_ELECTRON_VERSION").unwrap_or_default();
    let chrome = std::env::var("KIMI_CHROME_VERSION").unwrap_or_default();
    let cpus = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    let cpu_model = std::env::var("KIMI_CPU_MODEL")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let mem = std::env::var("KIMI_TOTAL_MEM_MB")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let log_path = lock_state()
        .log_file_path
        .clone()
        .unwrap_or_else(default_main_log_path);
    log_info(&format!(
        "[launch] version={version} channel={channel} launch={launch} os={os} arch={arch} electron={electron} chrome={chrome} cpus={cpus} cpu_model=\"{cpu_model}\" mem={mem}MB log={}",
        tildify(&log_path)
    ));
}

pub fn is_undici_stream_close_race(error: Option<&JsError>) -> bool {
    let Some(error) = error else {
        return false;
    };
    error.code.as_deref() == Some("ERR_INVALID_STATE")
        && error.message.contains("ReadableStream is already closed")
}

pub fn set_uncaught_error_notice(notice: Option<UncaughtErrorNotice>) {
    lock_state().uncaught_error_notice = notice;
}

fn format_js_error(error: &JsError) -> String {
    error
        .stack
        .clone()
        .filter(|stack| !stack.is_empty())
        .unwrap_or_else(|| error.message.clone())
}

pub fn uncaught_error_report(error: &JsError) -> UncaughtErrorReport {
    let locale = std::env::var("KIMI_DESKTOP_LOCALE")
        .unwrap_or_else(|_| "en-US".to_string())
        .to_lowercase();
    let zh = locale.starts_with("zh");
    let title = if zh {
        "应用发生内部错误".to_string()
    } else {
        "A JavaScript error occurred in the main process".to_string()
    };
    let guard = lock_state();
    let log_path = guard.log_file_path.clone();
    let shown_path = log_path.as_ref().map(|path| {
        if !Path::new(path).exists() {
            format!("{path}.1")
        } else {
            path.clone()
        }
    });
    let log_line = match shown_path {
        None => {
            if zh {
                "\n\n（日志文件不可用）".to_string()
            } else {
                "\n\n(log file unavailable)".to_string()
            }
        }
        Some(_) if !guard.last_line_written => {
            if zh {
                "\n\n（日志写入失败，本次错误可能未被记录）".to_string()
            } else {
                "\n\n(log write failed; this error may not be recorded)".to_string()
            }
        }
        Some(path) => {
            if zh {
                format!("\n\n日志文件：{path}")
            } else {
                format!("\n\nLog file: {path}")
            }
        }
    };
    UncaughtErrorReport {
        title,
        detail: format!("{}{log_line}", format_js_error(error)),
    }
}

static ERROR_BOX_CALLS: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();

fn error_box_calls_internal() -> &'static Mutex<Vec<(String, String)>> {
    ERROR_BOX_CALLS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn error_box_calls() -> Vec<(String, String)> {
    error_box_calls_internal()
        .lock()
        .map(|calls| calls.clone())
        .unwrap_or_default()
}

pub fn clear_error_box_calls() {
    if let Ok(mut calls) = error_box_calls_internal().lock() {
        calls.clear();
    }
}

pub fn surface_uncaught(error: &JsError) {
    let (main_window_created, notice, already_surfaced) = {
        let guard = lock_state();
        (
            guard.main_window_created,
            guard.uncaught_error_notice.clone(),
            guard.uncaught_error_surfaced,
        )
    };
    if already_surfaced || (main_window_created && notice.is_none()) {
        return;
    }
    lock_state().uncaught_error_surfaced = true;
    let report = uncaught_error_report(error);
    if main_window_created {
        if let Some(notice) = notice {
            notice(&report);
        }
    } else {
        error_box_calls_internal()
            .lock()
            .map(|mut calls| calls.push((report.title.clone(), report.detail.clone())))
            .ok();
    }
}

fn crash_properties(kind: &str, error: &JsError, fingerprint: &str, top_frame: Option<&str>) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("process".to_string(), json!("main"));
    map.insert("kind".to_string(), json!(kind));
    if !error.name.is_empty() {
        map.insert("error_name".to_string(), json!(error.name));
    }
    map.insert("app_uptime_ms".to_string(), json!(uptime_ms().round() as i64));
    map.insert("fingerprint".to_string(), json!(fingerprint));
    if let Some(top_frame) = top_frame {
        map.insert("top_frame".to_string(), json!(top_frame));
    }
    Value::Object(map)
}

pub fn handle_uncaught_exception(error: &JsError) {
    if is_undici_stream_close_race(Some(error)) {
        warn("ignored benign undici stream-close race (aborted fetch body)");
        return;
    }
    let signature = signature_of(&SignatureValue::Error {
        name: error.name.clone(),
        message: error.message.clone(),
        stack: error.stack.clone(),
    });
    self::error(
        &format!("uncaughtException fingerprint={}", signature.fingerprint),
        Some(&format_js_error(error)),
    );
    track_desktop_event(
        "app_crashed",
        crash_properties(
            "uncaught_exception",
            error,
            &signature.fingerprint,
            signature.top_frame.as_deref(),
        ),
    );
    surface_uncaught(error);
}

pub fn handle_unhandled_rejection(error: &JsError) {
    if is_undici_stream_close_race(Some(error)) {
        warn("ignored benign undici stream-close race (aborted fetch body)");
        return;
    }
    let signature = if error.name.is_empty() {
        signature_of(&SignatureValue::Other {
            type_name: "string".to_string(),
            message: error.message.clone(),
        })
    } else {
        signature_of(&SignatureValue::Error {
            name: error.name.clone(),
            message: error.message.clone(),
            stack: error.stack.clone(),
        })
    };
    self::error(
        &format!("unhandledRejection fingerprint={}", signature.fingerprint),
        Some(&format_js_error(error)),
    );
    let mut props = crash_properties(
        "unhandled_rejection",
        error,
        &signature.fingerprint,
        signature.top_frame.as_deref(),
    );
    if let Some(object) = props.as_object_mut() {
        if error.name.is_empty() {
            object.remove("error_name");
        }
    }
    track_desktop_event("app_crashed", props);
    surface_uncaught(error);
}

pub fn install_crash_guards() {
    {
        let mut guard = lock_state();
        if guard.guards_installed { return; }
        guard.guards_installed = true;
    }
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let message = panic.payload().downcast_ref::<&str>().copied().or_else(|| panic.payload().downcast_ref::<String>().map(String::as_str)).unwrap_or("Rust panic");
            let location = panic.location().map(|location| format!("{}:{}:{}", location.file(), location.line(), location.column()));
            let (path, recent) = state().try_lock().map(|state| (state.log_file_path.clone(), state.recent_lines.iter().cloned().collect::<Vec<_>>())).unwrap_or_default();
            let root = path.as_deref().and_then(|path| Path::new(path).parent()).map(Path::to_path_buf).unwrap_or_else(|| Path::new(&logs_dir()).to_path_buf());
            let incident = json!({"kind":"rust-panic", "pid":std::process::id(), "message":message, "location":location, "backtrace":std::backtrace::Backtrace::force_capture().to_string()});
            let _ = crate::diagnostics::incidents::write_incident(&root.join(INCIDENTS_DIR), "rust-panic", &incident, &recent);
            if let Ok(mut launch) = crate::app::launch_state::launch_state().try_lock() {
                if let Some(launch) = launch.as_mut() {
                    launch.main_exception = true;
                    let record = json!({"launchId":launch.launch_id,"pid":launch.pid,"version":launch.version,"startedAt":launch.started_at,"updatedAt":now_ms(),"stage":launch.stage,"cleanExit":false,"rendererGone":launch.renderer_gone,"mainException":true});
                    let _ = crate::app::atomic_json::write_atomic_json_sync(&crate::app::launch_state::launch_state_path(), &record);
                }
            }
            previous(panic);
        }));
    });
}

pub fn launchId() -> String {
    launch_id()
}
pub fn launchChannel() -> String {
    launch_channel()
}
pub fn recentLogLines() -> Vec<String> {
    recent_log_lines()
}
pub fn logsDir() -> String {
    logs_dir()
}
pub fn defaultMainLogPath() -> String {
    default_main_log_path()
}
pub fn addDiagnosticRoot(root: &str) {
    add_diagnostic_root(root)
}
pub fn diagnosticRoots() -> Vec<String> {
    diagnostic_roots()
}
pub fn tildify_path(path: &str) -> String {
    tildify(path)
}
pub fn uptimeMs() -> f64 {
    uptime_ms()
}
pub fn redactUrlForLog(raw: &str) -> String {
    redact_url_for_log(raw)
}
pub fn rotateLogFiles(path: &str) {
    rotate_log_files(path)
}
pub fn initMainLogging(path: &str) {
    init_main_logging(path)
}
pub fn writeLog(level: &str, message: &str, source: &str) {
    write_log(level, message, source)
}
pub fn onStartupStep<F>(listener: F) -> Box<dyn Fn() + Send + Sync>
where
    F: Fn(&StartupStep) + Send + Sync + 'static,
{
    on_startup_step(listener)
}
pub fn startupTimeline() -> Vec<StartupStep> {
    startup_timeline()
}
pub fn logStartup(step: &str, details: Option<&str>) {
    log_startup(step, details)
}
pub fn systemVersion() -> String {
    system_version()
}
pub fn logLaunchBanner() {
    log_launch_banner()
}
pub fn isUndiciStreamCloseRace(error: Option<&JsError>) -> bool {
    is_undici_stream_close_race(error)
}
pub fn setUncaughtErrorNotice(notice: Option<UncaughtErrorNotice>) {
    set_uncaught_error_notice(notice)
}
pub fn installCrashGuards() {
    install_crash_guards()
}
pub fn tildify_fn(path: &str) -> String {
    tildify(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_log() -> String {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let unique = format!(
            "kimi-log-test-{}-{}-{}",
            std::process::id(),
            now_ms(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = fs::create_dir_all(&dir);
        dir.join(MAIN_LOG_FILE).to_string_lossy().to_string()
    }

    #[core::prelude::v1::test]
    fn redacts_urls_and_tildifies_home() {
        assert_eq!(
            redact_url_for_log("http://user:pass@127.0.0.1:58627/api/v1?x=1#frag"),
            "http://127.0.0.1:58627/api/v1"
        );
        assert_eq!(
            redact_url_for_log("app://renderer/index.html?kimi_desktop=1#token=secret"),
            "app://renderer/index.html"
        );
        assert_eq!(redact_url_for_log("not a url?x=1#f"), "not a url");
        assert_eq!(
            redact_url_for_log("data:text/html;charset=utf-8,%3Ch1%3Eboom%3C%2Fh1%3E"),
            "data:(inline page)"
        );
        let home = home_dir();
        if !home.is_empty() {
            assert_eq!(tildify(&format!("{home}/.kimi-code/logs")), "~/.kimi-code/logs");
            assert_eq!(tildify(&home), "~");
            assert_eq!(tildify(&format!("{home}-other/logs")), format!("{home}-other/logs"));
        }
        assert_eq!(tildify("/var/log/system.log"), "/var/log/system.log");
    }

    #[core::prelude::v1::test]
    fn formats_launch_and_matches_undici_race() {
        let id = launch_id();
        assert_eq!(id.len(), 12);
        assert!(id.chars().all(|ch| ch.is_ascii_hexdigit()));
        let error = JsError::new("TypeError", "Invalid state: ReadableStream is already closed")
            .with_code("ERR_INVALID_STATE");
        assert!(is_undici_stream_close_race(Some(&error)));
        assert!(!is_undici_stream_close_race(Some(&JsError::new(
            "Error",
            "Invalid state: ReadableStream is already closed"
        ))));
        assert!(!is_undici_stream_close_race(Some(&JsError::new(
            "Error",
            "boom"
        ))));
        assert!(!is_undici_stream_close_race(None));
    }

    #[core::prelude::v1::test]
    fn writes_rotates_and_folds_repeated_lines() {
        let path = temp_log();
        let _ = fs::write(&path, "x".repeat(6 * 1024 * 1024));
        init_main_logging(&path);
        assert!(Path::new(&format!("{path}.1")).exists());
        log_info("hello main");
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("INFO  [m"));
        assert!(content.contains("hello main"));
        flush_repeats();
        warn("same failure");
        warn("same failure");
        warn("same failure");
        log_info("different line");
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("previous line repeated 2 more times"));
        assert!(content.contains("different line"));
        let roots = diagnostic_roots();
        assert_eq!(roots[0], logs_dir());
        let _ = fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[core::prelude::v1::test]
    fn startup_listeners_timeline_and_errors_are_isolated() {
        let path = temp_log();
        init_main_logging(&path);
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_slot = seen.clone();
        let stop_failing = on_startup_step(|_| panic!("listener broke"));
        let stop = on_startup_step(move |entry| {
            seen_slot
                .lock()
                .unwrap()
                .push(format!("{}:{}", entry.step, entry.details));
        });
        log_startup("boot-sessions", None);
        log_startup("connect-failed", Some("stage=load_url"));
        stop();
        stop_failing();
        log_startup("ui-ready", None);
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec!["boot-sessions:", "connect-failed:stage=load_url"]
        );
        let timeline = startup_timeline();
        let tail: Vec<&str> = timeline
            .iter()
            .rev()
            .take(3)
            .map(|entry| entry.step.as_str())
            .collect();
        assert!(tail.contains(&"boot-sessions"));
        assert!(tail.contains(&"connect-failed"));
        assert!(tail.contains(&"ui-ready"));
        assert!(recent_log_lines()
            .join("")
            .contains("[startup] listener failed: listener broke"));
        let _ = fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[core::prelude::v1::test]
    fn crash_surface_and_notice_fire_once() {
        clear_error_box_calls();
        {
            let mut guard = lock_state();
            guard.main_window_created = false;
            guard.uncaught_error_surfaced = false;
            guard.uncaught_error_notice = None;
        }
        let startup_error = JsError::new("Error", "startup broke");
        let report = uncaught_error_report(&startup_error);
        surface_uncaught(&startup_error);
        surface_uncaught(&JsError::new("Error", "startup broke again"));
        let calls = error_box_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, report.title);
        assert!(calls[0].1.contains("startup broke"));

        {
            let mut guard = lock_state();
            guard.main_window_created = true;
            guard.uncaught_error_surfaced = false;
        }
        clear_error_box_calls();
        surface_uncaught(&JsError::new("Error", "quietly logged"));
        assert!(error_box_calls().is_empty());
        let noticed: Arc<Mutex<Vec<UncaughtErrorReport>>> = Arc::new(Mutex::new(Vec::new()));
        let noticed_slot = noticed.clone();
        set_uncaught_error_notice(Some(Arc::new(move |report| {
            noticed_slot.lock().unwrap().push(report.clone());
        })));
        surface_uncaught(&JsError::new("Error", "noticed"));
        surface_uncaught(&JsError::new("Error", "not noticed again"));
        let noticed = noticed.lock().unwrap().clone();
        assert_eq!(noticed.len(), 1);
        assert!(noticed[0].detail.contains("noticed"));
        assert!(error_box_calls().is_empty());
        set_uncaught_error_notice(None);
    }
}
