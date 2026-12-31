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

pub trait PanelScrollHost {
    fn scroller_id(&self) -> Option<String>;
    fn scroller_connected(&self) -> bool;
    fn dock_id(&self) -> Option<String>;
    fn first_content_id(&self) -> Option<String>;
    fn bind_input_listeners(&mut self, el_id: &str);
    fn unbind_input_listeners(&mut self, el_id: &str);
    fn set_overflow_anchor(&mut self, el_id: &str, value: &str);
    fn controller_observe_aux(&mut self, role: &str, el_id: Option<&str>);
    fn controller_restore(&mut self, snapshot: Option<&Value>);
    fn controller_snapshot(&self) -> Option<Value>;
    fn controller_on_scroll(&mut self);
    fn controller_on_input(&mut self, event: &str);
    fn controller_follow(&mut self, smooth: bool);
    fn controller_hold(&mut self, el_id: &str, ms: Option<u64>);
    fn controller_dispose(&mut self);
    fn apply_layout_callback(&mut self, layout: &Value);
    fn schedule_frame(&mut self) -> u64;
    fn cancel_frame(&mut self, frame_id: u64);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelScrollController {
    pub memory: PanelScrollMemory,
    pub bound: Option<String>,
    pub content: Option<String>,
    pub identity: Option<String>,
    pub parked: Option<Value>,
    pub following: bool,
    pub show_jump: bool,
    pub published_following: bool,
    pub published_show_jump: bool,
    pub deactivated: bool,
    pub in_layout: bool,
    pub publish_frame: u64,
}

impl PanelScrollController {
    pub fn new(initial_identity: Option<String>) -> Self {
        let mut s = Self {
            following: true,
            published_following: true,
            identity: initial_identity,
            ..Self::default()
        };
        s.parked = s.memory.parked(s.identity.as_deref());
        s
    }

    pub fn publish(&mut self, host: &mut dyn PanelScrollHost) {
        if self.publish_frame != 0 {
            host.cancel_frame(self.publish_frame);
            self.publish_frame = 0;
        }
        self.following = self.published_following;
        self.show_jump = self.published_show_jump;
    }

    pub fn on_change(
        &mut self,
        host: &mut dyn PanelScrollHost,
        following: bool,
        show_jump: bool,
    ) {
        self.published_following = following;
        self.published_show_jump = show_jump;
        if self.bound.is_some() && host.scroller_connected() {
            self.parked = host.controller_snapshot();
        }
        if !self.in_layout {
            self.publish(host);
        } else if self.publish_frame == 0 {
            self.publish_frame = host.schedule_frame();
        }
    }

    pub fn apply_layout(&mut self, host: &mut dyn PanelScrollHost, layout: &Value) {
        self.in_layout = true;
        host.apply_layout_callback(layout);
        self.in_layout = false;
    }

    pub fn on_input(&mut self, host: &mut dyn PanelScrollHost, event: &str) {
        host.controller_on_input(event);
    }

    pub fn observe_content(&mut self, host: &mut dyn PanelScrollHost) {
        let next = if self.bound.is_some() {
            host.first_content_id()
        } else {
            None
        };
        if next == self.content {
            return;
        }
        self.content = next.clone();
        host.controller_observe_aux("content", next.as_deref());
    }

    pub fn unbind(&mut self, host: &mut dyn PanelScrollHost) {
        host.controller_dispose();
        self.content = None;
        if let Some(el_id) = self.bound.take() {
            host.unbind_input_listeners(&el_id);
            host.set_overflow_anchor(&el_id, "");
        }
    }

    pub fn connect(&mut self, host: &mut dyn PanelScrollHost) {
        self.unbind(host);
        if self.deactivated {
            return;
        }
        let Some(el_id) = host.scroller_id() else {
            return;
        };
        self.bound = Some(el_id.clone());
        host.set_overflow_anchor(&el_id, "none");
        host.bind_input_listeners(&el_id);
        if let Some(dock) = host.dock_id() {
            host.controller_observe_aux("dock", Some(&dock));
        }
        self.observe_content(host);
        host.controller_restore(self.parked.as_ref());
    }

    pub fn live(&self, host: &dyn PanelScrollHost) -> Option<Value> {
        if self.bound.is_some() && host.scroller_connected() {
            host.controller_snapshot()
        } else {
            self.parked.clone()
        }
    }

    pub fn on_scroll(&mut self, host: &mut dyn PanelScrollHost) {
        host.controller_on_scroll();
    }

    pub fn follow(&mut self, host: &mut dyn PanelScrollHost, smooth: bool) {
        host.controller_follow(smooth);
    }

    pub fn hold(&mut self, host: &mut dyn PanelScrollHost, el_id: &str, ms: Option<u64>) {
        host.controller_hold(el_id, ms);
    }
}

pub fn use_panel_scroll(initial_identity: Option<String>) -> PanelScrollController {
    PanelScrollController::new(initial_identity)
}
