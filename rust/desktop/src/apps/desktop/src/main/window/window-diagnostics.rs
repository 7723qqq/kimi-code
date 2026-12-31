//! Port of `apps/desktop/src/main/window/window-diagnostics.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::diagnostics::renderer_log::sanitize_renderer_log_message;
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/main/window/window-diagnostics.ts";
pub const TS_LINES: usize = 76;
pub const CONSOLE_CAPTURE_AFTER_LOAD_MS: f64 = 15_000.0;
pub const MAX_CONSOLE_LINES_PER_DOCUMENT: usize = 30;
pub const ERR_ABORTED: i64 = -3;

#[derive(Clone, Debug, PartialEq)]
pub enum WindowDiagEvent {
    DidStartNavigation { is_main_frame: bool, is_same_document: bool, url: String },
    DidFinishLoad,
    DidFailLoad { code: i64, description: String, url: String, is_main_frame: bool, provisional: bool },
    PreloadError { preload_path: String, error: String },
    Unresponsive,
    Responsive,
    RenderProcessGone { reason: String, exit_code: i64 },
    ConsoleMessage { level: String, message: String, source_id: String, line_number: i64 },
}

pub trait DiagnosedContents {
    fn get_os_process_id(&mut self) -> Result<i64, String>;
    fn subscribe(&mut self, handler: Box<dyn Fn(WindowDiagEvent) + Send>);
}

pub trait DiagnosticsLog: Send + Sync {
    fn info(&self, line: &str);
    fn warn(&self, line: &str);
    fn error(&self, line: &str, error: Option<&str>);
    fn uptime_ms(&self) -> i64;
}

pub fn redact_url_for_log(raw: &str) -> String {
    if raw.starts_with("data:") {
        return "data:(inline page)".to_string();
    }
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let without_query = without_fragment.split('?').next().unwrap_or(without_fragment);
    if let Some(scheme_end) = without_query.find("://") {
        let after_scheme = &without_query[scheme_end + 3..];
        if let Some(at) = after_scheme.find('@') {
            return format!("{}{}", &without_query[..scheme_end + 3], &after_scheme[at + 1..]);
        }
    }
    without_query.to_string()
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

struct DiagState {
    console_deadline: f64,
    console_lines: usize,
    unresponsive_since: Option<f64>,
    last_renderer_pid: Option<i64>,
}

fn log_load_failure(log: &dyn DiagnosticsLog, kind: &str, code: i64, description: &str, url: &str) {
    let line = format!("[nav] {kind} code={code} {description} url={}", redact_url_for_log(url));
    if code == ERR_ABORTED {
        log.info(&line);
    } else {
        log.warn(&line);
    }
}

pub fn attach_window_diagnostics(
    contents: &mut impl DiagnosedContents,
    log: Arc<dyn DiagnosticsLog>,
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
) {
    let state = Arc::new(Mutex::new(DiagState {
        console_deadline: f64::INFINITY,
        console_lines: 0,
        unresponsive_since: None,
        last_renderer_pid: None,
    }));
    let pid_source = contents.get_os_process_id().ok();
    contents.subscribe(Box::new(move |event| {
        let mut st = state.lock().unwrap();
        match event {
            WindowDiagEvent::DidStartNavigation { is_main_frame, is_same_document, url } => {
                if !is_main_frame || is_same_document {
                    return;
                }
                st.console_deadline = f64::INFINITY;
                st.console_lines = 0;
                log.info(&format!("[nav] start url={} at=+{}ms", redact_url_for_log(&url), log.uptime_ms()));
            }
            WindowDiagEvent::DidFinishLoad => {
                st.console_deadline = now() + CONSOLE_CAPTURE_AFTER_LOAD_MS;
                if let Some(pid) = pid_source.filter(|p| *p > 0) {
                    st.last_renderer_pid = Some(pid);
                }
                log.info(&format!(
                    "[nav] finish at=+{}ms renderer_pid={}",
                    log.uptime_ms(),
                    st.last_renderer_pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
                ));
            }
            WindowDiagEvent::DidFailLoad { code, description, url, is_main_frame, provisional } => {
                if is_main_frame {
                    log_load_failure(&*log, if provisional { "fail-provisional" } else { "fail" }, code, &description, &url);
                }
            }
            WindowDiagEvent::PreloadError { preload_path, error } => {
                log.error(&format!("[preload] {} threw", basename(&preload_path)), Some(&error));
            }
            WindowDiagEvent::Unresponsive => {
                st.unresponsive_since = Some(now());
                log.warn("[proc] renderer unresponsive");
            }
            WindowDiagEvent::Responsive => {
                let stalled_for = st.unresponsive_since.map(|since| format!(" after={}ms", (now() - since) as i64)).unwrap_or_default();
                st.unresponsive_since = None;
                log.info(&format!("[proc] renderer responsive{stalled_for}"));
            }
            WindowDiagEvent::RenderProcessGone { reason, exit_code } => {
                let line = format!(
                    "[proc] renderer gone reason={reason} exit_code={exit_code} pid={}",
                    st.last_renderer_pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
                );
                if reason == "clean-exit" {
                    log.info(&line);
                } else {
                    log.error(&line, None);
                }
            }
            WindowDiagEvent::ConsoleMessage { level, message, source_id, line_number } => {
                if level != "error" {
                    return;
                }
                if now() > st.console_deadline || st.console_lines >= MAX_CONSOLE_LINES_PER_DOCUMENT {
                    return;
                }
                st.console_lines += 1;
                let source = if source_id.is_empty() {
                    String::new()
                } else {
                    format!(" ({}:{line_number})", redact_url_for_log(&source_id))
                };
                log.error(&format!("[console] {}{source}", sanitize_renderer_log_message(&message)), None);
            }
        }
    }));
}

fn renderer_pid(pid: i64) -> Option<i64> {
    if pid > 0 { Some(pid) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Contents { events: Vec<Box<dyn Fn(WindowDiagEvent) + Send>> }
    impl DiagnosedContents for Contents {
        fn get_os_process_id(&mut self) -> Result<i64, String> { Ok(123) }
        fn subscribe(&mut self, handler: Box<dyn Fn(WindowDiagEvent) + Send>) { self.events.push(handler); }
    }
    #[derive(Default)]
    struct Log { lines: Mutex<Vec<(String, String)>> }
    impl DiagnosticsLog for Log {
        fn info(&self, line: &str) { self.lines.lock().unwrap().push(("info".into(), line.into())); }
        fn warn(&self, line: &str) { self.lines.lock().unwrap().push(("warn".into(), line.into())); }
        fn error(&self, line: &str, error: Option<&str>) { self.lines.lock().unwrap().push(("error".into(), format!("{line}{}", error.map(|e| format!(" {e}")).unwrap_or_default()))); }
        fn uptime_ms(&self) -> i64 { 500 }
    }

    #[core::prelude::v1::test]
    fn redacts_urls_and_logs_window_lifecycle() {
        assert_eq!(redact_url_for_log("data:text/html,hi"), "data:(inline page)");
        assert_eq!(redact_url_for_log("https://user:pass@example.com/a?token=1#x"), "https://example.com/a");
        let log = Arc::new(Log::default());
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1000));
        let now2 = now.clone();
        let mut contents = Contents { events: vec![] };
        attach_window_diagnostics(&mut contents, log.clone(), Arc::new(move || now2.load(std::sync::atomic::Ordering::SeqCst) as f64));
        let h = &contents.events[0];
        h(WindowDiagEvent::DidStartNavigation { is_main_frame: true, is_same_document: false, url: "https://a.test/x?q=1".into() });
        h(WindowDiagEvent::DidFinishLoad);
        h(WindowDiagEvent::DidFailLoad { code: -3, description: "abort".into(), url: "https://a.test/".into(), is_main_frame: true, provisional: false });
        h(WindowDiagEvent::PreloadError { preload_path: "/tmp/pre.js".into(), error: "boom".into() });
        h(WindowDiagEvent::Unresponsive);
        now.store(1500, std::sync::atomic::Ordering::SeqCst);
        h(WindowDiagEvent::Responsive);
        h(WindowDiagEvent::RenderProcessGone { reason: "clean-exit".into(), exit_code: 0 });
        h(WindowDiagEvent::ConsoleMessage { level: "warning".into(), message: "skip".into(), source_id: String::new(), line_number: 0 });
        h(WindowDiagEvent::ConsoleMessage { level: "error".into(), message: "bad".into(), source_id: "https://a.test/app.js?x=1".into(), line_number: 9 });
        let lines = log.lines.lock().unwrap();
        assert_eq!(lines.len(), 8);
        assert!(lines[0].1.contains("https://a.test/x"));
        assert_eq!(lines[1].1, "[nav] finish at=+500ms renderer_pid=123");
        assert_eq!(lines[2].0, "info");
        assert_eq!(lines[3].1, "[preload] pre.js threw boom");
        assert_eq!(lines[5].1, "[proc] renderer responsive after=500ms");
        assert_eq!(lines[6].1, "[proc] renderer gone reason=clean-exit exit_code=0 pid=123");
        assert_eq!(lines[7].1, "[console] bad (https://a.test/app.js:9)");
    }
}