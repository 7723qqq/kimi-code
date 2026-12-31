use super::{incidents, log, log_retention, system_metrics, track};
use gpui_kit::*;
use serde_json::{json, Value};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct Worker { stop: mpsc::Sender<()>, thread: std::thread::JoinHandle<()> }
static WINDOW_COUNT: AtomicU64 = AtomicU64::new(0);
static UI_HEARTBEAT_MS: AtomicU64 = AtomicU64::new(0);
static SESSION_COUNT: AtomicU64 = AtomicU64::new(u64::MAX);

fn worker() -> &'static Mutex<Option<Worker>> {
    static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(None))
}
fn snapshot_slot() -> &'static Mutex<Value> {
    static SNAPSHOT: OnceLock<Mutex<Value>> = OnceLock::new();
    SNAPSHOT.get_or_init(|| Mutex::new(Value::Null))
}

pub fn snapshot() -> Value { snapshot_slot().lock().unwrap_or_else(|error| error.into_inner()).clone() }
pub fn window_count() -> u64 { WINDOW_COUNT.load(Ordering::Acquire) }
pub fn record_session_count(count: usize) { SESSION_COUNT.store(count as u64, Ordering::Release); }
pub fn session_count() -> Option<u64> { let count = SESSION_COUNT.load(Ordering::Acquire); (count != u64::MAX).then_some(count) }

pub fn start() -> Result<(), String> {
    let mut slot = worker().lock().map_err(|_| "Native diagnostics state poisoned")?;
    if slot.is_some() { return Ok(()); }
    let (stop, receiver) = mpsc::channel();
    let thread = std::thread::Builder::new().name("desktop-native-diagnostics".into()).spawn(move || {
        let started = Instant::now();
        let mut next_health = started + Duration::from_millis(super::collector::HEALTH_FIRST_SAMPLE_MS as u64);
        let mut next_prune = started + Duration::from_millis(log_retention::FIRST_PRUNE_DELAY_MS as u64);
        let mut incident_counts = std::collections::HashMap::new();
        let mut stalled = false;
        while matches!(receiver.recv_timeout(Duration::from_secs(1)), Err(mpsc::RecvTimeoutError::Timeout)) {
            let now = Instant::now();
            if now >= next_health {
                let memory = system_metrics::phys_memory_bytes();
                log::log_info(&format!("[health] runtime=gpui uptime_ms={} rss_bytes={:?} free_mem_bytes={:?} windows={}", log::uptime_ms() as u64, system_metrics::process_rss_bytes(), memory.map(|memory| memory.0), window_count()));
                next_health = now + Duration::from_millis(super::collector::HEALTH_INTERVAL_MS as u64);
            }
            if now >= next_prune {
                let roots = log::diagnostic_roots().into_iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
                let removed = log_retention::prune_diagnostic_files(track::telemetry_now_ms(), &roots, log::MAIN_LOG_FILE, log::INCIDENTS_DIR, log::CRASH_DUMPS_DIR);
                if removed > 0 { log::log_info(&format!("[diagnostics] pruned {removed} expired files")); }
                next_prune = now + Duration::from_millis(log_retention::PRUNE_INTERVAL_MS as u64);
            }
            let heartbeat = UI_HEARTBEAT_MS.load(Ordering::Acquire);
            let elapsed = (log::uptime_ms().max(0.0) as u64).saturating_sub(heartbeat);
            let is_stalled = if heartbeat == 0 { started.elapsed() >= Duration::from_secs(10) } else { window_count() > 0 && elapsed >= 10_000 };
            if is_stalled && !stalled {
                use crate::window::white_screen_watchdog::{incident_allowed, SuspectKind};
                let kind = if heartbeat == 0 { SuspectKind::StartupStalled } else { SuspectKind::Unresponsive };
                if incident_allowed(&mut incident_counts, kind) {
                    let payload = json!({"kind":kind.as_str(),"runtime":"gpui","pid":std::process::id(),"launchId":log::launch_id(),"channel":log::launch_channel(),"version":crate::release::pr_preview_launcher::host_identity().0,"uptimeMs":log::uptime_ms(),"lastUiHeartbeatMs":heartbeat,"window":snapshot(),"rssBytes":system_metrics::process_rss_bytes()});
                    match incidents::write_incident(&std::path::Path::new(&log::logs_dir()).join(log::INCIDENTS_DIR), kind.incident_name(), &payload, &log::recent_log_lines()) {
                        Ok(path) => log::warn(&format!("[native-watchdog] {} incident={}", kind.as_str(), log::tildify(&path.to_string_lossy()))),
                        Err(error) => log::warn(&format!("[native-watchdog] incident write failed: {error}")),
                    }
                }
            }
            if stalled && !is_stalled { log::log_info("[native-watchdog] UI heartbeat recovered"); }
            stalled = is_stalled;
        }
    }).map_err(|error| error.to_string())?;
    *slot = Some(Worker { stop, thread });
    Ok(())
}

pub fn attach(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    fn record(window: &Window, cx: &App) {
        let bounds = window.bounds();
        let next = json!({"windowId":format!("{:?}",window.window_handle().window_id()),"bounds":{"x":f32::from(bounds.origin.x),"y":f32::from(bounds.origin.y),"width":f32::from(bounds.size.width),"height":f32::from(bounds.size.height)},"scaleFactor":window.scale_factor(),"active":window.is_window_active(),"gpu":window.gpu_specs()});
        *snapshot_slot().lock().unwrap_or_else(|error| error.into_inner()) = next;
        WINDOW_COUNT.store(cx.windows().len() as u64, Ordering::Release);
        UI_HEARTBEAT_MS.store((log::uptime_ms().max(0.0) as u64).max(1), Ordering::Release);
    }
    record(window, cx);
    log::log_info(&format!("[env] runtime=gpui platform={} arch={} window={}", std::env::consts::OS, std::env::consts::ARCH, snapshot()));
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if handle.update(cx, |_, window, cx| record(window, cx)).is_err() { break; }
        }
        WINDOW_COUNT.store(0, Ordering::Release);
    }).detach();
}

pub fn shutdown() -> Result<(), String> {
    let worker = worker().lock().map_err(|_| "Native diagnostics state poisoned")?.take();
    if let Some(worker) = worker { let _ = worker.stop.send(()); worker.thread.join().map_err(|_| "Native diagnostics worker panicked")?; }
    WINDOW_COUNT.store(0, Ordering::Release);
    SESSION_COUNT.store(u64::MAX, Ordering::Release);
    Ok(())
}
