//! Port of `apps/desktop/src/backend/diagnostics/telemetry.ts` (151 lines).
//! Full port: days-since-install cache, consent check, super properties,
//! telemetry wiring with cloud appender and once-only shutdown racing timeout.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use super::track::{get_runtime_locale, set_desktop_track_impl};

pub const TS_SOURCE: &str = "apps/desktop/src/backend/diagnostics/telemetry.ts";
pub const TS_LINES: usize = 151;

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
pub const DESKTOP_PRODUCT_NAME: &str = "kimi-code-desktop";
pub const DESKTOP_UI_MODE: &str = "desktop";

#[derive(Clone)]
pub struct DesktopTelemetryHandle {
    pub shutdown: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Default)]
pub struct DesktopTelemetryIdentity {
    pub device_id: String,
    pub theme: Option<String>,
    pub launch_id: Option<String>,
    pub release_channel: Option<String>,
    pub locale: Option<String>,
    pub first_launch: Option<bool>,
    pub on_first_launch: Option<Arc<dyn Fn() + Send + Sync>>,
}

pub struct CloudAppenderOptions {
    pub device_id: String,
    pub app_name: String,
    pub ui_mode: String,
    pub get_access_token: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

pub struct CloudTrackEvent<'a> {
    pub event: &'a str,
    pub session_id: Option<&'a str>,
    pub properties: Value,
}

pub trait CloudAppender: Send + Sync {
    fn track(&self, event: CloudTrackEvent<'_>);
    fn start_periodic_flush(&self);
    fn stop_periodic_flush(&self);
    fn retry_disk_events(&self) -> Result<(), String>;
}

/// The subset of the agent-core `Scope` / accessors telemetry wiring uses.
pub trait TelemetryCore: Send + Sync {
    fn config_ready(&self) -> Result<(), String>;
    fn config_get(&self, key: &str) -> Result<Value, String>;
    fn create_cloud_appender(&self, options: CloudAppenderOptions) -> Arc<dyn CloudAppender>;
    fn oauth_cached_access_token(&self) -> Option<String>;
    fn telemetry_add_appender(&self, appender: Arc<dyn CloudAppender>);
    fn telemetry_track2(&self, event: &str, properties: Option<&Value>);
    fn telemetry_shutdown(&self);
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

fn resolve_kimi_home() -> std::path::PathBuf {
    if let Ok(home) = std::env::var("KIMI_CODE_HOME") {
        if !home.is_empty() {
            return std::path::PathBuf::from(home);
        }
    }
    let os_home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    os_home.join(".kimi-code")
}

/// Unix millis of the file's birth time (`statSync().birthtimeMs`).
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

pub fn resetDaysSinceInstallCacheForTests() {
    *days_cache().lock().unwrap() = None;
}

pub fn reset_days_since_install_cache_for_tests() {
    resetDaysSinceInstallCacheForTests();
}

fn with_super_properties(
    identity: &DesktopTelemetryIdentity,
    properties: Option<&Value>,
) -> Value {
    let mut injected = Map::new();
    injected.insert(
        "app_uptime_ms".into(),
        Value::from(process_uptime_ms().round()),
    );
        injected.insert(
        "theme".into(),
        Value::String(identity.theme.clone().unwrap_or_else(|| "light".into())),
    );
    injected.insert(
        "launch_id".into(),
        Value::String(identity.launch_id.clone().unwrap_or_default()),
    );
    injected.insert(
        "release_channel".into(),
        Value::String(identity.release_channel.clone().unwrap_or_default()),
    );
    if let Some(days) = read_days_since_install() {
        injected.insert("days_since_install".into(), json!(days));
    }
    let locale = identity.locale.clone().or_else(get_runtime_locale);
    if let Some(locale) = locale {
        injected.insert("locale".into(), Value::String(locale));
    }
    if let Some(properties) = properties.and_then(Value::as_object) {
        for (key, value) in properties {
            injected.insert(key.clone(), value.clone());
        }
    }
    Value::Object(injected)
}

pub fn isTelemetryConsentEnabled(config_value: &Value, env_value: Option<&str>) -> bool {
    if let Some(env_value) = env_value {
        let normalized = env_value.trim().to_lowercase();
        if matches!(normalized.as_str(), "1" | "true" | "t" | "yes" | "y") {
            return false;
        }
    }
    config_value != &Value::Bool(false)
}

struct OnceShutdown {
    done: bool,
    result: Option<bool>,
}

fn race_timeout(core: Arc<dyn TelemetryCore>, timeout_ms: u64) -> Result<(), String> {
    let (sender, receiver) = std::sync::mpsc::channel::<Result<(), String>>();
    let handle = std::thread::Builder::new()
        .name("telemetry-shutdown".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                core.telemetry_shutdown();
            }));
            let _ = sender.send(if result.is_ok() { Ok(()) } else { Err("shutdown panicked".into()) });
        });
    match handle {
        Ok(_) => {
            let _ = receiver.recv_timeout(Duration::from_millis(timeout_ms));
            Ok(())
        }
        Err(_) => Ok(()),
    }
}

pub fn wireDesktopTelemetry(
    core: Arc<dyn TelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wire_desktop_telemetry_inner(core.clone(), identity.clone())
    }));
    match result {
        Ok(handle) => handle,
        Err(_) => {
            eprintln!("[kimi-desktop] telemetry wiring failed");
            None
        }
    }
}

pub fn wire_desktop_telemetry(
    core: Arc<dyn TelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    wireDesktopTelemetry(core, identity)
}

fn wire_desktop_telemetry_inner(
    core: Arc<dyn TelemetryCore>,
    identity: DesktopTelemetryIdentity,
) -> Option<DesktopTelemetryHandle> {
    if core.config_ready().is_err() {
        eprintln!("[kimi-desktop] telemetry wiring failed");
        return None;
    }
    let config_value = core.config_get("telemetry").unwrap_or(Value::Null);
    let env_value = std::env::var(DISABLE_ENV).ok();
    if !isTelemetryConsentEnabled(&config_value, env_value.as_deref()) {
        return None;
    }
    let started_at = now_ms();
    let token_core = core.clone();
    let appender = core.create_cloud_appender(CloudAppenderOptions {
        device_id: identity.device_id.clone(),
        app_name: DESKTOP_PRODUCT_NAME.to_string(),
        ui_mode: DESKTOP_UI_MODE.to_string(),
        get_access_token: Arc::new(move || token_core.oauth_cached_access_token()),
    });
    core.telemetry_add_appender(appender.clone());
    let track_appender = appender.clone();
    let track_identity = identity.clone();
    set_desktop_track_impl(Some(Arc::new(move |event: &str, properties: Option<&Value>| {
        let mut event_properties: Option<Map<String, Value>> =
            properties.and_then(Value::as_object).cloned();
        let mut session_id: Option<String> = None;
        if let Some(map) = event_properties.as_mut() {
            if let Some(value) = map.remove("session_id") {
                if let Some(text) = value.as_str() {
                    session_id = Some(text.to_string());
                }
            }
        }
        let filtered = event_properties.map(Value::Object);
        let properties = with_super_properties(&track_identity, filtered.as_ref());
        track_appender.track(CloudTrackEvent {
            event,
            session_id: session_id.as_deref(),
            properties,
        });
    })));
    appender.start_periodic_flush();
    let _ = appender.retry_disk_events();
    if identity.first_launch == Some(true) {
        core.telemetry_track2("first_launch", None);
        if let Some(callback) = &identity.on_first_launch {
            callback();
        }
    }

    let shutdown_state = Arc::new(Mutex::new(OnceShutdown { done: false, result: None }));
    let shutdown_core = core.clone();
    let shutdown_appender = appender.clone();
    let shutdown_state_inner = shutdown_state.clone();
    let started_at_copy = started_at;
    let shutdown = Arc::new(move || {
        {
            let mut state = shutdown_state.lock().unwrap();
            if state.done {
                return;
            }
            state.done = true;
        }
        let duration = now_ms() - started_at_copy;
        shutdown_core.telemetry_track2("exit", Some(&json!({"duration_ms": duration})));
        shutdown_appender.stop_periodic_flush();
        let _ = race_timeout(shutdown_core.clone(), SHUTDOWN_TIMEOUT_MS);
        set_desktop_track_impl(None);
        let mut state = shutdown_state_inner.lock().unwrap();
        state.result = Some(true);
    });
    Some(DesktopTelemetryHandle { shutdown })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeAppender {
        events: Arc<Mutex<Vec<(String, Option<String>, Value)>>>,
        started: Arc<AtomicUsize>,
        stopped: Arc<AtomicUsize>,
        retried: Arc<AtomicUsize>,
    }

    impl CloudAppender for FakeAppender {
        fn track(&self, event: CloudTrackEvent<'_>) {
            self.events.lock().unwrap().push((
                event.event.to_string(),
                event.session_id.map(str::to_string),
                event.properties,
            ));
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
        config_ready_ok: bool,
        config_value: Value,
        appender: Arc<FakeAppender>,
        track2: Arc<Mutex<Vec<(String, Option<Value>)>>>,
        shutdowns: Arc<AtomicUsize>,
    }

    impl TelemetryCore for FakeCore {
        fn config_ready(&self) -> Result<(), String> {
            if self.config_ready_ok { Ok(()) } else { Err("not ready".into()) }
        }
        fn config_get(&self, key: &str) -> Result<Value, String> {
            if let Some(object) = self.config_value.as_object() {
                if let Some(value) = object.get(key) {
                    return Ok(value.clone());
                }
            }
            Ok(self.config_value.clone())
        }
        fn create_cloud_appender(&self, _options: CloudAppenderOptions) -> Arc<dyn CloudAppender> {
            self.appender.clone()
        }
        fn oauth_cached_access_token(&self) -> Option<String> {
            None
        }
        fn telemetry_add_appender(&self, _appender: Arc<dyn CloudAppender>) {}
        fn telemetry_track2(&self, event: &str, properties: Option<&Value>) {
            self.track2.lock().unwrap().push((event.to_string(), properties.cloned()));
        }
        fn telemetry_shutdown(&self) {
            self.shutdowns.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn fake_core(config: Value) -> (Arc<FakeCore>, Arc<Mutex<Vec<(String, Option<String>, Value)>>>, Arc<AtomicUsize>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let appender = Arc::new(FakeAppender {
            events: events.clone(),
            started: Arc::new(AtomicUsize::new(0)),
            stopped: Arc::new(AtomicUsize::new(0)),
            retried: Arc::new(AtomicUsize::new(0)),
        });
        let core = Arc::new(FakeCore {
            config_ready_ok: true,
            config_value: config,
            appender,
            track2: Arc::new(Mutex::new(Vec::new())),
            shutdowns: Arc::new(AtomicUsize::new(0)),
        });
        let shutdowns = core.shutdowns.clone();
        (core, events, shutdowns)
    }

    #[core::prelude::v1::test]
    fn days_and_consent_helpers() {
        assert_eq!(days_since(0.0, DAY_MS * 3.5), 3.0);
        assert_eq!(days_since(1000.0, 500.0), 0.0);
        assert!(!isTelemetryConsentEnabled(&json!(false), None));
        assert!(!isTelemetryConsentEnabled(&json!(true), Some(" Yes ")));
        assert!(isTelemetryConsentEnabled(&json!(true), Some("0")));
        assert!(isTelemetryConsentEnabled(&Value::Null, None));
        assert!(isTelemetryConsentEnabled(&json!("off"), None));
    }

    #[core::prelude::v1::test]
    fn telemetry_wires_tracks_replays_and_shuts_down_once() {
        let _guard = crate::apps::desktop::src::backend::diagnostics::track::test_lock();
        crate::apps::desktop::src::backend::diagnostics::track::set_desktop_track_impl(None);
        reset_days_since_install_cache_for_tests();
        let (core, events, shutdowns) = fake_core(json!({"telemetry": true}));
        let first_launch_calls = Arc::new(AtomicUsize::new(0));
        let calls = first_launch_calls.clone();
        let identity = DesktopTelemetryIdentity {
            device_id: "dev1".into(),
            theme: Some("dark".into()),
            launch_id: Some("launch1".into()),
            release_channel: Some("stable".into()),
            locale: Some("zh-CN".into()),
            first_launch: Some(true),
            on_first_launch: Some(Arc::new(move || {
                calls.fetch_add(1, Ordering::SeqCst);
            })),
        };
        let handle = wireDesktopTelemetry(core.clone(), identity).expect("wired");
        assert_eq!(first_launch_calls.load(Ordering::SeqCst), 1);
        assert_eq!(core.appender.started.load(Ordering::SeqCst), 1);
        assert_eq!(core.appender.retried.load(Ordering::SeqCst), 1);
        assert!(core.track2.lock().unwrap().iter().any(|(e, _)| e == "first_launch"));

        super::super::track::try_send_desktop_event(
            "clicked",
            Some(&json!({"session_id": "s1", "button": "ok"})),
        );
        let recorded = events.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "clicked");
        assert_eq!(recorded[0].1.as_deref(), Some("s1"));
        assert_eq!(recorded[0].2["button"], "ok");
        assert_eq!(recorded[0].2["theme"], "dark");
        assert_eq!(recorded[0].2["launch_id"], "launch1");
        assert_eq!(recorded[0].2["release_channel"], "stable");
        assert_eq!(recorded[0].2["locale"], "zh-CN");
        assert!(recorded[0].2.get("session_id").is_none());

        (handle.shutdown)();
        (handle.shutdown)();
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
        assert_eq!(core.appender.stopped.load(Ordering::SeqCst), 1);
        let exit_events: Vec<_> = core
            .track2
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == "exit")
            .cloned()
            .collect();
        assert_eq!(exit_events.len(), 1);
        assert!(exit_events[0].1.as_ref().unwrap().get("duration_ms").is_some());
    }

    #[core::prelude::v1::test]
    fn consent_disabled_and_not_ready_return_none() {
        let _guard = crate::apps::desktop::src::backend::diagnostics::track::test_lock();
        let (core, _, _) = fake_core(json!({"telemetry": false}));
        assert!(wireDesktopTelemetry(core, DesktopTelemetryIdentity { device_id: "d".into(), ..Default::default() }).is_none());
        let (core2, _, _) = fake_core(json!({"telemetry": true}));
        // Not-ready core variant.
        let appender = core2.appender.clone();
        let not_ready = Arc::new(FakeCore {
            config_ready_ok: false,
            config_value: json!(true),
            appender,
            track2: core2.track2.clone(),
            shutdowns: core2.shutdowns.clone(),
        });
        assert!(wireDesktopTelemetry(not_ready, DesktopTelemetryIdentity { device_id: "d".into(), ..Default::default() }).is_none());
    }
}