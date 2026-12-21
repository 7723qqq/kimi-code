use std::cell::RefCell;
use std::rc::Rc;

use crate::packages::transcript::src::model::ids::AgentId;
use crate::packages::transcript::src::store::agentTranscript::{AgentTranscript, Disposable};

pub const TS_SOURCE: &str = "packages/transcript/src/store/transcriptStore.ts";
pub const TS_LINES: usize = 83;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentDescriptor {
    pub agent_id: AgentId,
    pub r#type: Option<String>,
    pub parent_agent_id: Option<AgentId>,
    pub label: Option<String>,
    pub created_at: Option<String>,
    pub disposed_at: Option<String>,
}

pub type RosterListener = Rc<dyn Fn(&[AgentDescriptor])>;

fn descriptor_equals(existing: Option<&AgentDescriptor>, next: &AgentDescriptor) -> bool {
    match existing {
        None => false,
        Some(existing) => {
            existing.agent_id == next.agent_id
                && existing.r#type == next.r#type
                && existing.parent_agent_id == next.parent_agent_id
                && existing.label == next.label
                && existing.created_at == next.created_at
                && existing.disposed_at == next.disposed_at
        }
    }
}

#[derive(Default)]
struct StoreState {
    agents: Vec<(AgentId, AgentTranscript)>,
    descriptors: Vec<(AgentId, AgentDescriptor)>,
    roster_listeners: Vec<RosterListener>,
}

#[derive(Clone)]
pub struct TranscriptStore {
    session_id: String,
    state: Rc<RefCell<StoreState>>,
}

impl TranscriptStore {
    pub fn new(session_id: &str) -> Self {
        Self { session_id: session_id.to_string(), state: Rc::new(RefCell::new(StoreState::default())) }
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn ensure_agent(&self, agent_id: &AgentId, descriptor: Option<AgentDescriptor>) -> AgentTranscript {
        let (transcript, should_emit) = {
            let mut state = self.state.borrow_mut();
            let transcript = match state.agents.iter().find(|(id, _)| id == agent_id) {
                Some((_, transcript)) => transcript.clone(),
                None => {
                    let transcript = AgentTranscript::new(agent_id.clone());
                    state.agents.push((agent_id.clone(), transcript.clone()));
                    transcript
                }
            };
            let mut should_emit = false;
            if let Some(descriptor) = descriptor {
                let existing = state
                    .descriptors
                    .iter()
                    .find(|(id, _)| id == &descriptor.agent_id)
                    .map(|(_, item)| item);
                if !descriptor_equals(existing, &descriptor) {
                    if let Some((_, slot)) = state
                        .descriptors
                        .iter_mut()
                        .find(|(id, _)| id == &descriptor.agent_id)
                    {
                        *slot = descriptor;
                    } else {
                        state.descriptors.push((descriptor.agent_id.clone(), descriptor));
                    }
                    should_emit = true;
                }
            }
            (transcript, should_emit)
        };
        if should_emit {
            self.emit_roster();
        }
        transcript
    }

    pub fn get_agent(&self, agent_id: &AgentId) -> Option<AgentTranscript> {
        self.state
            .borrow()
            .agents
            .iter()
            .find(|(id, _)| id == agent_id)
            .map(|(_, transcript)| transcript.clone())
    }

    pub fn remove_agent(&self, agent_id: &AgentId) -> bool {
        let (removed, should_emit) = {
            let mut state = self.state.borrow_mut();
            let agents_index = state.agents.iter().position(|(id, _)| id == agent_id);
            let removed = match agents_index {
                Some(index) => {
                    state.agents.remove(index);
                    true
                }
                None => false,
            };
            let descriptor_index = state.descriptors.iter().position(|(id, _)| id == agent_id);
            let descriptor_removed = match descriptor_index {
                Some(index) => {
                    state.descriptors.remove(index);
                    true
                }
                None => false,
            };
            (removed, descriptor_removed || removed)
        };
        if should_emit {
            self.emit_roster();
        }
        removed
    }

    pub fn describe_agent(&self, descriptor: AgentDescriptor) {
        let should_emit = {
            let mut state = self.state.borrow_mut();
            let existing = state
                .descriptors
                .iter()
                .find(|(id, _)| id == &descriptor.agent_id)
                .map(|(_, item)| item);
            if descriptor_equals(existing, &descriptor) {
                false
            } else {
                if let Some((_, slot)) = state
                    .descriptors
                    .iter_mut()
                    .find(|(id, _)| id == &descriptor.agent_id)
                {
                    *slot = descriptor;
                } else {
                    state.descriptors.push((descriptor.agent_id.clone(), descriptor));
                }
                true
            }
        };
        if should_emit {
            self.emit_roster();
        }
    }

    pub fn mark_disposed(&self, agent_id: &AgentId, disposed_at: &str) {
        let Some(descriptor) = self
            .state
            .borrow()
            .descriptors
            .iter()
            .find(|(id, _)| id == agent_id)
            .map(|(_, descriptor)| descriptor.clone())
        else {
            return;
        };
        if descriptor.disposed_at.is_some() {
            return;
        }
        let mut next = descriptor;
        next.disposed_at = Some(disposed_at.to_string());
        self.describe_agent(next);
    }

    pub fn agents(&self) -> Vec<AgentDescriptor> {
        self.state
            .borrow()
            .descriptors
            .iter()
            .map(|(_, descriptor)| descriptor.clone())
            .collect()
    }

    pub fn on_roster_change(&self, listener: RosterListener) -> Disposable {
        {
            let mut state = self.state.borrow_mut();
            if !state.roster_listeners.iter().any(|item| Rc::ptr_eq(item, &listener)) {
                state.roster_listeners.push(listener.clone());
            }
        }
        let state = self.state.clone();
        let dispose_listener = listener;
        Disposable::new(move || {
            let mut state = state.borrow_mut();
            if let Some(index) = state
                .roster_listeners
                .iter()
                .position(|item| Rc::ptr_eq(item, &dispose_listener))
            {
                state.roster_listeners.remove(index);
            }
        })
    }

    fn emit_roster(&self) {
        let agents = self.agents();
        let listeners = self.state.borrow().roster_listeners.clone();
        for listener in listeners {
            listener(&agents);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(agent_id: &str) -> AgentDescriptor {
        AgentDescriptor {
            agent_id: agent_id.to_string(),
            r#type: Some("main".to_string()),
            parent_agent_id: None,
            label: Some("Main".to_string()),
            created_at: Some("2026-01-01T00:00:00.000Z".to_string()),
            disposed_at: None,
        }
    }

    #[core::prelude::v1::test]
    fn roster_tracks_descriptors_disposal_and_removal() {
        let store = TranscriptStore::new("session-1");
        let rosters = Rc::new(RefCell::new(Vec::new()));
        let rosters_log = rosters.clone();
        let listener: RosterListener = Rc::new(move |agents| rosters_log.borrow_mut().push(agents.to_vec()));
        let subscription = store.on_roster_change(listener);
        let a = store.ensure_agent(&"agent-1".to_string(), Some(descriptor("agent-1")));
        assert_eq!(a.agent_id(), "agent-1");
        assert_eq!(rosters.borrow().len(), 1);
        store.ensure_agent(&"agent-1".to_string(), Some(descriptor("agent-1")));
        assert_eq!(rosters.borrow().len(), 1);
        store.mark_disposed(&"agent-1".to_string(), "2026-01-01T00:01:00.000Z");
        assert_eq!(rosters.borrow().last().unwrap()[0].disposed_at.as_deref(), Some("2026-01-01T00:01:00.000Z"));
        store.describe_agent(descriptor("agent-1"));
        assert_eq!(rosters.borrow().len(), 3);
        let transcript = store.ensure_agent(&"agent-2".to_string(), None);
        assert!(store.get_agent(&"agent-2".to_string()).is_some());
        assert_eq!(store.get_agent(&"agent-1".to_string()).unwrap().snapshot(None), a.snapshot(None));
        assert!(store.remove_agent(&"agent-2".to_string()));
        assert!(!store.remove_agent(&"agent-2".to_string()));
        assert_eq!(rosters.borrow().len(), 4);
        subscription.dispose();
        store.remove_agent(&"agent-1".to_string());
        assert_eq!(rosters.borrow().len(), 4);
        assert!(store.agents().is_empty());
        let _ = transcript;
    }
}