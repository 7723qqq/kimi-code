//! Port of `packages/app-client/src/client/connectionRecovery.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_client::src::stores::connection::EventConnection;

pub const TS_SOURCE: &str = "packages/app-client/src/client/connectionRecovery.ts";
pub const TS_LINES: usize = 19;

pub const TS_FUNCTIONS: &[&str] = &["recoverConnection"];

pub fn recover_connection(
    conn: Option<&dyn EventConnection>,
    active_session_id: Option<&str>,
    trace: &mut dyn FnMut(&str, &str, &Value),
) -> bool {
    let Some(conn) = conn else { return false };
    let Some(health) = conn.health() else { return false };
    if health.open && !health.stale {
        return false;
    }
    trace(
        "key",
        "ws:stale-reconnect",
        &json!({
            "sessionId": active_session_id,
            "status": if health.stale { "stale" } else { "closed" },
        }),
    );
    trace(
        "client",
        "ws: page resumed without a live socket, reconnecting",
        &json!({
            "activeSessionId": active_session_id,
            "stale": health.stale,
        }),
    );
    conn.reconnect();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::stores::connection::EventConnectionHealth;
    use crate::packages::app_core::src::api::types::TaskCommandResult;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    struct Conn {
        health: Option<EventConnectionHealth>,
        reconnects: Arc<AtomicUsize>,
        open_flag: Arc<AtomicBool>,
    }
    impl EventConnection for Conn {
        fn stop_task(&self, _: &str, _: &str, _: &str) -> TaskCommandResult {
            TaskCommandResult { code: 0.0, msg: String::new() }
        }
        fn background_task(&self, _: &str, _: &str, _: &str) -> TaskCommandResult {
            TaskCommandResult { code: 0.0, msg: String::new() }
        }
        fn health(&self) -> Option<EventConnectionHealth> {
            self.health
        }
        fn reconnect(&self) {
            self.reconnects.fetch_add(1, Ordering::SeqCst);
            self.open_flag.store(true, Ordering::SeqCst);
        }
    }

    #[core::prelude::v1::test]
    fn skips_missing_and_healthy_connections_and_reconnects_unhealthy() {
        let mut events: Vec<(String, String, Value)> = Vec::new();
        assert!(!recover_connection(None, Some("s1"), &mut |kind, label, props| {
            events.push((kind.into(), label.into(), props.clone()));
        }));
        let reconnects = Arc::new(AtomicUsize::new(0));
        let healthy = Conn {
            health: Some(EventConnectionHealth { open: true, stale: false }),
            reconnects: reconnects.clone(),
            open_flag: Arc::new(AtomicBool::new(true)),
        };
        let mut sink = |_: &str, _: &str, _: &Value| {};
        assert!(!recover_connection(Some(&healthy), Some("s1"), &mut sink));

        let stale = Conn {
            health: Some(EventConnectionHealth { open: true, stale: true }),
            reconnects: reconnects.clone(),
            open_flag: Arc::new(AtomicBool::new(true)),
        };
        let mut trace = |kind: &str, label: &str, props: &Value| {
            events.push((kind.to_string(), label.to_string(), props.clone()));
        };
        assert!(recover_connection(Some(&stale), Some("s1"), &mut trace));
        assert_eq!(reconnects.load(Ordering::SeqCst), 1);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].0, "key");
        assert_eq!(events[0].1, "ws:stale-reconnect");
        assert_eq!(events[0].2, json!({"sessionId": "s1", "status": "stale"}));
        assert_eq!(events[1].0, "client");
        assert_eq!(events[1].2, json!({"activeSessionId": "s1", "stale": true}));

        let mut closed_count = 0;
        let closed = Conn {
            health: Some(EventConnectionHealth { open: false, stale: false }),
            reconnects: Arc::new(AtomicUsize::new(0)),
            open_flag: Arc::new(AtomicBool::new(false)),
        };
        assert!(recover_connection(Some(&closed), Some("s1"), &mut |kind, _, props| {
            closed_count += 1;
            if kind == "key" {
                assert_eq!(props["status"], "closed");
            }
        }));
        assert_eq!(closed_count, 2);
    }
}
