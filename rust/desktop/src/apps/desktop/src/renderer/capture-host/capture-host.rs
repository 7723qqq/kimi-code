//! Port of `apps/desktop/src/renderer/capture-host/capture-host.ts`.
//!
//! The TS module wires `navigator.mediaDevices.getDisplayMedia`, a `<video>`
//! element and a 2D canvas into `window.__shotCapture`. Rust has no DOM or
//! MediaStream, so this port keeps the portable stream-registry state machine
//! (`startStream`/`stopStream`/`stopAll`/`has`/`grab` bookkeeping and the
//! first-frame timeout rule) behind an injectable backend; the DOM wiring itself
//! stays with the GPUI/webview host.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/capture-host/capture-host.ts";
pub const TS_LINES: usize = 97;

pub const TS_FUNCTIONS: &[&str] = &["startStream", "stopStream", "stopAll", "has", "grab"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const FIRST_FRAME_TIMEOUT_MS: u64 = 3_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamEntry {
    pub stream: String,
    pub video: String,
    pub canvas: String,
    pub ctx: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartResult {
    pub ok: bool,
    pub width: f64,
    pub height: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrabResult {
    pub width: f64,
    pub height: f64,
    pub data: Vec<u8>,
}

/// The DOM-facing half of a stream: everything the registry needs without
/// touching MediaStream or canvas.
pub trait CaptureBackend {
    fn open_stream(&mut self, display_id: &str) -> Result<(String, f64, f64), String>;
    fn stop_tracks(&mut self, stream: &str);
    fn release_video(&mut self, video: &str);
    fn draw_frame(&mut self, entry: &StreamEntry) -> Result<(f64, f64, Vec<u8>), String>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotCaptureHost {
    entries: HashMap<String, StreamEntry>,
}

impl ShotCaptureHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has(&self, display_id: &str) -> bool {
        self.entries.contains_key(display_id)
    }

    pub fn entry(&self, display_id: &str) -> Option<&StreamEntry> {
        self.entries.get(display_id)
    }

    pub fn stop_stream(&mut self, display_id: &str, backend: &mut dyn CaptureBackend) {
        let Some(entry) = self.entries.get(display_id).cloned() else {
            return;
        };
        backend.stop_tracks(&entry.stream);
        backend.release_video(&entry.video);
        self.entries.remove(display_id);
    }

    pub fn stop_all(&mut self, backend: &mut dyn CaptureBackend) {
        let ids: Vec<String> = self.entries.keys().cloned().collect();
        for id in ids {
            self.stop_stream(&id, backend);
        }
    }

    /// TS `startStream`: stop any existing stream for the display, open a new
    /// one, wait for the first frame (3s timeout), then register it. Failures
    /// stop every track of the partially opened stream and return the message.
    pub fn start_stream(
        &mut self,
        display_id: &str,
        backend: &mut dyn CaptureBackend,
        first_frame_ready: impl FnOnce(f64, f64) -> Result<(f64, f64), String>,
    ) -> StartResult {
        self.stop_stream(display_id, backend);
        match backend.open_stream(display_id) {
            Ok((stream, width, height)) => match first_frame_ready(width, height) {
                Ok((width, height)) => {
                    self.entries.insert(
                        display_id.to_string(),
                        StreamEntry {
                            stream,
                            video: format!("video:{display_id}"),
                            canvas: format!("canvas:{display_id}"),
                            ctx: format!("ctx:{display_id}"),
                        },
                    );
                    StartResult { ok: true, width, height, error: None }
                }
                Err(error) => {
                    backend.stop_tracks(&stream);
                    StartResult { ok: false, width: 0.0, height: 0.0, error: Some(error) }
                }
            },
            Err(error) => StartResult { ok: false, width: 0.0, height: 0.0, error: Some(error) },
        }
    }

    pub fn grab(&self, display_id: &str, backend: &mut dyn CaptureBackend) -> Result<GrabResult, String> {
        let Some(entry) = self.entries.get(display_id) else {
            return Err("stream-missing".to_string());
        };
        let (width, height, data) = backend.draw_frame(entry)?;
        Ok(GrabResult { width, height, data })
    }

    /// A track `ended` event removes the entry, exactly like the TS listener.
    pub fn on_track_ended(&mut self, display_id: &str) {
        self.entries.remove(display_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeBackend {
        opened: Vec<String>,
        stopped: Vec<String>,
        released: Vec<String>,
        frame: Option<(f64, f64, Vec<u8>)>,
    }

    impl CaptureBackend for FakeBackend {
        fn open_stream(&mut self, display_id: &str) -> Result<(String, f64, f64), String> {
            self.opened.push(display_id.to_string());
            Ok((format!("stream:{display_id}"), 640.0, 480.0))
        }
        fn stop_tracks(&mut self, stream: &str) {
            self.stopped.push(stream.to_string());
        }
        fn release_video(&mut self, video: &str) {
            self.released.push(video.to_string());
        }
        fn draw_frame(&mut self, _: &StreamEntry) -> Result<(f64, f64, Vec<u8>), String> {
            self.frame.clone().ok_or_else(|| "canvas-unavailable".to_string())
        }
    }

    #[core::prelude::v1::test]
    fn registers_streams_after_first_frame() {
        let mut host = ShotCaptureHost::new();
        let mut backend = FakeBackend::default();
        let started = host.start_stream("d1", &mut backend, |w, h| Ok((w, h)));
        assert!(started.ok);
        assert_eq!((started.width, started.height), (640.0, 480.0));
        assert!(host.has("d1"));
        assert_eq!(host.entry("d1").unwrap().stream, "stream:d1");

        // Restart stops the previous stream first.
        let _ = host.start_stream("d1", &mut backend, |w, h| Ok((w, h)));
        assert_eq!(backend.stopped, vec!["stream:d1".to_string()]);
        assert_eq!(backend.released, vec!["video:d1".to_string()]);
        assert_eq!(backend.opened.len(), 2);
    }

    #[core::prelude::v1::test]
    fn failed_first_frame_stops_partial_stream() {
        let mut host = ShotCaptureHost::new();
        let mut backend = FakeBackend::default();
        let failed = host.start_stream("d2", &mut backend, |_, _| Err("first-frame-timeout".to_string()));
        assert!(!failed.ok);
        assert_eq!(failed.error.as_deref(), Some("first-frame-timeout"));
        assert_eq!(failed.width, 0.0);
        assert!(!host.has("d2"));
        assert_eq!(backend.stopped, vec!["stream:d2".to_string()]);

        let mut backend = FakeBackend { opened: vec![], ..Default::default() };
        let mut missing = MissingBackend;
        let failed = host.start_stream("d3", &mut missing, |w, h| Ok((w, h)));
        assert!(!failed.ok);
        assert_eq!(failed.error.as_deref(), Some("no-video-track"));
        let _ = backend;
    }

    struct MissingBackend;

    impl CaptureBackend for MissingBackend {
        fn open_stream(&mut self, _: &str) -> Result<(String, f64, f64), String> {
            Err("no-video-track".to_string())
        }
        fn stop_tracks(&mut self, _: &str) {}
        fn release_video(&mut self, _: &str) {}
        fn draw_frame(&mut self, _: &StreamEntry) -> Result<(f64, f64, Vec<u8>), String> {
            Err("stream-missing".to_string())
        }
    }

    #[core::prelude::v1::test]
    fn grabs_frames_and_cleans_up() {
        let mut host = ShotCaptureHost::new();
        let mut backend = FakeBackend::default();
        let _ = host.start_stream("d1", &mut backend, |w, h| Ok((w, h)));
        assert_eq!(host.grab("d1", &mut backend).unwrap_err(), "canvas-unavailable");
        backend.frame = Some((2.0, 1.0, vec![1, 2, 3]));
        let grabbed = host.grab("d1", &mut backend).unwrap();
        assert_eq!((grabbed.width, grabbed.height), (2.0, 1.0));
        assert_eq!(grabbed.data, vec![1, 2, 3]);
        assert_eq!(host.grab("missing", &mut backend).unwrap_err(), "stream-missing");

        host.on_track_ended("d1");
        assert!(!host.has("d1"));
        let _ = host.start_stream("d1", &mut backend, |w, h| Ok((w, h)));
        let _ = host.start_stream("d2", &mut backend, |w, h| Ok((w, h)));
        host.stop_all(&mut backend);
        assert!(!host.has("d1") && !host.has("d2"));
    }
}
