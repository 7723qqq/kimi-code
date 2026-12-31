//! Port of `packages/app-client/src/composables/useSessionProfile.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::packages::app_client::src::client::useModelProviderState::PersistSessionProfilePatch;
use crate::packages::app_client::src::client::deps::{get_kimi_web_api, KimiWebApi};
use crate::packages::app_client::src::stores::{agent_states, auth, mode, permissions, session_runtime, sessions, workspaces};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionProfile.ts";
pub const TS_LINES: usize = 115;

pub const TS_FUNCTIONS: &[&str] = &["useSessionProfile"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileWriteTokens {
    pub model: Option<u64>,
    pub thinking: Option<u64>,
    pub swarm: Option<u64>,
    pub tower: Option<u64>,
    pub plan: Option<u64>,
    pub permission: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileWritePending {
    pub pending_model: Option<u64>,
    pub pending_thinking: Option<u64>,
    pub pending_swarm: Option<u64>,
    pub pending_tower: Option<u64>,
    pub pending_plan: Option<u64>,
    pub explicit_permission: Option<String>,
    pub explicit_seq: Option<u64>,
}

pub fn profile_write_tokens(
    patch: &PersistSessionProfilePatch,
    pending: &ProfileWritePending,
) -> ProfileWriteTokens {
    ProfileWriteTokens {
        model: patch.model.as_ref().and(pending.pending_model),
        thinking: patch.thinking.as_ref().and(pending.pending_thinking),
        swarm: patch.swarmMode.and(pending.pending_swarm),
        tower: patch.towerMode.and(pending.pending_tower),
        plan: patch.planMode.and(pending.pending_plan),
        permission: patch.permissionMode.as_ref().and_then(|mode| {
            (pending.explicit_permission.as_deref() == Some(mode.as_str()))
                .then_some(pending.explicit_seq)
                .flatten()
        }),
    }
}

pub fn should_run_chained_write(prev_ok: bool, teardown_generation_unchanged: bool) -> bool {
    let _ = prev_ok;
    teardown_generation_unchanged
}

pub fn settle_profile_write(
    ok: bool,
    preserve_draft_thinking: bool,
) -> (bool, bool) {
    (ok, !ok || !preserve_draft_thinking)
}

pub fn should_wait_for_workspace_switch(chat_host_missing: bool, switching_workspace_key_present: bool) -> bool {
    chat_host_missing && switching_workspace_key_present
}

#[derive(Default)]
pub struct ProfileWriteChain {
    in_flight: HashMap<String, usize>,
}

impl ProfileWriteChain {
    pub fn begin(&mut self, session_id: &str) -> bool {
        let count = self.in_flight.entry(session_id.to_string()).or_insert(0);
        let first = *count == 0;
        *count += 1;
        first
    }

    pub fn finish(&mut self, session_id: &str) {
        if let Some(count) = self.in_flight.get_mut(session_id) {
            if *count <= 1 {
                self.in_flight.remove(session_id);
            } else {
                *count -= 1;
            }
        }
    }

    pub fn has_pending(&self, session_id: &str) -> bool {
        self.in_flight.contains_key(session_id)
    }

    pub fn write_session_profile<T>(
        &mut self,
        session_id: &str,
        persist: impl FnOnce() -> T,
    ) -> T {
        self.begin(session_id);
        let result = persist();
        self.finish(session_id);
        result
    }

    pub fn when_session_profile_settled(&self, session_id: &str) -> bool {
        !self.has_pending(session_id)
    }
}

#[derive(Default)]
struct ProfileQueueState {
    next: u64,
    completed: u64,
    ok: bool,
}

#[derive(Default)]
struct ProfileQueue {
    state: Mutex<ProfileQueueState>,
    ready: Condvar,
}

#[derive(Default)]
struct ProfileWriteCoordinator {
    queues: Mutex<HashMap<String, Arc<ProfileQueue>>>,
}

struct QueuedProfileWrite<'a> {
    coordinator: &'a ProfileWriteCoordinator,
    session_id: &'a str,
    queue: Arc<ProfileQueue>,
    ticket: u64,
    finished: bool,
}

impl ProfileWriteCoordinator {
    fn enqueue<'a>(&'a self, session_id: &'a str) -> QueuedProfileWrite<'a> {
        let mut queues = self.queues.lock().unwrap_or_else(|error| error.into_inner());
        let queue = queues.entry(session_id.into()).or_insert_with(|| Arc::new(ProfileQueue::default())).clone();
        let ticket = {
            let mut state = queue.state.lock().unwrap_or_else(|error| error.into_inner());
            if state.next == state.completed { state.ok = true; }
            state.next += 1;
            state.next
        };
        QueuedProfileWrite { coordinator: self, session_id, queue, ticket, finished: false }
    }

    fn when_settled(&self, session_id: &str) -> bool {
        self.when_settled_while(session_id, &|| true)
    }

    fn when_settled_while(&self, session_id: &str, live: &dyn Fn() -> bool) -> bool {
        let mut ok = true;
        loop {
            let queue = self.queues.lock().unwrap_or_else(|error| error.into_inner()).get(session_id).cloned();
            let Some(queue) = queue else { return ok; };
            let mut state = queue.state.lock().unwrap_or_else(|error| error.into_inner());
            while state.completed != state.next {
                if !live() { return false; }
                state = queue.ready.wait_timeout(state, std::time::Duration::from_millis(50)).unwrap_or_else(|error| error.into_inner()).0;
            }
            if !live() { return false; }
            ok &= state.ok;
            drop(state);
            let current = self.queues.lock().unwrap_or_else(|error| error.into_inner()).get(session_id).cloned();
            if current.as_ref().is_none_or(|current| Arc::ptr_eq(current, &queue)) { return ok; }
        }
    }
}

impl QueuedProfileWrite<'_> {
    fn wait_for_turn(&self) {
        let mut state = self.queue.state.lock().unwrap_or_else(|error| error.into_inner());
        while state.completed + 1 != self.ticket {
            state = self.queue.ready.wait(state).unwrap_or_else(|error| error.into_inner());
        }
    }

    fn finish(&mut self, ok: bool) -> bool {
        let mut queues = self.coordinator.queues.lock().unwrap_or_else(|error| error.into_inner());
        let mut state = self.queue.state.lock().unwrap_or_else(|error| error.into_inner());
        state.ok &= ok;
        state.completed = self.ticket;
        let result = state.ok;
        if state.completed == state.next && queues.get(self.session_id).is_some_and(|queue| Arc::ptr_eq(queue, &self.queue)) {
            queues.remove(self.session_id);
        }
        self.finished = true;
        self.queue.ready.notify_all();
        result
    }
}

impl Drop for QueuedProfileWrite<'_> {
    fn drop(&mut self) {
        if !self.finished { self.wait_for_turn(); self.finish(false); }
    }
}

struct SubmitPreparation<'a>(&'a str);

impl Drop for SubmitPreparation<'_> {
    fn drop(&mut self) {
        permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).note_submit_prep_end(self.0);
    }
}

#[derive(Default)]
pub struct SessionProfileService {
    writes: ProfileWriteCoordinator,
    generation: AtomicU64,
}

impl SessionProfileService {
    pub fn invalidate(&self) { self.generation.fetch_add(1, Ordering::AcqRel); }

    pub fn persist_session_profile(&self, patch: &PersistSessionProfilePatch, session_id: Option<&str>, preserve_draft_thinking: bool) -> bool {
        let generation = self.generation.load(Ordering::Acquire);
        self.persist_with_api(patch, session_id, preserve_draft_thinking, generation, get_kimi_web_api())
    }

    pub fn persist_session_profile_on(&self, patch: &PersistSessionProfilePatch, session_id: &str, preserve_draft_thinking: bool, api: Arc<dyn KimiWebApi>, live: &dyn Fn() -> bool) -> bool {
        self.persist_with_api_while(patch, Some(session_id), preserve_draft_thinking, self.generation.load(Ordering::Acquire), Ok(api), live)
    }

    fn persist_with_api(&self, patch: &PersistSessionProfilePatch, session_id: Option<&str>, preserve_draft_thinking: bool, generation: u64, api: Result<Arc<dyn KimiWebApi>, String>) -> bool {
        self.persist_with_api_while(patch, session_id, preserve_draft_thinking, generation, api, &|| true)
    }

    fn persist_with_api_while(&self, patch: &PersistSessionProfilePatch, session_id: Option<&str>, preserve_draft_thinking: bool, generation: u64, api: Result<Arc<dyn KimiWebApi>, String>, live: &dyn Fn() -> bool) -> bool {
        if !live() { return false; }
        let session_id = session_id.map(str::to_string).or_else(sessions::active_session_id).filter(|id| !id.is_empty());
        let Some(session_id) = session_id else { return false; };
        let modes = mode::modeStore().snapshot();
        let pending_model = session_runtime::session_runtime_store().lock().unwrap_or_else(|error| error.into_inner())
            .peek_runtime(&session_id).and_then(|runtime| runtime.pending_model);
        let (tokens, teardown) = {
            let store = permissions::permissions_store();
            let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
            let tokens = profile_write_tokens(patch, &ProfileWritePending { pending_model,
                pending_thinking: modes.pendingThinkingBySession.get(&session_id), pending_swarm: modes.pendingSwarmBySession.get(&session_id),
                pending_tower: modes.pendingTowerBySession.get(&session_id), pending_plan: modes.pendingPlanBySession.get(&session_id),
                explicit_permission: store.explicit.get(&session_id).cloned(), explicit_seq: store.explicit_seq_for(&session_id) });
            let teardown = store.session_teardown_gen_for(&session_id);
            store.note_submit_prep_start(&session_id);
            (tokens, teardown)
        };
        let _preparation = SubmitPreparation(&session_id);
        let mut write = self.writes.enqueue(&session_id);
        write.wait_for_turn();
        let is_current = || {
            live() && self.generation.load(Ordering::Acquire) == generation
                && permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).session_teardown_gen_for(&session_id) == teardown
        };
        if !is_current() { return write.finish(false); }
        let result = api.and_then(|api| api.call("updateSession", &serde_json::json!([session_id, patch.to_app_value()])));
        if !is_current() { return write.finish(false); }
        let result = result.and_then(|updated| {
            if let Some(agent) = updated.get("agent").filter(|agent| !agent.is_null()) {
                let state = agent_states::agent_state_from_api(agent)?;
                agent_states::agent_states_store().lock().unwrap_or_else(|error| error.into_inner()).apply_settings(&session_id, "main", state);
            }
            Ok(())
        });
        if let Err(error) = &result {
            crate::packages::app_client::src::stores::warnings::push_shared_operation_failure("persistSessionProfile", error, Some(&session_id));
        }
        session_runtime::session_runtime_store().lock().unwrap_or_else(|error| error.into_inner()).ack_model_pending(&session_id, tokens.model);
        mode::modeStore().ack_profile_tokens(&tokens, &session_id);
        permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).settle_explicit(&session_id, tokens.permission, result.is_ok());
        if result.is_err() || !preserve_draft_thinking { super::useMainAgentState::resync_shared_main_agent_state(&session_id); }
        write.finish(result.is_ok())
    }

    pub fn when_session_profile_settled(&self, session_id: &str) -> bool {
        self.when_session_profile_settled_while(session_id, &|| true)
    }

    pub fn when_session_profile_settled_while(&self, session_id: &str, live: &dyn Fn() -> bool) -> bool {
        if !live() { return false; }
        let sessions = sessions::sessions_store_snapshot();
        let session = sessions.sessions.iter().find(|session| session.id == session_id);
        let workspaces = workspaces::workspacesStore().workspaces();
        let workspace = session.and_then(|session| workspaces.iter().find(|workspace| workspace.id == session.workspaceId));
        let host = super::useSessionHost::chat_host_id(session, workspace.map(|workspace| workspace.hostId.as_str()));
        if host.is_none() && !auth::wait_for_managed_workspace_switch_while(live) { return false; }
        self.writes.when_settled_while(session_id, live)
    }
}

pub fn use_session_profile() -> Arc<SessionProfileService> {
    static SERVICE: OnceLock<Arc<SessionProfileService>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        let service = Arc::new(SessionProfileService::default());
        let weak = Arc::downgrade(&service);
        crate::packages::app_client::src::client::deps::register_observation_scope_reset_hook(move || {
            if let Some(service) = weak.upgrade() { service.invalidate(); }
        });
        service
    }).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn captures_pending_tokens_for_patched_fields() {
        let patch = PersistSessionProfilePatch {
            model: Some("m2".into()),
            thinking: Some("high".into()),
            swarmMode: Some(true),
            towerMode: Some(false),
            planMode: Some(true),
            permissionMode: Some("auto".into()),
            ..Default::default()
        };
        let pending = ProfileWritePending {
            pending_model: Some(7),
            pending_thinking: Some(8),
            pending_swarm: Some(9),
            pending_tower: Some(10),
            pending_plan: Some(11),
            explicit_permission: Some("auto".into()),
            explicit_seq: Some(12),
        };
        let tokens = profile_write_tokens(&patch, &pending);
        assert_eq!(tokens.model, Some(7));
        assert_eq!(tokens.thinking, Some(8));
        assert_eq!(tokens.swarm, Some(9));
        assert_eq!(tokens.tower, Some(10));
        assert_eq!(tokens.plan, Some(11));
        assert_eq!(tokens.permission, Some(12));

        let mismatch = ProfileWritePending { explicit_permission: Some("plan".into()), ..pending.clone() };
        assert_eq!(profile_write_tokens(&patch, &mismatch).permission, None);
        let no_patch = PersistSessionProfilePatch::default();
        let tokens = profile_write_tokens(&no_patch, &pending);
        assert_eq!(tokens, ProfileWriteTokens::default());
    }

    #[core::prelude::v1::test]
    fn queued_profile_failure_keeps_fifo_writes_running_and_releases_chain() {
        let coordinator = ProfileWriteCoordinator::default();
        let mut first = coordinator.enqueue("s1");
        let mut second = coordinator.enqueue("s1");
        let mut other_session = coordinator.enqueue("s2");
        assert_eq!(first.ticket, 1);
        assert_eq!(second.ticket, 2);
        other_session.wait_for_turn();
        assert!(other_session.finish(true));
        first.wait_for_turn();
        assert!(!first.finish(false));
        assert_eq!(second.queue.state.lock().unwrap().completed, 1);
        second.wait_for_turn();
        assert!(!second.finish(true));
        assert!(coordinator.queues.lock().unwrap().is_empty());
        let mut independent = coordinator.enqueue("s1");
        independent.wait_for_turn();
        assert!(independent.finish(true));
        assert!(coordinator.when_settled("s1"));
    }

    #[core::prelude::v1::test]
    fn dropped_profile_writer_releases_waiters_and_retains_failure() {
        let coordinator = ProfileWriteCoordinator::default();
        let first = coordinator.enqueue("s1");
        let mut second = coordinator.enqueue("s1");
        drop(first);
        second.wait_for_turn();
        assert!(!second.finish(true));
        assert!(coordinator.queues.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn profile_response_after_reset_or_teardown_keeps_current_settings() {
        struct Api {
            service: std::sync::Weak<SessionProfileService>,
            teardown: bool,
            requests: Mutex<Vec<serde_json::Value>>,
        }
        impl KimiWebApi for Api {
            fn call(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value, String> {
                assert_eq!(method, "updateSession");
                self.requests.lock().unwrap().push(params.clone());
                if self.teardown {
                    permissions::permissions_store().lock().unwrap().clear_session_runtime(params[0].as_str().unwrap());
                } else {
                    self.service.upgrade().unwrap().invalidate();
                }
                Ok(serde_json::json!({ "agent": { "model": "late-model", "thinking": "low" } }))
            }
        }
        for teardown in [false, true] {
            let sid = if teardown { "profile-response-teardown" } else { "profile-response-reset" };
            let service = Arc::new(SessionProfileService::default());
            let api = Arc::new(Api { service: Arc::downgrade(&service), teardown, requests: Mutex::new(Vec::new()) });
            let agents = agent_states::agent_states_store();
            agents.lock().unwrap().set_state(sid, "main", agent_states::AppAgentState { model: Some("current-model".into()), ..Default::default() });
            assert!(!service.persist_with_api(&PersistSessionProfilePatch { model: Some("late-model".into()), ..Default::default() }, Some(sid), false, service.generation.load(Ordering::Acquire), Ok(api.clone())));
            assert_eq!(api.requests.lock().unwrap().len(), 1);
            assert_eq!(agents.lock().unwrap().state_of(sid, "main").unwrap().model.as_deref(), Some("current-model"));
            assert!(service.writes.queues.lock().unwrap().is_empty());
            assert!(!permissions::permissions_store().lock().unwrap().submit_prep_in_flight.contains_key(sid));
            agents.lock().unwrap().forget_session(sid);
        }
    }

    #[core::prelude::v1::test]
    fn gates_chains_and_settlement() {
        assert!(should_run_chained_write(true, true));
        assert!(should_run_chained_write(false, true));
        assert!(!should_run_chained_write(true, false));
        assert_eq!(settle_profile_write(true, false), (true, true));
        assert_eq!(settle_profile_write(true, true), (true, false));
        assert_eq!(settle_profile_write(false, true), (false, true));
        assert!(should_wait_for_workspace_switch(true, true));
        assert!(!should_wait_for_workspace_switch(true, false));
        assert!(!should_wait_for_workspace_switch(false, true));

        let mut chain = ProfileWriteChain::default();
        assert!(chain.begin("s1"));
        assert!(!chain.begin("s1"));
        assert!(chain.has_pending("s1"));
        chain.finish("s1");
        assert!(chain.has_pending("s1"));
        chain.finish("s1");
        assert!(!chain.has_pending("s1"));
    }
}
