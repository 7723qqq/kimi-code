//! Port of `apps/desktop/src/main/diagnostics/track.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TELEMETRY_MAX_PENDING: usize = 200;

pub const TELEMETRY_FLUSH_THRESHOLD: usize = 50;

pub const TELEMETRY_FLUSH_INTERVAL: Duration = Duration::from_secs(30);

pub fn telemetry_process_start() -> std::time::Instant {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    *START.get_or_init(std::time::Instant::now)
}

pub fn uuid_v4_string() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex = |bytes: &[u8]| bytes.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        hex(&b[0..4]),
        hex(&b[4..6]),
        hex(&b[6..8]),
        hex(&b[8..10]),
        hex(&b[10..16])
    )
}

pub fn telemetry_pending_path() -> PathBuf {
    telemetry_logs_dir().join("telemetry-pending.json")
}

// backend/diagnostics/telemetry.ts:77-80 isTelemetryConsentEnabled plus
// kap services/telemetry.ts:25-32: config `telemetry === false` or env
// KIMI_DISABLE_TELEMETRY in {1,true,t,yes,y} (trimmed, case-insensitive)
// disables. The config carrier here is a top-level `telemetry = false`
// line in config.toml (the settings toggle writes it through kap).

pub fn telemetry_consent_enabled() -> bool {
    if let Ok(v) = std::env::var("KIMI_DISABLE_TELEMETRY") {
        if matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "t" | "yes" | "y"
        ) {
            return false;
        }
    }
    if let Ok(text) = std::fs::read_to_string(kimi_home().join("config.toml")) {
        for line in text.lines() {
            let line = line.trim();
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "telemetry" && value.trim() == "false" {
                    return false;
                }
            }
        }
    }
    true
}

// packages/oauth/src/region.ts:77,87 profiles + resolver: env oauth host
// matched against the two profile oauthHosts (unmatched env host falls back
// to mainland-cn), else the <home>/region marker, else mainland-cn. The
// login-host / default-slot steps of the TS chain need the TS config oauth
// ref and are not carried (no Rust carrier at startup).

pub fn telemetry_endpoint() -> &'static str {
    let env_host = std::env::var("KIMI_CODE_OAUTH_HOST")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok().filter(|v| !v.is_empty()));
    let global = match env_host {
        Some(host) => host.trim().trim_end_matches('/') == "https://auth.kimi.ai",
        None => std::fs::read_to_string(kimi_home().join("region"))
            .map(|v| v.trim() == "global")
            .unwrap_or(false),
    };
    if global {
        "https://telemetry-logs.kimi.ai/v1/event"
    } else {
        "https://telemetry-logs.kimi.com/v1/event"
    }
}

pub struct TelemetryPendingEvent {
    pub event: String,
    pub properties: Value,
}

pub struct TelemetryState {
    pub pending: std::collections::VecDeque<TelemetryPendingEvent>,
    pub sender_ready: bool,
    pub persist: bool,
}

pub fn telemetry_state() -> &'static std::sync::Mutex<TelemetryState> {
    static STATE: OnceLock<std::sync::Mutex<TelemetryState>> = OnceLock::new();
    STATE.get_or_init(|| {
        std::sync::Mutex::new(TelemetryState {
            pending: std::collections::VecDeque::new(),
            sender_ready: false,
            persist: false,
        })
    })
}

pub fn telemetry_lock() -> std::sync::MutexGuard<'static, TelemetryState> {
    telemetry_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn telemetry_persist_locked(state: &TelemetryState) {
    if !state.persist {
        return;
    }
    let _ = std::fs::create_dir_all(telemetry_logs_dir());
    let arr: Vec<Value> = state
        .pending
        .iter()
        .map(|e| json!({ "event": e.event, "properties": e.properties }))
        .collect();
    if let Err(error) = crate::app::atomic_json::write_atomic_json_sync(&telemetry_pending_path(), &Value::Array(arr)) {
        crate::diagnostics::log::warn(&format!("Could not persist desktop telemetry: {error}"));
    }
}

enum TelemetryCommand { Flush, Shutdown }

struct TelemetryWorker {
    sender: std::sync::mpsc::SyncSender<TelemetryCommand>,
    thread: std::thread::JoinHandle<()>,
}

fn telemetry_worker() -> &'static std::sync::Mutex<Option<TelemetryWorker>> {
    static WORKER: OnceLock<std::sync::Mutex<Option<TelemetryWorker>>> = OnceLock::new();
    WORKER.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn telemetry_flush_async() {
    let worker = telemetry_worker().lock().unwrap_or_else(|error| error.into_inner());
    if let Some(worker) = worker.as_ref() { let _ = worker.sender.try_send(TelemetryCommand::Flush); }
}

pub fn shutdown_telemetry_slice() -> Result<(), String> {
    stop_desktop_system_metrics();
    let launch = crate::app::launch_state::stop_launch_tracking();
    let worker = telemetry_worker().lock().map_err(|_| "Telemetry worker state poisoned")?.take();
    let mut result = Ok(());
    if let Some(worker) = worker {
        let _ = worker.sender.send(TelemetryCommand::Shutdown);
        result = worker.thread.join().map_err(|_| "Desktop telemetry worker panicked".to_string());
    }
    {
        let mut state = telemetry_lock();
        telemetry_persist_locked(&state);
        state.sender_ready = false;
    }
    launch.and(result)
}

// cloudTransport.ts buildPayload/flattenEvent/applyServerPrefix (323-356)
// + cloudAppender.ts track enrichment (116-132) and the backend super
// properties (backend telemetry.ts:63-75,63: app_uptime_ms injected,
// properties win). Only primitive property values survive; nested values
// are flattened as property_<key>, nulls dropped.

pub fn telemetry_cloud_payload(batch: &[TelemetryPendingEvent]) -> Value {
    let device_id = kimi_device_id();
    let uptime_ms = telemetry_process_start().elapsed().as_millis() as i64;
    let events: Vec<Value> = batch
        .iter()
        .map(|e| {
            let mut props = serde_json::Map::new();
            props.insert("app_uptime_ms".to_string(), json!(uptime_ms));
            if let Value::Object(obj) = &e.properties {
                for (k, v) in obj {
                    props.insert(k.clone(), v.clone());
                }
            }
            let mut session_id: Option<String> = None;
            let mut out = serde_json::Map::new();
            out.insert(
                "event_id".to_string(),
                json!(uuid_v4_string().replace('-', "")),
            );
            out.insert("device_id".to_string(), json!(device_id));
            if let Some(sid) = props.get("session_id").and_then(Value::as_str) {
                session_id = Some(sid.to_string());
            }
            if let Some(sid) = &session_id {
                out.insert("session_id".to_string(), json!(sid));
            }
            let name = if e.event.is_empty() || e.event.starts_with("kfc_") {
                e.event.clone()
            } else {
                format!("kfc_{}", e.event)
            };
            out.insert("event".to_string(), json!(name));
            out.insert(
                "timestamp".to_string(),
                json!(telemetry_now_ms() as f64 / 1000.0),
            );
            for (k, v) in &props {
                if k == "session_id" {
                    continue;
                }
                match v {
                    Value::String(_) | Value::Bool(_) => {
                        out.insert(format!("property_{k}"), v.clone());
                    }
                    Value::Number(n) => {
                        if n.as_f64().map(|f| f.is_finite()).unwrap_or(false) {
                            out.insert(format!("property_{k}"), v.clone());
                        }
                    }
                    _ => {}
                }
            }
            out.insert(
                "context_app_name".to_string(),
                json!("kimi-code-desktop"),
            );
            out.insert("context_ui_mode".to_string(), json!("desktop"));
            Value::Object(out)
        })
        .collect();
    json!({
        "user_id": format!("kfc_device_id_{device_id}"),
        "events": events,
    })
}

pub fn telemetry_flush() {
    let batch: Vec<TelemetryPendingEvent> = {
        let mut state = telemetry_lock();
        if !state.sender_ready || state.pending.is_empty() {
            return;
        }
        let mut batch = Vec::new();
        while let Some(e) = state.pending.pop_front() {
            batch.push(e);
        }
        batch
    };
    let payload = telemetry_cloud_payload(&batch);
    let sent = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(crate::diagnostics::telemetry::SHUTDOWN_TIMEOUT_MS))
        .build()
        .and_then(|client| {
            client
                .post(telemetry_endpoint())
                .header("Content-Type", "application/json")
                .body(payload.to_string())
                .send()
        });
    let requeue = match sent {
        Ok(resp) => {
            let status = resp.status().as_u16();
            // cloudTransport handleStatus: >=500/429 transient (retry);
            // other 4xx also lands on disk there and retries until expiry;
            // here non-transient 4xx drops the batch to avoid a poison loop.
            status >= 500 || status == 429
        }
        Err(_) => true,
    };
    if requeue {
        let mut state = telemetry_lock();
        let mut merged: std::collections::VecDeque<TelemetryPendingEvent> =
            batch.into_iter().collect();
        merged.append(&mut state.pending);
        while merged.len() > TELEMETRY_MAX_PENDING { merged.pop_front(); }
        state.pending = merged;
        telemetry_persist_locked(&state);
    } else {
        let state = telemetry_lock();
        telemetry_persist_locked(&state);
    }
}


// --- launch-state (app/launch-state.ts) ---

pub fn telemetry_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}


// packages/oauth/src/identity.ts:43-72 readKimiDeviceId/createKimiDeviceId:
// trimmed non-empty text of <home>/device_id wins; otherwise a randomUUID is
// generated, the home dir created, and the bare id (no newline) written.
// The desktop passes resolveKimiHome() (app/identity.ts:13-21), i.e.
// $KIMI_CODE_HOME or ~/.kimi-code -- the same kimi_home() used here, so TS
// and Rust share one device_id file. Distinct from desktop-client-id above.

pub fn kimi_device_id() -> String {
    static DEVICE_ID: OnceLock<String> = OnceLock::new();
    DEVICE_ID
        .get_or_init(|| {
            let home = kimi_home();
            let path = home.join("device_id");
            if let Ok(text) = std::fs::read_to_string(&path) {
                let id = text.trim();
                if !id.is_empty() {
                    return id.to_string();
                }
            }
            let id = uuid_v4_string();
            let _ = std::fs::create_dir_all(&home);
            let _ = std::fs::write(&path, &id);
#[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            id
        })
        .clone()
}

pub fn telemetry_logs_dir() -> PathBuf {
    kimi_home().join("logs")
}


// backend/diagnostics/telemetry.ts:77-80 isTelemetryConsentEnabled plus
// kap services/telemetry.ts:25-32: config `telemetry === false` or env
// KIMI_DISABLE_TELEMETRY in {1,true,t,yes,y} (trimmed, case-insensitive)
// disables. The config carrier here is a top-level `telemetry = false`
// line in config.toml (the settings toggle writes it through kap).

// packages/oauth/src/region.ts:77,87 profiles + resolver: env oauth host
// matched against the two profile oauthHosts (unmatched env host falls back
// to mainland-cn), else the <home>/region marker, else mainland-cn. The
// login-host / default-slot steps of the TS chain need the TS config oauth
// ref and are not carried (no Rust carrier at startup).

thread_local! {
    static RUNTIME_LOCALE: std::cell::RefCell<String> = std::cell::RefCell::new("en".to_string());
}

pub fn set_runtime_locale(locale: &str) {
    RUNTIME_LOCALE.with(|slot| *slot.borrow_mut() = locale.to_string());
}

pub fn get_runtime_locale() -> String {
    RUNTIME_LOCALE.with(|slot| slot.borrow().clone())
}

pub fn set_desktop_track_impl(sender_ready: bool) {
    telemetry_lock().sender_ready = sender_ready;
}

pub fn try_send_desktop_event(event: &str, properties: Option<Value>) {
    crate::apps::desktop::src::backend::diagnostics::track::try_send_desktop_event(event, properties.as_ref());
}

pub fn track_desktop_event(event: &str, properties: Value) {
    let flush = {
        let mut state = telemetry_lock();
        if state.pending.len() >= TELEMETRY_MAX_PENDING {
            state.pending.pop_front();
        }
        state.pending.push_back(TelemetryPendingEvent {
            event: event.to_string(),
            properties,
        });
        telemetry_persist_locked(&state);
        state.sender_ready && state.pending.len() >= TELEMETRY_FLUSH_THRESHOLD
    };
    if flush {
        telemetry_flush_async();
    }
}



// cloudTransport.ts buildPayload/flattenEvent/applyServerPrefix (323-356)
// + cloudAppender.ts track enrichment (116-132) and the backend super
// properties (backend telemetry.ts:63-75,63: app_uptime_ms injected,
// properties win). Only primitive property values survive; nested values
// are flattened as property_<key>, nulls dropped.

pub fn init_telemetry_slice() {
    static INITED: AtomicBool = AtomicBool::new(false);
    if INITED.swap(true, Ordering::SeqCst) {
        return;
    }
    let consent = telemetry_consent_enabled();
    if consent { let _ = kimi_device_id(); }
    {
        let mut state = telemetry_lock();
        state.sender_ready = consent;
        state.persist = consent;
        if consent {
            if let Ok(text) = std::fs::read_to_string(telemetry_pending_path()) {
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&text) {
                    for item in arr {
                        let event = item
                            .get("event")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if event.is_empty() {
                            continue;
                        }
                        let properties = item
                            .get("properties")
                            .cloned()
                            .unwrap_or(Value::Object(serde_json::Map::new()));
                        if state.pending.len() >= TELEMETRY_MAX_PENDING {
                            state.pending.pop_front();
                        }
                        state.pending.push_back(TelemetryPendingEvent { event, properties });
                    }
                }
            }
        }
    }
    if consent {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        match std::thread::Builder::new().name("desktop-telemetry".into()).spawn(move || {
            loop {
                match receiver.recv_timeout(TELEMETRY_FLUSH_INTERVAL) {
                    Ok(TelemetryCommand::Shutdown) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(TelemetryCommand::Flush) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => telemetry_flush(),
                }
            }
        }) {
            Ok(thread) => {
                *telemetry_worker().lock().unwrap_or_else(|error| error.into_inner()) = Some(TelemetryWorker { sender, thread });
                telemetry_flush_async();
            }
            Err(error) => crate::diagnostics::log::warn(&format!("Could not start desktop telemetry: {error}")),
        }
        start_system_metrics();
    }
    start_launch_tracking();
}
