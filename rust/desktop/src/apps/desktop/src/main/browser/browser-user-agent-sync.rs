//! Port of `apps/desktop/src/main/browser/browser-user-agent-sync.ts`.
//!
//! The TS module drives Electron `WebContents` + the CDP `Emulation.setUserAgentOverride`
//! command. Rust keeps the portable half: the serialized queue that every user-agent
//! sync runs through (`tail` chaining, pending count, retry flag, settle and
//! navigate-readiness rules) behind an injectable contents host.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-user-agent-sync.ts";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &["baseBrowserUserAgent", "syncContentsUserAgent", "createBrowserUserAgentSync"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserUserAgentSync", "interface"),
    ("BrowserUserAgentSyncOptions", "interface"),
    ("baseBrowserUserAgent", "function"),
    ("syncContentsUserAgent", "function"),
    ("createBrowserUserAgentSync", "function"),
];

#[derive(Clone)]
pub struct BrowserUserAgentSyncOptions {
    pub label: String,
    pub canOverride: Option<Rc<dyn Fn() -> bool>>,
    pub onDebuggerDetach: Option<Rc<dyn Fn()>>,
}

pub trait WebContentsLike {
    fn is_destroyed(&self) -> bool;
    fn os_process_id(&self) -> u32;
    fn set_user_agent(&mut self, user_agent: &str);
    fn debugger_attached(&self) -> bool;
    fn debugger_has_consumer(&self, consumer: &str) -> bool;
    fn set_user_agent_override(&mut self, value: serde_json::Value) -> Result<(), String>;
    fn release_debugger(&mut self, consumer: &str);
    fn is_devtools_opened(&self) -> bool;
}

pub trait UserAgentSource {
    fn active(&self) -> (String, Option<serde_json::Value>);
}

pub struct DesktopUserAgentSource {
    pub state_file: std::path::PathBuf,
}

impl Default for DesktopUserAgentSource {
    fn default() -> Self {
        Self {
            state_file: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
        }
    }
}

impl UserAgentSource for DesktopUserAgentSource {
    fn active(&self) -> (String, Option<serde_json::Value>) {
        let prefs = crate::apps::desktop::src::main::app::ui_state::get_browser_preferences(&self.state_file);
        let ua = prefs.custom_user_agent.unwrap_or_default();
        (ua, None)
    }
}

pub fn base_browser_user_agent(source: &dyn UserAgentSource) -> String {
    source.active().0
}

pub fn sync_contents_user_agent(contents: &mut dyn WebContentsLike, source: &dyn UserAgentSource) -> Result<(), String> {
    if contents.is_destroyed() {
        return Ok(());
    }
    let base = base_browser_user_agent(source);
    contents.set_user_agent(&base);
    let (_, metadata) = source.active();
    if let Some(metadata) = metadata {
        let held = contents.debugger_has_consumer("user-agent");
        let payload = if metadata.is_object() {
            let mut obj = metadata.as_object().cloned().unwrap_or_default();
            obj.entry("userAgent".to_string())
                .or_insert_with(|| serde_json::Value::String(base));
            serde_json::Value::Object(obj)
        } else {
            serde_json::json!({ "userAgent": base, "userAgentMetadata": metadata })
        };
        let result = contents.set_user_agent_override(payload);
        if let Err(error) = result {
            if !held {
                contents.release_debugger("user-agent");
            }
            return Err(error);
        }
        return Ok(());
    }
    let active_override = contents.debugger_attached() && contents.debugger_has_consumer("user-agent");
    if !active_override {
        return Ok(());
    }
    contents.set_user_agent_override(serde_json::json!({ "userAgent": "" }))?;
    contents.release_debugger("user-agent");
    Ok(())
}

struct SyncInner {
    contents: Rc<RefCell<dyn WebContentsLike>>,
    source: Rc<dyn UserAgentSource>,
    can_override: Rc<dyn Fn() -> bool>,
    on_debugger_detach: Option<Rc<dyn Fn()>>,
    label: String,
    pending: usize,
    retry: bool,
    disposed: bool,
    active: bool,
    queue: Vec<Rc<QueuedTask>>,
}

struct QueuedTask {
    run: Rc<dyn Fn() -> Result<(), String>>,
    started: RefCell<bool>,
}

pub fn create_browser_user_agent_sync(
    contents: Rc<RefCell<dyn WebContentsLike>>,
    source: Rc<dyn UserAgentSource>,
    options: BrowserUserAgentSyncOptions,
) -> BrowserUserAgentSync {
    BrowserUserAgentSync::new(contents, source, options)
}

pub fn user_agent_override_active(contents: &dyn WebContentsLike) -> bool {
    contents.debugger_attached() && contents.debugger_has_consumer("user-agent")
}

pub struct BrowserUserAgentSync {
    inner: Rc<RefCell<SyncInner>>,
    warnings: Rc<RefCell<Vec<String>>>,
}

impl BrowserUserAgentSync {
    pub fn new(
        contents: Rc<RefCell<dyn WebContentsLike>>,
        source: Rc<dyn UserAgentSource>,
        options: BrowserUserAgentSyncOptions,
    ) -> Self {
        let inner = Rc::new(RefCell::new(SyncInner {
            contents,
            source,
            can_override: options.canOverride.unwrap_or_else(|| Rc::new(|| true)),
            on_debugger_detach: options.onDebuggerDetach,
            label: options.label,
            pending: 0,
            retry: false,
            disposed: false,
            active: false,
            queue: Vec::new(),
        }));
        Self { inner, warnings: Rc::new(RefCell::new(Vec::new())) }
    }

    pub fn warnings(&self) -> Vec<String> {
        self.warnings.borrow().clone()
    }

    /// TS `pending` getter: a queued retry counts as one more pending task.
    pub fn pending(&self) -> usize {
        let inner = self.inner.borrow();
        if inner.retry { inner.pending + 1 } else { inner.pending }
    }

    /// Queues `run` behind every earlier task; returns a flag that turns true
    /// once this task starts.
    pub fn enqueue(&self, run: Rc<dyn Fn() -> Result<(), String>>) -> Rc<RefCell<bool>> {
        let task = Rc::new(QueuedTask { run, started: RefCell::new(false) });
        let started = Rc::new(RefCell::new(false));
        let started_mirror = started.clone();
        let task_for_run = task.clone();
        let inner_handle = self.inner.clone();
        let run_wrapped: Rc<dyn Fn() -> Result<(), String>> = Rc::new(move || {
            *task_for_run.started.borrow_mut() = true;
            *started_mirror.borrow_mut() = true;
            inner_handle.borrow_mut().active = true;
            let result = (task_for_run.run)();
            inner_handle.borrow_mut().active = false;
            result
        });
        let wrapped_task = Rc::new(QueuedTask { run: run_wrapped, started: RefCell::new(false) });
        {
            let mut inner = self.inner.borrow_mut();
            inner.queue.push(wrapped_task);
            inner.pending += 1;
        }
        self.drain();
        started
    }

    fn drain(&self) {
        loop {
            let next = {
                let mut inner = self.inner.borrow_mut();
                if inner.active || inner.queue.is_empty() {
                    None
                } else {
                    inner.active = true;
                    Some(inner.queue.remove(0))
                }
            };
            let Some(task) = next else { return };
            let result = (task.run)();
            let mut inner = self.inner.borrow_mut();
            inner.active = false;
            inner.pending = inner.pending.saturating_sub(1);
            if let Err(error) = result {
                inner.retry = true;
                let label = inner.label.clone();
                drop(inner);
                self.warnings.borrow_mut().push(format!("[kimi-desktop] {label} user agent update failed: {error}"));
            }
        }
    }

    /// TS `sync`: reset the retry flag, set the base user agent, and enqueue an
    /// override pass unless nothing is pending, an override is possible, the
    /// active agent has no metadata and no override is attached.
    pub fn sync(&self) {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.disposed || inner.contents.borrow().is_destroyed() {
                return;
            }
            inner.retry = false;
        }
        let base = base_browser_user_agent(&*self.inner.borrow().source);
        self.inner.borrow().contents.borrow_mut().set_user_agent(&base);
        let skip = {
            let (pending, can_override, metadata, override_active) = {
                let inner = self.inner.borrow();
                let contents = inner.contents.borrow();
                let (_, metadata) = inner.source.active();
                let override_active = contents.debugger_attached() && contents.debugger_has_consumer("user-agent");
                (inner.pending, (inner.can_override)(), metadata, override_active)
            };
            pending == 0 && can_override && metadata.is_none() && !override_active
        };
        if skip {
            return;
        }
        let inner_handle = self.inner.clone();
        let run: Rc<dyn Fn() -> Result<(), String>> = Rc::new(move || {
            let (disposed, can_override, source, contents) = {
                let inner = inner_handle.borrow();
                (inner.disposed, (inner.can_override)(), inner.source.clone(), inner.contents.clone())
            };
            if disposed || !can_override {
                return Ok(());
            }
            let mut contents = contents.borrow_mut();
            sync_contents_user_agent(&mut *contents, &*source)
        });
        self.enqueue(run);
    }

    pub fn when_settled(&self) {
        if !self.inner.borrow().retry {
            return;
        }
        self.sync();
    }

    pub fn when_ready_to_navigate(&self) {
        let (destroyed, os_pid) = {
            let inner = self.inner.borrow();
            let contents = inner.contents.borrow();
            (contents.is_destroyed(), contents.os_process_id())
        };
        if destroyed || os_pid != 0 {
            self.when_settled();
            return;
        }
        if self.inner.borrow().retry {
            self.sync();
        }
    }

    pub fn dispose(&self) {
        self.inner.borrow_mut().disposed = true;
    }

    /// TS `observeBrowserDebuggerDetach` + `devtools-closed` wiring.
    pub fn on_debugger_detach(&self) {
        let (disposed, destroyed) = {
            let inner = self.inner.borrow();
            let disposed = inner.disposed;
            let destroyed = inner.contents.borrow().is_destroyed();
            (disposed, destroyed)
        };
        if disposed || destroyed {
            return;
        }
        let callback = self.inner.borrow().on_debugger_detach.clone();
        if let Some(callback) = callback {
            callback();
        }
        if !self.inner.borrow().contents.borrow().is_devtools_opened() {
            self.sync();
        }
    }

    pub fn on_destroyed(&self) {
        self.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Contents {
        destroyed: bool,
        os_pid: u32,
        user_agents: Vec<String>,
        attached: bool,
        consumers: Vec<String>,
        overrides: Vec<serde_json::Value>,
        fail_override: bool,
        released: Vec<String>,
        devtools: bool,
    }

    impl WebContentsLike for Contents {
        fn is_destroyed(&self) -> bool {
            self.destroyed
        }
        fn os_process_id(&self) -> u32 {
            self.os_pid
        }
        fn set_user_agent(&mut self, user_agent: &str) {
            self.user_agents.push(user_agent.to_string());
        }
        fn debugger_attached(&self) -> bool {
            self.attached
        }
        fn debugger_has_consumer(&self, consumer: &str) -> bool {
            self.consumers.iter().any(|item| item == consumer)
        }
        fn set_user_agent_override(&mut self, value: serde_json::Value) -> Result<(), String> {
            if self.fail_override {
                return Err("override failed".to_string());
            }
            self.overrides.push(value);
            Ok(())
        }
        fn release_debugger(&mut self, consumer: &str) {
            self.released.push(consumer.to_string());
            self.consumers.retain(|item| item != consumer);
        }
        fn is_devtools_opened(&self) -> bool {
            self.devtools
        }
    }

    struct Source {
        user_agent: String,
        metadata: Option<serde_json::Value>,
    }

    impl UserAgentSource for Source {
        fn active(&self) -> (String, Option<serde_json::Value>) {
            (self.user_agent.clone(), self.metadata.clone())
        }
    }

    fn harness(
        contents: Contents,
        metadata: Option<serde_json::Value>,
        can_override: bool,
    ) -> (BrowserUserAgentSync, Rc<RefCell<Contents>>) {
        let contents = Rc::new(RefCell::new(contents));
        let source: Rc<dyn UserAgentSource> = Rc::new(Source { user_agent: "Kimi/1".to_string(), metadata });
        let sync = BrowserUserAgentSync::new(
            contents.clone(),
            source,
            BrowserUserAgentSyncOptions {
                label: "browser".to_string(),
                canOverride: Some(Rc::new(move || can_override)),
                onDebuggerDetach: None,
            },
        );
        (sync, contents)
    }

    #[core::prelude::v1::test]
    fn sync_sets_base_and_enqueues_override_runs() {
        let (sync, contents) = harness(Contents::default(), None, true);
        sync.sync();
        assert_eq!(contents.borrow().user_agents, vec!["Kimi/1".to_string()]);
        assert_eq!(sync.pending(), 0);

        let (sync, contents) = harness(Contents::default(), Some(serde_json::json!({ "userAgent": "X" })), true);
        sync.sync();
        assert_eq!(contents.borrow().overrides, vec![serde_json::json!({ "userAgent": "X" })]);
        assert_eq!(sync.pending(), 0);

        let (sync, contents) = harness(Contents { attached: true, consumers: vec!["user-agent".to_string()], ..Default::default() }, None, true);
        sync.sync();
        assert_eq!(contents.borrow().overrides, vec![serde_json::json!({ "userAgent": "" })]);
        assert_eq!(contents.borrow().released, vec!["user-agent".to_string()]);

        let (sync, contents) = harness(Contents::default(), Some(serde_json::json!({})), false);
        sync.sync();
        assert_eq!(contents.borrow().user_agents, vec!["Kimi/1".to_string()]);
        assert_eq!(contents.borrow().overrides.len(), 0);
    }

    #[core::prelude::v1::test]
    fn failed_sync_sets_retry_and_keeps_pending_count() {
        let (sync, contents) = harness(
            Contents { fail_override: true, ..Default::default() },
            Some(serde_json::json!({ "userAgent": "X" })),
            true,
        );
        sync.sync();
        assert_eq!(sync.pending(), 1);
        assert!(sync.warnings()[0].starts_with("[kimi-desktop] browser user agent update failed"));
        assert_eq!(contents.borrow().released, vec!["user-agent".to_string()]);
    }

    #[core::prelude::v1::test]
    fn enqueue_serializes_tasks_and_tracks_started_state() {
        let (sync, _) = harness(Contents::default(), None, true);
        let order = Rc::new(RefCell::new(Vec::new()));
        let first_order = order.clone();
        let first_started = sync.enqueue(Rc::new(move || {
            first_order.borrow_mut().push("first");
            Ok(())
        }));
        assert!(*first_started.borrow());
        let second_order = order.clone();
        let second_started = sync.enqueue(Rc::new(move || {
            second_order.borrow_mut().push("second");
            Ok(())
        }));
        // The second task starts only after the first finishes.
        assert!(*second_started.borrow());
        assert_eq!(*order.borrow(), vec!["first", "second"]);
    }

    #[core::prelude::v1::test]
    fn dispose_and_destroyed_stop_sync_and_navigation_waits() {
        let (sync, contents) = harness(Contents::default(), Some(serde_json::json!({ "a": 1 })), true);
        sync.dispose();
        sync.sync();
        assert!(contents.borrow().user_agents.is_empty());

        let (sync, contents) = harness(Contents { destroyed: true, ..Default::default() }, None, true);
        sync.sync();
        assert!(contents.borrow().user_agents.is_empty());
        sync.when_ready_to_navigate();

        let (sync, contents) = harness(Contents { os_pid: 0, ..Default::default() }, None, true);
        sync.when_ready_to_navigate();
        sync.on_destroyed();
        sync.on_debugger_detach();
        assert!(contents.borrow().user_agents.is_empty());
    }

    #[core::prelude::v1::test]
    fn debugger_detach_resyncs_only_with_devtools_closed() {
        let (sync, contents) = harness(Contents { devtools: false, ..Default::default() }, None, true);
        sync.on_debugger_detach();
        assert_eq!(contents.borrow().user_agents, vec!["Kimi/1".to_string()]);
        let (sync, contents) = harness(Contents { devtools: true, ..Default::default() }, None, true);
        sync.on_debugger_detach();
        assert!(contents.borrow().user_agents.is_empty());
    }
}
