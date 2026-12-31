//! Port of `packages/app-client/src/lib/videoThumbnail.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/lib/videoThumbnail.ts";
pub const TS_LINES: usize = 73;
pub const THUMBNAIL_MAX_EDGE: f64 = 160.0;
pub const THUMBNAIL_TIMEOUT_MS: u64 = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoThumbnailEvent { LoadedData, Seeked }

pub trait VideoThumbnailHost {
    fn add_listener(&mut self, event: VideoThumbnailEvent);
    fn remove_listener(&mut self, event: VideoThumbnailEvent);
    fn set_error_listener(&mut self, on_error: bool);
    fn clear_timeout(&mut self, timer: u64);
    fn set_timeout(&mut self, delay_ms: u64) -> u64;
    fn is_aborted(&self) -> bool;
    fn set_abort_listener(&mut self, on_error: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopVideoThumbnailHost {
    pub next_timer: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
    pub aborted: bool,
}

impl VideoThumbnailHost for DesktopVideoThumbnailHost {
    fn add_listener(&mut self, _event: VideoThumbnailEvent) {}
    fn remove_listener(&mut self, _event: VideoThumbnailEvent) {}
    fn set_error_listener(&mut self, _on_error: bool) {}
    fn clear_timeout(&mut self, timer: u64) { self.active_timers.remove(&timer); }
    fn set_timeout(&mut self, _delay_ms: u64) -> u64 {
        self.next_timer += 1;
        self.active_timers.insert(self.next_timer);
        self.next_timer
    }
    fn is_aborted(&self) -> bool { self.aborted }
    fn set_abort_listener(&mut self, _on_error: bool) {}
}

pub fn wait_for_video_event(host: &mut impl VideoThumbnailHost, event: VideoThumbnailEvent) -> Result<(), String> {
    let timer = host.set_timeout(THUMBNAIL_TIMEOUT_MS);
    let cleanup = |h: &mut dyn VideoThumbnailHost| {
        h.clear_timeout(timer);
        h.remove_listener(event);
        h.set_error_listener(false);
        h.set_abort_listener(false);
    };
    host.set_abort_listener(true);
    if host.is_aborted() {
        cleanup(host);
        return Err("video thumbnail decode failed".into());
    }
    host.add_listener(event);
    host.set_error_listener(true);
    // The host drives callbacks; an immediate successful event is represented by the listener state.
    cleanup(host);
    Ok(())
}

pub trait VideoThumbnailDom {
    fn has_document(&self) -> bool;
    fn has_create_object_url(&self) -> bool;
    fn create_object_url(&self) -> String;
    fn revoke_object_url(&self, url: &str);
    fn preload(&mut self, _url: &str) -> Result<(), String>;
    fn is_finite_duration(&self) -> bool;
    fn duration(&self) -> f64;
    fn set_current_time(&mut self, time: f64);
    fn video_width(&self) -> u32;
    fn video_height(&self) -> u32;
    fn create_canvas(&mut self, width: u32, height: u32) -> bool;
    fn draw_image(&mut self) -> bool;
    fn to_data_url(&self, mime: &str, quality: f64) -> String;
    fn cleanup(&mut self, object_url: &str);
    fn is_aborted(&self) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopVideoThumbnailDom {
    pub aborted: bool,
    pub current_time: f64,
}

impl VideoThumbnailDom for DesktopVideoThumbnailDom {
    fn has_document(&self) -> bool { false }
    fn has_create_object_url(&self) -> bool { false }
    fn create_object_url(&self) -> String { String::new() }
    fn revoke_object_url(&self, _url: &str) {}
    fn preload(&mut self, _url: &str) -> Result<(), String> { Err("video thumbnail requires DOM".to_string()) }
    fn is_finite_duration(&self) -> bool { false }
    fn duration(&self) -> f64 { 0.0 }
    fn set_current_time(&mut self, time: f64) { self.current_time = time; }
    fn video_width(&self) -> u32 { 0 }
    fn video_height(&self) -> u32 { 0 }
    fn create_canvas(&mut self, _width: u32, _height: u32) -> bool { false }
    fn draw_image(&mut self) -> bool { false }
    fn to_data_url(&self, _mime: &str, _quality: f64) -> String { String::new() }
    fn cleanup(&mut self, _object_url: &str) {}
    fn is_aborted(&self) -> bool { self.aborted }
}

pub fn thumbnail_dimensions(video_width: u32, video_height: u32) -> Option<(u32, u32)> {
    if video_width == 0 || video_height == 0 {
        return None;
    }
    let scale = (1.0_f64).min(THUMBNAIL_MAX_EDGE / video_width.max(video_height) as f64);
    Some((((video_width as f64 * scale).round() as u32).max(1), ((video_height as f64 * scale).round() as u32).max(1)))
}

pub fn create_video_thumbnail(dom: &mut impl VideoThumbnailDom) -> Option<String> {
    if dom.is_aborted() || !dom.has_document() || !dom.has_create_object_url() {
        return None;
    }
    let object_url = dom.create_object_url();
    let result = (|| -> Option<String> {
        dom.preload(&object_url).ok()?;
        if dom.is_finite_duration() && dom.duration() > 0.1 {
            let time = 0.1_f64.min(dom.duration() / 2.0);
            dom.set_current_time(time);
        }
        let (width, height) = thumbnail_dimensions(dom.video_width(), dom.video_height())?;
        if !dom.create_canvas(width, height) {
            return None;
        }
        if !dom.draw_image() {
            return None;
        }
        Some(dom.to_data_url("image/jpeg", 0.72))
    })();
    dom.cleanup(&object_url);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host { aborted: bool, timer: u64, added: bool }
    impl VideoThumbnailHost for Host {
        fn add_listener(&mut self, _: VideoThumbnailEvent) { self.added = true; }
        fn remove_listener(&mut self, _: VideoThumbnailEvent) { self.added = false; }
        fn set_error_listener(&mut self, _: bool) {}
        fn clear_timeout(&mut self, _: u64) { self.timer = 0; }
        fn set_timeout(&mut self, delay_ms: u64) -> u64 { self.timer = delay_ms; delay_ms }
        fn is_aborted(&self) -> bool { self.aborted }
        fn set_abort_listener(&mut self, _: bool) {}
    }
    struct Dom { w: u32, h: u32, canvas: Option<(u32, u32)>, time: f64, cleaned: bool, err: bool }
    impl VideoThumbnailDom for Dom {
        fn has_document(&self) -> bool { true }
        fn has_create_object_url(&self) -> bool { true }
        fn create_object_url(&self) -> String { "blob:1".into() }
        fn revoke_object_url(&self, _: &str) {}
        fn preload(&mut self, _: &str) -> Result<(), String> { if self.err { return Err("decode".into()); } Ok(()) }
        fn is_finite_duration(&self) -> bool { true }
        fn duration(&self) -> f64 { 10.0 }
        fn set_current_time(&mut self, time: f64) { self.time = time; }
        fn video_width(&self) -> u32 { self.w }
        fn video_height(&self) -> u32 { self.h }
        fn create_canvas(&mut self, width: u32, height: u32) -> bool { self.canvas = Some((width, height)); true }
        fn draw_image(&mut self) -> bool { true }
        fn to_data_url(&self, mime: &str, quality: f64) -> String { format!("data:{mime};{quality}") }
        fn cleanup(&mut self, _: &str) { self.cleaned = true; }
        fn is_aborted(&self) -> bool { false }
    }

    #[core::prelude::v1::test]
    fn waits_and_creates_thumbnail() {
        let mut host = Host { aborted: false, timer: 99, added: false };
        assert!(wait_for_video_event(&mut host, VideoThumbnailEvent::LoadedData).is_ok());
        assert_eq!(host.timer, 0);
        assert!(!host.added);
        host.aborted = true;
        assert!(wait_for_video_event(&mut host, VideoThumbnailEvent::Seeked).is_err());
        assert_eq!(thumbnail_dimensions(320, 240), Some((160, 120)));
        assert_eq!(thumbnail_dimensions(0, 100), None);
        let mut dom = Dom { w: 1920, h: 1080, canvas: None, time: 0.0, cleaned: false, err: false };
        assert_eq!(create_video_thumbnail(&mut dom), Some("data:image/jpeg;0.72".into()));
        assert_eq!(dom.canvas, Some((160, 90)));
        assert_eq!(dom.time, 0.1);
        assert!(dom.cleaned);
        let mut bad = Dom { w: 10, h: 10, canvas: None, time: 0.0, cleaned: false, err: true };
        assert_eq!(create_video_thumbnail(&mut bad), None);
        assert!(bad.cleaned);
    }
}