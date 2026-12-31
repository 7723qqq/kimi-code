use crate::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, atomic::AtomicUsize};
use std::time::Instant;

const FIXTURE_BYTES: usize = 8 * 1024 * 1024;
const TAB: &str = "native-browser-selftest";

pub fn run(directory: &str) -> std::process::ExitCode {
    #[cfg(not(target_os = "windows"))]
    {
        eprintln!("Native browser selftest requires Windows WebView2");
        std::process::ExitCode::FAILURE
    }
    #[cfg(target_os = "windows")]
    match run_windows(directory) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => { eprintln!("Native browser selftest failed: {error}"); std::process::ExitCode::FAILURE }
    }
}

struct Fixture {
    url: String,
    stopping: Arc<AtomicBool>,
    retry_allowed: Arc<AtomicBool>,
    cookie_failures: Arc<AtomicUsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fixture {
    fn start() -> Result<Self, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        let url = format!("http://{}", listener.local_addr().map_err(|error| error.to_string())?);
        let stopping = Arc::new(AtomicBool::new(false));
        let retry_allowed = Arc::new(AtomicBool::new(false));
        let cookie_failures = Arc::new(AtomicUsize::new(0));
        let stop = stopping.clone();
        let retry = retry_allowed.clone();
        let failures = cookie_failures.clone();
        let thread = std::thread::spawn(move || {
            let mut workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let mut index = 0;
                        while index < workers.len() {
                            if workers[index].is_finished() { let _ = workers.swap_remove(index).join(); } else { index += 1; }
                        }
                        if workers.len() >= 16 { drop(stream); continue; }
                        let retry = retry.clone();
                        let failures = failures.clone();
                        let stop = stop.clone();
                        workers.push(std::thread::spawn(move || serve(stream, &retry, &failures, &stop)));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            for worker in workers { let _ = worker.join(); }
        });
        Ok(Self { url, stopping, retry_allowed, cookie_failures, thread: Some(thread) })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

fn serve(mut stream: TcpStream, retry: &AtomicBool, failures: &AtomicUsize, stop: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut block = [0; 2048];
    while request.len() < 16 * 1024 && !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut block) { Ok(0) | Err(_) => return, Ok(count) => request.extend_from_slice(&block[..count]) }
    }
    let request = String::from_utf8_lossy(&request);
    let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
    if matches!(path, "/retry/on" | "/retry/off") {
        retry.store(path == "/retry/on", Ordering::SeqCst);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    if path == "/" {
        let body = "<!doctype html><meta charset=utf-8><h1>Native browser fixture</h1><p>needle first</p><p>needle second</p><p>needle third</p><a href='/complete.bin'>download</a>";
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nSet-Cookie: native_smoke=1; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        return;
    }
    if !path.ends_with(".bin") { let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return; }
    if !request.lines().any(|line| line.to_ascii_lowercase().starts_with("cookie:") && line.contains("native_smoke=1")) {
        failures.fetch_add(1, Ordering::SeqCst);
        let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let offset = request.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_string))
        .and_then(|value| value.split('-').next().and_then(|value| value.trim().parse::<usize>().ok())).unwrap_or(0).min(FIXTURE_BYTES - 1);
    let filename = path.trim_start_matches('/');
    let status = if offset > 0 { "206 Partial Content" } else { "200 OK" };
    let range = if offset > 0 { format!("Content-Range: bytes {offset}-{}/{}\r\n", FIXTURE_BYTES - 1, FIXTURE_BYTES) } else { String::new() };
    let content_length = if path == "/streaming.bin" { String::new() } else { format!("Content-Length: {}\r\n", FIXTURE_BYTES - offset) };
    if write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"{filename}\"\r\nAccept-Ranges: bytes\r\nETag: \"native-smoke-v1\"\r\n{content_length}{range}Connection: close\r\n\r\n").is_err() { return; }
    let end = if matches!(path, "/interrupted.bin" | "/restart.bin") && !retry.load(Ordering::SeqCst) { (offset + 256 * 1024).min(FIXTURE_BYTES - 1) } else { FIXTURE_BYTES };
    let chunk = vec![0x5au8; 32 * 1024];
    let mut sent = offset;
    while sent < end && !stop.load(Ordering::SeqCst) {
        let count = (end - sent).min(chunk.len());
        if stream.write_all(&chunk[..count]).is_err() { break; }
        sent += count;
        std::thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(target_os = "windows")]
fn run_windows(directory: &str) -> Result<(), String> {
    let root = PathBuf::from(directory);
    if !root.is_absolute() { return Err("Selftest directory must be an absolute, absent path".to_string()); }
    if let Ok(phase) = std::env::var("KIMI_DESKTOP_SELFTEST_BROWSER_PHASE") {
        if !matches!(phase.as_str(), "seed" | "resume") { return Err("Invalid native browser selftest phase".to_string()); }
        let url = std::env::var("KIMI_DESKTOP_SELFTEST_BROWSER_FIXTURE").map_err(|error| error.to_string())?;
        let parsed = url::Url::parse(&url).map_err(|error| error.to_string())?;
        if parsed.scheme() != "http" || parsed.host_str() != Some("127.0.0.1") || parsed.port().is_none() { return Err("Selftest fixture must be a literal loopback HTTP endpoint".to_string()); }
        return run_phase(&root, &phase, &url);
    }
    std::fs::create_dir(&root).map_err(|error| format!("Could not create fresh selftest directory: {error}"))?;
    std::fs::create_dir(root.join("home")).and_then(|_| std::fs::create_dir(root.join("downloads"))).map_err(|error| error.to_string())?;
    let fixture = Fixture::start()?;
    let result = (|| -> Result<Vec<Value>, String> {
        let mut phases = Vec::new();
        let mut restart_id = String::new();
        for phase in ["seed", "resume"] {
            let log = std::fs::OpenOptions::new().write(true).create_new(true).open(root.join(format!("{phase}.log"))).map_err(|error| error.to_string())?;
            let mut child = Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
                .env("KIMI_DESKTOP_SELFTEST_BROWSER_NATIVE", &root)
                .env("KIMI_DESKTOP_SELFTEST_BROWSER_PHASE", phase)
                .env("KIMI_DESKTOP_SELFTEST_BROWSER_FIXTURE", &fixture.url)
                .env("KIMI_DESKTOP_SELFTEST_BROWSER_RESTART_ID", &restart_id)
                .env("KIMI_CODE_HOME", root.join("home"))
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::from(log))
                .spawn().map_err(|error| error.to_string())?;
            let started = Instant::now();
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status,
                    Ok(None) if started.elapsed() < Duration::from_secs(120) => std::thread::sleep(Duration::from_millis(20)),
                    Ok(None) => { let _ = child.kill(); let _ = child.wait(); return Err(format!("Native browser {phase} process timed out")); }
                    Err(error) => { let _ = child.kill(); let _ = child.wait(); return Err(error.to_string()); }
                }
            };
            let log: Value = std::fs::read(root.join(format!("{phase}.json"))).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).ok_or_else(|| format!("Native browser {phase} produced no result (exit {status})"))?;
            if !status.success() || log["passed"] != true { return Err(format!("Native browser {phase} failed: {}", log["error"].as_str().unwrap_or("child process failed"))); }
            if phase == "seed" { restart_id = log["restartId"].as_str().filter(|id| !id.is_empty()).ok_or("Restart download id was not persisted by the seed process")?.to_string(); }
            phases.push(log);
        }
        if fixture.cookie_failures.load(Ordering::SeqCst) != 0 { return Err("Browser profile cookie was missing across native processes".to_string()); }
        Ok(phases)
    })();
    drop(fixture);
    let log = match &result { Ok(phases) => json!({ "passed": true, "phases": phases, "checks": ["native_browser_real_process_restart", "native_browser_profile_cookie_survives_restart"] }), Err(error) => json!({ "passed": false, "error": error }) };
    write_result(&root.join("result.json"), &log)?;
    result.map(|_| ())
}

fn write_result(path: &Path, value: &Value) -> Result<(), String> {
    std::fs::write(path, serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?).map_err(|error| error.to_string())
}

#[cfg(target_os = "windows")]
fn run_phase(root: &Path, phase: &str, url: &str) -> Result<(), String> {
    std::env::set_var("KIMI_CODE_HOME", root.join("home"));
    let downloads = root.join("downloads");
    let retry = Arc::new(AtomicBool::new(false));
    let failures = Arc::new(AtomicUsize::new(0));
    let url = url.to_string();
    let resume = phase == "resume";
    let expected_id = std::env::var("KIMI_DESKTOP_SELFTEST_BROWSER_RESTART_ID").unwrap_or_default();
    let outcome: Rc<RefCell<Option<Result<Vec<String>, String>>>> = Rc::new(RefCell::new(None));
    let app_outcome = outcome.clone();
    gpui_kit::application().with_assets(crate::apps::desktop::src::renderer::assets::KimiAssets).run(move |cx| {
        gpui_kit::init(cx);
        native_download_configure_probe(&downloads, None);
        native_download_set_visible(Some(TAB));
        let opened = gpui_kit::open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(40.), px(40.)), size(px(900.), px(600.))))), ..Default::default() }, cx, move |window, cx| {
            cx.new(|cx| Probe::new(window, cx, url, retry, failures, downloads, app_outcome, resume, expected_id))
        });
        opened.detach_and_log_err(cx);
    });
    native_browser_find_shutdown();
    native_download_shutdown();
    let result = outcome.borrow_mut().take().unwrap_or_else(|| Err("Native selftest window closed before completion".to_string()));
    let records = crate::apps::desktop::src::main::app::ui_state::get_browser_records(&crate::apps::desktop::src::main::app::ui_state::default_ui_state_file());
    let restart_id = records.downloads.iter().find(|entry| entry.filename == "restart.bin").map(|entry| entry.id.clone());
    let log = match &result { Ok(checks) => json!({ "phase": phase, "passed": true, "checks": checks, "restartId": restart_id }), Err(error) => json!({ "phase": phase, "passed": false, "error": error }) };
    write_result(&root.join(format!("{phase}.json")), &log)?;
    result.map(|_| ())
}

#[cfg(target_os = "windows")]
struct Probe {
    view: Option<Entity<WebView>>,
    base: String,
    retry: Arc<AtomicBool>,
    failures: Arc<AtomicUsize>,
    downloads: PathBuf,
    stage: u8,
    stage_at: Instant,
    started: Instant,
    id: String,
    bytes_when_paused: f64,
    checks: Vec<String>,
    outcome: Rc<RefCell<Option<Result<Vec<String>, String>>>>,
}

#[cfg(target_os = "windows")]
impl Probe {
    fn new(window: &mut Window, cx: &mut Context<Self>, base: String, retry: Arc<AtomicBool>, failures: Arc<AtomicUsize>, downloads: PathBuf, outcome: Rc<RefCell<Option<Result<Vec<String>, String>>>>, resume: bool, expected_id: String) -> Self {
        let view = match build_browser_webview(TAB, window, cx) {
            Ok(view) => Some(cx.new(|_| view)),
            Err(error) => { *outcome.borrow_mut() = Some(Err(error)); cx.quit(); None }
        };
        if !resume { if let Some(view) = &view { let _ = view.read(cx).raw().load_url(&format!("{base}/")); } }
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let result = weak.update(cx, |probe, cx| {
                    match probe.step(cx) {
                        Ok(false) => { cx.notify(); false }
                        Ok(true) => { *probe.outcome.borrow_mut() = Some(Ok(probe.checks.clone())); cx.quit(); true }
                        Err(error) => { *probe.outcome.borrow_mut() = Some(Err(format!("stage {}: {error}", probe.stage))); cx.quit(); true }
                    }
                });
                if !matches!(result, Ok(false)) { break; }
            }
        }).detach();
        Self { view, base, retry, failures, downloads, stage: if resume { 30 } else { 0 }, stage_at: Instant::now(), started: Instant::now(), id: expected_id, bytes_when_paused: 0.0, checks: Vec::new(), outcome }
    }

    fn advance(&mut self, label: &str) {
        if !label.is_empty() { self.checks.push(label.to_string()); }
        self.stage += 1;
        self.stage_at = Instant::now();
    }

    fn load(&self, endpoint: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.view.as_ref().ok_or("Native webview was not created")?.read(cx).raw().load_url(&format!("{}{endpoint}", self.base)).map_err(|error| error.to_string())
    }

    fn find(&self, query: &str, forward: bool, next: bool, cx: &mut Context<Self>) -> Result<(), String> {
        native_browser_find(self.view.as_ref().ok_or("Native webview was not created")?.read(cx).raw(), TAB, query, forward, next)
    }

    fn set_retry(&self, enabled: bool) -> Result<(), String> {
        let url = url::Url::parse(&self.base).map_err(|error| error.to_string())?;
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], url.port().ok_or("Fixture port missing")?));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1)).map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).map_err(|error| error.to_string())?;
        stream.set_write_timeout(Some(Duration::from_secs(1))).map_err(|error| error.to_string())?;
        write!(stream, "GET /retry/{} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n", if enabled { "on" } else { "off" }).map_err(|error| error.to_string())?;
        let mut response = String::new();
        stream.take(1024).read_to_string(&mut response).map_err(|error| error.to_string())?;
        if !response.starts_with("HTTP/1.1 200 ") { return Err("Fixture retry state update failed".to_string()); }
        self.retry.store(enabled, Ordering::SeqCst);
        Ok(())
    }

    fn entry(&self, filename: &str) -> Option<Value> {
        native_download_items_value().into_iter().find(|entry| entry.get("filename").and_then(Value::as_str) == Some(filename))
    }

    fn step(&mut self, cx: &mut Context<Self>) -> Result<bool, String> {
        native_download_poll();
        if self.started.elapsed() > Duration::from_secs(100) || self.stage_at.elapsed() > Duration::from_secs(25) { return Err("Native browser operation timed out".to_string()); }
        if self.failures.load(Ordering::SeqCst) > 0 { return Err("Browser session cookie was missing from a download or retry".to_string()); }
        match self.stage {
            0 if browser_live_state().lock().ok().and_then(|state| state.get(TAB).map(|tab| !tab.loading)).unwrap_or(false) && self.stage_at.elapsed() > Duration::from_millis(600) => { self.find("needle", true, false, cx)?; self.advance(""); }
            1 => if native_browser_find_result(TAB).is_some_and(|result| !result.pending && result.count == Some(3) && result.index == 1) { self.find("needle", true, true, cx)?; self.advance("native_find_first_match"); },
            2 => if native_browser_find_result(TAB).is_some_and(|result| result.index == 2) { self.find("needle", false, true, cx)?; self.advance("native_find_next"); },
            3 => if native_browser_find_result(TAB).is_some_and(|result| result.index == 1) { self.find("needle", false, false, cx)?; self.advance("native_find_previous"); },
            4 => if native_browser_find_result(TAB).is_some_and(|result| !result.pending && result.index == 3) { self.find("", true, false, cx)?; self.advance("native_find_reverse_first_wrap"); },
            5 => if native_browser_find_result(TAB).is_some_and(|result| result.count == Some(0) && result.query.is_empty()) { self.load("/complete.bin", cx)?; self.advance("native_find_clear"); },
            6 => if let Some(entry) = self.entry("complete.bin").filter(|entry| entry["receivedBytes"].as_f64().unwrap_or(0.0) > 64.0 * 1024.0) {
                self.id = entry["id"].as_str().ok_or("Download id missing")?.to_string();
                if !native_download_control(&self.id, "pause", Some(TAB))? { return Err("Native pause failed".to_string()); }
                self.advance("native_download_progress");
            },
            7 if self.stage_at.elapsed() > Duration::from_millis(400) => {
                let entry = self.entry("complete.bin").ok_or("Paused download missing")?;
                if entry["resumable"] != true { return Err("Paused download is not resumable".to_string()); }
                self.bytes_when_paused = entry["receivedBytes"].as_f64().unwrap_or(0.0);
                self.advance("");
            }
            8 if self.stage_at.elapsed() > Duration::from_millis(400) => {
                let entry = self.entry("complete.bin").ok_or("Paused download missing")?;
                if entry["receivedBytes"].as_f64().unwrap_or(0.0) != self.bytes_when_paused { return Err("Download continued receiving bytes while paused".to_string()); }
                if !native_download_control(&self.id, "resume", Some(TAB))? { return Err("Native resume failed".to_string()); }
                self.advance("native_download_pause_stops_bytes_and_resume");
            }
            9 => if let Some(entry) = self.entry("complete.bin").filter(|entry| entry["state"] == "completed") {
                if entry["id"] != self.id || native_download_items_value().iter().filter(|entry| entry["filename"] == "complete.bin").count() != 1 { return Err("Pause/resume duplicated the native operation or replaced its record id".to_string()); }
                let path = entry["savePath"].as_str().ok_or("Completed path missing")?;
                let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
                if bytes.len() != FIXTURE_BYTES || bytes.iter().any(|byte| *byte != 0x5a) { return Err("Native download bytes did not match the fixture".to_string()); }
                std::fs::rename(path, self.downloads.join("complete-held.bin")).map_err(|error| error.to_string())?;
                self.checks.push("native_download_cookie_and_completed_bytes".to_string());
                self.stage = 34;
                self.stage_at = Instant::now();
            },
            34 => if self.entry("complete.bin").is_some_and(|entry| entry["fileMissing"] == true) {
                std::fs::rename(self.downloads.join("complete-held.bin"), self.downloads.join("complete.bin")).map_err(|error| error.to_string())?;
                self.advance("native_download_list_detects_deleted_file");
            },
            35 => if let Some(entry) = self.entry("complete.bin").filter(|entry| entry["fileMissing"] == false) {
                let source = entry["savePath"].as_str().ok_or("Restored path missing")?;
                if !native_download_move(&self.id, source, &self.downloads.join("complete-moved.bin").to_string_lossy())? { return Err("Native download move was rejected".to_string()); }
                self.advance("native_download_list_detects_restored_file");
            },
            36 => if let Some(entry) = self.entry("complete.bin").filter(|entry| entry["savePath"].as_str().is_some_and(|path| path.ends_with("complete-moved.bin"))) {
                let path = entry["savePath"].as_str().ok_or("Moved path missing")?;
                if self.downloads.join("complete.bin").exists() || std::fs::read(path).map_err(|error| error.to_string())? != vec![0x5a; FIXTURE_BYTES] { return Err("Native download move did not preserve the file and record".to_string()); }
                self.load("/cancel.bin", cx)?;
                self.checks.push("native_download_move_updates_persisted_record".to_string());
                self.stage = 10;
                self.stage_at = Instant::now();
            },
            10 => if let Some(entry) = self.entry("cancel.bin").filter(|entry| entry["receivedBytes"].as_f64().unwrap_or(0.0) > 64.0 * 1024.0) {
                let id = entry["id"].as_str().ok_or("Download id missing")?;
                if !native_download_control(id, "pause", Some(TAB))? { return Err("Native pause before cancel failed".to_string()); }
                if !native_download_control(id, "cancel", Some(TAB))? { return Err("Native cancel failed".to_string()); }
                self.advance("");
            },
            11 => if self.entry("cancel.bin").is_some_and(|entry| entry["state"] == "cancelled" && entry["active"] != true) { self.load("/interrupted.bin", cx)?; self.advance("native_download_cancel_paused_releases_handle"); },
            12 => if let Some(entry) = self.entry("interrupted.bin").filter(|entry| entry["state"] == "interrupted") {
                self.set_retry(true)?;
                self.id = entry["id"].as_str().ok_or("Download id missing")?.to_string();
                if !native_download_control(&self.id, "retry", Some(TAB))? { return Err("Native interrupted retry failed".to_string()); }
                self.advance("");
            },
            13 => if let Some(entry) = self.entry("interrupted.bin").filter(|entry| entry["state"] == "completed") {
                if entry["id"] != self.id { return Err("Native retry changed the persisted record id".to_string()); }
                let bytes = std::fs::read(entry["savePath"].as_str().ok_or("Retried path missing")?).map_err(|error| error.to_string())?;
                if bytes.len() != FIXTURE_BYTES || bytes.iter().any(|byte| *byte != 0x5a) { return Err("Retried native download contents differ".to_string()); }
                self.set_retry(false)?;
                self.load("/restart.bin", cx)?;
                self.advance("native_download_interrupted_retry_preserves_session_and_record");
            },
            14 => if let Some(entry) = self.entry("restart.bin").filter(|entry| entry["state"] == "interrupted") {
                self.id = entry["id"].as_str().ok_or("Restart download id missing")?.to_string();
                self.advance("native_download_seed_persists_interrupted_record");
                return Ok(true);
            },
            30 if self.stage_at.elapsed() > Duration::from_millis(800) => {
                let entry = self.entry("restart.bin").ok_or("Fresh process did not load the interrupted record")?;
                if self.id.is_empty() || entry["id"] != self.id || entry["active"] == true || entry["state"] != "interrupted" { return Err("Fresh process retained a live operation or changed the persisted retry record".to_string()); }
                self.set_retry(true)?;
                if !native_download_control(&self.id, "retry", Some(TAB))? { return Err("Cross-process native retry failed".to_string()); }
                self.advance("native_download_fresh_process_reloads_interrupted_record");
            },
            31 => if let Some(entry) = self.entry("restart.bin").filter(|entry| entry["state"] == "completed") {
                if entry["id"] != self.id { return Err("Cross-process retry changed its record id".to_string()); }
                let bytes = std::fs::read(entry["savePath"].as_str().ok_or("Cross-process retry path missing")?).map_err(|error| error.to_string())?;
                if bytes.len() != FIXTURE_BYTES || bytes.iter().any(|byte| *byte != 0x5a) { return Err("Cross-process retry contents differ".to_string()); }
                if self.view.as_ref().and_then(|view| view.read(cx).raw().url().ok()).is_some_and(|url| !url.is_empty() && url != "about:blank") { return Err("Download retry navigated the visible tab".to_string()); }
                self.checks.push("native_download_real_restart_cookie_record_and_bytes".to_string());
                native_download_configure_probe(&self.downloads, Some(1024));
                native_download_set_controls(vec![(TAB.to_string(), "selftest-agent".to_string())]);
                native_download_attribute_agent(TAB);
                native_download_take_notices();
                self.load("/blocked.bin", cx)?;
                self.stage = 16;
                self.stage_at = Instant::now();
            },
            16 => {
                let notices = native_download_take_notices();
                if notices.iter().any(|notice| notice.outcome == "too-large") {
                    if self.entry("blocked.bin").is_some() { return Err("Over-limit download was tracked".to_string()); }
                    self.load("/streaming.bin", cx)?;
                    self.advance("native_download_known_size_agent_limit");
                }
            }
            17 => if let Some(entry) = self.entry("streaming.bin").filter(|entry| entry["state"] == "cancelled" && entry["active"] != true) {
                let path = entry["savePath"].as_str().ok_or("Streaming download path missing")?;
                if Path::new(path).exists() { return Ok(false); }
                let records = crate::apps::desktop::src::main::app::ui_state::get_browser_records(&crate::apps::desktop::src::main::app::ui_state::default_ui_state_file());
                if !records.downloads.iter().any(|entry| entry.id == self.id && entry.state == "completed") { return Err("Native download record was not persisted".to_string()); }
                self.advance("native_download_streaming_limit_removes_partial_and_persists");
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
impl Render for Probe {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().when_some(self.view.clone(), |root, view| root.child(view))
    }
}
