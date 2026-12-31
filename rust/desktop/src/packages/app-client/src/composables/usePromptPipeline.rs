//! Port of `packages/app-client/src/composables/usePromptPipeline.ts` (61 lines).
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub use crate::packages::app_client::src::client::usePromptPipeline::{
    delivery_for_send, held_prompt_failure_key, queue_held, would_enqueue_prompt,
    WorktreeWaiterRegistry,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePromptPipeline.ts";
pub const TS_LINES: usize = 61;

#[derive(Clone, Debug, Default)]
pub struct PromptPipelineContext {
    pub has_active_session: bool,
    pub is_main_turn_running: bool,
    pub has_unechoed_prompt: bool,
    pub is_compacting: bool,
    pub is_queue_held: bool,
    pub is_main_wait_for_waiting: bool,
    pub tower_mode: bool,
}

pub fn create_shared_prompt_pipeline() -> PromptPipelineContext {
    PromptPipelineContext::default()
}

pub fn use_prompt_pipeline() -> PromptPipelineContext {
    create_shared_prompt_pipeline()
}

impl PromptPipelineContext {
    pub fn delivery(&self) -> &'static str {
        delivery_for_send(self.tower_mode, self.is_main_wait_for_waiting)
    }

    pub fn should_enqueue(&self) -> bool {
        let backlog_clear =
            !self.is_main_turn_running && !self.has_unechoed_prompt && !self.is_compacting;
        would_enqueue_prompt(
            self.has_active_session,
            self.is_queue_held,
            backlog_clear,
            self.delivery(),
        )
    }
}

pub fn last_agent_turn_id<'a>(turns: &'a [(&'a str, &'a str)]) -> Option<&'a str> {
    turns
        .iter()
        .rev()
        .find(|(kind, _)| *kind == "agent")
        .map(|(_, id)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_delivery_enqueue_and_last_agent_turn() {
        let mut ctx = PromptPipelineContext::default();
        assert_eq!(ctx.delivery(), "queue");
        assert!(!ctx.should_enqueue());
        ctx.has_active_session = true;
        assert!(!ctx.should_enqueue());
        ctx.is_main_turn_running = true;
        assert!(ctx.should_enqueue());
        ctx.tower_mode = true;
        assert_eq!(ctx.delivery(), "steer");
        assert!(!ctx.should_enqueue());
        ctx.is_main_wait_for_waiting = true;
        assert_eq!(ctx.delivery(), "queue");
        assert!(ctx.should_enqueue());
        assert_eq!(last_agent_turn_id(&[("user", "u1"), ("agent", "a1"), ("user", "u2")]), Some("a1"));
        assert_eq!(last_agent_turn_id(&[("user", "u1")]), None);
    }
}
