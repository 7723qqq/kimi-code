// Launch-state tracking: apps/desktop/src/main/app/launch-state.ts + lifecycle markers.

#[derive(Clone)]
struct LaunchRecord {
    launch_id: String,
    pid: u32,
    version: String,
    started_at: i64,
    updated_at: i64,
    stage: String,
    clean_exit: bool,
    renderer_gone: bool,
    main_exception: bool,
}

fn launch_channel_name() -> &'static str {
    let version = env!("CARGO_PKG_VERSION");
    if version.contains("-canary.") {
        "canary"
    } else if version.contains("-preview.") {
        "preview"
    } else {
        "stable"
    }
}

fn launch_state_path() -> PathBuf {
    telemetry_logs_dir().join(format!("desktop-launch-{}.json", launch_channel_name()))
}

fn evaluate_previous_launch(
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
fn process_alive(pid: u32) -> bool {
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
fn process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if unsafe { kill(pid as i32, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc_eperm())
}

#[cfg(unix)]
fn libc_eperm() -> i32 {
    1
}

#[cfg(not(any(windows, unix)))]
fn process_alive(_pid: u32) -> bool {
    false
}

fn launch_state() -> &'static std::sync::Mutex<Option<LaunchRecord>> {
    static STATE: OnceLock<std::sync::Mutex<Option<LaunchRecord>>> = OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(None))
}

fn launch_persist_locked(current: &mut LaunchRecord) {
    current.updated_at = telemetry_now_ms();
    let text = json!({
        "launchId": current.launch_id,
        "pid": current.pid,
        "version": current.version,
        "startedAt": current.started_at,
        "updatedAt": current.updated_at,
        "stage": current.stage,
        "cleanExit": current.clean_exit,
        "rendererGone": current.renderer_gone,
        "mainException": current.main_exception,
    })
    .to_string();
    let _ = std::fs::write(launch_state_path(), text);
}

fn launch_update(f: impl FnOnce(&mut LaunchRecord)) {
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

fn mark_renderer_gone() {
    launch_update(|r| r.renderer_gone = true);
}

fn mark_quit_started() {
    launch_update(|r| r.stage = "quitting".to_string());
}

fn mark_clean_exit() {
    launch_update(|r| {
        r.stage = "quit".to_string();
        r.clean_exit = true;
    });
}

fn start_launch_tracking() {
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
        evaluate_previous_launch(previous.as_ref(), env!("CARGO_PKG_VERSION"), std::process::id(), &process_alive)
    {
        track_desktop_event("previous_launch_abnormal", abnormal);
    }
    let now = telemetry_now_ms();
    let uptime_ms = telemetry_process_start().elapsed().as_millis() as i64;
    let current = LaunchRecord {
        // diagnostics/log.ts:28 launchId = uuid-no-dash.slice(0, 12).
        launch_id: uuid_v4_string().replace('-', "")[..12].to_string(),
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").to_string(),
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
    std::thread::spawn(move || loop {
        std::thread::sleep(LAUNCH_HEARTBEAT_INTERVAL);
        launch_update(|_| {});
    });
}

fn launch_pending_slot() -> &'static std::sync::Mutex<Option<(bool, Option<String>)>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<(bool, Option<String>)>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}
#[derive(Clone)]
struct LaunchRecord {
    launch_id: String,
    pid: u32,
    version: String,
    started_at: i64,
    updated_at: i64,
    stage: String,
    clean_exit: bool,
    renderer_gone: bool,
    main_exception: bool,
}

fn launch_channel_name() -> &'static str {
    let version = env!("CARGO_PKG_VERSION");
    if version.contains("-canary.") {
        "canary"
    } else if version.contains("-preview.") {
        "preview"
    } else {
        "stable"
    }
}

fn launch_state_path() -> PathBuf {
    telemetry_logs_dir().join(format!("desktop-launch-{}.json", launch_channel_name()))
}

fn evaluate_previous_launch(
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
fn process_alive(pid: u32) -> bool {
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
fn process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if unsafe { kill(pid as i32, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc_eperm())
}

#[cfg(unix)]
fn libc_eperm() -> i32 {
    1
}

#[cfg(not(any(windows, unix)))]
fn process_alive(_pid: u32) -> bool {
    false
}

fn launch_state() -> &'static std::sync::Mutex<Option<LaunchRecord>> {
    static STATE: OnceLock<std::sync::Mutex<Option<LaunchRecord>>> = OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(None))
}

fn launch_persist_locked(current: &mut LaunchRecord) {
    current.updated_at = telemetry_now_ms();
    let text = json!({
        "launchId": current.launch_id,
        "pid": current.pid,
        "version": current.version,
        "startedAt": current.started_at,
        "updatedAt": current.updated_at,
        "stage": current.stage,
        "cleanExit": current.clean_exit,
        "rendererGone": current.renderer_gone,
        "mainException": current.main_exception,
    })
    .to_string();
    let _ = std::fs::write(launch_state_path(), text);
}

fn launch_update(f: impl FnOnce(&mut LaunchRecord)) {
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

fn mark_renderer_gone() {
    launch_update(|r| r.renderer_gone = true);
}

fn mark_quit_started() {
    launch_update(|r| r.stage = "quitting".to_string());
}

fn mark_clean_exit() {
    launch_update(|r| {
        r.stage = "quit".to_string();
        r.clean_exit = true;
    });
}

fn start_launch_tracking() {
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
        evaluate_previous_launch(previous.as_ref(), env!("CARGO_PKG_VERSION"), std::process::id(), &process_alive)
    {
        track_desktop_event("previous_launch_abnormal", abnormal);
    }
    let now = telemetry_now_ms();
    let uptime_ms = telemetry_process_start().elapsed().as_millis() as i64;
    let current = LaunchRecord {
        // diagnostics/log.ts:28 launchId = uuid-no-dash.slice(0, 12).
        launch_id: uuid_v4_string().replace('-', "")[..12].to_string(),
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").to_string(),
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
    std::thread::spawn(move || loop {
        std::thread::sleep(LAUNCH_HEARTBEAT_INTERVAL);
        launch_update(|_| {});
    });
}

fn launch_pending_slot() -> &'static std::sync::Mutex<Option<(bool, Option<String>)>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<(bool, Option<String>)>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}
