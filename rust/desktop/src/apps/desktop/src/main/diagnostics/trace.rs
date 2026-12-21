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
