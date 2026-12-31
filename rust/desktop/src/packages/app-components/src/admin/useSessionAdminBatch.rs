//! Port of `packages/app-components/src/admin/useSessionAdminBatch.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::client::admin_batch_toast::{
    plan_admin_batch_toast, AdminBatchToastPlan, SessionAdminBatchDirection, SessionAdminBatchOutcome,
};
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/useSessionAdminBatch.ts";
pub const TS_LINES: usize = 36;

pub trait SessionAdminClient {
    fn archive_sessions(&mut self, ids: &[String]) -> SessionAdminBatchOutcome;
    fn restore_sessions(&mut self, ids: &[String]) -> SessionAdminBatchOutcome;
    fn notify_error(&mut self, title: &str);
    fn show_action_toast(&mut self, plan: AdminBatchToastPlan);
}

#[derive(Default)]
pub struct DesktopSessionAdminClient {
    pub errors: Vec<String>,
}

impl SessionAdminClient for DesktopSessionAdminClient {
    fn archive_sessions(&mut self, ids: &[String]) -> SessionAdminBatchOutcome {
        SessionAdminBatchOutcome { ok_ids: Vec::new(), succeeded: 0, failed: ids.len() }
    }
    fn restore_sessions(&mut self, ids: &[String]) -> SessionAdminBatchOutcome {
        SessionAdminBatchOutcome { ok_ids: Vec::new(), succeeded: 0, failed: ids.len() }
    }
    fn notify_error(&mut self, title: &str) { self.errors.push(title.to_string()); }
    fn show_action_toast(&mut self, _plan: AdminBatchToastPlan) {}
}

pub trait Translator {
    fn t(&self, key: &str, params: Option<&HashMap<String, String>>) -> String;
}

pub struct SessionAdminBatch {
    pub running: Option<SessionAdminBatchDirection>,
}

pub fn run_session_admin_batch(
    batch: &mut SessionAdminBatch,
    direction: SessionAdminBatchDirection,
    ids: &[String],
    client: &mut impl SessionAdminClient,
    t: &impl Translator,
) {
    batch.run(direction, ids, client, t);
}

pub fn use_session_admin_batch() -> SessionAdminBatch {
    SessionAdminBatch::new()
}

impl SessionAdminBatch {
    pub fn new() -> Self {
        Self { running: None }
    }

    pub fn run(
        &mut self,
        direction: SessionAdminBatchDirection,
        ids: &[String],
        client: &mut impl SessionAdminClient,
        t: &impl Translator,
    ) {
        if ids.is_empty() || self.running.is_some() {
            return;
        }
        self.running = Some(direction);
        let outcome = match direction {
            SessionAdminBatchDirection::Archive => client.archive_sessions(ids),
            SessionAdminBatchDirection::Restore => client.restore_sessions(ids),
        };
        if let Some(plan) = plan_admin_batch_toast(direction, &outcome) {
            client.show_action_toast(plan);
        } else {
            let mut params = HashMap::new();
            params.insert("n".to_string(), outcome.failed.to_string());
            let key = match direction {
                SessionAdminBatchDirection::Archive => "admin.batchDoneFailedNotice",
                SessionAdminBatchDirection::Restore => "admin.batchReopenFailedNotice",
            };
            client.notify_error(&t.t(key, Some(&params)));
        }
        self.running = None;
    }
}

impl Default for SessionAdminBatch {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Client {
        archive_ok: usize,
        failure: usize,
        toast: Option<AdminBatchToastPlan>,
        error: Option<String>,
    }
    impl SessionAdminClient for Client {
        fn archive_sessions(&mut self, ids: &[String]) -> SessionAdminBatchOutcome {
            SessionAdminBatchOutcome { ok_ids: ids.iter().take(self.archive_ok).cloned().collect(), succeeded: self.archive_ok, failed: self.failure }
        }
        fn restore_sessions(&mut self, _: &[String]) -> SessionAdminBatchOutcome {
            SessionAdminBatchOutcome { ok_ids: vec![], succeeded: 0, failed: 1 }
        }
        fn notify_error(&mut self, title: &str) { self.error = Some(title.into()); }
        fn show_action_toast(&mut self, plan: AdminBatchToastPlan) { self.toast = Some(plan); }
    }
    struct T;
    impl Translator for T {
        fn t(&self, key: &str, params: Option<&HashMap<String, String>>) -> String {
            format!("{key}:{}", params.and_then(|p| p.get("n")).cloned().unwrap_or_default())
        }
    }

    #[core::prelude::v1::test]
    fn runs_batch_and_handles_failure_toast() {
        let mut batch = SessionAdminBatch::new();
        let mut client = Client { archive_ok: 1, failure: 1, toast: None, error: None };
        batch.run(SessionAdminBatchDirection::Archive, &["a".into(), "b".into()], &mut client, &T);
        assert_eq!(client.toast.as_ref().unwrap().succeeded, 1);
        assert!(batch.running.is_none());
        let mut client2 = Client { archive_ok: 0, failure: 2, toast: None, error: None };
        batch.run(SessionAdminBatchDirection::Restore, &["a".into()], &mut client2, &T);
        assert!(client2.toast.is_none());
        assert_eq!(client2.error.as_deref(), Some("admin.batchReopenFailedNotice:1"));
        let mut client3 = Client { archive_ok: 0, failure: 0, toast: None, error: None };
        batch.run(SessionAdminBatchDirection::Archive, &[], &mut client3, &T);
        assert!(client3.error.is_none());
    }
}