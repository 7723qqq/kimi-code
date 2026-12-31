//! Port of `apps/desktop/src/main/window/window-registry.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;

pub const TS_SOURCE: &str = "apps/desktop/src/main/window/window-registry.ts";
pub const TS_LINES: usize = 96;

pub const TS_FUNCTIONS: &[&str] = &[
    "getMainWindow",
    "setMainWindow",
    "windowForWebContents",
    "focusedWindowWebContents",
    "installQuitWatch",
    "markQuitting",
    "isMarkedQuitting",
    "isQuitConfirmSkipped",
    "cancelQuitting",
    "sendToRenderer",
    "onMainWindowGone",
    "notifyMainWindowGone",
    "addMainWindowCloseInterceptor",
    "shouldInterceptMainWindowClose",
];

pub trait WindowRegistryHost {
    fn browser_window_for_contents(&self, contents_id: u64) -> Option<u64>;
    fn focused_window(&self) -> Option<u64>;
    fn window_destroyed(&self, window_id: u64) -> bool;
    fn browser_window_contents(&self, window_id: u64) -> Option<u64>;
    fn main_window_destroyed(&self) -> bool;
    fn main_web_contents_id(&self) -> u64;
    fn main_web_contents_destroyed(&self) -> bool;
    fn main_web_contents_crashed(&self) -> bool;
    fn send_to_web_contents(&mut self, channel: &str, args: &serde_json::Value) -> Result<(), String>;
    fn e2e_window_mode(&self) -> Option<String>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWindowRegistryHost {
    pub window_to_contents: std::collections::HashMap<u64, u64>,
    pub destroyed_windows: std::collections::HashSet<u64>,
    pub focused: Option<u64>,
    pub main_contents_id: u64,
    pub main_destroyed: bool,
    pub main_contents_destroyed: bool,
    pub main_contents_crashed: bool,
    pub sent: Vec<(String, serde_json::Value)>,
}

impl WindowRegistryHost for DesktopWindowRegistryHost {
    fn browser_window_for_contents(&self, contents_id: u64) -> Option<u64> {
        self.window_to_contents.iter().find_map(|(w, c)| if *c == contents_id { Some(*w) } else { None })
    }
    fn focused_window(&self) -> Option<u64> { self.focused }
    fn window_destroyed(&self, window_id: u64) -> bool { self.destroyed_windows.contains(&window_id) }
    fn browser_window_contents(&self, window_id: u64) -> Option<u64> { self.window_to_contents.get(&window_id).copied() }
    fn main_window_destroyed(&self) -> bool { self.main_destroyed }
    fn main_web_contents_id(&self) -> u64 { self.main_contents_id }
    fn main_web_contents_destroyed(&self) -> bool { self.main_contents_destroyed }
    fn main_web_contents_crashed(&self) -> bool { self.main_contents_crashed }
    fn send_to_web_contents(&mut self, channel: &str, args: &serde_json::Value) -> Result<(), String> {
        if self.main_contents_destroyed {
            return Err("main webContents destroyed".to_string());
        }
        self.sent.push((channel.to_string(), args.clone()));
        Ok(())
    }
    fn e2e_window_mode(&self) -> Option<String> {
        std::env::var("KIMI_E2E_WINDOW_MODE").ok().filter(|s| !s.is_empty())
    }
}

struct WindowRegistryState {
    main_window: Option<u64>,
    is_quitting: bool,
    quit_confirm_skipped: bool,
    quit_watch_installed: bool,
    gone_listeners: Vec<Box<dyn Fn()>>,
    close_interceptors: Vec<Box<dyn Fn() -> bool>>,
}

thread_local! {
    static STATE: RefCell<WindowRegistryState> = RefCell::new(WindowRegistryState {
        main_window: None,
        is_quitting: false,
        quit_confirm_skipped: false,
        quit_watch_installed: false,
        gone_listeners: Vec::new(),
        close_interceptors: Vec::new(),
    });
}

pub fn get_main_window() -> Option<u64> {
    STATE.with(|state| state.borrow().main_window)
}

pub fn set_main_window(window: Option<u64>) {
    STATE.with(|state| state.borrow_mut().main_window = window);
}

pub fn window_for_web_contents(host: &dyn WindowRegistryHost, contents_id: u64) -> Option<u64> {
    let main = get_main_window();
    if let Some(main) = main {
        if !host.main_window_destroyed() && host.main_web_contents_id() == contents_id {
            return Some(main);
        }
    }
    host.browser_window_for_contents(contents_id)
}

pub fn focused_window_web_contents(host: &dyn WindowRegistryHost) -> Option<u64> {
    let focused = host.focused_window()?;
    if host.window_destroyed(focused) {
        return None;
    }
    if Some(focused) == get_main_window() {
        return Some(host.main_web_contents_id());
    }
    host.browser_window_contents(focused)
}

pub fn install_quit_watch() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.quit_watch_installed {
            return;
        }
        state.quit_watch_installed = true;
    });
}

pub fn mark_quitting() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.is_quitting = true;
        state.quit_confirm_skipped = true;
    });
}

pub fn is_marked_quitting() -> bool {
    STATE.with(|state| state.borrow().is_quitting)
}

pub fn is_quit_confirm_skipped(host: &dyn WindowRegistryHost) -> bool {
    STATE.with(|state| state.borrow().quit_confirm_skipped) || host.e2e_window_mode().is_some()
}

pub fn cancel_quitting() {
    STATE.with(|state| state.borrow_mut().is_quitting = false);
}

pub fn send_to_renderer(
    host: &mut dyn WindowRegistryHost,
    channel: &str,
    args: &serde_json::Value,
) -> bool {
    let Some(_main) = get_main_window() else { return false };
    if host.main_window_destroyed() {
        return false;
    }
    if host.main_web_contents_destroyed() || host.main_web_contents_crashed() {
        return false;
    }
    host.send_to_web_contents(channel, args).is_ok()
}

pub fn on_main_window_gone(listener: impl Fn() + 'static) {
    STATE.with(|state| state.borrow_mut().gone_listeners.push(Box::new(listener)));
}

pub fn notify_main_window_gone() {
    let listeners = STATE.with(|state| {
        let mut state = state.borrow_mut();
        std::mem::take(&mut state.gone_listeners)
    });
    // Listeners stay registered after notification like the TS Set.
    for listener in &listeners {
        listener();
    }
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let mut restored = listeners;
        restored.append(&mut state.gone_listeners);
        state.gone_listeners = restored;
    });
}

pub fn add_main_window_close_interceptor(interceptor: impl Fn() -> bool + 'static) {
    STATE.with(|state| state.borrow_mut().close_interceptors.push(Box::new(interceptor)));
}

pub fn should_intercept_main_window_close() -> bool {
    STATE.with(|state| state.borrow().close_interceptors.iter().any(|interceptor| interceptor()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Host {
        browser_windows: Vec<(u64, u64)>, // (window id, contents id)
        focused: Option<u64>,
        destroyed_windows: Vec<u64>,
        main_destroyed: bool,
        main_contents: u64,
        contents_destroyed: bool,
        contents_crashed: bool,
        sent: Vec<String>,
        e2e: Option<String>,
    }

    impl WindowRegistryHost for Host {
        fn browser_window_for_contents(&self, contents_id: u64) -> Option<u64> {
            self.browser_windows.iter().find(|(_, contents)| *contents == contents_id).map(|(window, _)| *window)
        }
        fn focused_window(&self) -> Option<u64> { self.focused }
        fn window_destroyed(&self, window_id: u64) -> bool { self.destroyed_windows.contains(&window_id) }
        fn browser_window_contents(&self, window_id: u64) -> Option<u64> {
            self.browser_windows.iter().find(|(w, _)| *w == window_id).map(|(_, contents)| *contents)
        }
        fn main_window_destroyed(&self) -> bool { self.main_destroyed }
        fn main_web_contents_id(&self) -> u64 { self.main_contents }
        fn main_web_contents_destroyed(&self) -> bool { self.contents_destroyed }
        fn main_web_contents_crashed(&self) -> bool { self.contents_crashed }
        fn send_to_web_contents(&mut self, channel: &str, args: &serde_json::Value) -> Result<(), String> {
            self.sent.push(format!("{channel}:{args}"));
            Ok(())
        }
        fn e2e_window_mode(&self) -> Option<String> { self.e2e.clone() }
    }

    #[core::prelude::v1::test]
    fn resolves_windows_and_focused_contents() {
        set_main_window(Some(1));
        let mut host = Host { browser_windows: vec![(2, 200)], main_contents: 100, ..Default::default() };
        assert_eq!(get_main_window(), Some(1));
        assert_eq!(window_for_web_contents(&host, 100), Some(1));
        assert_eq!(window_for_web_contents(&host, 200), Some(2));
        assert_eq!(window_for_web_contents(&host, 999), None);
        host.main_destroyed = true;
        assert_eq!(window_for_web_contents(&host, 100), None);

        host.focused = Some(1);
        assert_eq!(focused_window_web_contents(&host), Some(100));
        host.focused = Some(2);
        assert_eq!(focused_window_web_contents(&host), Some(200));
        host.destroyed_windows.push(2);
        assert_eq!(focused_window_web_contents(&host), None);
        host.focused = None;
        assert_eq!(focused_window_web_contents(&host), None);
    }

    #[core::prelude::v1::test]
    fn tracks_quitting_and_sends_only_to_live_renderer() {
        set_main_window(Some(1));
        let mut host = Host { main_contents: 100, ..Default::default() };
        assert!(send_to_renderer(&mut host, "ch", &serde_json::json!(1)));
        host.contents_destroyed = true;
        assert!(!send_to_renderer(&mut host, "ch", &serde_json::json!(2)));
        host.contents_destroyed = false;
        host.contents_crashed = true;
        assert!(!send_to_renderer(&mut host, "ch", &serde_json::json!(3)));
        host.contents_crashed = false;
        host.main_destroyed = true;
        assert!(!send_to_renderer(&mut host, "ch", &serde_json::json!(4)));
        set_main_window(None);
        assert!(!send_to_renderer(&mut host, "ch", &serde_json::json!(5)));
        assert_eq!(host.sent.len(), 1);

        install_quit_watch();
        install_quit_watch();
        assert!(!is_marked_quitting());
        mark_quitting();
        assert!(is_marked_quitting());
        assert!(is_quit_confirm_skipped(&host));
        cancel_quitting();
        assert!(!is_marked_quitting());
        assert!(is_quit_confirm_skipped(&host));
        host.e2e = Some("small".into());
        assert!(is_quit_confirm_skipped(&host));
    }

    #[core::prelude::v1::test]
    fn keeps_listeners_and_close_interceptors_persistent() {
        let called = Rc::new(Cell::new(0));
        let called_cb = called.clone();
        on_main_window_gone(move || called_cb.set(called_cb.get() + 1));
        notify_main_window_gone();
        notify_main_window_gone();
        assert_eq!(called.get(), 2);

        let allow = Rc::new(Cell::new(false));
        let allow_cb = allow.clone();
        add_main_window_close_interceptor(move || allow_cb.get());
        assert!(!should_intercept_main_window_close());
        allow.set(true);
        assert!(should_intercept_main_window_close());
    }
}
