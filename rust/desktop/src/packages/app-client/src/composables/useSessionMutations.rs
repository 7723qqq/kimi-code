//! Port of `packages/app-client/src/composables/useSessionMutations.ts`.
//!
//! Durable row merge + external owner epochs + coalesced session row refresh.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::app_core::src::api::types::{AppSession, ExternalSessionOwner};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionMutations.ts";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &["useSessionMutations", "bumpExternalOwnerEpoch", "clearExternalOwnerEpoch"];

pub fn bump_external_owner_epoch(epochs: &mut HashMap<String, u64>, session_id: &str) -> u64 {
    let next = epochs.get(session_id).copied().unwrap_or(0) + 1;
    epochs.insert(session_id.to_string(), next);
    next
}

pub fn clear_external_owner_epoch(epochs: &mut HashMap<String, u64>, session_id: &str) {
    epochs.remove(session_id);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRowPatch {
    pub title: Option<String>,
    pub archived: Option<bool>,
    pub archivedAt: Option<String>,
    pub updatedAt: Option<String>,
    pub lastPrompt: Option<String>,
    pub messageCount: Option<f64>,
    pub externalOwner: Option<ExternalSessionOwner>,
    pub busy: Option<bool>,
    pub mainTurnActive: Option<bool>,
    pub pendingInteraction: Option<String>,
    pub lastTurnReason: Option<String>,
}

fn owner_defined(owner: &ExternalSessionOwner) -> bool {
    !owner.clientIdentity.is_empty() || !owner.clientDisplayName.is_empty() || owner.pid != 0.0
}

fn timestamp_ms(value: &str) -> Option<f64> {
    crate::packages::product::src::resource_configs::common::rules::parse_iso_time_ms(value)
}

pub fn merge_session_row_durable(
    current: &AppSession,
    row: &SessionRowPatch,
    owner_current: bool,
    before: Option<&AppSession>,
    in_flight: bool,
) -> AppSession {
    let external_owner = if owner_current {
        row.externalOwner.clone().unwrap_or_else(|| current.externalOwner.clone())
    } else {
        current.externalOwner.clone()
    };
    let follows_external = owner_defined(&external_owner) || owner_defined(&current.externalOwner);
    let adopt_work = owner_current && follows_external && !in_flight;
    let mut next = current.clone();
    if before.map(|before| before.title == current.title).unwrap_or(true) {
        if let Some(title) = &row.title {
            next.title = title.clone();
        }
    }
    if let Some(archived) = row.archived {
        next.archived = archived;
    }
    if let Some(archived_at) = &row.archivedAt {
        next.archivedAt = archived_at.clone();
    }
    if let Some(updated_at) = &row.updatedAt {
        let newer = match (timestamp_ms(updated_at), timestamp_ms(&current.updatedAt)) {
            (Some(new_ms), Some(old_ms)) => new_ms > old_ms,
            (Some(_), None) => true,
            _ => updated_at > &current.updatedAt,
        };
        if newer {
            next.updatedAt = updated_at.clone();
        }
    }
    if before.map(|before| before.lastPrompt == current.lastPrompt).unwrap_or(true) {
        if let Some(last_prompt) = &row.lastPrompt {
            next.lastPrompt = last_prompt.clone();
        }
    }
    if let Some(message_count) = row.messageCount {
        next.messageCount = message_count;
    }
    next.externalOwner = external_owner;
    if adopt_work {
        if let Some(busy) = row.busy {
            next.busy = busy;
        }
        if let Some(active) = row.mainTurnActive {
            next.mainTurnActive = active;
        }
        if let Some(pending) = &row.pendingInteraction {
            next.pendingInteraction = pending.clone();
        }
        if let Some(reason) = &row.lastTurnReason {
            next.lastTurnReason = reason.clone();
        }
    }
    next
}

#[derive(Default)]
pub struct SessionRefreshScheduler {
    in_flight: HashSet<String>,
    forced: HashSet<String>,
    pub started: Vec<(String, bool)>,
}

impl SessionRefreshScheduler {
    pub fn schedule(&mut self, session_id: &str, force: bool) -> Option<bool> {
        if self.in_flight.contains(session_id) {
            if force {
                self.forced.insert(session_id.to_string());
            }
            return None;
        }
        self.in_flight.insert(session_id.to_string());
        self.started.push((session_id.to_string(), force));
        Some(force)
    }

    pub fn finish(&mut self, session_id: &str) -> Option<bool> {
        self.in_flight.remove(session_id);
        if self.forced.remove(session_id) {
            self.in_flight.insert(session_id.to_string());
            self.started.push((session_id.to_string(), false));
            Some(false)
        } else {
            None
        }
    }

    pub fn schedule_session_row_refresh(&mut self, session_id: &str, force: bool) -> Option<bool> {
        self.schedule(session_id, force)
    }

    pub fn set_active_session_id(&mut self, active: &mut Option<String>, next: Option<String>) {
        *active = next;
    }

    pub fn task<T>(&mut self, session_id: &str, force: bool, run: impl FnOnce() -> T) -> Option<T> {
        let _ = self.schedule(session_id, force)?;
        let out = run();
        self.finish(session_id);
        Some(out)
    }
}

pub fn use_session_mutations() -> SessionRefreshScheduler {
    SessionRefreshScheduler::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(title: &str) -> AppSession {
        AppSession {
            id: "s1".into(),
            title: title.into(),
            updatedAt: "2026-01-01T00:00:00Z".into(),
            lastPrompt: "old".into(),
            messageCount: 1.0,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn tracks_external_owner_epochs() {
        let mut epochs = HashMap::new();
        assert_eq!(bump_external_owner_epoch(&mut epochs, "s1"), 1);
        assert_eq!(bump_external_owner_epoch(&mut epochs, "s1"), 2);
        clear_external_owner_epoch(&mut epochs, "s1");
        assert_eq!(bump_external_owner_epoch(&mut epochs, "s1"), 1);
    }

    #[core::prelude::v1::test]
    fn merges_durable_fields_respecting_local_edits_and_adopts_external_work() {
        let current = session("Local title");
        let before = session("Before");
        let external = ExternalSessionOwner { clientIdentity: "cli".into(), clientDisplayName: "CLI".into(), pid: 42.0 };
        let patch = SessionRowPatch {
            title: Some("Remote".into()),
            updatedAt: Some("2026-01-02T00:00:00Z".into()),
            externalOwner: Some(external.clone()),
            busy: Some(true),
            lastPrompt: Some("new".into()),
            ..Default::default()
        };
        // Title changed locally so remote title is ignored; owner epoch current adopts work.
        let merged = merge_session_row_durable(&current, &patch, true, Some(&before), false);
        assert_eq!(merged.title, "Local title");
        assert_eq!(merged.updatedAt, "2026-01-02T00:00:00Z");
        assert_eq!(merged.externalOwner, external);
        assert!(merged.busy);
        assert_eq!(merged.lastPrompt, "new");

        // Stale owner epoch keeps current external owner and does not adopt work.
        let merged = merge_session_row_durable(&current, &patch, false, Some(&current), false);
        assert!(merged.externalOwner.clientIdentity.is_empty());
        assert!(!merged.busy);
        assert_eq!(merged.title, "Remote");

        // In-flight local prompt blocks adopting external work.
        let merged = merge_session_row_durable(&current, &patch, true, Some(&current), true);
        assert!(!merged.busy);
    }

    #[core::prelude::v1::test]
    fn coalesces_forced_refresh() {
        let mut scheduler = SessionRefreshScheduler::default();
        assert_eq!(scheduler.schedule("s1", false), Some(false));
        assert_eq!(scheduler.schedule("s1", false), None);
        assert_eq!(scheduler.schedule("s1", true), None);
        assert_eq!(scheduler.finish("s1"), Some(false));
        assert_eq!(scheduler.started.len(), 2);
        assert_eq!(scheduler.finish("s1"), None);
    }
}
