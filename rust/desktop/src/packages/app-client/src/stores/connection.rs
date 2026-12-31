//! Port of packages/app-client/src/stores/connection.ts (pure connection state).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const SESSION_WORK_BASELINE_RETRY_MAX_MS: f64 = 30_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionWorkBaselineState {
    pub run_id: Option<u64>,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub cooldown_until: Option<f64>,
    pub retry_scheduled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionStore {
    pub connected: bool,
    pub connection: ConnectionState,
    pub connection_generation: u64,
    pub ws_ever_connected: bool,
    pub ws_disconnected_at: Option<f64>,
    pub event_count_by_session: HashMap<String, u64>,
    pub session_work_baseline: SessionWorkBaselineState,
    next_run_id: u64,
}

impl Default for ConnectionStore {
    fn default() -> Self {
        Self {
            connected: false,
            connection: ConnectionState::Disconnected,
            connection_generation: 0,
            ws_ever_connected: false,
            ws_disconnected_at: None,
            event_count_by_session: HashMap::new(),
            session_work_baseline: SessionWorkBaselineState::default(),
            next_run_id: 0,
        }
    }
}

impl ConnectionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_connecting(&mut self) {
        self.connection = ConnectionState::Connecting;
    }

    pub fn mark_connected(&mut self) -> Option<f64> {
        self.connected = true;
        self.connection = ConnectionState::Connected;
        self.connection_generation += 1;
        self.ws_ever_connected = true;
        let disconnected_at = self.ws_disconnected_at;
        self.ws_disconnected_at = None;
        disconnected_at
    }

    pub fn mark_disconnected(&mut self, now_ms: f64) -> bool {
        self.connected = false;
        self.connection = ConnectionState::Disconnected;
        let was_live = self.ws_ever_connected && self.ws_disconnected_at.is_none();
        if was_live {
            self.ws_disconnected_at = Some(now_ms);
        }
        self.session_work_baseline.run_id = None;
        self.cancel_session_work_baseline_retry();
        self.session_work_baseline.attempts = 0;
        self.session_work_baseline.last_error = None;
        was_live
    }

    pub fn note_session_event(&mut self, session_id: &str) {
        let count = self
            .event_count_by_session
            .entry(session_id.to_string())
            .or_insert(0);
        *count += 1;
    }

    pub fn session_event_count(&self, session_id: &str) -> u64 {
        self.event_count_by_session.get(session_id).copied().unwrap_or(0)
    }

    pub fn begin_session_work_baseline(&mut self) -> u64 {
        self.next_run_id += 1;
        let id = self.next_run_id;
        self.session_work_baseline.run_id = Some(id);
        id
    }

    pub fn is_session_work_baseline_current(&self, run_id: u64) -> bool {
        self.session_work_baseline.run_id == Some(run_id)
    }

    pub fn clear_session_work_baseline(&mut self) {
        self.session_work_baseline.run_id = None;
    }

    pub fn cancel_session_work_baseline_retry(&mut self) {
        if !self.session_work_baseline.retry_scheduled {
            return;
        }
        self.session_work_baseline.retry_scheduled = false;
        self.session_work_baseline.cooldown_until = None;
    }

    pub fn schedule_session_work_baseline_retry(
        &mut self,
        error: impl Into<String>,
        now_ms: f64,
    ) -> Option<f64> {
        if !self.connected || self.session_work_baseline.retry_scheduled {
            return None;
        }
        let delay = SESSION_WORK_BASELINE_RETRY_MAX_MS.min(
            1000.0 * 2f64.powi(self.session_work_baseline.attempts as i32),
        );
        self.session_work_baseline.attempts += 1;
        self.session_work_baseline.last_error = Some(error.into());
        self.session_work_baseline.cooldown_until = Some(now_ms + delay);
        self.session_work_baseline.retry_scheduled = true;
        Some(delay)
    }

    pub fn complete_session_work_baseline_retry_timer(&mut self) -> bool {
        self.session_work_baseline.retry_scheduled = false;
        self.session_work_baseline.cooldown_until = None;
        self.connected
    }

    pub fn reset_session_work_baseline_backoff(&mut self) {
        self.session_work_baseline.attempts = 0;
        self.session_work_baseline.last_error = None;
    }

    pub fn forget_session(&mut self, session_id: &str) {
        self.event_count_by_session.remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_connection_generation_and_disconnect_time_once() {
        let mut store = ConnectionStore::new();
        store.mark_connecting();
        assert_eq!(store.connection, ConnectionState::Connecting);
        assert_eq!(store.mark_connected(), None);
        assert_eq!(store.connection_generation, 1);
        assert!(store.mark_disconnected(1000.0));
        assert_eq!(store.ws_disconnected_at, Some(1000.0));
        assert!(!store.mark_disconnected(2000.0));
        assert_eq!(store.ws_disconnected_at, Some(1000.0));
        store.mark_connected();
        assert_eq!(store.connection_generation, 2);
        assert_eq!(store.ws_disconnected_at, None);
        assert!(store.mark_disconnected(3000.0));
        assert_eq!(store.ws_disconnected_at, Some(3000.0));
    }

    #[core::prelude::v1::test]
    fn counts_session_events_and_retries_with_capped_exponential_backoff() {
        let mut store = ConnectionStore::new();
        store.note_session_event("s1");
        store.note_session_event("s1");
        assert_eq!(store.session_event_count("s1"), 2);
        assert_eq!(store.schedule_session_work_baseline_retry("offline", 0.0), None);
        store.mark_connected();
        assert_eq!(store.schedule_session_work_baseline_retry("e1", 100.0), Some(1000.0));
        assert_eq!(store.session_work_baseline.cooldown_until, Some(1100.0));
        assert_eq!(store.schedule_session_work_baseline_retry("e2", 200.0), None);
        assert!(store.complete_session_work_baseline_retry_timer());
        assert_eq!(store.schedule_session_work_baseline_retry("e2", 200.0), Some(2000.0));
        store.complete_session_work_baseline_retry_timer();
        for _ in 0..5 {
            store.complete_session_work_baseline_retry_timer();
            store.schedule_session_work_baseline_retry("e", 0.0);
        }
        assert_eq!(store.session_work_baseline.attempts, 7);
        assert_eq!(store.session_work_baseline.cooldown_until, Some(30_000.0));
        store.cancel_session_work_baseline_retry();
        assert!(!store.session_work_baseline.retry_scheduled);
        assert_eq!(store.session_work_baseline.cooldown_until, None);
        store.reset_session_work_baseline_backoff();
        assert_eq!(store.session_work_baseline.attempts, 0);
        store.forget_session("s1");
        assert_eq!(store.session_event_count("s1"), 0);
    }

    #[core::prelude::v1::test]
    fn baseline_run_identity_and_disconnect_reset() {
        let mut store = ConnectionStore::new();
        let run = store.begin_session_work_baseline();
        assert!(store.is_session_work_baseline_current(run));
        store.mark_connected();
        store.schedule_session_work_baseline_retry("e", 0.0);
        store.mark_disconnected(10.0);
        assert!(store.session_work_baseline.run_id.is_none());
        assert!(!store.session_work_baseline.retry_scheduled);
        assert_eq!(store.session_work_baseline.attempts, 0);
        assert!(store.session_work_baseline.last_error.is_none());
    }
}

// ---------------------------------------------------------------------------
// Active event connection (`getEventConn` in the TS store).
// The transport implements this trait; task commands dispatch through the
// currently registered connection just like the TS global slot.

use crate::packages::app_core::src::api::types::TaskCommandResult;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventConnectionHealth {
    pub open: bool,
    pub stale: bool,
}

pub trait EventConnection: Send + Sync {
    fn stop_task(&self, session_id: &str, agent_id: &str, task_id: &str) -> TaskCommandResult;
    fn background_task(&self, session_id: &str, agent_id: &str, task_id: &str) -> TaskCommandResult;
    fn health(&self) -> Option<EventConnectionHealth> {
        None
    }
    fn reconnect(&self) {}
}

fn event_conn_slot() -> &'static Mutex<Option<Arc<dyn EventConnection>>> {
    static SLOT: OnceLock<Mutex<Option<Arc<dyn EventConnection>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn set_event_conn(connection: Option<Arc<dyn EventConnection>>) {
    *event_conn_slot().lock().unwrap_or_else(|p| p.into_inner()) = connection;
}

pub fn get_event_conn() -> Option<Arc<dyn EventConnection>> {
    event_conn_slot().lock().unwrap_or_else(|p| p.into_inner()).clone()
}


pub fn connection_store() -> ConnectionStore {
    ConnectionStore::new()
}

pub fn connectionStore() -> ConnectionStore {
    connection_store()
}

pub fn shared_connection_store() -> Arc<Mutex<ConnectionStore>> {
    static STORE: OnceLock<Arc<Mutex<ConnectionStore>>> = OnceLock::new();
    STORE.get_or_init(|| Arc::new(Mutex::new(ConnectionStore::new()))).clone()
}
