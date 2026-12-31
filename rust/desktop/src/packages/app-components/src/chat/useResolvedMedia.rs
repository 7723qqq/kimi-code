//! Port of `packages/app-components/src/chat/useResolvedMedia.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/chat/useResolvedMedia.ts";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &["useResolvedMedia"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedMediaStatus {
    Idle,
    Loading,
    Ready,
    Error,
}

impl ResolvedMediaStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResolvedMediaStatus::Idle => "idle",
            ResolvedMediaStatus::Loading => "loading",
            ResolvedMediaStatus::Ready => "ready",
            ResolvedMediaStatus::Error => "error",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedMediaSource {
    pub url: String,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
}

pub enum MediaFetchOutcome {
    Ready(String),
    Pending,
}

pub trait ResolvedMediaHost {
    fn revoke_object_url(&mut self, url: &str);
    fn begin_media_fetch(
        &mut self,
        session_id: Option<&str>,
        file_id: &str,
    ) -> Option<Result<String, String>>;
    fn observe_intersection(&mut self, observer_id: u64);
    fn disconnect_observer(&mut self, observer_id: u64);
}

pub struct DesktopResolvedMediaHost<'a> {
    pub http: crate::packages::app_core::src::api::daemon::http::Http,
    pub origin: crate::prelude::AttachmentOrigin,
    pub intersection: &'a mut dyn FnMut(u64, bool),
    resources: std::collections::HashMap<String, std::path::PathBuf>,
    observers: std::collections::HashSet<u64>,
}

impl<'a> DesktopResolvedMediaHost<'a> {
    pub fn new(http: crate::packages::app_core::src::api::daemon::http::Http, origin: crate::prelude::AttachmentOrigin, intersection: &'a mut dyn FnMut(u64, bool)) -> Self {
        Self { http, origin, intersection, resources: Default::default(), observers: Default::default() }
    }

    fn fetch(&mut self, session_id: Option<&str>, file_id: &str) -> Result<String, String> {
        use crate::prelude::*;
        use crate::packages::app_core::src::api::daemon::client::{attachment_media_path, random_hex16};
        if session_id.is_some() && session_id != self.origin.session_id.as_deref() { return Err("media session differs from its attachment origin".into()); }
        let route = attachment_media_path(&self.http, &self.origin, file_id)?;
        let bytes = self.http.request_bytes(&route)?;
        let directory = kimi_home().join("media-cache");
        std::fs::create_dir_all(&directory).map_err(|error| format!("create media cache: {error}"))?;
        let extension = Desktop::media_image_format(&bytes).map(|format| format.extension().to_string()).unwrap_or_else(|| "bin".into());
        let path = directory.join(format!("resolved-{}.{}", random_hex16(), extension));
        let url = url::Url::from_file_path(&path).map_err(|_| "media cache path must be absolute")?.to_string();
        let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|error| format!("create resolved media: {error}"))?;
        if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            if let Err(cleanup) = std::fs::remove_file(&path) { crate::packages::app_components::src::composables::desktopHost::warn(&cleanup.to_string()); }
            return Err(format!("write resolved media: {error}"));
        }
        self.resources.insert(url.clone(), path); Ok(url)
    }
}

impl ResolvedMediaHost for DesktopResolvedMediaHost<'_> {
    fn revoke_object_url(&mut self, url: &str) {
        if let Some(path) = self.resources.remove(url) { if let Err(error) = std::fs::remove_file(&path) {
            if error.kind() != std::io::ErrorKind::NotFound { crate::packages::app_components::src::composables::desktopHost::warn(&format!("release resolved media: {error}")); }
        } }
    }
    fn begin_media_fetch(&mut self, session_id: Option<&str>, file_id: &str) -> Option<Result<String, String>> { Some(self.fetch(session_id, file_id)) }
    fn observe_intersection(&mut self, observer_id: u64) { if self.observers.insert(observer_id) { (self.intersection)(observer_id, true); } }
    fn disconnect_observer(&mut self, observer_id: u64) { if self.observers.remove(&observer_id) { (self.intersection)(observer_id, false); } }
}

impl Drop for DesktopResolvedMediaHost<'_> {
    fn drop(&mut self) {
        for observer in self.observers.drain() { (self.intersection)(observer, false); }
        for url in self.resources.keys().cloned().collect::<Vec<_>>() { self.revoke_object_url(&url); }
    }
}

pub const MEDIA_OBSERVER_ID: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchKey {
    file_id: Option<String>,
    session_id: Option<String>,
    url: String,
    visible: bool,
    retry_tick: u64,
}

pub struct ResolvedMediaController {
    source: Box<dyn FnMut() -> ResolvedMediaSource>,
    resolved_url: String,
    status: ResolvedMediaStatus,
    visible: bool,
    retry_tick: u64,
    object_url: Option<String>,
    request_seq: u64,
    pending_seq: Option<u64>,
    disposed: bool,
    observer_active: bool,
    last_key: WatchKey,
}

impl ResolvedMediaController {
    pub fn new(source: impl FnMut() -> ResolvedMediaSource + 'static) -> Self {
        let mut source = Box::new(source);
        let initial = source();
        let has_file = initial.file_id.is_some();
        let resolved_url = if has_file { String::new() } else { initial.url.clone() };
        let status = if has_file {
            ResolvedMediaStatus::Idle
        } else if initial.url.is_empty() {
            ResolvedMediaStatus::Error
        } else {
            ResolvedMediaStatus::Loading
        };
        let visible = !has_file;
        let last_key = WatchKey {
            file_id: initial.file_id,
            session_id: initial.session_id,
            url: initial.url,
            visible,
            retry_tick: 0,
        };
        Self {
            source,
            resolved_url,
            status,
            visible,
            retry_tick: 0,
            object_url: None,
            request_seq: 0,
            pending_seq: None,
            disposed: false,
            observer_active: false,
            last_key,
        }
    }

    pub fn resolved_url(&self) -> &str {
        &self.resolved_url
    }

    pub fn status(&self) -> ResolvedMediaStatus {
        self.status
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn retry_tick(&self) -> u64 {
        self.retry_tick
    }

    pub fn pending_seq(&self) -> Option<u64> {
        self.pending_seq
    }

    fn revoke(&mut self, host: &mut dyn ResolvedMediaHost) {
        if let Some(object_url) = self.object_url.take() {
            host.revoke_object_url(&object_url);
        }
    }

    fn disconnect_observer(&mut self, host: &mut dyn ResolvedMediaHost) {
        if self.observer_active {
            self.observer_active = false;
            host.disconnect_observer(MEDIA_OBSERVER_ID);
        }
    }

    pub fn mark_loaded(&mut self) {
        if self.status == ResolvedMediaStatus::Error && self.resolved_url.is_empty() {
            return;
        }
        self.status = ResolvedMediaStatus::Ready;
    }

    pub fn mark_error(&mut self) {
        if self.resolved_url.is_empty() && self.status == ResolvedMediaStatus::Idle {
            return;
        }
        self.status = ResolvedMediaStatus::Error;
    }

    fn resolve(&mut self, host: &mut dyn ResolvedMediaHost) {
        self.request_seq += 1;
        let seq = self.request_seq;
        let source = (self.source)();
        let Some(file_id) = source.file_id else {
            self.revoke(host);
            self.resolved_url = source.url.clone();
            self.status = if source.url.is_empty() {
                ResolvedMediaStatus::Error
            } else {
                ResolvedMediaStatus::Loading
            };
            self.pending_seq = None;
            return;
        };
        self.revoke(host);
        self.resolved_url.clear();
        if !self.visible {
            self.status = ResolvedMediaStatus::Idle;
            self.pending_seq = None;
            return;
        }
        self.status = ResolvedMediaStatus::Loading;
        match host.begin_media_fetch(source.session_id.as_deref(), &file_id) {
            None => {
                self.pending_seq = Some(seq);
            }
            Some(Ok(next_url)) => {
                if self.disposed || seq != self.request_seq {
                    host.revoke_object_url(&next_url);
                    return;
                }
                self.object_url = Some(next_url.clone());
                self.resolved_url = next_url;
                self.pending_seq = None;
            }
            Some(Err(_)) => {
                if self.disposed || seq != self.request_seq {
                    return;
                }
                self.resolved_url.clear();
                self.status = ResolvedMediaStatus::Error;
                self.pending_seq = None;
            }
        }
    }

    pub fn sync(&mut self, host: &mut dyn ResolvedMediaHost) {
        let next = (self.source)();
        let key = WatchKey {
            file_id: next.file_id,
            session_id: next.session_id,
            url: next.url,
            visible: self.visible,
            retry_tick: self.retry_tick,
        };
        if key == self.last_key {
            return;
        }
        self.last_key = key;
        self.resolve(host);
    }

    pub fn complete_fetch(
        &mut self,
        seq: u64,
        outcome: Result<String, String>,
        host: &mut dyn ResolvedMediaHost,
    ) {
        if self.pending_seq == Some(seq) {
            self.pending_seq = None;
        }
        if self.disposed || seq != self.request_seq {
            if let Ok(url) = outcome {
                host.revoke_object_url(&url);
            }
            return;
        }
        match outcome {
            Ok(next_url) => {
                self.object_url = Some(next_url.clone());
                self.resolved_url = next_url;
            }
            Err(_) => {
                self.resolved_url.clear();
                self.status = ResolvedMediaStatus::Error;
            }
        }
    }

    pub fn mount(
        &mut self,
        has_intersection_observer: bool,
        element_present: bool,
        host: &mut dyn ResolvedMediaHost,
    ) {
        if self.visible {
            return;
        }
        if has_intersection_observer && element_present {
            self.observer_active = true;
            host.observe_intersection(MEDIA_OBSERVER_ID);
        } else {
            self.visible = true;
            self.sync(host);
        }
    }

    pub fn on_intersection(&mut self, intersecting: bool, host: &mut dyn ResolvedMediaHost) {
        if intersecting {
            self.visible = true;
            self.disconnect_observer(host);
            self.sync(host);
        }
    }

    pub fn retry(&mut self, host: &mut dyn ResolvedMediaHost) {
        self.visible = true;
        self.retry_tick += 1;
        self.sync(host);
    }

    pub fn unmount(&mut self, host: &mut dyn ResolvedMediaHost) {
        self.disposed = true;
        self.request_seq += 1;
        self.disconnect_observer(host);
        self.revoke(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[core::prelude::v1::test]
    fn desktop_media_host_validates_origin_and_releases_observers() {
        use crate::prelude::*;
        let http = crate::packages::app_core::src::api::daemon::http::Http { addr: "127.0.0.1:0".into(), token: Default::default(), token_from_file: false,
            host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default() };
        let mut observed = Vec::new();
        {
            let mut intersection = |id, active| observed.push((id, active));
            let mut host = DesktopResolvedMediaHost::new(http, AttachmentOrigin { session_id: Some("origin".into()), ..Default::default() }, &mut intersection);
            assert_eq!(host.begin_media_fetch(Some("other"), "file"), Some(Err("media session differs from its attachment origin".into())));
            host.observe_intersection(1); host.observe_intersection(1);
            host.disconnect_observer(1); host.observe_intersection(2);
        }
        assert_eq!(observed, vec![(1, true), (1, false), (2, true), (2, false)]);
    }

    #[derive(Default)]
    struct HostState {
        created: Vec<String>,
        revoked: Vec<String>,
        fetch_calls: Vec<(Option<String>, String)>,
        outcomes: Vec<Option<Result<String, String>>>,
        observed: Vec<u64>,
        disconnected: Vec<u64>,
    }

    struct Host {
        state: Rc<RefCell<HostState>>,
    }

    impl Host {
        fn new() -> (Self, Rc<RefCell<HostState>>) {
            let state = Rc::new(RefCell::new(HostState::default()));
            (Self { state: state.clone() }, state)
        }
    }

    impl ResolvedMediaHost for Host {
        fn revoke_object_url(&mut self, url: &str) {
            self.state.borrow_mut().revoked.push(url.to_string());
        }
        fn begin_media_fetch(
            &mut self,
            session_id: Option<&str>,
            file_id: &str,
        ) -> Option<Result<String, String>> {
            let mut state = self.state.borrow_mut();
            state.fetch_calls.push((session_id.map(str::to_string), file_id.to_string()));
            let outcome = if state.outcomes.is_empty() { None } else { state.outcomes.remove(0) };
            outcome
        }
        fn observe_intersection(&mut self, observer_id: u64) {
            self.state.borrow_mut().observed.push(observer_id);
        }
        fn disconnect_observer(&mut self, observer_id: u64) {
            self.state.borrow_mut().disconnected.push(observer_id);
        }
    }

    #[core::prelude::v1::test]
    fn revokes_stale_urls_when_source_changes_or_unmounts() {
        let (mut host, state) = Host::new();
        let file_id = Rc::new(RefCell::new("f1".to_string()));
        let file_cb = file_id.clone();
        let mut controller = ResolvedMediaController::new(move || ResolvedMediaSource {
            url: "/api/v1/files/x".into(),
            file_id: Some(file_cb.borrow().clone()),
            session_id: None,
        });
        // Immediate watch yields idle, and mounting with no observer flips visibility.
        controller.mount(false, false, &mut host);
        assert_eq!(controller.status(), ResolvedMediaStatus::Loading);
        let first_seq = controller.pending_seq().unwrap();
        *file_id.borrow_mut() = "f2".to_string();
        controller.sync(&mut host);
        let second_seq = controller.pending_seq().unwrap();
        assert_ne!(first_seq, second_seq);
        controller.complete_fetch(first_seq, Ok("blob:mock-0".into()), &mut host);
        assert_eq!(state.borrow().revoked, vec!["blob:mock-0"]);
        assert_eq!(controller.resolved_url(), "");
        controller.complete_fetch(second_seq, Ok("blob:mock-1".into()), &mut host);
        assert_eq!(controller.resolved_url(), "blob:mock-1");
        controller.unmount(&mut host);
        assert_eq!(state.borrow().revoked, vec!["blob:mock-0", "blob:mock-1"]);
    }

    #[core::prelude::v1::test]
    fn transitions_to_error_and_recovers_on_retry() {
        let (mut host, state) = Host::new();
        {
            let mut s = state.borrow_mut();
            s.outcomes.push(Some(Err("boom".into())));
            s.outcomes.push(Some(Ok("blob:mock-0".into())));
        }
        let mut controller = ResolvedMediaController::new(|| ResolvedMediaSource {
            url: "/api/v1/files/y".into(),
            file_id: Some("f9".into()),
            session_id: Some("s9".into()),
        });
        controller.mount(false, false, &mut host);
        assert_eq!(controller.status(), ResolvedMediaStatus::Error);
        assert_eq!(controller.resolved_url(), "");
        controller.retry(&mut host);
        assert_eq!(controller.resolved_url(), "blob:mock-0");
        assert_eq!(state.borrow().fetch_calls.len(), 2);
        assert_eq!(state.borrow().fetch_calls[0], (Some("s9".to_string()), "f9".to_string()));
    }

    #[core::prelude::v1::test]
    fn waits_for_intersection_observer_before_fetching() {
        let (mut host, state) = Host::new();
        let mut controller = ResolvedMediaController::new(|| ResolvedMediaSource {
            url: "/api/v1/files/z".into(),
            file_id: Some("fz".into()),
            session_id: None,
        });
        controller.mount(true, true, &mut host);
        assert_eq!(controller.status(), ResolvedMediaStatus::Idle);
        assert!(state.borrow().fetch_calls.is_empty());
        assert_eq!(state.borrow().observed, vec![MEDIA_OBSERVER_ID]);
        state.borrow_mut().outcomes.push(Some(Ok("blob:mock-0".into())));
        controller.on_intersection(true, &mut host);
        assert_eq!(state.borrow().disconnected, vec![MEDIA_OBSERVER_ID]);
        assert_eq!(state.borrow().fetch_calls.len(), 1);
        assert_eq!(controller.resolved_url(), "blob:mock-0");
    }

    #[core::prelude::v1::test]
    fn marks_loaded_and_error_only_for_mounted_media() {
        let (mut host, _) = Host::new();
        let mut controller = ResolvedMediaController::new(|| ResolvedMediaSource {
            url: "/a.png".into(),
            file_id: None,
            session_id: None,
        });
        assert_eq!(controller.status(), ResolvedMediaStatus::Loading);
        controller.mark_error();
        assert_eq!(controller.status(), ResolvedMediaStatus::Error);
        controller.mark_loaded();
        assert_eq!(controller.status(), ResolvedMediaStatus::Ready);
        let mut idle = ResolvedMediaController::new(|| ResolvedMediaSource {
            url: "/a.png".into(),
            file_id: Some("f".into()),
            session_id: None,
        });
        idle.mark_error();
        assert_eq!(idle.status(), ResolvedMediaStatus::Idle);
        let _ = &mut host;
    }
}
