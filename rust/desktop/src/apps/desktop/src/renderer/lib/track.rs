//! Port of `apps/desktop/src/renderer/lib/track.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/track.ts";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &["track"];

pub trait TrackBridge {
    fn track(&self, event: &str, properties: &Value);
}

pub fn track_event(bridge: Option<&dyn TrackBridge>, event: &str, properties: &Value) -> bool {
    let Some(bridge) = bridge else {
        return false;
    };
    bridge.track(event, properties);
    true
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopTrackBridge;

impl TrackBridge for DesktopTrackBridge {
    fn track(&self, event: &str, properties: &Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            event,
            properties.clone(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::track_event;
    use super::TrackBridge;
    use crate::prelude::Value;

    #[derive(Default)]
    struct Bridge {
        events: Vec<(String, Value)>,
    }
    impl TrackBridge for Bridge {
        fn track(&self, _event: &str, _properties: &Value) {}
    }

    #[test]
    fn no_bridge_is_noop() {
        assert!(!track_event(None, "evt", &Value::Null));
        let b = Bridge::default();
        assert!(track_event(Some(&b), "evt", &Value::Null));
        assert!(b.events.is_empty());
    }
}