//! Port of `packages/app-client/src/lib/oauthAuthWake.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/oauthAuthWake.ts";
pub const TS_LINES: usize = 43;

pub type Unsubscribe = Box<dyn Fn()>;

pub trait OAuthAuthWakeDriver {
    fn subscribe(&self, run: Arc<dyn Fn()>) -> Unsubscribe;
}

/// Event source abstraction mirroring the browser `window`/`document` hooks.
pub trait AuthWakeHost {
    fn on_deep_link(&self, run: Arc<dyn Fn()>) -> Option<Unsubscribe>;
    fn on_focus(&self, run: Arc<dyn Fn()>) -> Unsubscribe;
    fn on_visibility_change(&self, run: Arc<dyn Fn()>) -> Unsubscribe;
    fn visibility_state(&self) -> String;
}

#[derive(Clone, Debug)]
pub struct DesktopAuthWakeHost {
    pub visibility: String,
}

impl Default for DesktopAuthWakeHost {
    fn default() -> Self {
        Self { visibility: "visible".to_string() }
    }
}

impl AuthWakeHost for DesktopAuthWakeHost {
    fn on_deep_link(&self, _run: Arc<dyn Fn()>) -> Option<Unsubscribe> { None }
    fn on_focus(&self, _run: Arc<dyn Fn()>) -> Unsubscribe { Box::new(|| {}) }
    fn on_visibility_change(&self, _run: Arc<dyn Fn()>) -> Unsubscribe { Box::new(|| {}) }
    fn visibility_state(&self) -> String { self.visibility.clone() }
}

pub fn create_desktop_auth_wake(host: Box<dyn AuthWakeHost>) -> DesktopAuthWake {
    DesktopAuthWake { host }
}

pub fn create_web_auth_wake(host: Arc<dyn AuthWakeHost>) -> WebAuthWake {
    WebAuthWake { host }
}

pub struct DesktopAuthWake {
    pub host: Box<dyn AuthWakeHost>,
}

impl OAuthAuthWakeDriver for DesktopAuthWake {
    fn subscribe(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
        let mut unsubs: Vec<Unsubscribe> = Vec::new();
        if let Some(off) = self.host.on_deep_link(run.clone()) {
            unsubs.push(off);
        }
        unsubs.push(self.host.on_focus(run));
        let unsubs = std::cell::RefCell::new(unsubs);
        Box::new(move || {
            for off in unsubs.borrow_mut().drain(..) {
                off();
            }
        })
    }
}

pub struct WebAuthWake {
    pub host: Arc<dyn AuthWakeHost>,
}

impl OAuthAuthWakeDriver for WebAuthWake {
    fn subscribe(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
        let host = self.host.clone();
        let visibility_run = run.clone();
        let vis = self.host.on_visibility_change(Arc::new(move || {
            if host.visibility_state() == "visible" {
                visibility_run();
            }
        }));
        let focus = self.host.on_focus(run);
        Box::new(move || {
            focus();
            vis();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct HostState {
        deep: Vec<Arc<dyn Fn()>>,
        focus: Vec<Arc<dyn Fn()>>,
        vis: Vec<Arc<dyn Fn()>>,
        visibility: String,
        events: Vec<String>,
    }

    struct Host {
        state: Rc<RefCell<HostState>>,
        deep_result: bool,
    }

    impl Host {
        fn new(visibility: &str, deep_result: bool) -> (Self, Rc<RefCell<HostState>>) {
            let state = Rc::new(RefCell::new(HostState {
                visibility: visibility.to_string(),
                ..Default::default()
            }));
            (
                Self {
                    state: state.clone(),
                    deep_result,
                },
                state,
            )
        }
    }

    impl AuthWakeHost for Host {
        fn on_deep_link(&self, run: Arc<dyn Fn()>) -> Option<Unsubscribe> {
            if !self.deep_result {
                return None;
            }
            self.state.borrow_mut().events.push("deep".into());
            self.state.borrow_mut().deep.push(run);
            let state = self.state.clone();
            Some(Box::new(move || {
                state.borrow_mut().events.push("off-deep".into());
            }))
        }

        fn on_focus(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
            self.state.borrow_mut().events.push("focus".into());
            self.state.borrow_mut().focus.push(run);
            let state = self.state.clone();
            Box::new(move || {
                state.borrow_mut().events.push("off-focus".into());
            })
        }

        fn on_visibility_change(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
            self.state.borrow_mut().events.push("vis".into());
            self.state.borrow_mut().vis.push(run);
            let state = self.state.clone();
            Box::new(move || {
                state.borrow_mut().events.push("off-vis".into());
            })
        }

        fn visibility_state(&self) -> String {
            self.state.borrow().visibility.clone()
        }
    }

    #[core::prelude::v1::test]
    fn desktop_subscribes_when_bridge_exists_and_unsubscribes_once() {
        let (host, state) = Host::new("visible", true);
        let d = DesktopAuthWake {
            host: Box::new(host),
        };
        let calls = Rc::new(RefCell::new(0usize));
        let calls_clone = calls.clone();
        let off = d.subscribe(Arc::new(move || {
            *calls_clone.borrow_mut() += 1;
        }));
        assert_eq!(&state.borrow().events, &["deep", "focus"]);
        let deep = state.borrow().deep[0].clone();
        let focus = state.borrow().focus[0].clone();
        deep();
        focus();
        assert_eq!(*calls.borrow(), 2);
        off();
        off();
        assert_eq!(&state.borrow().events, &["deep", "focus", "off-deep", "off-focus"]);
    }

    #[core::prelude::v1::test]
    fn desktop_without_bridge_still_listens_to_focus() {
        let (host, state) = Host::new("visible", false);
        let d = DesktopAuthWake {
            host: Box::new(host),
        };
        let off = d.subscribe(Arc::new(|| {}));
        assert_eq!(&state.borrow().events, &["focus"]);
        off();
        assert_eq!(&state.borrow().events, &["focus", "off-focus"]);
    }

    #[core::prelude::v1::test]
    fn web_checks_visibility_at_event_time_and_unsubscribes_both() {
        let (host, state) = Host::new("visible", false);
        let w = WebAuthWake {
            host: Arc::new(host),
        };
        let calls = Rc::new(RefCell::new(0usize));
        let calls_clone = calls.clone();
        let off = w.subscribe(Arc::new(move || {
            *calls_clone.borrow_mut() += 1;
        }));
        assert_eq!(&state.borrow().events, &["vis", "focus"]);
        let vis = state.borrow().vis[0].clone();
        let focus = state.borrow().focus[0].clone();
        vis();
        assert_eq!(*calls.borrow(), 1);
        state.borrow_mut().visibility = "hidden".into();
        vis();
        assert_eq!(*calls.borrow(), 1);
        focus();
        assert_eq!(*calls.borrow(), 2);
        state.borrow_mut().visibility = "visible".into();
        vis();
        assert_eq!(*calls.borrow(), 3);
        off();
        assert_eq!(
            &state.borrow().events,
            &["vis", "focus", "off-focus", "off-vis"]
        );
    }
}