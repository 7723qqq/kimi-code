//! Port of `apps/desktop/src/renderer/composables/useSessionBusyLongtasks.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use super::super::lib::sessionBusyLongtasks::BusyLongtaskWatcher;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useSessionBusyLongtasks.ts";
pub const TS_LINES: usize = 65;

pub trait SessionBusySource {
    fn active_session_id(&self) -> Option<String>;
    fn is_busy(&self, session_id: &str) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSessionBusySource {
    pub active_session_id: Option<String>,
    pub busy_sessions: std::collections::HashSet<String>,
}

impl SessionBusySource for DesktopSessionBusySource {
    fn active_session_id(&self) -> Option<String> { self.active_session_id.clone() }
    fn is_busy(&self, session_id: &str) -> bool { self.busy_sessions.contains(session_id) }
}

pub fn default_session_busy_source<'a>(source: &'a dyn SessionBusySource) -> &'a dyn SessionBusySource {
    source
}

pub fn use_session_busy_longtasks<'a>(
    watcher: &'a mut BusyLongtaskWatcher,
    source: &'a dyn SessionBusySource,
) -> SessionBusyLongtasks<'a> {
    SessionBusyLongtasks::new(watcher, source)
}

pub struct SessionBusyLongtasks<'a> {
    watcher: &'a mut BusyLongtaskWatcher,
    source: &'a dyn SessionBusySource,
    watching_id: Option<String>,
}

impl<'a> SessionBusyLongtasks<'a> {
    pub fn new(watcher: &'a mut BusyLongtaskWatcher, source: &'a dyn SessionBusySource) -> Self {
        Self { watcher, source, watching_id: None }
    }

    pub fn stop_watching(&mut self) {
        if self.watching_id.is_none() { return; }
        self.watching_id = None;
        self.watcher.stop();
    }

    /// Mirrors the `watch(..., { immediate: true })` callback.
    pub fn sync(&mut self) {
        let Some(session_id) = self.source.active_session_id() else {
            self.stop_watching();
            return;
        };
        let busy = self.source.is_busy(&session_id);
        if self.watching_id.as_deref().is_some_and(|id| id != session_id) {
            self.stop_watching();
        }
        if busy {
            if self.watching_id.as_deref() != Some(session_id.as_str()) {
                self.watching_id = Some(session_id.clone());
                self.watcher.start(&session_id);
            }
        } else {
            self.stop_watching();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Source { active: Option<&'static str>, busy: bool }
    impl SessionBusySource for Source {
        fn active_session_id(&self) -> Option<String> { self.active.map(str::to_string) }
        fn is_busy(&self, _: &str) -> bool { self.busy }
    }

    #[core::prelude::v1::test]
    fn starts_for_busy_and_stops_when_not_busy() {
        let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let l2 = log.clone();
        let mut watcher = BusyLongtaskWatcher::new(
            Box::new(move |s| l2.borrow_mut().push(format!("stop:{}", s.session_id))),
            Box::new(|| 10.0),
            Box::new(|| true),
        );
        let source = Source { active: Some("a"), busy: true };
        {
            let mut tasks = SessionBusyLongtasks::new(&mut watcher, &source);
            tasks.sync();
            assert_eq!(tasks.watching_id.as_deref(), Some("a"));
            tasks.sync();
            assert_eq!(tasks.watching_id.as_deref(), Some("a"));
        }
        {
            let idle = Source { active: Some("a"), busy: false };
            let mut tasks = SessionBusyLongtasks::new(&mut watcher, &idle);
            tasks.sync();
            assert!(tasks.watching_id.is_none());
        }
        watcher.stop();
        assert_eq!(&*log.borrow(), &["stop:a"]);
    }
}