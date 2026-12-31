//! Port of `packages/app-components/src/chat/useVideoRailPreview.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/chat/useVideoRailPreview.ts";
pub const TS_LINES: usize = 49;
pub const MAX_PREVIEW_BYTES: usize = 2 * 1024 * 1024;
pub const ROOT_MARGIN: &str = "200px";

pub trait VideoRailMediaApi {
    fn get_session_media_blob(&mut self, session_id: &str, file_id: &str, prefix_bytes: usize) -> Result<Vec<u8>, ()>;
    fn get_file_blob(&mut self, file_id: &str, prefix_bytes: usize) -> Result<Vec<u8>, ()>;
}

#[derive(Default)]
pub struct DesktopVideoRailMediaApi;

impl VideoRailMediaApi for DesktopVideoRailMediaApi {
    fn get_session_media_blob(&mut self, _session_id: &str, _file_id: &str, _prefix_bytes: usize) -> Result<Vec<u8>, ()> { Err(()) }
    fn get_file_blob(&mut self, _file_id: &str, _prefix_bytes: usize) -> Result<Vec<u8>, ()> { Err(()) }
}

pub trait VideoThumbnailer {
    fn create_video_thumbnail(&mut self, blob: &[u8], aborted: &impl Fn() -> bool) -> Result<String, ()>;
}

pub struct VideoRailPreviewState {
    pub visible: bool,
    pub thumbnail: Option<String>,
    pub observer_active: bool,
    pub file_id: String,
    pub session_id: Option<String>,
    generation: u64,
}

impl VideoRailPreviewState {
    pub fn new(file_id: &str, session_id: Option<&str>) -> Self {
        Self {
            visible: false,
            thumbnail: None,
            observer_active: false,
            file_id: file_id.to_string(),
            session_id: session_id.map(str::to_string),
            generation: 0,
        }
    }

    pub fn on_mounted(&mut self, host_present: bool, has_intersection_observer: bool) {
        if !has_intersection_observer || !host_present {
            self.visible = true;
            self.observer_active = false;
            return;
        }
        self.observer_active = true;
    }

    pub fn on_intersect(&mut self, is_intersecting: bool, root_margin: &str) -> bool {
        if root_margin != ROOT_MARGIN {
            return false;
        }
        if !is_intersecting {
            return false;
        }
        self.visible = true;
        self.observer_active = false;
        true
    }

    pub fn on_before_unmount(&mut self) {
        self.observer_active = false;
        self.generation += 1;
    }

    pub fn refresh(
        &mut self,
        api: &mut impl VideoRailMediaApi,
        thumbnailer: &mut impl VideoThumbnailer,
        aborted: &impl Fn() -> bool,
    ) {
        self.thumbnail = None;
        if !self.visible {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        let blob = match &self.session_id {
            Some(id) => api.get_session_media_blob(id, &self.file_id, MAX_PREVIEW_BYTES),
            None => api.get_file_blob(&self.file_id, MAX_PREVIEW_BYTES),
        };
        let Ok(blob) = blob else {
            if !aborted() && generation == self.generation {
                self.thumbnail = None;
            }
            return;
        };
        if aborted() {
            return;
        }
        match thumbnailer.create_video_thumbnail(&blob, aborted) {
            Ok(result) => {
                if !aborted() && generation == self.generation {
                    self.thumbnail = Some(result);
                }
            }
            Err(()) => {
                if !aborted() && generation == self.generation {
                    self.thumbnail = None;
                }
            }
        }
    }

    pub fn set_props(&mut self, file_id: &str, session_id: Option<&str>) {
        self.file_id = file_id.to_string();
        self.session_id = session_id.map(str::to_string);
        self.thumbnail = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Api;
    impl VideoRailMediaApi for Api {
        fn get_session_media_blob(&mut self, _: &str, _: &str, prefix: usize) -> Result<Vec<u8>, ()> {
            assert_eq!(prefix, MAX_PREVIEW_BYTES);
            Ok(vec![1, 2, 3])
        }
        fn get_file_blob(&mut self, _: &str, _: usize) -> Result<Vec<u8>, ()> { Ok(vec![4]) }
    }
    struct Thumb {
        fail: bool,
        aborted_after: std::cell::Cell<bool>,
    }
    impl VideoThumbnailer for Thumb {
        fn create_video_thumbnail(&mut self, blob: &[u8], _: &impl Fn() -> bool) -> Result<String, ()> {
            if self.fail { Err(()) } else { Ok(format!("thumb:{}", blob[0])) }
        }
    }

    #[core::prelude::v1::test]
    fn observes_visibility_and_loads_thumbnail() {
        let mut state = VideoRailPreviewState::new("f1", Some("s1"));
        state.on_mounted(true, true);
        assert!(state.observer_active);
        assert!(!state.on_intersect(false, ROOT_MARGIN));
        assert!(state.on_intersect(true, ROOT_MARGIN));
        assert!(!state.observer_active);
        let mut thumb = Thumb { fail: false, aborted_after: std::cell::Cell::new(false) };
        state.refresh(&mut Api, &mut thumb, &|| false);
        assert_eq!(state.thumbnail.as_deref(), Some("thumb:1"));
        let aborted = std::cell::Cell::new(true);
        state.refresh(&mut Api, &mut thumb, &|| aborted.get());
        assert!(state.thumbnail.is_none());
        let mut state2 = VideoRailPreviewState::new("f2", None);
        state2.on_mounted(false, true);
        assert!(state2.visible);
        state2.refresh(&mut Api, &mut thumb, &|| false);
        assert_eq!(state2.thumbnail.as_deref(), Some("thumb:4"));
        state2.on_before_unmount();
        assert!(!state2.observer_active);
    }
}