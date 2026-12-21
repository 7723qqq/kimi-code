use std::cell::RefCell;
use std::rc::Rc;

use crate::packages::transcript::src::model::attachment::TranscriptAttachment;
use crate::packages::transcript::src::model::ids::{
    AgentId, AttachmentId, InteractionId, PromptId, TaskId, TurnId,
};
use crate::packages::transcript::src::model::interaction::TranscriptInteraction;
use crate::packages::transcript::src::model::item::TranscriptItem;
use crate::packages::transcript::src::model::prompt::TranscriptPrompt;
use crate::packages::transcript::src::model::task::TranscriptTask;
use crate::packages::transcript::src::model::turn::TranscriptTurn;
use crate::packages::transcript::src::ops::apply::{SnapshotWindow, TranscriptDocument, TranscriptMap};
use crate::packages::transcript::src::ops::operation::{
    AgentTranscriptSnapshot, AppendGap, AppendTarget, AppliedOps, TranscriptChangeEvent, TranscriptOperation,
};

pub const TS_SOURCE: &str = "packages/transcript/src/store/agentTranscript.ts";
pub const TS_LINES: usize = 115;

pub type TranscriptListener = Rc<dyn Fn(&TranscriptChangeEvent)>;

pub struct Disposable {
    dispose: Rc<dyn Fn()>,
}

impl Disposable {
    pub fn new(dispose: impl Fn() + 'static) -> Self {
        Self { dispose: Rc::new(dispose) }
    }

    pub fn dispose(&self) {
        (self.dispose)();
    }
}

struct AgentTranscriptState {
    doc: TranscriptDocument,
    listeners: Vec<TranscriptListener>,
}

#[derive(Clone)]
pub struct AgentTranscript {
    agent_id: AgentId,
    state: Rc<RefCell<AgentTranscriptState>>,
}

impl AgentTranscript {
    pub fn new(agent_id: AgentId) -> Self {
        Self {
            agent_id,
            state: Rc::new(RefCell::new(AgentTranscriptState {
                doc: TranscriptDocument::new(None),
                listeners: Vec::new(),
            })),
        }
    }

    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    pub fn receive(&self, ops: &[TranscriptOperation]) -> AppliedOps {
        self.apply(ops)
    }

    pub fn apply(&self, ops: &[TranscriptOperation]) -> AppliedOps {
        let mut accepted: Vec<TranscriptOperation> = Vec::new();
        let mut gap: Option<AppendGap> = None;
        {
            let mut state = self.state.borrow_mut();
            for op in ops {
                let result = state.doc.apply(op);
                if let Some(result_gap) = result.gap {
                    if gap.is_none() {
                        if let TranscriptOperation::Append(append) = op {
                            gap = Some(AppendGap {
                                target: match &append.target {
                                    AppendTarget::Frame { turn_id, step_id, frame_id } => AppendTarget::Frame {
                                        turn_id: turn_id.clone(),
                                        step_id: step_id.clone(),
                                        frame_id: frame_id.clone(),
                                    },
                                    AppendTarget::Task { task_id } => AppendTarget::Task { task_id: task_id.clone() },
                                },
                                expected: result_gap.expected,
                                got: result_gap.got,
                            });
                        }
                    }
                    continue;
                }
                if !result.changed {
                    continue;
                }
                accepted.push(op.clone());
            }
        }
        if !accepted.is_empty() {
            let event = TranscriptChangeEvent { agent_id: self.agent_id.clone(), ops: accepted.clone() };
            let listeners = self.state.borrow().listeners.clone();
            for listener in listeners {
                listener(&event);
            }
        }
        AppliedOps { accepted, gap }
    }

    pub fn on_change(&self, listener: TranscriptListener) -> Disposable {
        {
            let mut state = self.state.borrow_mut();
            if !state.listeners.iter().any(|item| Rc::ptr_eq(item, &listener)) {
                state.listeners.push(listener.clone());
            }
        }
        let state = self.state.clone();
        let dispose_listener = listener.clone();
        Disposable::new(move || {
            let mut state = state.borrow_mut();
            if let Some(index) = state
                .listeners
                .iter()
                .position(|item| Rc::ptr_eq(item, &dispose_listener))
            {
                state.listeners.remove(index);
            }
        })
    }

    pub fn get_items(&self) -> Vec<TranscriptItem> {
        self.state.borrow().doc.items().to_vec()
    }

    pub fn get_turn(&self, turn_id: &TurnId) -> Option<TranscriptTurn> {
        self.state.borrow().doc.get_turn(turn_id).cloned()
    }

    pub fn get_tasks(&self) -> TranscriptMap<TranscriptTask> {
        self.state.borrow().doc.tasks().clone()
    }

    pub fn get_task(&self, task_id: &TaskId) -> Option<TranscriptTask> {
        self.state.borrow().doc.tasks().get(task_id).cloned()
    }

    pub fn get_interactions(&self) -> TranscriptMap<TranscriptInteraction> {
        self.state.borrow().doc.interactions().clone()
    }

    pub fn get_interaction(&self, interaction_id: &InteractionId) -> Option<TranscriptInteraction> {
        self.state.borrow().doc.interactions().get(interaction_id).cloned()
    }

    pub fn get_attachments(&self) -> TranscriptMap<TranscriptAttachment> {
        self.state.borrow().doc.attachments().clone()
    }

    pub fn get_attachment(&self, attachment_id: &AttachmentId) -> Option<TranscriptAttachment> {
        self.state.borrow().doc.attachments().get(attachment_id).cloned()
    }

    pub fn get_prompts(&self) -> TranscriptMap<TranscriptPrompt> {
        self.state.borrow().doc.prompts().clone()
    }

    pub fn get_prompt(&self, prompt_id: &PromptId) -> Option<TranscriptPrompt> {
        self.state.borrow().doc.prompts().get(prompt_id).cloned()
    }

    pub fn list_pending_interactions(&self) -> Vec<InteractionId> {
        self.state.borrow().doc.pending_interactions().to_vec()
    }

    pub fn has_more_older(&self) -> bool {
        self.state.borrow().doc.has_more_older()
    }

    pub fn snapshot(&self, window: Option<SnapshotWindow>) -> AgentTranscriptSnapshot {
        self.state.borrow().doc.snapshot(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::ops::operation::AppendOp;
    use std::cell::RefCell;

    #[core::prelude::v1::test]
    fn applies_ops_emits_changes_and_reports_first_gap() {
        let transcript = AgentTranscript::new("agent-1".to_string());
        let events = Rc::new(RefCell::new(Vec::new()));
        let events_log = events.clone();
        let listener: TranscriptListener = Rc::new(move |event| events_log.borrow_mut().push(event.clone()));
        let subscription = transcript.on_change(listener);
        let append = TranscriptOperation::Append(AppendOp {
            op: "append",
            target: AppendTarget::Task { task_id: "task-1".to_string() },
            offset: 0.0,
            text: "hi".to_string(),
        });
        let applied = transcript.receive(&[append.clone()]);
        assert_eq!(applied.accepted, vec![append]);
        assert!(applied.gap.is_none());
        assert_eq!(events.borrow().len(), 1);
        assert_eq!(transcript.get_task(&"task-1".to_string()).unwrap().output_tail, "hi");
        let gap_op = TranscriptOperation::Append(AppendOp {
            op: "append",
            target: AppendTarget::Task { task_id: "task-1".to_string() },
            offset: 5.0,
            text: "!".to_string(),
        });
        let gap = transcript.receive(&[gap_op]);
        assert!(gap.accepted.is_empty());
        assert_eq!(
            gap.gap,
            Some(AppendGap {
                target: AppendTarget::Task { task_id: "task-1".to_string() },
                expected: 2.0,
                got: 5.0
            })
        );
        subscription.dispose();
        subscription.dispose();
        let applied = transcript.receive(&[TranscriptOperation::Append(AppendOp {
            op: "append",
            target: AppendTarget::Task { task_id: "task-1".to_string() },
            offset: 2.0,
            text: "!".to_string(),
        })]);
        assert_eq!(applied.accepted.len(), 1);
        assert_eq!(events.borrow().len(), 1);
        assert_eq!(transcript.snapshot(None).tasks.len(), 1);
    }
}