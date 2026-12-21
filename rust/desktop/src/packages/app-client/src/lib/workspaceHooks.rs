//! Port of `packages/app-client/src/lib/workspaceHooks.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/workspaceHooks.ts";
pub const TS_LINES: usize = 27;

pub type HookFn = Arc<dyn Fn(&[Value]) -> Value + Send + Sync>;

#[derive(Clone)]
pub struct ModeHooksConfig {
    pub persist_session_profile: HookFn,
    pub notify_swarm_enabled: HookFn,
}

#[derive(Clone)]
pub struct GoalHooksConfig {
    pub push_operation_failure: HookFn,
    pub confirm_goal_start: HookFn,
    pub create_draft_session: HookFn,
    pub send_prompt: HookFn,
    pub steer_prompt_direct: HookFn,
    pub submit_prompt_internal: HookFn,
    pub flush_queue_head: HookFn,
}

#[derive(Clone)]
pub struct PermissionsHooksConfig {
    pub persist_session_profile: HookFn,
}

pub trait WorkspaceHookRegistry {
    fn set_mode_hooks(&mut self, hooks: ModeHooksConfig);
    fn set_goal_hooks(&mut self, hooks: GoalHooksConfig);
    fn set_permissions_hooks(&mut self, hooks: PermissionsHooksConfig);
}

pub struct WorkspaceHookOptions {
    pub persist_session_profile: HookFn,
    pub confirm_goal_start: HookFn,
    pub create_draft_session: HookFn,
    pub send_prompt: HookFn,
    pub steer_prompt_direct: HookFn,
    pub submit_prompt_internal: HookFn,
    pub flush_queue_head: HookFn,
}

pub fn configureWorkspaceHooks(
    registry: &mut impl WorkspaceHookRegistry,
    options: WorkspaceHookOptions,
    notify_swarm_enabled: HookFn,
    push_operation_failure: HookFn,
) {
    registry.set_mode_hooks(ModeHooksConfig {
        persist_session_profile: options.persist_session_profile.clone(),
        notify_swarm_enabled,
    });
    registry.set_goal_hooks(GoalHooksConfig {
        push_operation_failure,
        confirm_goal_start: options.confirm_goal_start,
        create_draft_session: options.create_draft_session,
        send_prompt: options.send_prompt,
        steer_prompt_direct: options.steer_prompt_direct,
        submit_prompt_internal: options.submit_prompt_internal,
        flush_queue_head: options.flush_queue_head,
    });
    registry.set_permissions_hooks(PermissionsHooksConfig { persist_session_profile: options.persist_session_profile });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Reg { calls: Mutex<Vec<String>> }
    impl WorkspaceHookRegistry for Reg {
        fn set_mode_hooks(&mut self, hooks: ModeHooksConfig) {
            assert_eq!((hooks.persist_session_profile)(&[]), Value::from("persist"));
            assert_eq!((hooks.notify_swarm_enabled)(&[]), Value::from("notify"));
            self.calls.lock().unwrap().push("mode".into());
        }
        fn set_goal_hooks(&mut self, hooks: GoalHooksConfig) {
            assert_eq!((hooks.push_operation_failure)(&[]), Value::from("warn"));
            assert_eq!((hooks.confirm_goal_start)(&[]), Value::from("confirm"));
            assert_eq!((hooks.flush_queue_head)(&[]), Value::from("flush"));
            self.calls.lock().unwrap().push("goal".into());
        }
        fn set_permissions_hooks(&mut self, hooks: PermissionsHooksConfig) {
            assert_eq!((hooks.persist_session_profile)(&[]), Value::from("persist"));
            self.calls.lock().unwrap().push("permissions".into());
        }
    }
    fn tag(name: &'static str) -> HookFn { Arc::new(move |_| Value::from(name)) }

    #[core::prelude::v1::test]
    fn wires_all_three_stores_in_order() {
        let mut reg = Reg { calls: Mutex::new(vec![]) };
        let opts = WorkspaceHookOptions {
            persist_session_profile: tag("persist"),
            confirm_goal_start: tag("confirm"),
            create_draft_session: tag("draft"),
            send_prompt: tag("send"),
            steer_prompt_direct: tag("steer"),
            submit_prompt_internal: tag("submit"),
            flush_queue_head: tag("flush"),
        };
        configureWorkspaceHooks(&mut reg, opts, tag("notify"), tag("warn"));
        assert_eq!(*reg.calls.lock().unwrap(), vec!["mode", "goal", "permissions"]);
    }
}