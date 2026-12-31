//! Port of `apps/desktop/src/main/diagnostics/telemetry.ts` (177 lines).
//!
//! Main-process desktop telemetry wiring: days-since-install cache, consent check,
//! super-property injection (`app_uptime_ms`, `theme`, `launch_id`, `release_channel`,
//! `days_since_install`, `locale`), first-launch reporting, and idempotent shutdown
//! with timeout racing.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::apps::desktop::src::main::app::ui_state::{
    default_ui_state_file, mark_first_launch_reported, should_report_first_launch,
};
use crate::apps::desktop::src::main::diagnostics::get_runtime_locale;
use crate::apps::desktop::src::main::diagnostics::log::{launch_channel, launch_id};
use crate::apps::desktop::src::shared::identity::{DESKTOP_PRODUCT_NAME, DESKTOP_UI_MODE};

pub const TS_SOURCE: &str = "apps/desktop/src/main/diagnostics/telemetry.ts";
pub const TS_LINES: usize = 177;

pub const TS_FUNCTIONS: &[&str] = &[
    "daysSince",
    "resetDaysSinceInstallCacheForTests",
    "isTelemetryConsentEnabled",
    "wireDesktopTelemetry",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopTelemetryHandle", "interface"),
    ("DesktopTelemetryIdentity", "interface"),
    ("daysSince", "function"),
    ("resetDaysSinceInstallCacheForTests", "function"),
    ("isTelemetryConsentEnabled", "function"),
    ("wireDesktopTelemetry", "function"),
];

pub const SHUTDOWN_TIMEOUT_MS: u64 = 3_000;
pub const DISABLE_ENV: &str = "KIMI_DISABLE_TELEMETRY";
pub const DAY_MS: f64 = 86_400_000.0;
pub const DAYS_SINCE_INSTALL_TTL_MS: f64 = 3_600_000.0;

#[derive(Clone)]
pub struct DesktopTelemetryHandle {
    pub shutdown: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopTelemetryIdentity {
    pub device_id: String,
    pub dark_theme: bool,
    pub ui_state_path: Option<PathBuf>,
}

pub struct MainCloudAppenderOptions {
    pub device_id: String,
    pub app_name: String,
    pub ui_mode: String,
    pub get_access_token: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub get_identity: Arc<dyn Fn() -> Option<Value> + Send + Sync>,
}

pub struct MainCloudTrackEvent<'a> {
    pub event: &'a str,
    pub session_id: Option<&'a str>,
    pub properties: Value,
}

pub trait MainCloudAppender: Send + Sync {
    fn track(&self, event: MainCloudTrackEvent<'_>);
    fn refresh_identity(&self) {}
    fn start_periodic_flush(&self);
    fn stop_periodic_flush(&self);
    fn retry_disk_events(&self) -> Result<(), String>;
}

pub trait MainTelemetryCore: Send + Sync {
    fn config_ready(&self) -> Result<(), String>;
    fn config_get(&self, key: &str) -> Result<Value, String>;
    fn create_cloud_appender(&self, options: MainCloudAppenderOptions) -> Arc<dyn MainCloudAppender>;
    fn oauth_cached_access_token(&self) -> Option<String>;
    fn oauth_telemetry_identity(&self) -> Option<Value> {
        None
    }
    fn telemetry_add_appender(&self, appender: Arc<dyn MainCloudAppender>);
    fn telemetry_track2(&self, event: &str, properties: Option<&Value>);
    fn telemetry_shutdown(&self);
    fn start_system_metrics(&self) {}
    fn stop_system_metrics(&self) {}
}

pub type MainDesktopTrackFn = Arc<dyn Fn(&str, Option<&Value>) + Send + Sync>;

static MAIN_TRACK_IMPL: OnceLock<Mutex<Option<MainDesktopTrackFn>>> = OnceLock::new();

fn main_track_slot() -> &'static Mutex<Option<MainDesktopTrackFn>> {
    MAIN_TRACK_IMPL.get_or_init(|| Mutex::new(None))
}

pub fn set_main_desktop_track_impl(next: Option<MainDesktopTrackFn>) {
    *main_track_slot().lock().unwrap() = next;
}

pub fn dispatch_main_desktop_track(event: &str, properties: Option<&Value>) {
    let handler = main_track_slot().lock().unwrap().clone();
    if let Some(handler) = handler {
        handler(event, properties);
    }
}

pub fn days_since(birthtime_ms: f64, now_ms: f64) -> f64 {
    ((now_ms - birthtime_ms) / DAY_MS).floor().max(0.0)
}

pub fn daysSince(birthtime_ms: f64, now_ms: f64) -> f64 {
    days_since(birthtime_ms, now_ms)
}

struct DaysSinceCache {
    at: f64,
    value: Option<f64>,
}

static DAYS_CACHE: OnceLock<Mutex<Option<DaysSinceCache>>> = OnceLock::new();

fn days_cache() -> &'static Mutex<Option<DaysSinceCache>> {
    DAYS_CACHE.get_or_init(|| Mutex::new(None))
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

fn process_uptime_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn resolve_kimi_home() -> PathBuf {
    if let Ok(home) = std::env::var("KIMI_CODE_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    let os_home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default();
    os_home.join(".kimi-code")
}

fn file_birthtime_ms(path: &std::path::Path) -> Option<f64> {
    let metadata = std::fs::metadata(path).ok()?;
    let created = metadata.created().ok()?;
    created
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis() as f64)
}

fn read_days_since_install() -> Option<f64> {
    let now = now_ms();
    if let Some(cache) = days_cache().lock().unwrap().as_ref() {
        if now - cache.at < DAYS_SINCE_INSTALL_TTL_MS {
            return cache.value;
        }
    }
    let mut value = None;
    let path = resolve_kimi_home().join("device_id");
    if let Some(birthtime_ms) = file_birthtime_ms(&path) {
        if birthtime_ms > 0.0 {
            value = Some(days_since(birthtime_ms, now));
        }
    }
    *days_cache().lock().unwrap() = Some(DaysSinceCache { at: now, value });
    value
}

pub fn reset_days_since_install_cache_for_tests() {
    *days_cache().lock().unwrap() = None;
}

pub fn resetDaysSinceInstallCacheForTests() {
    reset_days_since_install_cache_for_tests();
}

fn with_super_properties(dark_theme: bool, properties: Option<&Value>) -> Value {
    let mut injected = Map::new();
    injected.insert(
        "app_uptime_ms".into(),
        Value::from(process_uptime_ms().round()),
    );
    injected.insert(
        "theme".into(),
        Value::String(if dark_theme { "dark" } else { "light" }.into()),
    );
    injected.insert("launch_id".into(), Value::String(launch_id()));
    injected.insert("release_channel".into(), Value::String(launch_channel()));
    if let Some(days) = read_days_since_install() {
        injected.insert("days_since_install".into(), json!(days));
    }
    if let Some(locale) = get_runtime_locale() {
        injected.insert("locale".into(), Value::String(locale));
    }
    if let Some(properties) = properties.and_then(Value::as_object) {
        for (key, value) in properties {
            injected.insert(key.clone(), value.clone());
        }
    }
    Value::Object(injected)
}

pub fn is_telemetry_consent_enabled(config_value: &Value, env_value: Option<&str>) -> bool {
    if let Some(env_value) = env_value {
        let normalized = env_value.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "1" | "true" | "t" | "yes" | "y") {
            return false;
        }
    }
    config_value != &Value::Bool(false)
}

pub fn isTelemetryConsentEnabled(config_value: &Value, env_value: Option<&str>) -> bool {
    is_telemetry_consent_enabled(config_value, env_value)
}

fn race_timeout(core: Arc<dyn MainTelemetryCore>, timeout_ms: u64) {
    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    let handle = std::thread::Builder::new()
        .name("main-telemetry-shutdown".into())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                core.telemetry_shutdown();
            }));
            let _ = sender.send(());
        });
    if handle.is_ok() {
        let _ = receiver.recv_timeout(Duration::from_millis(timeout_ms));
    }
}

pub fn wire_desktop_telemetry(
    core: Arc<dyn MainTelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wire_desktop_telemetry_inner(core.clone(), identity.clone())
    }));
    match result {
        Ok(handle) => handle,
        Err(_) => None,
    }
}

pub fn wireDesktopTelemetry(
    core: Arc<dyn MainTelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    wire_desktop_telemetry(core, identity)
}

fn wire_desktop_telemetry_inner(
    core: Arc<dyn MainTelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    if core.config_ready().is_err() {
        return None;
    }
    let config_value = core.config_get("telemetry").unwrap_or(Value::Null);
    let env_value = std::env::var(DISABLE_ENV).ok();
    if !is_telemetry_consent_enabled(&config_value, env_value.as_deref()) {
        return None;
    }

    let started_at = now_ms();
    let token_core = core.clone();
    let identity_core = core.clone();
    let appender = core.create_cloud_appender(MainCloudAppenderOptions {
        device_id: identity.device_id.clone(),
        app_name: DESKTOP_PRODUCT_NAME.to_string(),
        ui_mode: DESKTOP_UI_MODE.to_string(),
        get_access_token: Arc::new(move || token_core.oauth_cached_access_token()),
        get_identity: Arc::new(move || identity_core.oauth_telemetry_identity()),
    });
    core.telemetry_add_appender(appender.clone());
    appender.refresh_identity();

    let track_appender = appender.clone();
    let dark_theme = identity.dark_theme;
    set_main_desktop_track_impl(Some(Arc::new(move |event: &str, properties: Option<&Value>| {
        let mut event_properties = properties.and_then(Value::as_object).cloned();
        let mut session_id: Option<String> = None;
        if let Some(map) = event_properties.as_mut() {
            if let Some(value) = map.remove("session_id") {
                if let Some(text) = value.as_str() {
                    session_id = Some(text.to_string());
                }
            }
        }
        let filtered = event_properties.map(Value::Object);
        let merged = with_super_properties(dark_theme, filtered.as_ref());
        track_appender.track(MainCloudTrackEvent {
            event,
            session_id: session_id.as_deref(),
            properties: merged,
        });
    })));

    appender.start_periodic_flush();
    let _ = appender.retry_disk_events();
    core.start_system_metrics();

    let ui_state_path = identity
        .ui_state_path
        .unwrap_or_else(default_ui_state_file);
    if should_report_first_launch(&ui_state_path) {
        core.telemetry_track2("first_launch", None);
        mark_first_launch_reported(&ui_state_path);
    }

    let shutdown_done = Arc::new(Mutex::new(false));
    let shutdown_core = core.clone();
    let shutdown_appender = appender.clone();
    let shutdown = Arc::new(move || {
        {
            let mut done = shutdown_done.lock().unwrap();
            if *done {
                return;
            }
            *done = true;
        }
        shutdown_core.stop_system_metrics();
        let duration = (now_ms() - started_at).max(0.0);
        shutdown_core.telemetry_track2("exit", Some(&json!({ "duration_ms": duration })));
        shutdown_appender.stop_periodic_flush();
        race_timeout(shutdown_core.clone(), SHUTDOWN_TIMEOUT_MS);
        set_main_desktop_track_impl(None);
    });

    Some(DesktopTelemetryHandle { shutdown })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeAppender {
        events: Arc<Mutex<Vec<(String, Option<String>, Value)>>>,
        refreshed: Arc<AtomicUsize>,
        started: Arc<AtomicUsize>,
        stopped: Arc<AtomicUsize>,
        retried: Arc<AtomicUsize>,
    }

    impl MainCloudAppender for FakeAppender {
        fn track(&self, event: MainCloudTrackEvent<'_>) {
            self.events.lock().unwrap().push((
                event.event.to_string(),
                event.session_id.map(str::to_string),
                event.properties,
            ));
        }
        fn refresh_identity(&self) {
            self.refreshed.fetch_add(1, Ordering::SeqCst);
        }
        fn start_periodic_flush(&self) {
            self.started.fetch_add(1, Ordering::SeqCst);
        }
        fn stop_periodic_flush(&self) {
            self.stopped.fetch_add(1, Ordering::SeqCst);
        }
        fn retry_disk_events(&self) -> Result<(), String> {
            self.retried.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    struct FakeCore {
        telemetry_config: Value,
        appender: Arc<FakeAppender>,
        tracked2: Arc<Mutex<Vec<(String, Option<Value>)>>>,
        shutdowns: Arc<AtomicUsize>,
        metrics_started: Arc<AtomicUsize>,
        metrics_stopped: Arc<AtomicUsize>,
    }

    impl MainTelemetryCore for FakeCore {
        fn config_ready(&self) -> Result<(), String> {
            Ok(())
        }
        fn config_get(&self, _key: &str) -> Result<Value, String> {
            Ok(self.telemetry_config.clone())
        }
        fn create_cloud_appender(&self, _options: MainCloudAppenderOptions) -> Arc<dyn MainCloudAppender> {
            self.appender.clone()
        }
        fn oauth_cached_access_token(&self) -> Option<String> {
            Some("tok".into())
        }
        fn telemetry_add_appender(&self, _appender: Arc<dyn MainCloudAppender>) {}
        fn telemetry_track2(&self, event: &str, properties: Option<&Value>) {
            self.tracked2
                .lock()
                .unwrap()
                .push((event.to_string(), properties.cloned()));
        }
        fn telemetry_shutdown(&self) {
            self.shutdowns.fetch_add(1, Ordering::SeqCst);
        }
        fn start_system_metrics(&self) {
            self.metrics_started.fetch_add(1, Ordering::SeqCst);
        }
        fn stop_system_metrics(&self) {
            self.metrics_stopped.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[core::prelude::v1::test]
    fn consent_and_days_since_match_ts_rules() {
        assert_eq!(days_since(1_000.0, 1_000.0 + 2.9 * DAY_MS), 2.0);
        assert_eq!(days_since(5_000.0, 1_000.0), 0.0);
        assert!(is_telemetry_consent_enabled(&Value::Null, None));
        assert!(!is_telemetry_consent_enabled(&Value::Bool(false), None));
        assert!(!is_telemetry_consent_enabled(&Value::Bool(true), Some(" YES ")));
        assert!(is_telemetry_consent_enabled(&Value::Bool(true), Some("0")));
    }

    #[core::prelude::v1::test]
    fn wires_tracks_and_shuts_down_once() {
        let appender = Arc::new(FakeAppender {
            events: Arc::new(Mutex::new(Vec::new())),
            refreshed: Arc::new(AtomicUsize::new(0)),
            started: Arc::new(AtomicUsize::new(0)),
            stopped: Arc::new(AtomicUsize::new(0)),
            retried: Arc::new(AtomicUsize::new(0)),
        });
        let tracked2 = Arc::new(Mutex::new(Vec::new()));
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let metrics_started = Arc::new(AtomicUsize::new(0));
        let metrics_stopped = Arc::new(AtomicUsize::new(0));
        let core = Arc::new(FakeCore {
            telemetry_config: Value::Bool(true),
            appender: appender.clone(),
            tracked2: tracked2.clone(),
            shutdowns: shutdowns.clone(),
            metrics_started: metrics_started.clone(),
            metrics_stopped: metrics_stopped.clone(),
        });

        let ui_state_path = std::env::temp_dir().join(format!(
            "kimi-main-telemetry-test-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&ui_state_path);

        let handle = wire_desktop_telemetry(
            core,
            DesktopTelemetryIdentity {
                device_id: "dev-1".into(),
                dark_theme: true,
                ui_state_path: Some(ui_state_path.clone()),
            },
        )
        .expect("telemetry handle");

        assert_eq!(appender.refreshed.load(Ordering::SeqCst), 1);
        assert_eq!(appender.started.load(Ordering::SeqCst), 1);
        assert_eq!(appender.retried.load(Ordering::SeqCst), 1);
        assert_eq!(metrics_started.load(Ordering::SeqCst), 1);

        dispatch_main_desktop_track(
            "demo_event",
            Some(&json!({ "session_id": "s1", "extra": 42 })),
        );
        {
            let events = appender.events.lock().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].0, "demo_event");
            assert_eq!(events[0].1.as_deref(), Some("s1"));
            assert_eq!(events[0].2.get("theme").and_then(Value::as_str), Some("dark"));
            assert_eq!(events[0].2.get("extra").and_then(Value::as_i64), Some(42));
            assert!(events[0].2.get("session_id").is_none());
        }

        (handle.shutdown)();
        (handle.shutdown)();
        assert_eq!(appender.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(metrics_stopped.load(Ordering::SeqCst), 1);
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
        let t2 = tracked2.lock().unwrap();
        assert_eq!(t2[0].0, "first_launch");
        assert_eq!(t2[1].0, "exit");

        let _ = std::fs::remove_file(&ui_state_path);
    }
}
