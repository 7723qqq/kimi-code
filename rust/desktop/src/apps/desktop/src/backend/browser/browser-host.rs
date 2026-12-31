//! Port of `apps/desktop/src/backend/browser/browser-host.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{json, Value};

use crate::prelude::*;

use crate::apps::desktop::src::backend::browser::browser_dialog_reminder::format_browser_dialog_reminder;
use crate::apps::desktop::src::backend::browser::browser_host_contract::{
    HostBrowserMessages, HostBrowserRun, HostBrowserRunRequest, HostBrowserRunResult,
    HostBrowserSubagent, HostBrowserSubagentState, HostBrowserToolDefinition, IDisposable,
    IHostBrowser,
};
use crate::apps::desktop::src::backend::browser::browser_subagent_control::{
    BrowserSubagentAgent, BrowserSubagentAgentState, BrowserSubagentRunRegistry,
    DesktopBrowserSubagentRun,
};
use crate::apps::desktop::src::backend::browser::browser_tool::{
    describe_rejected_desktop_browser_approval, describe_tool_policy_desktop_browser,
    desktop_browser_disabled_error, desktop_browser_tool, refuse_desktop_browser_tool_after_takeover,
    run_desktop_browser_tool, DesktopBrowserAccess, DesktopBrowserAgentControl,
    DesktopBrowserBridge, DesktopBrowserToolContent, DesktopBrowserToolRequest,
    DesktopBrowserToolResult, DESKTOP_BROWSER_UNAVAILABLE_NOTICE,
};
use crate::apps::desktop::src::backend::browser::host::{
    BrowserDialogReminder, DesktopBrowserHost as DesktopBrowserBridgeHost,
};
use crate::apps::desktop::src::backend::browser::host_client::BrowserAbortSignal;
use crate::apps::desktop::src::shared::browser_run::BrowserSubagentRun;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-host.ts";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &["createDesktopBrowserHost"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBrowserHost", "interface"),
    ("DESKTOP_BROWSER_REMINDER_VARIANT", "const"),
    ("DESKTOP_BROWSER_ENABLED_REMINDER", "const"),
    ("DESKTOP_BROWSER_DIRECT_REMINDER", "const"),
    ("DESKTOP_BROWSER_DISABLED_REMINDER", "const"),
    ("createDesktopBrowserHost", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserHost {
    pub control: Value,
    pub subagentControl: Value,
    pub kept: Value,
    pub runs: Value,
}

pub const DESKTOP_BROWSER_REMINDER_VARIANT: &str = "desktop_browser";
pub const DESKTOP_BROWSER_ROUTING_GUIDANCE: &str = "- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";
pub const DESKTOP_BROWSER_ENABLED_REMINDER: &str = "The Kimi Code Desktop built-in browser is available. With on-demand tool loading, call select_tools with `mcp__desktop_browser__run` to load it before use.\n\n- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";
pub const DESKTOP_BROWSER_DIRECT_REMINDER: &str = "The Kimi Code Desktop built-in browser is available. Call `mcp__desktop_browser__run` directly to use it.\n\n- Follow the user's requested browser, profile, or tool. If it is unavailable, explain why and wait for the user to choose. If the user rejects an approval or explicitly says not to operate a browser, stop and ask; do not switch to Kimi Web Extension (formerly known as Kimi WebBridge), CU, shell, or another path.\n- For a one-off lookup of public information, prefer WebSearch or FetchURL. Use a browser when the task requires opening a page, inspecting the current tab, taking a screenshot, or verifying rendering. Use Computer Use (if available) for native desktop apps, system UI, and cross-app tasks.\n- For web tasks, keep using the browser already in use for the current task when it remains suitable. Default to the built-in browser when neither option has a clear advantage.\n- Use Kimi Web Extension when the task needs the user's real Chrome or Edge tabs, profile, extensions, password manager, or enterprise authentication, or when the built-in browser cannot perform the required network request and response inspection, PDF export, popup OAuth flow, or external protocol handling. Kimi Web Extension is ready only when its skill is available and both its daemon and browser extension are connected. If it is not ready, use the built-in browser for ordinary tasks; if a real browser is required or was requested by the user, explain the required configuration and wait.\n- If the built-in browser is already logged in, keep using it. Switch to Kimi Web Extension solely to reuse an existing login only when all of these are true: the built-in browser is not logged in, the target profile is known to be logged in, Kimi Web Extension is ready, and the task is lightweight and low-risk. Prefer the built-in browser for long-running, multi-step, high-frequency, or background tasks, and for guest or test accounts, sign-out, account switching, or storage clearing.\n- If locating an element fails, the page does not change, or a submission result is unclear, inspect the page and relevant tabs first; do not repeat the submission. Consider switching tools only when the current tool is unavailable or does not support the required operation.\n- When both the built-in browser and Kimi Web Extension are unavailable, verify that Computer Use (if available) has a working browser path, then tell the user and use it for lightweight, low-risk tasks. For batch or high-frequency work, test-account activity, or operations that could affect real accounts or stored data, get user consent before using Computer Use. If none of the three paths is available, explain why and offer the options of re-enabling the built-in browser or configuring Kimi Web Extension.";

pub fn desktop_browser_disabled_reminder() -> &'static str {
    desktop_browser_disabled_error()
}

pub struct DesktopBrowserMessages;

impl HostBrowserMessages for DesktopBrowserMessages {
    fn enabled_reminder(&self) -> &str {
        DESKTOP_BROWSER_ENABLED_REMINDER
    }

    fn direct_reminder(&self) -> &str {
        DESKTOP_BROWSER_DIRECT_REMINDER
    }

    fn disabled_reminder(&self) -> &str {
        desktop_browser_disabled_reminder()
    }

    fn unavailable_notice(&self) -> &str {
        DESKTOP_BROWSER_UNAVAILABLE_NOTICE
    }

    fn control_off_guidance(&self) -> &str {
        desktop_browser_disabled_error()
    }

    fn describe_tool_policy(&self, reason: &str) -> String {
        describe_tool_policy_desktop_browser(reason)
    }

    fn describe_rejected_approval(&self, reason: &str) -> String {
        describe_rejected_desktop_browser_approval(reason)
    }
}

/// Session-kept bookkeeping from `createDesktopBrowserHost`: a session stays
/// allowed after browser control turns off only while it is in `kept`, and a
/// re-enable clears the set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptSessions {
    kept: std::collections::HashSet<String>,
    control_enabled: bool,
}

impl KeptSessions {
    pub fn new(control_enabled: bool) -> Self {
        Self { kept: std::collections::HashSet::new(), control_enabled }
    }

    pub fn allows(&self, session_id: &str) -> bool {
        self.control_enabled || self.kept.contains(session_id)
    }

    pub fn keep_session(&mut self, session_id: &str) {
        self.kept.insert(session_id.to_string());
    }

    pub fn close_session(&mut self, session_id: &str) {
        self.kept.remove(session_id);
    }

    pub fn on_control_changed(&mut self, enabled: bool) {
        self.control_enabled = enabled;
        if enabled {
            self.kept.clear();
        }
    }

    pub fn kept(&self) -> Vec<String> {
        let mut items: Vec<String> = self.kept.iter().cloned().collect();
        items.sort();
        items
    }

    /// `syncSubagentRuns`: restore runs only while both controls are enabled.
    pub fn should_restore_subagent_runs(main_enabled: bool, subagent_enabled: bool) -> bool {
        main_enabled && subagent_enabled
    }
}

struct DisabledSubagentControl;

impl DesktopBrowserAgentControl for DisabledSubagentControl {
    fn enabled(&self) -> bool {
        false
    }

    fn on_did_change(&self, _listener: Rc<dyn Fn(bool)>) -> Box<dyn Fn()> {
        Box::new(|| {})
    }
}

struct SubagentAdapter {
    inner: Rc<dyn HostBrowserSubagent>,
}

impl BrowserSubagentAgent for SubagentAdapter {
    fn agent_id(&self) -> &str {
        self.inner.agent_id()
    }

    fn generation(&self) -> u64 {
        self.inner.generation()
    }

    fn state(&self) -> BrowserSubagentAgentState {
        let state: HostBrowserSubagentState = self.inner.state();
        BrowserSubagentAgentState {
            running: state.running,
            turn_id: state.turn_id,
            profile: state.profile,
            eligible: state.eligible,
        }
    }
}

struct BridgeAdapter {
    bridge: Rc<RefCell<Box<dyn DesktopBrowserBridgeHost>>>,
}

impl DesktopBrowserBridge for BridgeAdapter {
    fn local_files_enabled(&self) -> bool {
        self.bridge.borrow().local_files_enabled()
    }

    fn run(
        &mut self,
        input: &Value,
        _signal: Option<std::sync::Arc<BrowserAbortSignal>>,
        session_id: &str,
        run: Option<&BrowserSubagentRun>,
        image_max_edge_px: f64,
    ) -> Result<Value, String> {
        let run_json = run.map(subagent_run_to_value);
        let edge = if image_max_edge_px.is_finite() && image_max_edge_px > 0.0 {
            Some(image_max_edge_px.round() as u32)
        } else {
            None
        };
        self.bridge
            .borrow_mut()
            .run(input, Some(session_id), run_json.as_ref(), edge)
            .map_err(|error| error.to_string())
    }

    fn takeover_refusal(
        &mut self,
        input: &Value,
        session_id: &str,
        run: Option<&BrowserSubagentRun>,
        _signal: Option<std::sync::Arc<BrowserAbortSignal>>,
    ) -> Result<Option<Value>, String> {
        let run_json = run.map(subagent_run_to_value);
        self.bridge
            .borrow_mut()
            .takeover_refusal(input, session_id, run_json.as_ref())
            .map_err(|error| error.to_string())
    }

    fn track(&mut self, event: &str, properties: Option<&Value>) {
        self.bridge.borrow_mut().track(event, properties);
    }
}

fn subagent_run_to_value(run: &BrowserSubagentRun) -> Value {
    json!({
        "agentId": run.agent_id,
        "generation": run.generation,
        "turnId": run.turn_id,
    })
}

fn reminder_to_value(reminder: &BrowserDialogReminder) -> Value {
    let tabs: Vec<Value> = reminder
        .tabs
        .iter()
        .map(|tab| {
            json!({
                "tabId": tab.tab_id,
                "title": tab.title,
                "url": tab.url,
            })
        })
        .collect();
    json!({
        "tabs": tabs,
        "pendingDialogs": reminder.pending_dialogs,
        "handledDialogs": reminder.handled_dialogs,
        "more": reminder.more,
    })
}

fn tool_result_to_host_result(result: DesktopBrowserToolResult) -> HostBrowserRunResult {
    let content = result
        .content
        .into_iter()
        .map(|item| match item {
            DesktopBrowserToolContent::Text { text } => json!({ "type": "text", "text": text }),
            DesktopBrowserToolContent::Image { data, mimeType } => {
                json!({ "type": "image", "data": data, "mimeType": mimeType })
            }
        })
        .collect();
    HostBrowserRunResult { content, is_error: result.isError }
}

fn to_tool_request(request: HostBrowserRunRequest) -> DesktopBrowserToolRequest {
    let run = request.run.map(|run| BrowserSubagentRun {
        agent_id: run.agent_id,
        generation: run.generation,
        turn_id: run.turn_id,
    });
    DesktopBrowserToolRequest {
        sessionId: request.session_id,
        args: request.args,
        run,
        signal: request.signal,
        imageMaxEdgePx: request.image_max_edge_px,
    }
}

pub struct DesktopBrowserHostHandle {
    bridge: Rc<RefCell<Box<dyn DesktopBrowserBridgeHost>>>,
    pub control: Rc<dyn DesktopBrowserAgentControl>,
    pub subagent_control: Rc<dyn DesktopBrowserAgentControl>,
    kept: RefCell<KeptSessions>,
    pub runs: BrowserSubagentRunRegistry,
    messages: Rc<dyn HostBrowserMessages>,
    availability_listeners: Rc<RefCell<Vec<Rc<dyn Fn()>>>>,
    subscriptions: RefCell<Vec<Box<dyn Fn()>>>,
}

impl DesktopBrowserHostHandle {
    pub fn allows(&self, session_id: &str) -> bool {
        self.kept.borrow().allows(session_id)
    }

    pub fn kept(&self) -> Vec<String> {
        self.kept.borrow().kept()
    }

    pub fn resolve_run(
        &self,
        session_id: &str,
        run: &BrowserSubagentRun,
    ) -> Option<DesktopBrowserSubagentRun> {
        self.runs.resolve(session_id, run)
    }

    fn fire_availability(&self) {
        let listeners = self.availability_listeners.borrow().clone();
        for listener in listeners {
            listener();
        }
    }
}

impl DesktopBrowserAccess for DesktopBrowserHostHandle {
    fn allows(&self, session_id: &str) -> bool {
        self.kept.borrow().allows(session_id)
    }

    fn resolve_run(
        &self,
        session_id: &str,
        run: &BrowserSubagentRun,
    ) -> Option<DesktopBrowserSubagentRun> {
        self.runs.resolve(session_id, run)
    }
}

impl IHostBrowser for DesktopBrowserHostHandle {
    fn tool(&self) -> HostBrowserToolDefinition {
        let def = desktop_browser_tool();
        let parameters = def
            .parameters
            .as_object()
            .cloned()
            .unwrap_or_default();
        HostBrowserToolDefinition {
            name: def.name.clone(),
            description: def.description.clone(),
            parameters,
        }
    }

    fn messages(&self) -> Rc<dyn HostBrowserMessages> {
        self.messages.clone()
    }

    fn on_did_change_availability(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()> {
        self.availability_listeners.borrow_mut().push(listener.clone());
        let listeners = self.availability_listeners.clone();
        Box::new(move || {
            let mut list = listeners.borrow_mut();
            if let Some(index) = list.iter().position(|existing| Rc::ptr_eq(existing, &listener)) {
                list.remove(index);
            }
        })
    }

    fn allows(&self, session_id: &str) -> bool {
        self.kept.borrow().allows(session_id)
    }

    fn keep_session(&self, session_id: &str) {
        self.kept.borrow_mut().keep_session(session_id);
    }

    fn observe_main_turn(&self, session_id: &str, turn_id: u64) {
        self.bridge.borrow_mut().observe_main_turn(session_id, turn_id);
    }

    fn run(&self, request: HostBrowserRunRequest) -> Result<HostBrowserRunResult, String> {
        let mut adapter = BridgeAdapter { bridge: self.bridge.clone() };
        let result = run_desktop_browser_tool(&mut adapter, self, to_tool_request(request))?;
        Ok(tool_result_to_host_result(result))
    }

    fn refuse_before_approval(
        &self,
        request: HostBrowserRunRequest,
    ) -> Result<Option<HostBrowserRunResult>, String> {
        let mut adapter = BridgeAdapter { bridge: self.bridge.clone() };
        let refusal =
            refuse_desktop_browser_tool_after_takeover(&mut adapter, self, to_tool_request(request))?;
        Ok(refusal.map(tool_result_to_host_result))
    }

    fn attach_subagent(&self, session_id: &str, agent: Rc<dyn HostBrowserSubagent>) {
        self.runs.attach(session_id, Rc::new(SubagentAdapter { inner: agent }));
    }

    fn describe_subagent(
        &self,
        session_id: &str,
        agent_id: &str,
        generation: u64,
        description: Option<&str>,
    ) {
        self.runs.describe(session_id, agent_id, generation, description);
    }

    fn finish_subagent_turn(&self, session_id: &str, run: HostBrowserRun) {
        self.runs.finish(
            session_id,
            &BrowserSubagentRun {
                agent_id: run.agent_id,
                generation: run.generation,
                turn_id: run.turn_id,
            },
        );
    }

    fn close_subagent(&self, session_id: &str, agent_id: &str, generation: u64) {
        self.runs.close_agent(session_id, agent_id, generation);
    }

    fn close_session(&self, session_id: &str) {
        self.runs.close_session(session_id);
        self.kept.borrow_mut().close_session(session_id);
    }

    fn dialog_reminder(&self, session_id: &str) -> Option<String> {
        let reminder = self.bridge.borrow_mut().collect_dialogs(session_id)?;
        Some(format_browser_dialog_reminder(&reminder_to_value(&reminder)))
    }
}

impl IDisposable for DesktopBrowserHostHandle {
    fn dispose(&self) {
        let subscriptions: Vec<Box<dyn Fn()>> = self.subscriptions.borrow_mut().drain(..).collect();
        for unsubscribe in subscriptions {
            unsubscribe();
        }
        self.availability_listeners.borrow_mut().clear();
        self.kept.borrow_mut().kept.clear();
    }
}

pub fn create_desktop_browser_host(
    bridge: Box<dyn DesktopBrowserBridgeHost>,
    control: Rc<dyn DesktopBrowserAgentControl>,
    subagent_control: Option<Rc<dyn DesktopBrowserAgentControl>>,
) -> Rc<DesktopBrowserHostHandle> {
    let subagent_control = subagent_control.unwrap_or_else(|| Rc::new(DisabledSubagentControl));
    let bridge = Rc::new(RefCell::new(bridge));
    let runs_control = control.clone();
    let runs_subagent = subagent_control.clone();
    let runs = BrowserSubagentRunRegistry::new(move || {
        runs_control.enabled() && runs_subagent.enabled()
    });
    let host = Rc::new(DesktopBrowserHostHandle {
        bridge: bridge.clone(),
        control: control.clone(),
        subagent_control: subagent_control.clone(),
        kept: RefCell::new(KeptSessions::new(control.enabled())),
        runs,
        messages: Rc::new(DesktopBrowserMessages),
        availability_listeners: Rc::new(RefCell::new(Vec::new())),
        subscriptions: RefCell::new(Vec::new()),
    });

    let sync_subagent_runs = {
        let control = control.clone();
        let subagent_control = subagent_control.clone();
        let bridge = bridge.clone();
        let weak = Rc::downgrade(&host);
        Rc::new(move || {
            if KeptSessions::should_restore_subagent_runs(
                control.enabled(),
                subagent_control.enabled(),
            ) {
                bridge.borrow_mut().restore_subagent_runs();
                return;
            }
            if let Some(host) = weak.upgrade() {
                host.runs.revoke_all();
            }
        })
    };

    let weak_control = Rc::downgrade(&host);
    let sync_on_control = sync_subagent_runs.clone();
    let sub_control = control.on_did_change(Rc::new(move |enabled| {
        sync_on_control();
        if let Some(host) = weak_control.upgrade() {
            host.kept.borrow_mut().on_control_changed(enabled);
            host.fire_availability();
        }
    }));

    let sync_on_subagent = sync_subagent_runs;
    let sub_subagent = subagent_control.on_did_change(Rc::new(move |_enabled| {
        sync_on_subagent();
    }));

    let bridge_revoke = bridge;
    let sub_revoke = host.runs.on_did_revoke(Rc::new(move |session_id, run| {
        bridge_revoke
            .borrow_mut()
            .revoke_subagent_run(session_id, &subagent_run_to_value(run));
    }));

    {
        let mut subscriptions = host.subscriptions.borrow_mut();
        subscriptions.push(sub_control);
        subscriptions.push(sub_subagent);
        subscriptions.push(Box::new(move || sub_revoke.unsubscribe()));
    }

    host
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::backend::browser::host::{
        BrowserControlError, DesktopBrowserHostState,
    };
    use crate::apps::desktop::src::shared::browser_automation::BROWSER_AUTOMATION_PROTOCOL;

    struct FakeControl {
        enabled: std::cell::Cell<bool>,
        listeners: RefCell<Vec<Rc<dyn Fn(bool)>>>,
    }

    impl FakeControl {
        fn new(enabled: bool) -> Rc<Self> {
            Rc::new(Self {
                enabled: std::cell::Cell::new(enabled),
                listeners: RefCell::new(Vec::new()),
            })
        }

        fn set(&self, enabled: bool) {
            self.enabled.set(enabled);
            let listeners = self.listeners.borrow().clone();
            for listener in listeners {
                listener(enabled);
            }
        }
    }

    impl DesktopBrowserAgentControl for FakeControl {
        fn enabled(&self) -> bool {
            self.enabled.get()
        }

        fn on_did_change(&self, listener: Rc<dyn Fn(bool)>) -> Box<dyn Fn()> {
            self.listeners.borrow_mut().push(listener.clone());
            let listeners = &self.listeners;
            Box::new(|| {})
        }
    }

    struct FakeBridge {
        observed_turns: Rc<RefCell<Vec<(String, u64)>>>,
        restored: Rc<std::cell::Cell<u32>>,
        takeover: Option<Value>,
        events: Rc<RefCell<Vec<String>>>,
    }

    impl DesktopBrowserBridgeHost for FakeBridge {
        fn url(&self) -> &str {
            "http://127.0.0.1:0"
        }
        fn token(&self) -> &str {
            "tok"
        }
        fn state(&self) -> DesktopBrowserHostState {
            DesktopBrowserHostState::default()
        }
        fn local_files_enabled(&self) -> bool {
            false
        }
        fn run(
            &mut self,
            input: &Value,
            _session_id: Option<&str>,
            _run: Option<&Value>,
            _image_max_edge_px: Option<u32>,
        ) -> Result<Value, BrowserControlError> {
            Ok(json!({
                "protocol": BROWSER_AUTOMATION_PROTOCOL,
                "operation": input.get("operation").cloned().unwrap_or(json!("browser.get_state")),
                "ok": true,
            }))
        }
        fn collect_dialogs(&mut self, _session_id: &str) -> Option<BrowserDialogReminder> {
            None
        }
        fn forget_session(&mut self, _session_id: &str) {}
        fn observe_main_turn(&mut self, session_id: &str, turn_id: u64) {
            self.observed_turns
                .borrow_mut()
                .push((session_id.to_string(), turn_id));
        }
        fn takeover_refusal(
            &mut self,
            _input: &Value,
            _session_id: &str,
            _run: Option<&Value>,
        ) -> Result<Option<Value>, BrowserControlError> {
            Ok(self.takeover.clone())
        }
        fn restore_subagent_runs(&mut self) {
            self.restored.set(self.restored.get() + 1);
        }
        fn revoke_subagent_run(&mut self, _session_id: &str, _run: &Value) {}
        fn track(&mut self, event: &str, _properties: Option<&Value>) {
            self.events.borrow_mut().push(event.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn tracks_kept_sessions_across_control_changes() {
        let mut kept = KeptSessions::new(false);
        assert!(!kept.allows("s1"));
        kept.keep_session("s1");
        assert!(kept.allows("s1"));
        assert!(!kept.allows("s2"));
        kept.close_session("s1");
        assert!(!kept.allows("s1"));

        kept.keep_session("s1");
        kept.keep_session("s2");
        kept.on_control_changed(true);
        assert!(kept.allows("s1"));
        assert_eq!(kept.kept(), Vec::<String>::new());
        kept.on_control_changed(false);
        assert!(!kept.allows("s1"));
        kept.keep_session("s3");
        kept.on_control_changed(false);
        assert_eq!(kept.kept(), vec!["s3".to_string()]);
        assert!(KeptSessions::should_restore_subagent_runs(true, true));
        assert!(!KeptSessions::should_restore_subagent_runs(true, false));
    }

    #[core::prelude::v1::test]
    fn create_desktop_browser_host_wires_turn_takeover_and_control() {
        let observed_turns = Rc::new(RefCell::new(Vec::new()));
        let restored = Rc::new(std::cell::Cell::new(0));
        let events = Rc::new(RefCell::new(Vec::new()));
        let control = FakeControl::new(false);
        let subagent = FakeControl::new(true);
        let host = create_desktop_browser_host(
            Box::new(FakeBridge {
                observed_turns: observed_turns.clone(),
                restored: restored.clone(),
                takeover: Some(json!({
                    "protocol": BROWSER_AUTOMATION_PROTOCOL,
                    "operation": "browser.get_state",
                    "ok": false,
                    "error": { "code": "BROWSER_USER_TAKEOVER", "message": "taken over" },
                })),
                events: events.clone(),
            }),
            control.clone(),
            Some(subagent),
        );
        assert!(!host.allows("s1"));
        host.keep_session("s1");
        assert!(host.allows("s1"));
        host.observe_main_turn("s1", 7);
        assert_eq!(observed_turns.borrow().as_slice(), &[("s1".to_string(), 7)]);
        let refusal = host
            .refuse_before_approval(HostBrowserRunRequest {
                session_id: "s1".to_string(),
                args: json!({
                    "protocol": BROWSER_AUTOMATION_PROTOCOL,
                    "operation": "browser.get_state",
                }),
                ..Default::default()
            })
            .unwrap()
            .expect("expected takeover refusal");
        assert!(refusal.is_error);
        assert_eq!(events.borrow().as_slice(), &["browser_operation_result".to_string()]);

        let fired = Rc::new(std::cell::Cell::new(0));
        let fired_clone = fired.clone();
        let _unsub = host.on_did_change_availability(Rc::new(move || {
            fired_clone.set(fired_clone.get() + 1);
        }));
        control.set(true);
        assert_eq!(restored.get(), 1);
        assert_eq!(fired.get(), 1);
        assert!(host.kept().is_empty());
        host.dispose();
        assert!(host.kept().is_empty());
    }
}
