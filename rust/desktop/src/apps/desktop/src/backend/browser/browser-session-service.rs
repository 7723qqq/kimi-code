//! Port of `apps/desktop/src/backend/browser/browser-session-service.ts` (112 lines).
//!
//! Real synchronous model of the session-scoped host-browser bridge:
//! `history_used_host_browser` works directly on transcript messages, and
//! `SessionHostBrowserService` wires the same create-session, availability,
//! subagent-spawned and disposal subscriptions used by the desktop backend.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub const TS_SOURCE: &str = "apps/desktop/src/backend/browser/browser-session-service.ts";
pub const TS_LINES: usize = 112;

pub const SELECT_TOOLS_TOOL_NAME: &str = "select_tools";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextContentPart {
    pub r#type: String,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextTool {
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextMessage {
    pub role: String,
    pub content: Vec<ContextContentPart>,
    pub tools: Vec<ContextTool>,
    pub toolCallId: Option<String>,
    pub toolCalls: Vec<ContextToolCall>,
}

impl ContextMessage {
    pub fn system(tools: Vec<ContextTool>) -> Self {
        Self { role: "system".to_string(), tools, ..Self::default() }
    }
    pub fn assistant(toolCalls: Vec<ContextToolCall>) -> Self {
        Self { role: "assistant".to_string(), toolCalls, ..Self::default() }
    }
    pub fn tool_result(toolCallId: &str, text: &str) -> Self {
        Self {
            role: "tool".to_string(),
            toolCallId: Some(toolCallId.to_string()),
            content: vec![ContextContentPart { r#type: "text".to_string(), text: Some(text.to_string()) }],
            ..Self::default()
        }
    }
}

fn tool_results(history: &[ContextMessage]) -> Vec<(String, String)> {
    let mut results: Vec<(String, String)> = Vec::new();
    for message in history {
        if message.role != "tool" {
            continue;
        }
        let Some(tool_call_id) = message.toolCallId.as_ref() else { continue };
        let text: String = message
            .content
            .iter()
            .map(|part| {
                if part.r#type == "text" {
                    part.text.clone().unwrap_or_default()
                } else {
                    String::new()
                }
            })
            .collect();
        if let Some(existing) = results.iter_mut().find(|(id, _)| id == tool_call_id) {
            existing.1 = text;
        } else {
            results.push((tool_call_id.clone(), text));
        }
    }
    results
}

fn lookup_result<'a>(results: &'a [(String, String)], id: &str) -> Option<&'a str> {
    results.iter().find(|(candidate, _)| candidate == id).map(|(_, text)| text.as_str())
}

pub fn history_used_host_browser(
    history: &[ContextMessage],
    name: &str,
    unavailable_notice: &str,
) -> bool {
    let mentions_browser = |text: Option<&str>| -> bool {
        text.map(|value| value.contains(name)).unwrap_or(false)
    };
    if history.iter().any(|message| {
        message.role == "system" && message.tools.iter().any(|tool| tool.name == name)
    }) {
        return true;
    }
    let results = tool_results(history);
    for message in history {
        if message.role != "assistant" {
            continue;
        }
        for call in &message.toolCalls {
            let result = lookup_result(&results, &call.id);
            if call.name == name {
                let refused = result
                    .map(|result| {
                        result.starts_with(&format!("Tool \"{}\" not found", name))
                            || result
                                .starts_with(&format!("Tool \"{}\" is available but not loaded", name))
                            || result.contains(unavailable_notice)
                    })
                    .unwrap_or(false);
                if !refused {
                    return true;
                }
            } else if call.name == SELECT_TOOLS_TOOL_NAME
                && mentions_browser(call.arguments.as_deref())
            {
                let Some(result) = result else { return true };
                if result
                    .split('\n')
                    .any(|line| !line.starts_with("Unknown tool: ") && mentions_browser(Some(line)))
                {
                    return true;
                }
            }
        }
    }
    false
}

pub type Listener = Rc<dyn Fn()>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionCreatedEvent {
    pub session_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentSpawnedEvent {
    pub subagent_id: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentInfo {
    pub agent_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentHandle {
    pub generation: f64,
}

pub trait ISessionManagerLike {
    fn on_did_create_session(
        &self,
        listener: Rc<dyn Fn(&SessionCreatedEvent)>,
    ) -> Option<Box<dyn Fn()>>;
}

pub trait ISessionEventBusLike {
    fn subscribe_subagent_spawned(
        &self,
        listener: Rc<dyn Fn(&SubagentSpawnedEvent)>,
    ) -> Box<dyn Fn()>;
}

pub trait IAgentLifecycleServiceLike {
    fn list(&self) -> Vec<AgentInfo>;
    fn get(&self, agent_id: &str) -> Option<AgentHandle>;
    fn history(&self, agent_id: &str) -> Vec<ContextMessage>;
}

pub trait IHostBrowserLike {
    fn tool_name(&self) -> String;
    fn unavailable_notice(&self) -> String;
    fn allows(&self, session_id: &str) -> bool;
    fn keep_session(&self, session_id: &str);
    fn describe_subagent(
        &self,
        session_id: &str,
        agent_id: &str,
        generation: f64,
        description: Option<&str>,
    );
    fn close_session(&self, session_id: &str);
    fn on_did_change_availability(&self, listener: Listener) -> Box<dyn Fn()>;
}

struct ServiceState {
    session_id: String,
    host: Rc<dyn IHostBrowserLike>,
    lifecycle: Rc<dyn IAgentLifecycleServiceLike>,
    availability_listeners: RefCell<Vec<Listener>>,
    disposables: RefCell<Vec<Box<dyn Fn()>>>,
    disposed: RefCell<bool>,
}

impl ServiceState {
    fn fire_availability(&self) {
        let listeners: Vec<Listener> = self.availability_listeners.borrow().clone();
        for listener in listeners {
            listener();
        }
    }

    fn emit_availability(&self) {
        self.fire_availability();
    }

    fn keep_if_used(&self, host: &Rc<dyn IHostBrowserLike>) {
        if host.allows(&self.session_id) || !self.used_browser(host) {
            return;
        }
        host.keep_session(&self.session_id);
    }

    fn used_browser(&self, host: &Rc<dyn IHostBrowserLike>) -> bool {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let name = host.tool_name();
            let notice = host.unavailable_notice();
            for agent in self.lifecycle.list() {
                let history = match self.lifecycle.get(&agent.agent_id) {
                    Some(_) => self.lifecycle.history(&agent.agent_id),
                    None => Vec::new(),
                };
                if history_used_host_browser(&history, &name, &notice) {
                    return true;
                }
            }
            false
        }));
        outcome.unwrap_or(false)
    }
}

pub struct SessionHostBrowserService {
    state: Rc<ServiceState>,
}

impl SessionHostBrowserService {
    pub fn new(
        host: Rc<dyn IHostBrowserLike>,
        lifecycle: Rc<dyn IAgentLifecycleServiceLike>,
        session_id: &str,
        sessions: &dyn ISessionManagerLike,
        event_bus: &dyn ISessionEventBusLike,
    ) -> Self {
        let state = Rc::new(ServiceState {
            session_id: session_id.to_string(),
            host: host.clone(),
            lifecycle: lifecycle.clone(),
            availability_listeners: RefCell::new(Vec::new()),
            disposables: RefCell::new(Vec::new()),
            disposed: RefCell::new(false),
        });
        let weak: Weak<ServiceState> = Rc::downgrade(&state);
        if let Some(unsubscribe) = sessions.on_did_create_session(Rc::new(move |event| {
            let Some(state) = weak.upgrade() else { return };
            if event.session_id != state.session_id {
                return;
            }
            state.keep_if_used(&state.host.clone());
            state.emit_availability();
        })) {
            state.disposables.borrow_mut().push(unsubscribe);
        }

        let weak: Weak<ServiceState> = Rc::downgrade(&state);
        let unsubscribe = host.on_did_change_availability(Rc::new(move || {
            let Some(state) = weak.upgrade() else { return };
            state.keep_if_used(&state.host.clone());
            state.emit_availability();
        }));
        state.disposables.borrow_mut().push(unsubscribe);

        let weak: Weak<ServiceState> = Rc::downgrade(&state);
        let unsubscribe = event_bus.subscribe_subagent_spawned(Rc::new(move |event| {
            let Some(state) = weak.upgrade() else { return };
            if let Some(agent) = state.lifecycle.get(&event.subagent_id) {
                state.host.describe_subagent(
                    &state.session_id,
                    &event.subagent_id,
                    agent.generation,
                    event.description.as_deref(),
                );
            }
        }));
        state.disposables.borrow_mut().push(unsubscribe);

        let host_for_close = host.clone();
        let session_id_owned = state.session_id.clone();
        state.disposables.borrow_mut().push(Box::new(move || {
            host_for_close.close_session(&session_id_owned);
        }));

        Self { state }
    }

    pub fn available(&self) -> bool {
        self.state.host.allows(&self.state.session_id)
    }

    pub fn session_id(&self) -> &str {
        &self.state.session_id
    }

    pub fn host(&self) -> Rc<dyn IHostBrowserLike> {
        self.state.host.clone()
    }

    pub fn on_did_change_availability(&self, listener: Listener) -> Box<dyn Fn()> {
        self.state.availability_listeners.borrow_mut().push(listener.clone());
        let state = Rc::downgrade(&self.state);
        Box::new(move || {
            let Some(state) = state.upgrade() else { return };
            let mut listeners = state.availability_listeners.borrow_mut();
            if let Some(index) = listeners.iter().position(|candidate| Rc::ptr_eq(candidate, &listener)) {
                listeners.remove(index);
            }
        })
    }

    pub fn dispose(&self) {
        if *self.state.disposed.borrow() {
            return;
        }
        *self.state.disposed.borrow_mut() = true;
        let disposables: Vec<Box<dyn Fn()>> = self.state.disposables.borrow_mut().drain(..).collect();
        for dispose in disposables.into_iter().rev() {
            dispose();
        }
        self.state.availability_listeners.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[core::prelude::v1::test]
    fn history_detects_tool_usage_and_refusals() {
        let tool_name = "browser";
        let notice = "host browser unavailable";
        let sys = vec![ContextMessage::system(vec![ContextTool { name: tool_name.to_string() }])];
        assert!(history_used_host_browser(&sys, tool_name, notice));

        let refused = vec![
            ContextMessage::assistant(vec![ContextToolCall {
                id: "1".to_string(),
                name: tool_name.to_string(),
                arguments: Some("{}".to_string()),
            }]),
            ContextMessage::tool_result("1", "Tool \"browser\" not found"),
        ];
        assert!(!history_used_host_browser(&refused, tool_name, notice));

        let used = vec![
            ContextMessage::assistant(vec![ContextToolCall {
                id: "2".to_string(),
                name: tool_name.to_string(),
                arguments: None,
            }]),
        ];
        assert!(history_used_host_browser(&used, tool_name, notice));

        let selected = vec![
            ContextMessage::assistant(vec![ContextToolCall {
                id: "3".to_string(),
                name: SELECT_TOOLS_TOOL_NAME.to_string(),
                arguments: Some("{\"tools\":[\"browser\"]}".to_string()),
            }]),
            ContextMessage::tool_result("3", "Unknown tool: browser\nloaded browser"),
        ];
        assert!(history_used_host_browser(&selected, tool_name, notice));

        let unknown_only = vec![
            ContextMessage::assistant(vec![ContextToolCall {
                id: "4".to_string(),
                name: SELECT_TOOLS_TOOL_NAME.to_string(),
                arguments: Some("browser".to_string()),
            }]),
            ContextMessage::tool_result("4", "Unknown tool: browser"),
        ];
        assert!(!history_used_host_browser(&unknown_only, tool_name, notice));
    }

    struct FakeHost {
        allows: Cell<bool>,
        kept: RefCell<Vec<String>>,
        closed: RefCell<Vec<String>>,
        described: RefCell<Vec<(String, f64, Option<String>)>>,
        availability: RefCell<Vec<Listener>>,
    }

    impl IHostBrowserLike for FakeHost {
        fn tool_name(&self) -> String {
            "browser".to_string()
        }
        fn unavailable_notice(&self) -> String {
            "unavailable".to_string()
        }
        fn allows(&self, _session_id: &str) -> bool {
            self.allows.get()
        }
        fn keep_session(&self, session_id: &str) {
            self.kept.borrow_mut().push(session_id.to_string());
        }
        fn describe_subagent(
            &self,
            _session_id: &str,
            agent_id: &str,
            generation: f64,
            description: Option<&str>,
        ) {
            self.described.borrow_mut().push((agent_id.to_string(), generation, description.map(str::to_string)));
        }
        fn close_session(&self, session_id: &str) {
            self.closed.borrow_mut().push(session_id.to_string());
        }
        fn on_did_change_availability(&self, listener: Listener) -> Box<dyn Fn()> {
            self.availability.borrow_mut().push(listener);
            Box::new(|| {})
        }
    }

    struct FakeLifecycle {
        history: Vec<ContextMessage>,
    }
    impl IAgentLifecycleServiceLike for FakeLifecycle {
        fn list(&self) -> Vec<AgentInfo> {
            vec![AgentInfo { agent_id: "a1".to_string() }]
        }
        fn get(&self, agent_id: &str) -> Option<AgentHandle> {
            (agent_id == "a1" || agent_id == "sa1").then_some(AgentHandle { generation: 2.0 })
        }
        fn history(&self, agent_id: &str) -> Vec<ContextMessage> {
            if agent_id == "a1" { self.history.clone() } else { Vec::new() }
        }
    }

    struct FakeSessions {
        listener: RefCell<Option<Rc<dyn Fn(&SessionCreatedEvent)>>>,
    }
    impl ISessionManagerLike for FakeSessions {
        fn on_did_create_session(
            &self,
            listener: Rc<dyn Fn(&SessionCreatedEvent)>,
        ) -> Option<Box<dyn Fn()>> {
            *self.listener.borrow_mut() = Some(listener.clone());
            Some(Box::new(move || {
                let _ = &listener;
            }))
        }
    }

    struct FakeBus {
        listener: RefCell<Option<Rc<dyn Fn(&SubagentSpawnedEvent)>>>,
    }
    impl ISessionEventBusLike for FakeBus {
        fn subscribe_subagent_spawned(
            &self,
            listener: Rc<dyn Fn(&SubagentSpawnedEvent)>,
        ) -> Box<dyn Fn()> {
            *self.listener.borrow_mut() = Some(listener);
            Box::new(|| {})
        }
    }

    #[core::prelude::v1::test]
    fn service_registers_lifecycle_and_availability_handlers() {
        let host = Rc::new(FakeHost {
            allows: Cell::new(false),
            kept: RefCell::new(Vec::new()),
            closed: RefCell::new(Vec::new()),
            described: RefCell::new(Vec::new()),
            availability: RefCell::new(Vec::new()),
        });
        let lifecycle = Rc::new(FakeLifecycle { history: Vec::new() });
        let sessions = FakeSessions { listener: RefCell::new(None) };
        let bus = FakeBus { listener: RefCell::new(None) };
        let service = SessionHostBrowserService::new(
            host.clone(),
            lifecycle,
            "s1",
            &sessions,
            &bus,
        );
        let fired = Rc::new(Cell::new(0));
        let fired_clone = fired.clone();
        let unlisten = service.on_did_change_availability(Rc::new(move || {
            fired_clone.set(fired_clone.get() + 1);
        }));
        let create = sessions.listener.borrow().clone().unwrap();
        create(&SessionCreatedEvent { session_id: "other".to_string() });
        assert_eq!(fired.get(), 0);
        create(&SessionCreatedEvent { session_id: "s1".to_string() });
        assert_eq!(fired.get(), 1);
        let availability = host.availability.borrow()[0].clone();
        availability();
        assert_eq!(service.available(), false);
        assert!(host.kept.borrow().is_empty());
        let spawn = bus.listener.borrow().clone().unwrap();
        spawn(&SubagentSpawnedEvent { subagent_id: "sa1".to_string(), description: Some("worker".to_string()) });
        assert_eq!(
            host.described.borrow().as_slice(),
            &[("sa1".to_string(), 2.0, Some("worker".to_string()))]
        );
        unlisten();
        availability();
        assert_eq!(fired.get(), 2);
        service.dispose();
        assert_eq!(host.closed.borrow().as_slice(), &["s1".to_string()]);
        service.dispose();
        assert_eq!(host.closed.borrow().len(), 1);
    }
}
