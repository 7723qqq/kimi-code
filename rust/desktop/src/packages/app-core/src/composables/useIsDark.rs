//! Port of `packages/app-core/src/composables/useIsDark.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useIsDark.ts";
pub const TS_LINES: usize = 32;

pub type Unsubscribe = Box<dyn Fn() + Send + Sync>;

pub fn compute_is_dark(color_scheme: Option<&str>, prefers_dark: bool) -> bool {
    match color_scheme {
        Some("dark") => true,
        Some("light") => false,
        _ => prefers_dark,
    }
}

pub trait ColorSchemeHost: Send + Sync {
    fn color_scheme(&self) -> Option<String>;
    fn prefers_dark(&self) -> bool;
    fn on_color_scheme_change(&self, run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe;
    fn on_media_change(&self, run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe;
}

#[derive(Default)]
pub struct DesktopColorSchemeHost {
    pub prefers_dark_flag: bool,
}

impl ColorSchemeHost for DesktopColorSchemeHost {
    fn color_scheme(&self) -> Option<String> {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        Some(crate::apps::desktop::src::main::app::ui_state::get_color_scheme(&path).to_string())
    }
    fn prefers_dark(&self) -> bool {
        self.prefers_dark_flag
    }
    fn on_color_scheme_change(&self, _run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe {
        Box::new(|| {})
    }
    fn on_media_change(&self, _run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe {
        Box::new(|| {})
    }
}

struct SharedIsDarkState {
    value: bool,
    started: bool,
    unsubs: Vec<Unsubscribe>,
}

#[derive(Clone)]
pub struct UseIsDark {
    state: Arc<Mutex<SharedIsDarkState>>,
}

impl UseIsDark {
    pub fn value(&self) -> bool {
        self.state.lock().unwrap().value
    }

    pub fn is_started(&self) -> bool {
        self.state.lock().unwrap().started
    }
}

impl Default for UseIsDark {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(SharedIsDarkState {
                value: false,
                started: false,
                unsubs: Vec::new(),
            })),
        }
    }
}

fn start_is_dark(handle: &UseIsDark, host: Option<Arc<dyn ColorSchemeHost>>) {
    let Some(host) = host else {
        return;
    };
    {
        let mut state = handle.state.lock().unwrap();
        if state.started {
            return;
        }
        state.started = true;
        state.value = compute_is_dark(host.color_scheme().as_deref(), host.prefers_dark());
    }
    let recompute = |state: &Arc<Mutex<SharedIsDarkState>>,
                     host: &Arc<dyn ColorSchemeHost>| {
        let next = compute_is_dark(host.color_scheme().as_deref(), host.prefers_dark());
        state.lock().unwrap().value = next;
    };
    let state_for_scheme = handle.state.clone();
    let host_for_scheme = host.clone();
    let scheme_unsub = host.on_color_scheme_change(Arc::new(move || {
        recompute(&state_for_scheme, &host_for_scheme);
    }));
    let state_for_media = handle.state.clone();
    let host_for_media = host.clone();
    let media_unsub = host.on_media_change(Arc::new(move || {
        recompute(&state_for_media, &host_for_media);
    }));
    let mut state = handle.state.lock().unwrap();
    state.unsubs.push(scheme_unsub);
    state.unsubs.push(media_unsub);
}

pub fn use_is_dark(host: Option<Arc<dyn ColorSchemeHost>>) -> UseIsDark {
    static SHARED: std::sync::OnceLock<Mutex<UseIsDark>> = std::sync::OnceLock::new();
    let shared = SHARED.get_or_init(|| Mutex::new(UseIsDark::default()));
    let handle = shared.lock().unwrap().clone();
    start_is_dark(&handle, host);
    handle
}

#[cfg(test)]
fn fresh_is_dark(host: Option<Arc<dyn ColorSchemeHost>>) -> UseIsDark {
    let handle = UseIsDark::default();
    start_is_dark(&handle, host);
    handle
}

#[derive(Debug, Default)]
pub struct IsDarkState {
    pub value: bool,
    started: bool,
}

impl IsDarkState {
    pub fn start(&mut self, color_scheme: Option<&str>, prefers_dark: bool) {
        if self.started {
            return;
        }
        self.started = true;
        self.value = compute_is_dark(color_scheme, prefers_dark);
    }

    pub fn recompute(&mut self, color_scheme: Option<&str>, prefers_dark: bool) {
        self.value = compute_is_dark(color_scheme, prefers_dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[core::prelude::v1::test]
    fn scheme_wins_over_media() {
        assert!(compute_is_dark(Some("dark"), false));
        assert!(!compute_is_dark(Some("light"), true));
        assert!(compute_is_dark(None, true));
        assert!(!compute_is_dark(Some("system"), false));
        let mut s = IsDarkState::default();
        s.start(Some("dark"), false);
        assert!(s.value);
        s.start(Some("light"), true);
        assert!(s.value);
        s.recompute(Some("light"), true);
        assert!(!s.value);
    }

    struct TestHost {
        scheme: Mutex<Option<String>>,
        prefers_dark: Mutex<bool>,
        scheme_listeners: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
        media_listeners: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
        registrations: AtomicUsize,
    }

    impl TestHost {
        fn new(scheme: Option<&str>, prefers_dark: bool) -> Arc<Self> {
            Arc::new(Self {
                scheme: Mutex::new(scheme.map(str::to_string)),
                prefers_dark: Mutex::new(prefers_dark),
                scheme_listeners: Mutex::new(Vec::new()),
                media_listeners: Mutex::new(Vec::new()),
                registrations: AtomicUsize::new(0),
            })
        }

        fn set_scheme(&self, value: Option<&str>) {
            *self.scheme.lock().unwrap() = value.map(str::to_string);
            for listener in self.scheme_listeners.lock().unwrap().clone() {
                listener();
            }
        }

        fn set_media(&self, value: bool) {
            *self.prefers_dark.lock().unwrap() = value;
            for listener in self.media_listeners.lock().unwrap().clone() {
                listener();
            }
        }
    }

    impl ColorSchemeHost for TestHost {
        fn color_scheme(&self) -> Option<String> {
            self.scheme.lock().unwrap().clone()
        }

        fn prefers_dark(&self) -> bool {
            *self.prefers_dark.lock().unwrap()
        }

        fn on_color_scheme_change(&self, run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe {
            self.registrations.fetch_add(1, Ordering::SeqCst);
            self.scheme_listeners.lock().unwrap().push(run);
            Box::new(|| {})
        }

        fn on_media_change(&self, run: Arc<dyn Fn() + Send + Sync>) -> Unsubscribe {
            self.registrations.fetch_add(1, Ordering::SeqCst);
            self.media_listeners.lock().unwrap().push(run);
            Box::new(|| {})
        }
    }

    #[core::prelude::v1::test]
    fn initializes_once_and_tracks_attribute_and_media_changes() {
        let host = TestHost::new(None, true);
        let first = fresh_is_dark(Some(host.clone()));
        let second = fresh_is_dark(Some(host.clone()));
        assert!(first.is_started());
        assert!(first.value());
        assert_eq!(host.registrations.load(Ordering::SeqCst), 4);
        host.set_scheme(Some("light"));
        assert!(!first.value());
        assert!(!second.value());
        host.set_media(false);
        host.set_scheme(None);
        assert!(!first.value());
        host.set_media(true);
        assert!(first.value());
        host.set_scheme(Some("dark"));
        assert!(first.value());
        assert_eq!(host.registrations.load(Ordering::SeqCst), 4);
    }

    #[core::prelude::v1::test]
    fn missing_host_and_shared_handle_do_not_start() {
        let handle = fresh_is_dark(None);
        assert!(!handle.is_started());
        assert!(!handle.value());
        let host = TestHost::new(Some("dark"), false);
        let first = fresh_is_dark(Some(host.clone()));
        let second = fresh_is_dark(Some(host));
        assert!(first.value());
        assert!(second.value());
        assert_eq!(first.is_started(), second.is_started());
    }
}