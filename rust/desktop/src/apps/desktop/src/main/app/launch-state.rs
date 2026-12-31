//! Ported from apps/desktop/src/main/app/launch-state.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::*;

// --- launch-state (app/launch-state.ts) ---

#[derive(Clone)]
pub struct LaunchRecord {
    pub launch_id: String,
    pub pid: u32,
    pub version: String,
    pub started_at: i64,
    pub updated_at: i64,
    pub stage: String,
    pub clean_exit: bool,
    pub renderer_gone: bool,
    pub main_exception: bool,
}

struct LaunchWorker {
    stop: std::sync::mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
    listener: u64,
}

fn launch_worker() -> &'static std::sync::Mutex<Option<LaunchWorker>> {
    static WORKER: OnceLock<std::sync::Mutex<Option<LaunchWorker>>> = OnceLock::new();
    WORKER.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn stop_launch_tracking() -> Result<(), String> {
    let worker = launch_worker().lock().map_err(|_| "Launch heartbeat state poisoned")?.take();
    if let Some(worker) = worker {
        crate::diagnostics::log::remove_startup_listener(worker.listener);
        let _ = worker.stop.send(());
        worker.thread.join().map_err(|_| "Launch heartbeat thread panicked")?;
    }
    Ok(())
}


pub fn mark_quit_started() {
    launch_update(|r| r.stage = "quitting".to_string());
}

pub fn mark_clean_exit() {
    launch_update(|r| {
        r.stage = "quit".to_string();
        r.clean_exit = true;
    });
}

pub const LAUNCH_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5 * 60);

pub fn launch_channel_name() -> &'static str {
    static CHANNEL: OnceLock<String> = OnceLock::new();
    CHANNEL.get_or_init(crate::diagnostics::log::launch_channel)
}

pub fn launch_state_path() -> PathBuf {
    telemetry_logs_dir().join(format!("desktop-launch-{}.json", launch_channel_name()))
}

// app/launch-state.ts:28-38 asLaunchRecord type gate.

pub fn parse_launch_record(value: &Value) -> Option<LaunchRecord> {
    let obj = value.as_object()?;
    let strings_ok = ["launchId", "version", "stage"]
        .iter()
        .all(|k| obj.get(*k).map(|v| v.is_string()).unwrap_or(false));
    let numbers_ok = ["pid", "startedAt", "updatedAt"].iter().all(|k| {
        obj.get(*k)
            .and_then(Value::as_f64)
            .map(|n| n.is_finite())
            .unwrap_or(false)
    });
    let flags_ok = ["cleanExit", "rendererGone", "mainException"]
        .iter()
        .all(|k| obj.get(*k).map(|v| v.is_boolean()).unwrap_or(false));
    if !strings_ok || !numbers_ok || !flags_ok {
        return None;
    }
    Some(LaunchRecord {
        launch_id: obj["launchId"].as_str()?.to_string(),
        pid: obj["pid"].as_u64()? as u32,
        version: obj["version"].as_str()?.to_string(),
        started_at: obj["startedAt"].as_i64()?,
        updated_at: obj["updatedAt"].as_i64()?,
        stage: obj["stage"].as_str()?.to_string(),
        clean_exit: obj["cleanExit"].as_bool()?,
        renderer_gone: obj["rendererGone"].as_bool()?,
        main_exception: obj["mainException"].as_bool()?,
    })
}

// app/launch-state.ts:40-55 evaluatePreviousLaunch.

pub fn evaluate_previous_launch(
    previous: Option<&LaunchRecord>,
    current_version: &str,
    current_pid: u32,
    is_process_alive: &dyn Fn(u32) -> bool,
) -> Option<Value> {
    let previous = previous?;
    if previous.clean_exit {
        return None;
    }
    if previous.pid != current_pid && is_process_alive(previous.pid) {
        return None;
    }
    Some(json!({
        "last_stage": previous.stage,
        "uptime_ms": (previous.updated_at - previous.started_at).max(0),
        "version_changed": previous.version != current_version,
        "renderer_gone": previous.renderer_gone,
        "main_exception": previous.main_exception,
        "previous_launch_id": previous.launch_id,
    }))
}

#[cfg(windows)]
pub fn process_alive(pid: u32) -> bool {
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetExitCodeProcess(handle: isize, code: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle == 0 {
        return false;
    }
    let mut code: u32 = 0;
    let ok = unsafe { GetExitCodeProcess(handle, &mut code) != 0 };
    unsafe {
        CloseHandle(handle);
    }
    ok && code == STILL_ACTIVE
}

#[cfg(unix)]
pub fn process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if unsafe { kill(pid as i32, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc_eperm())
}

#[cfg(unix)]
pub fn libc_eperm() -> i32 {
    1
}

#[cfg(not(any(windows, unix)))]
pub fn process_alive(_pid: u32) -> bool {
    false
}

pub fn launch_state() -> &'static std::sync::Mutex<Option<LaunchRecord>> {
    static STATE: OnceLock<std::sync::Mutex<Option<LaunchRecord>>> = OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn launch_persist_locked(current: &mut LaunchRecord) {
    current.updated_at = telemetry_now_ms();
    let record = json!({
        "launchId": current.launch_id,
        "pid": current.pid,
        "version": current.version,
        "startedAt": current.started_at,
        "updatedAt": current.updated_at,
        "stage": current.stage,
        "cleanExit": current.clean_exit,
        "rendererGone": current.renderer_gone,
        "mainException": current.main_exception,
    });
    if let Err(error) = crate::app::atomic_json::write_atomic_json_sync(&launch_state_path(), &record) { crate::diagnostics::log::warn(&format!("Could not persist desktop launch state: {error}")); }
}

pub fn launch_update(f: impl FnOnce(&mut LaunchRecord)) {
    let mut guard = launch_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(current) = guard.as_mut() {
        if current.clean_exit {
            return;
        }
        f(current);
        launch_persist_locked(current);
    }
}

pub fn mark_renderer_gone() {
    launch_update(|r| r.renderer_gone = true);
}

pub fn as_launch_record(value: &Value) -> Option<LaunchRecord> {
    parse_launch_record(value)
}

pub fn read_launch_record(path: &Path) -> Option<LaunchRecord> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| as_launch_record(&v))
}

pub fn persist() {
    let mut guard = launch_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(current) = guard.as_mut() {
        launch_persist_locked(current);
    }
}

pub fn update(change: impl FnOnce(&mut LaunchRecord)) {
    launch_update(change);
}



pub fn start_launch_tracking() {
    let mut worker = launch_worker().lock().unwrap_or_else(|error| error.into_inner());
    if worker.is_some() { return; }
    {
        let guard = launch_state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_some() {
            return;
        }
    }
    let path = launch_state_path();
    let previous = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| parse_launch_record(&v));
    if let Some(abnormal) =
        evaluate_previous_launch(previous.as_ref(), crate::release::pr_preview_launcher::host_identity().0.as_str(), std::process::id(), &process_alive)
    {
        track_desktop_event("previous_launch_abnormal", abnormal);
    }
    let now = telemetry_now_ms();
    let uptime_ms = telemetry_process_start().elapsed().as_millis() as i64;
    let current = LaunchRecord {
        launch_id: crate::diagnostics::log::launch_id(),
        pid: std::process::id(),
        version: crate::release::pr_preview_launcher::host_identity().0,
        started_at: now - uptime_ms,
        updated_at: now,
        stage: "launched".to_string(),
        clean_exit: false,
        renderer_gone: false,
        main_exception: false,
    };
    if std::fs::create_dir_all(telemetry_logs_dir()).is_err() {
        return;
    }
    {
        let mut guard = launch_state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(current);
        if let Some(rec) = guard.as_mut() {
            launch_persist_locked(rec);
        }
    }
    let listener = crate::diagnostics::log::add_startup_listener(std::sync::Arc::new(|entry| {
        launch_update(|record| {
            if record.stage != "quitting" { record.stage = entry.step.clone(); }
        });
    }));
    let (stop, receiver) = std::sync::mpsc::channel();
    match std::thread::Builder::new().name("desktop-launch-heartbeat".into()).spawn(move || {
        while matches!(receiver.recv_timeout(LAUNCH_HEARTBEAT_INTERVAL), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
            launch_update(|_| {});
        }
    }) {
        Ok(thread) => *worker = Some(LaunchWorker { stop, thread, listener }),
        Err(error) => {
            crate::diagnostics::log::remove_startup_listener(listener);
            crate::diagnostics::log::warn(&format!("Could not start launch heartbeat: {error}"));
        }
    }
}

// --- updater (release/updater.ts, release-channel.ts, canary.ts,
// update-rollout.ts, server/region.ts feed segment) ---
// The packaged TS build polls the generic feed {cdnBase}/desktop/
// {channel}.yml through electron-updater, gates staged rollouts by
// SHA256(deviceId:version) bucket, downloads to a temp file, verifies the
// feed sha512, and quitAndInstalls silently. Preview builds get no updater
// at all (updater.ts initAutoUpdater). The region derivation reuses the
// telemetry_endpoint carrier (env oauth host, else the <home>/region
// marker); the TS refreshServerRegion oauth round-trip has no Rust carrier
// at startup, so no late feed recheck is armed.
