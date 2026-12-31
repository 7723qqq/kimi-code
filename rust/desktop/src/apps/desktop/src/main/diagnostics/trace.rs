//! Ported from apps/desktop/src/main/diagnostics/trace.ts (115 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TRACE_CATEGORIES: &str = "blink,v8,toplevel,ipc,loading,navigation,renderer_host,disabled-by-default-v8.cpu_profiler,disabled-by-default-blink.main_frame";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceToggleResult {
    Started,
    Saved { path: String },
    Discarded,
    Busy,
    Error { message: String, kept_at: Option<String> },
}

/// trace.ts: traceFileName — `kimi-code-trace-YYYYMMDD-HHmmss.pftrace` in local time.
pub fn trace_file_name(secs: i64) -> String {
    let (year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    let second = secs.rem_euclid(60) as u32;
    format!(
        "kimi-code-trace-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}.pftrace"
    )
}

/// trace.ts: createTraceRecorder state machine. The deps are supplied by the
/// caller so the toggle order (busy guard, start, stop, save dialog, move,
/// remove-on-cancel) is exercised without Electron.
pub struct TraceRecorderDeps {
    pub start_recording: Box<dyn FnMut(&str) -> Result<(), String>>,
    pub stop_recording: Box<dyn FnMut() -> Result<String, String>>,
    pub show_save_dialog: Box<dyn FnMut(&str) -> Option<String>>,
    pub move_file: Box<dyn FnMut(&str, &str) -> Result<(), String>>,
    pub remove_file: Box<dyn FnMut(&str) -> Result<(), String>>,
    pub downloads_dir: Box<dyn Fn() -> String>,
}

pub struct TraceRecorder {
    recording: bool,
    busy: bool,
}

pub fn create_trace_recorder() -> TraceRecorder {
    TraceRecorder::new()
}

pub fn get_trace_recorder() -> TraceRecorder {
    TraceRecorder::new()
}

impl TraceRecorder {
    pub fn new() -> Self {
        Self { recording: false, busy: false }
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }

    /// trace.ts: toggle
    pub fn toggle(&mut self, deps: &mut TraceRecorderDeps, now_secs: i64) -> TraceToggleResult {
        if self.busy {
            return TraceToggleResult::Busy;
        }
        self.busy = true;
        let result = if !self.recording {
            match (deps.start_recording)(TRACE_CATEGORIES) {
                Err(error) => TraceToggleResult::Error { message: error, kept_at: None },
                Ok(()) => {
                    self.recording = true;
                    TraceToggleResult::Started
                }
            }
        } else {
            self.recording = false;
            match (deps.stop_recording)() {
                Err(error) => TraceToggleResult::Error { message: error, kept_at: None },
                Ok(temp_path) => {
                    let default_path = format!(
                        "{}/{}",
                        (deps.downloads_dir)().trim_end_matches(['/', '\\']),
                        trace_file_name(now_secs)
                    );
                    match (deps.show_save_dialog)(&default_path) {
                        None => {
                            let _ = (deps.remove_file)(&temp_path);
                            TraceToggleResult::Discarded
                        }
                        Some(target) => match (deps.move_file)(&temp_path, &target) {
                            Ok(()) => TraceToggleResult::Saved { path: target },
                            Err(error) => TraceToggleResult::Error {
                                message: error,
                                kept_at: Some(temp_path),
                            },
                        },
                    }
                }
            }
        };
        self.busy = false;
        result
    }
}

impl Default for TraceRecorder {
    fn default() -> Self {
        Self::new()
    }
}

const NATIVE_TRACE_BYTES: usize = 32 * 1024 * 1024;
const NATIVE_TRACE_EVENTS: usize = 100_000;

#[derive(Default)]
struct NativeTraceBuffer {
    events: std::collections::BTreeMap<(u128, u64), Vec<u8>>,
    bytes: usize,
    discarded: u64,
    cutoff: Option<(u128, u64)>,
}
impl NativeTraceBuffer {
    fn insert(&mut self, key: (u128, u64), event: Vec<u8>) {
        if self.cutoff.is_some_and(|cutoff| key <= cutoff) { return; }
        let length = event.len();
        if let Some(previous) = self.events.insert(key, event) { self.bytes = self.bytes.saturating_sub(previous.len()); }
        self.bytes += length;
        while self.bytes > NATIVE_TRACE_BYTES || self.events.len() > NATIVE_TRACE_EVENTS {
            let Some(entry) = self.events.first_entry() else { break; };
            let (key, event) = entry.remove_entry();
            self.bytes -= event.len();
            self.cutoff = Some(key);
            self.discarded += 1;
        }
    }

    fn write(self, path: &std::path::Path) -> Result<(), String> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        let mut output = std::io::BufWriter::new(options.open(path).map_err(|error| error.to_string())?);
        output.write_all(b"{\"traceEvents\":[").map_err(|error| error.to_string())?;
        for (index, event) in self.events.values().enumerate() {
            if index > 0 { output.write_all(b",").map_err(|error| error.to_string())?; }
            output.write_all(event).map_err(|error| error.to_string())?;
        }
        output.write_all(b"],\"displayTimeUnit\":\"ms\",\"metadata\":").map_err(|error| error.to_string())?;
        serde_json::to_writer(&mut output, &json!({"runtime":"gpui","discardedEvents":self.discarded})).map_err(|error| error.to_string())?;
        output.write_all(b"}").map_err(|error| error.to_string())?;
        output.flush().map_err(|error| error.to_string())?;
        output.get_ref().sync_all().map_err(|error| error.to_string())
    }
}

struct NativeTraceWorker { stop: std::sync::mpsc::Sender<()>, thread: std::thread::JoinHandle<Result<std::path::PathBuf, String>> }
fn native_trace_worker() -> &'static std::sync::Mutex<Option<NativeTraceWorker>> {
    static WORKER: std::sync::Mutex<Option<NativeTraceWorker>> = std::sync::Mutex::new(None);
    &WORKER
}
struct NativeTraceEnabled;
impl Drop for NativeTraceEnabled { fn drop(&mut self) { gpui_kit::profiler::set_trace_enabled(false); } }

struct NativeTraceStopping {
    thread: Option<std::thread::JoinHandle<Result<std::path::PathBuf, String>>>,
    result: Option<Result<std::path::PathBuf, String>>,
}
type SharedTraceStopping = std::sync::Arc<std::sync::Mutex<NativeTraceStopping>>;
fn native_trace_stopping() -> &'static std::sync::Mutex<Option<SharedTraceStopping>> {
    static STOPPING: std::sync::Mutex<Option<SharedTraceStopping>> = std::sync::Mutex::new(None);
    &STOPPING
}
fn join_native_trace(stopping: &SharedTraceStopping) -> Result<std::path::PathBuf, String> {
    let mut state = stopping.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(thread) = state.thread.take() {
        state.result = Some(thread.join().map_err(|_| "Native performance trace worker panicked".to_string()).and_then(|result| result));
    }
    state.result.clone().ok_or_else(|| "Native performance trace result is missing".to_string())?
}
static NATIVE_TRACE_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn native_trace_recording() -> bool { native_trace_worker().lock().unwrap_or_else(|error| error.into_inner()).is_some() }

fn start_native_trace(cx: &gpui_kit::App) -> Result<(), String> {
    use gpui_kit::{profiler, TasksIncluded};
    if profiler::trace_enabled() { return Err("A GPUI profiler trace is already recording".into()); }
    if profiler::get_all_timings(TasksIncluded::CompletedAndRunning).is_empty() { return Err("GPUI task profiling is not active in this build; enable gpui-kit/profiler".into()); }
    let anchor = cx.background_executor().now();
    let directory = std::path::Path::new(&crate::diagnostics::log::logs_dir()).join("traces");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("native-{}.pftrace", crate::prelude::uuid_v4_string()));
    let (stop, receiver) = std::sync::mpsc::channel();
    profiler::set_trace_enabled(true);
    let thread = std::thread::Builder::new().name("desktop-performance-trace".into()).spawn(move || {
        let _enabled = NativeTraceEnabled;
        let mut buffer = NativeTraceBuffer::default();
        let mut threads = std::collections::HashMap::new();
        loop {
            let stopped = !matches!(receiver.recv_timeout(std::time::Duration::from_millis(100)), Err(std::sync::mpsc::RecvTimeoutError::Timeout));
            for thread in profiler::get_all_timings(TasksIncluded::CompletedAndRunning) {
                let next = threads.len() as u64 + 1;
                if next > 4096 && !threads.contains_key(&thread.thread_id) { return Err("Native trace exceeded 4096 observed threads".into()); }
                let id = *threads.entry(thread.thread_id).or_insert(next);
                for timing in thread.timings {
                    if timing.start < anchor { continue; }
                    let start = timing.start.duration_since(anchor).as_nanos();
                    let event = json!({"name":format!("{}:{}",timing.location.file(),timing.location.line()),"cat":"gpui.task","ph":"X","pid":std::process::id(),"tid":id,"ts":start as f64 / 1000.0,"dur":timing.poll_duration().as_nanos() as f64 / 1000.0,"args":{"thread":thread.thread_name,"column":timing.location.column()}});
                    buffer.insert((start, id), serde_json::to_vec(&event).map_err(|error| error.to_string())?);
                }
            }
            if stopped { break; }
        }
        buffer.write(&path).map(|()| path)
    });
    match thread {
        Ok(thread) => { *native_trace_worker().lock().unwrap_or_else(|error| error.into_inner()) = Some(NativeTraceWorker { stop, thread }); Ok(()) },
        Err(error) => { profiler::set_trace_enabled(false); Err(error.to_string()) },
    }
}

fn native_trace_notice(result: TraceToggleResult, locale: Locale) {
    let copy = crate::shell::menu::menu_strings(locale);
    if let Some(notice) = crate::shell::menu::trace_toggle_menu_step(&result, &copy) { crate::app::native_dialog::warning(&copy.performanceTrace, &notice.message); }
}

pub fn toggle_native_trace(cx: &mut gpui_kit::App, locale: Locale) {
    use gpui_kit::*;
    use std::sync::atomic::Ordering;
    if NATIVE_TRACE_BUSY.swap(true, Ordering::AcqRel) { return; }
    let worker = native_trace_worker().lock().unwrap_or_else(|error| error.into_inner()).take();
    let Some(worker) = worker else {
        let result = start_native_trace(cx);
        NATIVE_TRACE_BUSY.store(false, Ordering::Release);
        if let Err(message) = result { native_trace_notice(TraceToggleResult::Error { message, kept_at: None }, locale); }
        return;
    };
    let _ = worker.stop.send(());
    let stopping = std::sync::Arc::new(std::sync::Mutex::new(NativeTraceStopping { thread: Some(worker.thread), result: None }));
    *native_trace_stopping().lock().unwrap_or_else(|error| error.into_inner()) = Some(stopping.clone());
    let finished = cx.background_executor().spawn(async move { join_native_trace(&stopping) });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = async {
            let temporary = match finished.await { Ok(path) => path, Err(message) => return TraceToggleResult::Error { message, kept_at: None } };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_secs() as i64).unwrap_or(0);
            let kept_at = Some(temporary.to_string_lossy().into_owned());
            let directory = match crate::browser::native_file_jobs::system_downloads_directory() {
                Ok(directory) => std::path::PathBuf::from(directory),
                Err(message) => return TraceToggleResult::Error { message, kept_at },
            };
            let picked = cx.update(|cx| cx.prompt_for_new_path(&directory, Some(&trace_file_name(now))));
            match picked.await {
                Ok(Ok(Some(target))) => {
                    if target == temporary { return TraceToggleResult::Saved { path: target.to_string_lossy().into_owned() }; }
                    match std::fs::copy(&temporary, &target) {
                        Ok(_) => { if let Err(error) = std::fs::remove_file(&temporary) { crate::diagnostics::log::warn(&format!("Native trace temporary file cleanup failed: {error}")); } TraceToggleResult::Saved { path: target.to_string_lossy().into_owned() } },
                        Err(error) => TraceToggleResult::Error { message: error.to_string(), kept_at },
                    }
                }
                Ok(Ok(None)) => match std::fs::remove_file(&temporary) { Ok(()) => TraceToggleResult::Discarded, Err(error) => TraceToggleResult::Error { message: error.to_string(), kept_at } },
                error => TraceToggleResult::Error { message: format!("Native trace save dialog failed: {error:?}"), kept_at },
            }
        }.await;
        native_trace_stopping().lock().unwrap_or_else(|error| error.into_inner()).take();
        native_trace_notice(result, locale);
        NATIVE_TRACE_BUSY.store(false, Ordering::Release);
    }).detach();
}

pub fn shutdown_native_trace() -> Result<(), String> {
    let mut results = Vec::new();
    if let Some(worker) = native_trace_worker().lock().unwrap_or_else(|error| error.into_inner()).take() {
        let _ = worker.stop.send(());
        results.push(worker.thread.join().map_err(|_| "Native performance trace worker panicked".to_string()).and_then(|result| result));
    }
    if let Some(stopping) = native_trace_stopping().lock().unwrap_or_else(|error| error.into_inner()).take() { results.push(join_native_trace(&stopping)); }
    NATIVE_TRACE_BUSY.store(false, std::sync::atomic::Ordering::Release);
    let mut failures = Vec::new();
    for result in results {
        match result {
            Ok(path) => crate::diagnostics::log::log_info(&format!("[trace] recording kept at {}", path.display())),
            Err(error) => failures.push(error),
        }
    }
    if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_trace_ring_replaces_samples_and_bounds_retention() {
        let mut buffer = NativeTraceBuffer::default();
        buffer.insert((1, 1), b"{\"dur\":1}".to_vec());
        buffer.insert((1, 1), b"{\"dur\":100}".to_vec());
        assert_eq!(buffer.events.len(), 1);
        assert_eq!(buffer.bytes, b"{\"dur\":100}".len());
        buffer.insert((2, 1), vec![0; NATIVE_TRACE_BYTES + 1]);
        assert!(buffer.events.is_empty());
        assert_eq!(buffer.bytes, 0);
        let discarded = buffer.discarded;
        buffer.insert((1, 1), b"{}".to_vec());
        assert!(buffer.events.is_empty());
        buffer.insert((3, 1), b"{\"ph\":\"X\",\"dur\":2}".to_vec());
        assert_eq!(buffer.discarded, discarded);
        let path = std::env::temp_dir().join(format!("kimi-native-trace-{}.pftrace", crate::prelude::uuid_v4_string()));
        buffer.write(&path).unwrap();
        let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["traceEvents"].as_array().unwrap().len(), 1);
        assert_eq!(value["metadata"]["runtime"], "gpui");
        assert_eq!(value["metadata"]["discardedEvents"], discarded);
        assert!(NativeTraceBuffer::default().write(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}

pub fn trace_self_checks() -> Result<(), String> {
    let stamp = trace_file_name(0);
    if stamp.len() != "kimi-code-trace-19700101-000000.pftrace".len() || !stamp.starts_with("kimi-code-trace-") || !stamp.ends_with(".pftrace") {
        return Err(format!("trace_file_name: {stamp}"));
    }
    let mut deps = TraceRecorderDeps {
        start_recording: Box::new(|_| Ok(())),
        stop_recording: Box::new(|| Ok("tmp.pftrace".into())),
        show_save_dialog: Box::new(|_| Some("saved.pftrace".into())),
        move_file: Box::new(|_, _| Ok(())),
        remove_file: Box::new(|_| Ok(())),
        downloads_dir: Box::new(|| "/downloads".into()),
    };
    let mut recorder = TraceRecorder::new();
    if recorder.toggle(&mut deps, 0) != TraceToggleResult::Started || !recorder.is_recording() {
        return Err("start".into());
    }
    if recorder.toggle(&mut deps, 0) != (TraceToggleResult::Saved { path: "saved.pftrace".into() }) {
        return Err("save".into());
    }
    if recorder.is_recording() {
        return Err("recording must stop".into());
    }
    let mut cancel = TraceRecorderDeps {
        start_recording: Box::new(|_| Ok(())),
        stop_recording: Box::new(|| Ok("tmp.pftrace".into())),
        show_save_dialog: Box::new(|_| None),
        move_file: Box::new(|_, _| Ok(())),
        remove_file: Box::new(|_| Ok(())),
        downloads_dir: Box::new(|| "/downloads".into()),
    };
    let mut recorder = TraceRecorder::new();
    recorder.toggle(&mut cancel, 0);
    if recorder.toggle(&mut cancel, 0) != TraceToggleResult::Discarded {
        return Err("discard".into());
    }
    let mut failing = TraceRecorderDeps {
        start_recording: Box::new(|_| Err("boom".into())),
        stop_recording: Box::new(|| Ok("t".into())),
        show_save_dialog: Box::new(|_| Some("s".into())),
        move_file: Box::new(|_, _| Ok(())),
        remove_file: Box::new(|_| Ok(())),
        downloads_dir: Box::new(|| "/d".into()),
    };
    let mut recorder = TraceRecorder::new();
    if recorder.toggle(&mut failing, 0) != (TraceToggleResult::Error { message: "boom".into(), kept_at: None }) {
        return Err("start error".into());
    }
    let mut busy = TraceRecorderDeps {
        start_recording: Box::new(|_| Ok(())),
        stop_recording: Box::new(|| Ok("t".into())),
        show_save_dialog: Box::new(|_| Some("s".into())),
        move_file: Box::new(|_, _| Ok(())),
        remove_file: Box::new(|_| Ok(())),
        downloads_dir: Box::new(|| "/d".into()),
    };
    let mut recorder = TraceRecorder { recording: false, busy: true };
    if recorder.toggle(&mut busy, 0) != TraceToggleResult::Busy {
        return Err("busy".into());
    }
    Ok(())
}
