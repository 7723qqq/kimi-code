//! Port of `apps/desktop/src/main/screenshot/screenshot-capture-stream.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::screenshot::screenshot_source::find_single_display_source_fallback;
use crate::prelude::*;
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-capture-stream.ts";
pub const TS_LINES: usize = 190;

pub const TS_FUNCTIONS: &[&str] = &[
    "warmCaptureStreams",
    "grabStreamFrames",
    "shutdownCaptureStreams",
    "resetCaptureStreamsForDisplayChange",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StreamFrame", "interface"),
    ("warmCaptureStreams", "function"),
    ("grabStreamFrames", "function"),
    ("shutdownCaptureStreams", "function"),
    ("resetCaptureStreamsForDisplayChange", "function"),
];

pub const GRAB_TIMEOUT_MS: u64 = 1_000;
pub const STREAM_START_TIMEOUT_MS: u64 = 5_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamFrame {
    pub width: u64,
    pub height: u64,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartResult {
    pub ok: bool,
    pub width: f64,
    pub height: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureSource {
    pub id: String,
    pub display_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayMediaRequest {
    pub frame_is_host_main_frame: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayMediaDecision {
    pub source: Option<CaptureSource>,
}

pub trait CaptureStreamHost: Send + Sync {
    fn platform(&self) -> String;
    fn is_packaged(&self) -> bool;
    fn renderer_dev_url(&self) -> Option<String>;
    fn install_display_media_handler(
        &self,
        handler: Arc<dyn Fn(DisplayMediaRequest) -> DisplayMediaDecision + Send + Sync>,
    );
    fn create_host_window(&self, url: &str) -> Result<u64, String>;
    fn is_window_destroyed(&self, window: u64) -> bool;
    fn contents_destroyed(&self, window: u64) -> bool;
    fn contents_crashed(&self, window: u64) -> bool;
    fn destroy_window(&self, window: u64);
    fn on_window_closed(&self, window: u64, handler: Arc<dyn Fn() + Send + Sync>);
    fn on_render_process_gone(&self, window: u64, handler: Arc<dyn Fn() + Send + Sync>);
    fn execute_has(&self, window: u64, display_id: &str) -> Result<bool, String>;
    fn execute_start_stream(
        &self,
        window: u64,
        display_id: &str,
        timeout_ms: u64,
    ) -> Result<StartResult, String>;
    fn execute_grab(
        &self,
        window: u64,
        display_id: &str,
        timeout_ms: u64,
    ) -> Result<Option<StreamFrame>, String>;
    fn enumerate_sources(&self) -> Result<Vec<CaptureSource>, String>;
    fn log(&self, level: &str, message: &str);
}

#[derive(Default)]
pub struct DesktopCaptureStreamHost;

impl CaptureStreamHost for DesktopCaptureStreamHost {
    fn platform(&self) -> String { std::env::consts::OS.to_string() }
    fn is_packaged(&self) -> bool { !cfg!(debug_assertions) }
    fn renderer_dev_url(&self) -> Option<String> {
        std::env::var("KIMI_RENDERER_URL").ok().filter(|s| !s.is_empty())
    }
    fn install_display_media_handler(
        &self,
        _handler: Arc<dyn Fn(DisplayMediaRequest) -> DisplayMediaDecision + Send + Sync>,
    ) {}
    fn create_host_window(&self, _url: &str) -> Result<u64, String> {
        Err("capture stream host window requires Electron renderer".to_string())
    }
    fn is_window_destroyed(&self, _window: u64) -> bool { true }
    fn contents_destroyed(&self, _window: u64) -> bool { true }
    fn contents_crashed(&self, _window: u64) -> bool { false }
    fn destroy_window(&self, _window: u64) {}
    fn on_window_closed(&self, _window: u64, _handler: Arc<dyn Fn() + Send + Sync>) {}
    fn on_render_process_gone(&self, _window: u64, _handler: Arc<dyn Fn() + Send + Sync>) {}
    fn execute_has(&self, _window: u64, _display_id: &str) -> Result<bool, String> { Ok(false) }
    fn execute_start_stream(
        &self,
        _window: u64,
        _display_id: &str,
        _timeout_ms: u64,
    ) -> Result<StartResult, String> {
        Err("capture stream start requires Electron renderer".to_string())
    }
    fn execute_grab(
        &self,
        _window: u64,
        _display_id: &str,
        _timeout_ms: u64,
    ) -> Result<Option<StreamFrame>, String> {
        Ok(None)
    }
    fn enumerate_sources(&self) -> Result<Vec<CaptureSource>, String> { Ok(Vec::new()) }
    fn log(&self, level: &str, message: &str) {
        if level.eq_ignore_ascii_case("warn") || level.eq_ignore_ascii_case("error") {
            crate::apps::desktop::src::main::diagnostics::log::warn(message);
        } else {
            crate::apps::desktop::src::main::diagnostics::log::log_info(message);
        }
    }
}

#[derive(Default)]
struct CaptureState {
    host_window: Option<u64>,
    handler_installed: bool,
    pending_source: Option<CaptureSource>,
}

pub struct CaptureStreamManager {
    host: Arc<dyn CaptureStreamHost>,
    state: Arc<Mutex<CaptureState>>,
}

/// `captureHostUrl`: the dev server only when unpackaged and configured.
/// Mirrors `new URL('capture-host/index.html', dev).toString()`.
pub fn capture_host_url(packaged: bool, dev_url: Option<&str>) -> String {
    if !packaged {
        if let Some(dev) = dev_url.map(str::trim).filter(|url| !url.is_empty()) {
            let without_frag = dev.split('#').next().unwrap_or(dev);
            let without_query = without_frag.split('?').next().unwrap_or(without_frag);
            if let Some(scheme_end) = without_query.find("://") {
                let rest = &without_query[scheme_end + 3..];
                if let Some(path_rel) = rest.find('/') {
                    let path_start = scheme_end + 3 + path_rel;
                    let base_dir = match without_query[path_start..].rfind('/') {
                        Some(last_slash) => &without_query[..path_start + last_slash + 1],
                        None => &without_query[..path_start + 1],
                    };
                    return format!("{base_dir}capture-host/index.html");
                }
                return format!("{without_query}/capture-host/index.html");
            }
            let trimmed = without_query.trim_end_matches('/');
            return format!("{trimmed}/capture-host/index.html");
        }
    }
    "app://renderer/capture-host/index.html".to_string()
}

/// Pure decision helper for `setDisplayMediaRequestHandler`.
pub fn display_media_source(
    host_window_alive: bool,
    request_is_host_main_frame: bool,
    has_pending_source: bool,
) -> Option<&'static str> {
    if host_window_alive && request_is_host_main_frame && has_pending_source {
        Some("pending-source")
    } else {
        None
    }
}

/// `ensureHost` fast path: an existing, live and uncrashed host is reused.
pub fn host_is_reusable(
    window_exists: bool,
    window_destroyed: bool,
    contents_destroyed: bool,
    contents_crashed: bool,
) -> bool {
    window_exists && !window_destroyed && !contents_destroyed && !contents_crashed
}

/// `grabStreamFrames` acceptance: an object frame with non-empty data.
pub fn accept_stream_frame(frame: Option<StreamFrame>) -> Option<StreamFrame> {
    let frame = frame?;
    if frame.data.is_empty() {
        return None;
    }
    Some(frame)
}

impl CaptureStreamManager {
    pub fn new(host: Arc<dyn CaptureStreamHost>) -> Self {
        Self {
            host,
            state: Arc::new(Mutex::new(CaptureState::default())),
        }
    }

    fn capture_host_url(&self) -> String {
        capture_host_url(self.host.is_packaged(), self.host.renderer_dev_url().as_deref())
    }

    fn install_display_media_handler(&self) {
        {
            let mut state = self.state.lock().unwrap();
            if state.handler_installed {
                return;
            }
            state.handler_installed = true;
        }
        let state = self.state.clone();
        let host = self.host.clone();
        self.host
            .install_display_media_handler(Arc::new(move |request| {
                let state = state.lock().unwrap();
                if let Some(window) = state.host_window {
                    if !host.is_window_destroyed(window)
                        && request.frame_is_host_main_frame
                        && state.pending_source.is_some()
                    {
                        return DisplayMediaDecision {
                            source: state.pending_source.clone(),
                        };
                    }
                }
                DisplayMediaDecision { source: None }
            }));
    }

    fn destroy_host(&self) {
        let window = {
            let mut state = self.state.lock().unwrap();
            state.pending_source = None;
            state.host_window.take()
        };
        if let Some(window) = window {
            if !self.host.is_window_destroyed(window) {
                self.host.destroy_window(window);
            }
        }
    }

    fn create_host(&self) -> bool {
        self.destroy_host();
        self.install_display_media_handler();
        let url = self.capture_host_url();
        let window = match self.host.create_host_window(&url) {
            Ok(window) => window,
            Err(error) => {
                self.host
                    .log("warn", &format!("[screenshot] capture host load failed: {error}"));
                return false;
            }
        };
        self.state.lock().unwrap().host_window = Some(window);
        let state_closed = self.state.clone();
        self.host.on_window_closed(
            window,
            Arc::new(move || {
                let mut state = state_closed.lock().unwrap();
                if state.host_window == Some(window) {
                    state.host_window = None;
                }
            }),
        );
        let state_gone = self.state.clone();
        let host_gone = self.host.clone();
        self.host.on_render_process_gone(
            window,
            Arc::new(move || {
                let current = {
                    let state = state_gone.lock().unwrap();
                    state.host_window == Some(window)
                };
                if current {
                    let taken = {
                        let mut state = state_gone.lock().unwrap();
                        state.pending_source = None;
                        state.host_window.take()
                    };
                    if let Some(window) = taken {
                        if !host_gone.is_window_destroyed(window) {
                            host_gone.destroy_window(window);
                        }
                    }
                }
            }),
        );
        true
    }

    fn ensure_host(&self) -> bool {
        let existing = self.state.lock().unwrap().host_window;
        if let Some(window) = existing {
            if host_is_reusable(
                true,
                self.host.is_window_destroyed(window),
                self.host.contents_destroyed(window),
                self.host.contents_crashed(window),
            ) {
                return true;
            }
            self.destroy_host();
        }
        self.create_host()
    }

    pub fn warm_capture_streams(&self, display_ids: &[String]) {
        if self.host.platform() != "win32" {
            return;
        }
        if !self.ensure_host() {
            return;
        }
        let window = match self.state.lock().unwrap().host_window {
            Some(window) => window,
            None => return,
        };
        let sources = match self.host.enumerate_sources() {
            Ok(sources) => sources,
            Err(error) => {
                self.host.log(
                    "warn",
                    &format!("[screenshot] capture stream warmup failed: {error}"),
                );
                return;
            }
        };
        let fallback = find_single_display_source_fallback(&sources, display_ids.len(), |source| {
            source.display_id.clone()
        })
        .cloned();
        for display_id in display_ids {
            if self.state.lock().unwrap().host_window != Some(window) {
                return;
            }
            let has = match self.host.execute_has(window, display_id) {
                Ok(has) => has,
                Err(error) => {
                    self.host.log(
                        "warn",
                        &format!("[screenshot] capture stream warmup failed: {error}"),
                    );
                    return;
                }
            };
            if has {
                continue;
            }
            let source = sources
                .iter()
                .find(|item| item.display_id == *display_id)
                .cloned()
                .or_else(|| fallback.clone());
            let Some(source) = source else {
                continue;
            };
            self.state.lock().unwrap().pending_source = Some(source);
            let result = self.host.execute_start_stream(
                window,
                display_id,
                STREAM_START_TIMEOUT_MS,
            );
            match result {
                Ok(result) => {
                    if result.ok {
                        self.host.log(
                            "info",
                            &format!(
                                "[screenshot] capture stream ready display={} size={}x{}",
                                display_id, result.width, result.height
                            ),
                        );
                    } else {
                        self.host.log(
                            "warn",
                            &format!(
                                "[screenshot] capture stream failed display={} reason={}",
                                display_id,
                                result.error.as_deref().unwrap_or("unknown")
                            ),
                        );
                    }
                }
                Err(error) => {
                    self.host.log(
                        "warn",
                        &format!(
                            "[screenshot] capture stream failed display={} reason={}",
                            display_id, error
                        ),
                    );
                }
            }
            self.state.lock().unwrap().pending_source = None;
        }
    }

    fn discard_failed_grab_host(&self, window: u64) {
        let current = self.state.lock().unwrap().host_window == Some(window);
        if current {
            self.destroy_host();
        }
    }

    pub fn grab_stream_frames(&self, display_ids: &[String]) -> Option<Vec<(String, StreamFrame)>> {
        let window = {
            let state = self.state.lock().unwrap();
            state.host_window?
        };
        if self.host.is_window_destroyed(window)
            || self.host.contents_destroyed(window)
            || self.host.contents_crashed(window)
        {
            return None;
        }
        let mut frames: Vec<(String, StreamFrame)> = Vec::new();
        for display_id in display_ids {
            match self.host.execute_grab(window, display_id, GRAB_TIMEOUT_MS) {
                Ok(frame) => match accept_stream_frame(frame) {
                    Some(frame) => frames.push((display_id.clone(), frame)),
                    None => {
                        self.host.log(
                            "warn",
                            &format!(
                                "[screenshot] capture stream grab returned no frame display={}",
                                display_id
                            ),
                        );
                        self.discard_failed_grab_host(window);
                        return None;
                    }
                },
                Err(error) => {
                    self.host.log(
                        "warn",
                        &format!(
                            "[screenshot] capture stream grab failed display={}: {}",
                            display_id, error
                        ),
                    );
                    self.discard_failed_grab_host(window);
                    return None;
                }
            }
        }
        Some(frames)
    }

    pub fn shutdown_capture_streams(&self) {
        self.destroy_host();
    }

    pub fn reset_capture_streams_for_display_change(&self) {
        self.destroy_host();
    }
}

pub fn warm_capture_streams(host: Arc<dyn CaptureStreamHost>, display_ids: &[String]) {
    CaptureStreamManager::new(host).warm_capture_streams(display_ids);
}

pub fn grab_stream_frames(
    host: Arc<dyn CaptureStreamHost>,
    display_ids: &[String],
) -> Option<Vec<(String, StreamFrame)>> {
    CaptureStreamManager::new(host).grab_stream_frames(display_ids)
}

pub fn shutdown_capture_streams(host: Arc<dyn CaptureStreamHost>) {
    CaptureStreamManager::new(host).shutdown_capture_streams();
}

pub fn reset_capture_streams_for_display_change(host: Arc<dyn CaptureStreamHost>) {
    CaptureStreamManager::new(host).reset_capture_streams_for_display_change();
}

/// `raceHostScript(work, timeoutMs, message)`: races host script execution
/// against a timeout and returns `Err(message)` when elapsed exceeds `timeout_ms`.
pub fn race_host_script<T>(work: impl FnOnce() -> Result<T, String>, timeout_ms: u64, message: &str) -> Result<T, String> {
    let start = std::time::Instant::now();
    let result = work()?;
    if start.elapsed().as_millis() as u64 > timeout_ms {
        return Err(message.to_string());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    #[core::prelude::v1::test]
    fn resolves_capture_host_url() {
        assert_eq!(
            capture_host_url(false, Some("http://localhost:5173/")),
            "http://localhost:5173/capture-host/index.html"
        );
        assert_eq!(
            capture_host_url(false, Some("  ")),
            "app://renderer/capture-host/index.html"
        );
        assert_eq!(
            capture_host_url(true, Some("http://localhost:5173")),
            "app://renderer/capture-host/index.html"
        );
        assert_eq!(
            capture_host_url(false, None),
            "app://renderer/capture-host/index.html"
        );
    }

    #[core::prelude::v1::test]
    fn gates_display_media_and_host_reuse() {
        assert_eq!(display_media_source(true, true, true), Some("pending-source"));
        assert_eq!(display_media_source(false, true, true), None);
        assert_eq!(display_media_source(true, false, true), None);
        assert_eq!(display_media_source(true, true, false), None);
        assert!(host_is_reusable(true, false, false, false));
        assert!(!host_is_reusable(true, true, false, false));
        assert!(!host_is_reusable(true, false, false, true));
        assert!(!host_is_reusable(false, false, false, false));
    }

    #[core::prelude::v1::test]
    fn accepts_only_non_empty_frames() {
        assert_eq!(
            accept_stream_frame(Some(StreamFrame {
                width: 2,
                height: 1,
                data: vec![1, 2],
            })),
            Some(StreamFrame {
                width: 2,
                height: 1,
                data: vec![1, 2],
            })
        );
        assert_eq!(
            accept_stream_frame(Some(StreamFrame {
                width: 0,
                height: 0,
                data: vec![],
            })),
            None
        );
        assert_eq!(accept_stream_frame(None), None);
        assert_eq!((GRAB_TIMEOUT_MS, STREAM_START_TIMEOUT_MS), (1_000, 5_000));
    }

    struct FakeHost {
        platform: String,
        packaged: bool,
        dev_url: Option<String>,
        state: Mutex<FakeState>,
        next_window: AtomicU64,
        create_count: AtomicUsize,
        destroy_count: AtomicUsize,
        start_timeouts: Mutex<Vec<u64>>,
        grab_timeouts: Mutex<Vec<u64>>,
        logs: Mutex<Vec<(String, String)>>,
    }

    #[derive(Default)]
    struct FakeState {
        handler: Option<Arc<dyn Fn(DisplayMediaRequest) -> DisplayMediaDecision + Send + Sync>>,
        closed_handlers: Vec<Arc<dyn Fn() + Send + Sync>>,
        gone_handlers: Vec<Arc<dyn Fn() + Send + Sync>>,
        window_destroyed: bool,
        contents_destroyed: bool,
        contents_crashed: bool,
        has_result: bool,
        has_error: Option<String>,
        sources: Vec<CaptureSource>,
        start_result: Option<StartResult>,
        start_error: Option<String>,
        on_start: Option<Arc<dyn Fn() + Send + Sync>>,
        grab_result: Option<StreamFrame>,
        grab_error: Option<String>,
        create_error: Option<String>,
        decisions: Vec<DisplayMediaDecision>,
    }

    impl FakeHost {
        fn new() -> Arc<Self> {
            Self::with_platform("win32")
        }

        fn with_platform(platform: &str) -> Arc<Self> {
            Arc::new(Self {
                platform: platform.into(),
                packaged: false,
                dev_url: Some("http://dev/".into()),
                state: Mutex::new(FakeState::default()),
                next_window: AtomicU64::new(1),
                create_count: AtomicUsize::new(0),
                destroy_count: AtomicUsize::new(0),
                start_timeouts: Mutex::new(Vec::new()),
                grab_timeouts: Mutex::new(Vec::new()),
                logs: Mutex::new(Vec::new()),
            })
        }
    }

    impl CaptureStreamHost for FakeHost {
        fn platform(&self) -> String {
            self.platform.clone()
        }
        fn is_packaged(&self) -> bool {
            self.packaged
        }
        fn renderer_dev_url(&self) -> Option<String> {
            self.dev_url.clone()
        }
        fn install_display_media_handler(
            &self,
            handler: Arc<dyn Fn(DisplayMediaRequest) -> DisplayMediaDecision + Send + Sync>,
        ) {
            self.state.lock().unwrap().handler = Some(handler);
        }
        fn create_host_window(&self, url: &str) -> Result<u64, String> {
            if !url.ends_with("/capture-host/index.html") {
                return Err("bad url".into());
            }
            self.create_count.fetch_add(1, Ordering::SeqCst);
            let mut state = self.state.lock().unwrap();
            if let Some(error) = state.create_error.clone() {
                return Err(error);
            }
            state.window_destroyed = false;
            state.contents_destroyed = false;
            state.contents_crashed = false;
            Ok(self.next_window.fetch_add(1, Ordering::SeqCst))
        }
        fn is_window_destroyed(&self, _window: u64) -> bool {
            self.state.lock().unwrap().window_destroyed
        }
        fn contents_destroyed(&self, _window: u64) -> bool {
            self.state.lock().unwrap().contents_destroyed
        }
        fn contents_crashed(&self, _window: u64) -> bool {
            self.state.lock().unwrap().contents_crashed
        }
        fn destroy_window(&self, _window: u64) {
            self.destroy_count.fetch_add(1, Ordering::SeqCst);
            self.state.lock().unwrap().window_destroyed = true;
        }
        fn on_window_closed(&self, _window: u64, handler: Arc<dyn Fn() + Send + Sync>) {
            self.state.lock().unwrap().closed_handlers.push(handler);
        }
        fn on_render_process_gone(&self, _window: u64, handler: Arc<dyn Fn() + Send + Sync>) {
            self.state.lock().unwrap().gone_handlers.push(handler);
        }
        fn execute_has(&self, _window: u64, _display_id: &str) -> Result<bool, String> {
            let state = self.state.lock().unwrap();
            if let Some(error) = state.has_error.clone() {
                return Err(error);
            }
            Ok(state.has_result)
        }
        fn execute_start_stream(
            &self,
            _window: u64,
            display_id: &str,
            timeout_ms: u64,
        ) -> Result<StartResult, String> {
            self.start_timeouts.lock().unwrap().push(timeout_ms);
            let (callback, handler) = {
                let state = self.state.lock().unwrap();
                (state.on_start.clone(), state.handler.clone())
            };
            if let Some(callback) = callback {
                callback();
            }
            if let Some(handler) = handler {
                let decision = handler(DisplayMediaRequest {
                    frame_is_host_main_frame: true,
                });
                self.state.lock().unwrap().decisions.push(decision);
            }
            let state = self.state.lock().unwrap();
            if let Some(error) = state.start_error.clone() {
                return Err(error);
            }
            if let Some(result) = state.start_result.clone() {
                return Ok(result);
            }
            Ok(StartResult {
                ok: true,
                width: 100.0,
                height: 50.0,
                error: None,
            })
        }
        fn execute_grab(
            &self,
            _window: u64,
            _display_id: &str,
            timeout_ms: u64,
        ) -> Result<Option<StreamFrame>, String> {
            self.grab_timeouts.lock().unwrap().push(timeout_ms);
            let state = self.state.lock().unwrap();
            if let Some(error) = state.grab_error.clone() {
                return Err(error);
            }
            Ok(state.grab_result.clone())
        }
        fn enumerate_sources(&self) -> Result<Vec<CaptureSource>, String> {
            Ok(self.state.lock().unwrap().sources.clone())
        }
        fn log(&self, level: &str, message: &str) {
            self.logs
                .lock()
                .unwrap()
                .push((level.to_string(), message.to_string()));
        }
    }

    fn source(id: &str, display_id: &str) -> CaptureSource {
        CaptureSource {
            id: id.into(),
            display_id: display_id.into(),
            name: id.into(),
        }
    }

    #[core::prelude::v1::test]
    fn warm_skips_other_platforms_and_handles_fallback_source() {
        let host = FakeHost::new();
        let manager = CaptureStreamManager::new(host.clone());
        let displays = vec!["d1".to_string()];
        {
            let mut state = host.state.lock().unwrap();
            state.sources = vec![source("s1", "")];
            state.has_result = false;
        }
        manager.warm_capture_streams(&displays);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 1);
        assert_eq!(&*host.start_timeouts.lock().unwrap(), &[STREAM_START_TIMEOUT_MS]);
        {
            let state = host.state.lock().unwrap();
            assert_eq!(state.decisions.len(), 1);
            assert_eq!(state.decisions[0].source.as_ref().unwrap().id, "s1");
        }
        let logs = host.logs.lock().unwrap();
        assert!(logs[0].1.contains("ready display=d1 size=100x50"));
        drop(logs);
        manager.warm_capture_streams(&displays);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 1);
        assert_eq!(host.start_timeouts.lock().unwrap().len(), 2);
    }

    #[core::prelude::v1::test]
    fn warm_reports_start_failures_and_errors() {
        let host = FakeHost::new();
        let manager = CaptureStreamManager::new(host.clone());
        let displays = vec!["d1".to_string()];
        {
            let mut state = host.state.lock().unwrap();
            state.sources = vec![source("s1", "d1")];
            state.start_result = Some(StartResult {
                ok: false,
                width: 0.0,
                height: 0.0,
                error: Some("boom".into()),
            });
        }
        manager.warm_capture_streams(&displays);
        let logs = host.logs.lock().unwrap();
        assert!(logs[0].1.contains("reason=boom"));
        drop(logs);
        host.state.lock().unwrap().start_error = Some("stream-start-timeout".into());
        manager.warm_capture_streams(&displays);
        let logs = host.logs.lock().unwrap();
        assert!(logs[1].1.contains("reason=stream-start-timeout"));
        drop(logs);
        {
            let mut state = host.state.lock().unwrap();
            state.has_error = Some("script-failed".into());
        }
        manager.warm_capture_streams(&displays);
        let logs = host.logs.lock().unwrap();
        assert!(logs[2].1.contains("warmup failed: script-failed"));
    }

    #[core::prelude::v1::test]
    fn warm_recreates_destroyed_or_crashed_host_and_stops_on_close() {
        let host = FakeHost::new();
        let manager = CaptureStreamManager::new(host.clone());
        let displays = vec!["d1".to_string()];
        host.state.lock().unwrap().sources = vec![source("s1", "d1")];
        manager.warm_capture_streams(&displays);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 1);
        host.state.lock().unwrap().contents_crashed = true;
        manager.warm_capture_streams(&displays);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 2);
        let closed = host.state.lock().unwrap().closed_handlers.last().unwrap().clone();
        closed();
        manager.warm_capture_streams(&displays);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 3);
        let gone = host.state.lock().unwrap().gone_handlers[2].clone();
        let before = host.destroy_count.load(Ordering::SeqCst);
        gone();
        assert!(host.destroy_count.load(Ordering::SeqCst) > before);
    }

    #[core::prelude::v1::test]
    fn grab_requires_live_host_and_discards_failed_host() {
        let host = FakeHost::new();
        let manager = CaptureStreamManager::new(host.clone());
        let displays = vec!["d1".to_string()];
        assert!(manager.grab_stream_frames(&displays).is_none());
        host.state.lock().unwrap().sources = vec![source("s1", "d1")];
        manager.warm_capture_streams(&displays);
        let frame = StreamFrame {
            width: 10,
            height: 20,
            data: vec![1, 2, 3],
        };
        host.state.lock().unwrap().grab_result = Some(frame.clone());
        assert_eq!(
            manager.grab_stream_frames(&displays),
            Some(vec![("d1".to_string(), frame)])
        );
        assert_eq!(&*host.grab_timeouts.lock().unwrap(), &[GRAB_TIMEOUT_MS]);
        host.state.lock().unwrap().grab_result = Some(StreamFrame::default());
        assert!(manager.grab_stream_frames(&displays).is_none());
        assert_eq!(host.destroy_count.load(Ordering::SeqCst), 1);
        assert!(manager.grab_stream_frames(&displays).is_none());
        manager.shutdown_capture_streams();
        manager.reset_capture_streams_for_display_change();
        assert_eq!(host.create_count.load(Ordering::SeqCst), 1);
    }

    #[core::prelude::v1::test]
    fn non_windows_platform_does_nothing() {
        let host = FakeHost::with_platform("linux");
        let manager = CaptureStreamManager::new(host.clone());
        manager.warm_capture_streams(&["d1".to_string()]);
        assert_eq!(host.create_count.load(Ordering::SeqCst), 0);
        assert!(manager.grab_stream_frames(&["d1".to_string()]).is_none());
    }
}