//! Port of `apps/desktop/src/main/browser/browser-debugger.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;
use std::rc::Rc;

use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-debugger.ts";
pub const TS_LINES: usize = 164;

pub const TS_FUNCTIONS: &[&str] = &[
    "isBrowserInputActive",
    "observeBrowserDebuggerDetach",
    "browserDebuggerHasConsumer",
    "browserDebuggerGeneration",
    "ensureBrowserDebugger",
    "withBrowserDebugger",
    "setBrowserMouseTouchEmulation",
    "suspendBrowserMouseTouch",
    "setBrowserInputActive",
    "releaseBrowserDebugger",
    "browserFocusEmulationEnabled",
    "setBrowserFocusEmulation",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Consumer", "type"),
    ("isBrowserInputActive", "function"),
    ("observeBrowserDebuggerDetach", "function"),
    ("browserDebuggerHasConsumer", "function"),
    ("browserDebuggerGeneration", "function"),
    ("ensureBrowserDebugger", "function"),
    ("withBrowserDebugger", "function"),
    ("setBrowserMouseTouchEmulation", "function"),
    ("suspendBrowserMouseTouch", "function"),
    ("setBrowserInputActive", "function"),
    ("releaseBrowserDebugger", "function"),
    ("browserFocusEmulationEnabled", "function"),
    ("setBrowserFocusEmulation", "function"),
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Consumer {
    Automation,
    Device,
    Focus,
    Dialogs,
    UserAgent,
    Lease(u64),
}

#[derive(Clone)]
pub struct Connection {
    pub owned: bool,
    pub consumers: HashSet<Consumer>,
    pub mouse_touch: bool,
    pub input_active: bool,
    pub focus_emulated: bool,
    pub generation: u64,
    pub focus_revision: u64,
    pub expected_detach: bool,
    pub detach_listeners: Vec<Rc<dyn Fn()>>,
}

impl Default for Connection {
    fn default() -> Self {
        Self {
            owned: false,
            consumers: HashSet::new(),
            mouse_touch: false,
            input_active: false,
            focus_emulated: false,
            generation: 0,
            focus_revision: 0,
            expected_detach: false,
            detach_listeners: Vec::new(),
        }
    }
}

/// The state Electron hangs off each `WebContents` in the WeakMaps.
pub struct BrowserDebuggerState {
    pub connection: Option<Connection>,
    pub mouse_touch_suspensions: u32,
}

impl Default for BrowserDebuggerState {
    fn default() -> Self {
        Self { connection: None, mouse_touch_suspensions: 0 }
    }
}

/// Abstraction of the `WebContents.debugger` surface used by the module.
/// The host owns a [`BrowserDebuggerState`] and reports debugger detach events
/// through [`handle_debugger_detach`].
pub trait BrowserDebuggerHost {
    fn debugger_state(&mut self) -> &mut BrowserDebuggerState;
    fn debugger_is_attached(&self) -> bool;
    fn debugger_attach(&mut self, protocol_version: &str);
    fn debugger_detach(&mut self);
    fn debugger_send_command(&mut self, method: &str, params: Value) -> Result<Value, String>;
    fn is_destroyed(&self) -> bool;
}

#[derive(Default)]
pub struct DesktopBrowserDebuggerHost {
    pub state: BrowserDebuggerState,
    pub attached: bool,
    pub destroyed: bool,
    pub protocol_version: Option<String>,
    pub command_history: Vec<(String, Value)>,
}

impl BrowserDebuggerHost for DesktopBrowserDebuggerHost {
    fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
        &mut self.state
    }
    fn debugger_is_attached(&self) -> bool {
        self.attached
    }
    fn debugger_attach(&mut self, protocol_version: &str) {
        self.attached = true;
        self.protocol_version = Some(protocol_version.to_string());
    }
    fn debugger_detach(&mut self) {
        self.attached = false;
        self.protocol_version = None;
    }
    fn debugger_send_command(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.destroyed {
            return Err("webContents has been destroyed".to_string());
        }
        if !self.attached {
            return Err("debugger is not attached".to_string());
        }
        self.command_history.push((method.to_string(), params));
        Err(format!("CDP command '{}' requires live Electron debugger transport", method))
    }
    fn is_destroyed(&self) -> bool {
        self.destroyed
    }
}

fn browser_connection(host: &mut dyn BrowserDebuggerHost) -> &mut Connection {
    let state = host.debugger_state();
    state.connection.get_or_insert_with(Connection::default)
}

pub fn handle_debugger_detach(host: &mut dyn BrowserDebuggerHost) {
    let Some(connection) = host.debugger_state().connection.as_mut() else {
        return;
    };
    let expected = connection.expected_detach;
    connection.expected_detach = false;
    connection.owned = false;
    connection.mouse_touch = false;
    connection.focus_emulated = false;
    connection.input_active = false;
    connection.consumers.remove(&Consumer::Device);
    connection.consumers.remove(&Consumer::Focus);
    connection.consumers.remove(&Consumer::UserAgent);
    if expected {
        return;
    }
    connection.generation += 1;
    let listeners = connection.detach_listeners.clone();
    for listener in listeners {
        listener();
    }
}

pub fn is_browser_input_active(host: &mut dyn BrowserDebuggerHost) -> bool {
    host.debugger_state()
        .connection
        .as_ref()
        .map(|connection| connection.input_active)
        .unwrap_or(false)
}

pub fn observe_browser_debugger_detach(host: &mut dyn BrowserDebuggerHost, listener: Rc<dyn Fn()>) {
    let connection = browser_connection(host);
    if !connection.detach_listeners.iter().any(|existing| Rc::ptr_eq(existing, &listener)) {
        connection.detach_listeners.push(listener);
    }
}

pub fn browser_debugger_has_consumer(host: &mut dyn BrowserDebuggerHost, consumer: &Consumer) -> bool {
    host.debugger_state()
        .connection
        .as_ref()
        .map(|connection| connection.consumers.contains(consumer))
        .unwrap_or(false)
}

pub fn browser_debugger_generation(host: &mut dyn BrowserDebuggerHost) -> u64 {
    browser_connection(host).generation
}

pub fn ensure_browser_debugger(host: &mut dyn BrowserDebuggerHost, consumer: Consumer) {
    if !host.debugger_is_attached() {
        host.debugger_attach("1.3");
        host.debugger_state().connection.get_or_insert_with(Connection::default).owned = true;
    }
    browser_connection(host).consumers.insert(consumer);
}

static NEXT_LEASE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn with_browser_debugger<T>(
    host: &mut dyn BrowserDebuggerHost,
    work: impl FnOnce(&mut dyn BrowserDebuggerHost) -> Result<T, String>,
) -> Result<T, String> {
    let lease = Consumer::Lease(NEXT_LEASE.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
    ensure_browser_debugger(host, lease.clone());
    let result = work(host);
    release_browser_debugger(host, &lease);
    result
}

pub fn set_browser_mouse_touch_emulation(
    host: &mut dyn BrowserDebuggerHost,
    enabled: bool,
) -> Result<Value, String> {
    let suspended;
    {
        let state = host.debugger_state();
        let Some(connection) = state.connection.as_ref() else {
            return Err("Browser debugger is not attached".into());
        };
        suspended = state.mouse_touch_suspensions > 0;
        let _ = connection;
    }
    let input_active;
    {
        let state = host.debugger_state();
        let connection = state.connection.as_mut().unwrap();
        connection.mouse_touch = enabled;
        input_active = connection.input_active;
    }
    let effective = enabled && !input_active && !suspended;
    let params = if enabled {
        json!({ "enabled": effective, "configuration": "mobile" })
    } else {
        json!({ "enabled": effective })
    };
    host.debugger_send_command("Emulation.setEmitTouchEventsForMouse", params)
}

fn refresh_browser_mouse_touch(host: &mut dyn BrowserDebuggerHost) {
    let should = {
        let state = host.debugger_state();
        state
            .connection
            .as_ref()
            .map(|connection| connection.mouse_touch)
            .unwrap_or(false)
    };
    if !should || host.is_destroyed() || !host.debugger_is_attached() {
        return;
    }
    let _ = set_browser_mouse_touch_emulation(host, true);
}

/// Suspends mouse/touch emulation. The returned closure restores it and is
/// idempotent, mirroring the TS `restore` callback.
pub struct MouseTouchRestoration {
    pub restored: bool,
    pub remaining: u32,
    pub active: bool,
}

impl MouseTouchRestoration {
    pub fn restore(mut self, host: &mut dyn BrowserDebuggerHost) {
        if self.restored {
            return;
        }
        self.restored = true;
        let remaining = host.debugger_state().mouse_touch_suspensions.saturating_sub(1);
        if remaining > 0 {
            host.debugger_state().mouse_touch_suspensions = remaining;
            return;
        }
        host.debugger_state().mouse_touch_suspensions = 0;
        refresh_browser_mouse_touch(host);
    }
}

pub fn suspend_browser_mouse_touch(host: &mut dyn BrowserDebuggerHost) -> MouseTouchRestoration {
    {
        let state = host.debugger_state();
        state.mouse_touch_suspensions += 1;
    }
    refresh_browser_mouse_touch(host);
    MouseTouchRestoration { restored: false, remaining: 1, active: true }
}

pub fn set_browser_input_active(host: &mut dyn BrowserDebuggerHost, active: bool) -> Result<(), String> {
    let mouse_touch;
    {
        let state = host.debugger_state();
        let Some(connection) = state.connection.as_mut() else {
            return Err("Browser debugger is not attached".into());
        };
        connection.input_active = active;
        mouse_touch = connection.mouse_touch;
    }
    if active && mouse_touch {
        let _ = set_browser_mouse_touch_emulation(host, true);
    }
    let focus_result = apply_browser_focus_emulation(host);
    if !active && mouse_touch {
        let _ = set_browser_mouse_touch_emulation(host, true);
    }
    focus_result.map(|_| ())
}

fn apply_browser_focus_emulation(host: &mut dyn BrowserDebuggerHost) -> Result<Value, String> {
    let enabled;
    {
        let state = host.debugger_state();
        let Some(connection) = state.connection.as_ref() else {
            return Err("Browser debugger is not attached".into());
        };
        enabled = connection.focus_emulated || connection.input_active;
    }
    host.debugger_send_command("Emulation.setFocusEmulationEnabled", json!({ "enabled": enabled }))
}

pub fn release_browser_debugger(host: &mut dyn BrowserDebuggerHost, consumer: &Consumer) {
    let should_detach;
    let can_detach = !host.is_destroyed() && host.debugger_is_attached();
    {
        let Some(connection) = host.debugger_state().connection.as_mut() else {
            return;
        };
        connection.consumers.remove(consumer);
        if !connection.consumers.is_empty() || !connection.owned {
            return;
        }
        connection.owned = false;
        should_detach = can_detach;
        if should_detach {
            connection.expected_detach = true;
        }
    }
    if should_detach {
        host.debugger_detach();
    }
}

pub fn browser_focus_emulation_enabled(host: &mut dyn BrowserDebuggerHost) -> bool {
    host.debugger_state()
        .connection
        .as_ref()
        .map(|connection| connection.focus_emulated)
        .unwrap_or(false)
}

pub fn set_browser_focus_emulation(host: &mut dyn BrowserDebuggerHost, enabled: bool) -> Result<(), String> {
    ensure_browser_debugger(host, Consumer::Focus);
    let (revision, previous, generation);
    {
        let connection = browser_connection(host);
        connection.focus_revision += 1;
        revision = connection.focus_revision;
        previous = connection.focus_emulated;
        generation = connection.generation;
        connection.focus_emulated = enabled;
    }
    let result = apply_browser_focus_emulation(host);
    if result.is_ok() {
        let current_generation = browser_connection(host).generation;
        if current_generation != generation {
            revert_focus(host, generation, revision, previous);
            return Err("Browser debugger detached while setting focus emulation.".to_string());
        }
    } else {
        revert_focus(host, generation, revision, previous);
        return result.map(|_| ());
    }
    {
        let connection = browser_connection(host);
        if !enabled && connection.focus_revision == revision {
            release_browser_debugger(host, &Consumer::Focus);
        }
    }
    Ok(())
}

fn revert_focus(
    host: &mut dyn BrowserDebuggerHost,
    generation: u64,
    revision: u64,
    previous: bool,
) {
    let should_release;
    {
        let connection = browser_connection(host);
        if connection.generation != generation || connection.focus_revision != revision {
            return;
        }
        connection.focus_emulated = previous;
        should_release = !previous;
    }
    if should_release {
        release_browser_debugger(host, &Consumer::Focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockHost {
        state: BrowserDebuggerState,
        attached: bool,
        destroyed: bool,
        commands: Rc<RefCell<Vec<(String, Value)>>>,
        fail: Rc<RefCell<Option<String>>>,
    }

    impl MockHost {
        fn new() -> Self {
            Self {
                state: Default::default(),
                attached: false,
                destroyed: false,
                commands: Rc::new(RefCell::new(Vec::new())),
                fail: Rc::new(RefCell::new(None)),
            }
        }
    }

    impl BrowserDebuggerHost for MockHost {
        fn debugger_state(&mut self) -> &mut BrowserDebuggerState {
            &mut self.state
        }
        fn debugger_is_attached(&self) -> bool {
            self.attached
        }
        fn debugger_attach(&mut self, _protocol_version: &str) {
            self.attached = true;
        }
        fn debugger_detach(&mut self) {
            self.attached = false;
            handle_debugger_detach(self);
        }
        fn debugger_send_command(&mut self, method: &str, params: Value) -> Result<Value, String> {
            if let Some(error) = self.fail.borrow().clone() {
                return Err(error);
            }
            self.commands.borrow_mut().push((method.to_string(), params));
            Ok(json!(true))
        }
        fn is_destroyed(&self) -> bool {
            self.destroyed
        }
    }

    #[core::prelude::v1::test]
    fn lease_attach_release_and_detach_generation() {
        let mut host = MockHost::new();
        assert_eq!(browser_debugger_generation(&mut host), 0);
        let mut work_called = 0;
        let result: Result<(), String> = with_browser_debugger(&mut host, |host| {
            work_called += 1;
            assert!(host.debugger_is_attached());
            assert!(!browser_debugger_has_consumer(host, &Consumer::Focus));
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(work_called, 1);
        assert!(!host.attached);
        assert_eq!(browser_debugger_generation(&mut host), 0);

        let detached = Rc::new(RefCell::new(0));
        let flag = detached.clone();
        observe_browser_debugger_detach(&mut host, Rc::new(move || *flag.borrow_mut() += 1));
        ensure_browser_debugger(&mut host, Consumer::Automation);
        assert!(host.attached);
        host.attached = false;
        handle_debugger_detach(&mut host);
        assert_eq!(*detached.borrow(), 1);
        assert_eq!(browser_debugger_generation(&mut host), 1);
        // A detach removes device/focus/user-agent consumers but leaves automation.
        assert!(browser_debugger_has_consumer(&mut host, &Consumer::Automation));
    }

    #[core::prelude::v1::test]
    fn focus_emulation_revision_and_mouse_touch_suspension() {
        let mut host = MockHost::new();
        ensure_browser_debugger(&mut host, Consumer::Automation);
        set_browser_mouse_touch_emulation(&mut host, true).unwrap();
        set_browser_input_active(&mut host, true).unwrap();
        let commands = host.commands.borrow().clone();
        assert_eq!(commands.last().unwrap().0, "Emulation.setFocusEmulationEnabled");
        assert_eq!(commands.last().unwrap().1, json!({ "enabled": true }));
        assert!(is_browser_input_active(&mut host));
        let suspension = suspend_browser_mouse_touch(&mut host);
        assert_eq!(host.state.mouse_touch_suspensions, 1);
        let last = host.commands.borrow().last().unwrap().clone();
        assert_eq!(last.1, json!({ "enabled": false, "configuration": "mobile" }));
        suspension.restore(&mut host);
        assert_eq!(host.state.mouse_touch_suspensions, 0);

        set_browser_input_active(&mut host, false).unwrap();
        set_browser_focus_emulation(&mut host, true).unwrap();
        assert!(browser_focus_emulation_enabled(&mut host));
        assert!(browser_debugger_has_consumer(&mut host, &Consumer::Focus));
        set_browser_focus_emulation(&mut host, false).unwrap();
        assert!(!browser_focus_emulation_enabled(&mut host));
        assert!(!browser_debugger_has_consumer(&mut host, &Consumer::Focus));

        *host.fail.borrow_mut() = Some("boom".into());
        assert!(set_browser_focus_emulation(&mut host, true).is_err());
        assert!(!browser_focus_emulation_enabled(&mut host));
        assert!(!browser_debugger_has_consumer(&mut host, &Consumer::Focus));
    }
}