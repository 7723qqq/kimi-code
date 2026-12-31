//! Port of `apps/desktop/src/renderer/composables/useTerminalActivity.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useTerminalActivity.ts";
pub const TS_LINES: usize = 39;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTab {
    pub id: String,
    pub status: String,
}

pub trait NativeTerminalStore {
    fn all_tabs(&self) -> Vec<TerminalTab>;
    fn inspect(&mut self, ids: &[String]) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopNativeTerminalStore {
    pub tabs: Vec<TerminalTab>,
    pub last_inspected: Vec<String>,
}

impl NativeTerminalStore for DesktopNativeTerminalStore {
    fn all_tabs(&self) -> Vec<TerminalTab> { self.tabs.clone() }
    fn inspect(&mut self, ids: &[String]) -> bool {
        self.last_inspected = ids.to_vec();
        !ids.is_empty()
    }
}

pub trait TimerScheduler {
    fn set_timeout(&mut self, delay_ms: u64) -> u64;
    fn clear_timeout(&mut self, handle: u64);
}

pub struct TerminalActivity {
    pub page_visible: bool,
    pub ids: Vec<String>,
    generation: u64,
    timer: Option<u64>,
    queue_running: bool,
    visible_ids: Box<dyn Fn() -> Vec<String>>,
    interval_ms: u64,
}

impl TerminalActivity {
    pub fn new(visible_ids: impl Fn() -> Vec<String> + 'static, interval_ms: u64, page_visible: bool) -> Self {
        Self {
            page_visible,
            ids: Vec::new(),
            generation: 0,
            timer: None,
            queue_running: false,
            visible_ids: Box::new(visible_ids),
            interval_ms,
        }
    }

    pub fn compute_ids(&self, store: &impl NativeTerminalStore) -> Vec<String> {
        if !self.page_visible {
            return Vec::new();
        }
        let visible = (self.visible_ids)();
        store
            .all_tabs()
            .into_iter()
            .filter(|tab| tab.status == "running" && visible.iter().any(|id| id == &tab.id))
            .map(|tab| tab.id)
            .collect()
    }

    pub fn sync(&mut self, store: &mut impl NativeTerminalStore, timers: &mut impl TimerScheduler) {
        let next_ids = self.compute_ids(store);
        if next_ids == self.ids {
            return;
        }
        self.ids = next_ids;
        self.generation += 1;
        let current = self.generation;
        if let Some(handle) = self.timer.take() {
            timers.clear_timeout(handle);
        }
        if self.ids.is_empty() {
            return;
        }
        self.refresh(store, timers, current);
    }

    fn refresh(&mut self, store: &mut impl NativeTerminalStore, timers: &mut impl TimerScheduler, current: u64) {
        if self.generation != current || self.ids.is_empty() {
            return;
        }
        self.queue_running = true;
        let ok = store.inspect(&self.ids);
        self.queue_running = false;
        if !ok {
            return;
        }
        if self.generation == current {
            self.timer = Some(timers.set_timeout(self.interval_ms));
        }
    }

    pub fn on_timer(&mut self, store: &mut impl NativeTerminalStore, timers: &mut impl TimerScheduler) {
        self.timer = None;
        let current = self.generation;
        self.refresh(store, timers, current);
    }

    pub fn on_visibility(&mut self, visible: bool, store: &mut impl NativeTerminalStore, timers: &mut impl TimerScheduler) {
        self.page_visible = visible;
        self.sync(store, timers);
    }

    pub fn dispose(&mut self, timers: &mut impl TimerScheduler) {
        self.generation += 1;
        if let Some(handle) = self.timer.take() {
            timers.clear_timeout(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Store {
        tabs: Vec<TerminalTab>,
        inspected: Vec<Vec<String>>,
        fail: bool,
    }
    impl NativeTerminalStore for Store {
        fn all_tabs(&self) -> Vec<TerminalTab> { self.tabs.clone() }
        fn inspect(&mut self, ids: &[String]) -> bool {
            self.inspected.push(ids.to_vec());
            !self.fail
        }
    }
    #[derive(Default)]
    struct Timers { handle: u64, pending: Vec<u64>, cleared: Vec<u64> }
    impl TimerScheduler for Timers {
        fn set_timeout(&mut self, _: u64) -> u64 { self.handle += 1; self.pending.push(self.handle); self.handle }
        fn clear_timeout(&mut self, h: u64) { self.cleared.push(h); }
    }

    #[core::prelude::v1::test]
    fn inspects_visible_running_tabs_and_respects_visibility() {
        let mut store = Store {
            tabs: vec![
                TerminalTab { id: "a".into(), status: "running".into() },
                TerminalTab { id: "b".into(), status: "exited".into() },
                TerminalTab { id: "c".into(), status: "running".into() },
            ],
            ..Default::default()
        };
        let mut activity = TerminalActivity::new(|| vec!["a".into(), "c".into()], 1000, true);
        let mut timers = Timers::default();
        activity.sync(&mut store, &mut timers);
        assert_eq!(activity.ids, vec!["a", "c"]);
        assert_eq!(store.inspected.len(), 1);
        assert_eq!(timers.pending.len(), 1);
        activity.on_timer(&mut store, &mut timers);
        assert_eq!(store.inspected.len(), 2);
        activity.on_visibility(false, &mut store, &mut timers);
        assert!(activity.ids.is_empty());
        assert_eq!(timers.cleared.len(), 1);
        activity.dispose(&mut timers);
    }
}