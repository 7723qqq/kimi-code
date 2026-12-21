//! Port of `packages/app-client/src/composables/usePanelScroll.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePanelScroll.ts";
pub const TS_LINES: usize = 186;

pub const TS_FUNCTIONS: &[&str] = &["usePanelScroll"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PanelScrollOptions", "interface"),
    ("PanelScroll", "interface"),
    ("usePanelScroll", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelScrollOptions {
    pub identity: Value,
    pub snapshots: Value,
    pub applyLayout: Value,
    pub controller: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelScroll {
    pub scroller: Value,
    pub dock: Value,
    pub following: Value,
    pub showJump: Value,
    pub onScroll: Value,
    pub onInput: Value,
    pub follow: Value,
    pub hold: Value,
}

pub const SNAPSHOT_LIMIT: usize = 50;

pub const INPUT_EVENTS: &[&str] = &[
    "wheel", "pointerdown", "touchstart", "touchmove", "touchend", "touchcancel", "keydown", "scrollend",
];

/// The panel's per-identity scroll memory (`snapshots` map + `remember`/`parked`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelScrollMemory {
    snapshots: Vec<(String, Value)>,
}

impl PanelScrollMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// TS `remember`: re-inserting refreshes the order and the oldest entry is
    /// evicted past the 50-entry limit; a null snapshot only forgets the key.
    pub fn remember(&mut self, key: &str, snapshot: Option<Value>) {
        self.snapshots.retain(|(existing, _)| existing != key);
        let Some(snapshot) = snapshot else {
            return;
        };
        self.snapshots.push((key.to_string(), snapshot));
        while self.snapshots.len() > SNAPSHOT_LIMIT {
            self.snapshots.remove(0);
        }
    }

    pub fn parked(&self, identity: Option<&str>) -> Option<Value> {
        let identity = identity?;
        self.snapshots
            .iter()
            .find(|(key, _)| key == identity)
            .map(|(_, snapshot)| snapshot.clone())
    }

    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    pub fn keys(&self) -> Vec<String> {
        self.snapshots.iter().map(|(key, _)| key.clone()).collect()
    }

    /// TS identity watcher body: remember the old identity's live snapshot, then
    /// park the new identity's stored snapshot (null when unknown).
    pub fn switch_identity(&mut self, current: Option<&str>, next: Option<&str>, live: Option<Value>) -> Option<Value> {
        if current == next {
            return self.parked(next);
        }
        if let Some(current) = current {
            self.remember(current, live);
        }
        self.parked(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn remembers_with_cap_and_reorder() {
        let mut memory = PanelScrollMemory::new();
        assert_eq!(memory.parked(Some("a")), None);
        memory.remember("a", Some(json!(1)));
        assert_eq!(memory.parked(Some("a")), Some(json!(1)));
        memory.remember("a", Some(json!(2)));
        assert_eq!(memory.parked(Some("a")), Some(json!(2)));
        assert_eq!(memory.keys(), vec!["a".to_string()]);
        memory.remember("a", None);
        assert!(memory.is_empty());
        for i in 0..(SNAPSHOT_LIMIT + 5) {
            memory.remember(&format!("k{i}"), Some(json!(i)));
        }
        assert_eq!(memory.len(), SNAPSHOT_LIMIT);
        assert_eq!(memory.keys()[0], "k5");
        assert_eq!(memory.keys()[SNAPSHOT_LIMIT - 1], format!("k{}", SNAPSHOT_LIMIT + 4));
        assert_eq!(memory.parked(None), None);
    }

    #[core::prelude::v1::test]
    fn switches_identity_saving_the_old_snapshot() {
        let mut memory = PanelScrollMemory::new();
        memory.remember("b", Some(json!("b-old")));
        let parked = memory.switch_identity(Some("a"), Some("b"), Some(json!("a-live")));
        assert_eq!(parked, Some(json!("b-old")));
        assert_eq!(memory.parked(Some("a")), Some(json!("a-live")));
        // Same identity is a no-op.
        let same = memory.switch_identity(Some("b"), Some("b"), Some(json!("ignored")));
        assert_eq!(same, Some(json!("b-old")));
        // The live snapshot is not saved under the same identity again.
        assert_eq!(memory.parked(Some("b")), Some(json!("b-old")));
        // Switching from no identity only parks.
        assert_eq!(memory.switch_identity(None, Some("c"), None), None);
    }

    #[core::prelude::v1::test]
    fn input_events_match_ts() {
        assert_eq!(INPUT_EVENTS.len(), 8);
        assert!(INPUT_EVENTS.contains(&"wheel"));
        assert!(INPUT_EVENTS.contains(&"scrollend"));
    }
}
