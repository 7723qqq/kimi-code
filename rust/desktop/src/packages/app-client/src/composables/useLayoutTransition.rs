//! Port of packages/app-client/src/composables/useLayoutTransition.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const FINISH_GRACE_MS: f64 = 50.0;

fn parse_css_duration_ms(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    let (number, multiplier) = if let Some(prefix) = trimmed.strip_suffix("ms") {
        (prefix.trim(), 1.0)
    } else if let Some(prefix) = trimmed.strip_suffix('s') {
        (prefix.trim(), 1000.0)
    } else {
        (trimmed, 1000.0)
    };
    let parsed = number.parse::<f64>().ok()?;
    if parsed.is_finite() {
        Some(parsed * multiplier)
    } else {
        None
    }
}

/// Mirrors `longestTransitionMs`: parses the computed `transition-duration`
/// list and returns the maximum finite duration, or 0.
pub fn longest_transition_ms(transition_duration: &str) -> f64 {
    let mut max = 0.0f64;
    for part in transition_duration.split(',') {
        if let Some(ms) = parse_css_duration_ms(part) {
            if ms > max {
                max = ms;
            }
        }
    }
    max
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutTransitionTarget {
    pub element_id: usize,
    pub property: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutTransitionStart {
    Ignore,
    Finish,
    Wait {
        target: LayoutTransitionTarget,
        timeout_ms: f64,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutTransitionState {
    pub moving: bool,
    revision: u64,
    target: Option<LayoutTransitionTarget>,
}

impl LayoutTransitionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn target(&self) -> Option<&LayoutTransitionTarget> {
        self.target.as_ref()
    }

    pub fn start(&mut self) -> u64 {
        self.start_begin()
    }

    pub fn on_transition_end(&mut self, element_id: usize, property: &str) -> bool {
        self.transition_end(element_id, property)
    }

    /// `start()` begins a new revision and enters the moving state before the
    /// next tick resolves the element and its transition duration.
    pub fn start_begin(&mut self) -> u64 {
        self.revision += 1;
        self.target = None;
        self.moving = true;
        self.revision
    }

    pub fn start_resolve(
        &mut self,
        token: u64,
        element: Option<(usize, f64)>,
        property: &str,
    ) -> LayoutTransitionStart {
        if token != self.revision {
            return LayoutTransitionStart::Ignore;
        }
        let Some((element_id, duration)) = element else {
            self.finish();
            return LayoutTransitionStart::Finish;
        };
        if !(duration > 1.0) {
            self.finish();
            return LayoutTransitionStart::Finish;
        }
        let target = LayoutTransitionTarget {
            element_id,
            property: property.to_string(),
        };
        self.target = Some(target.clone());
        LayoutTransitionStart::Wait {
            target,
            timeout_ms: duration + FINISH_GRACE_MS,
        }
    }

    pub fn transition_end(&mut self, element_id: usize, property: &str) -> bool {
        let matches = self
            .target
            .as_ref()
            .is_some_and(|target| target.element_id == element_id && target.property == property);
        if matches {
            self.finish();
        }
        matches
    }

    pub fn finish(&mut self) {
        self.revision += 1;
        self.target = None;
        self.moving = false;
    }

    /// `onScopeDispose`: invalidates pending async starts without touching the
    /// moving flag (the component is going away).
    pub fn dispose(&mut self) {
        self.revision += 1;
    }
}

pub fn use_layout_transition() -> LayoutTransitionState {
    LayoutTransitionState::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_transition_duration_lists() {
        assert_eq!(longest_transition_ms("0.2s"), 200.0);
        assert_eq!(longest_transition_ms("120ms, 0.3s, bad, -5ms"), 300.0);
        assert_eq!(longest_transition_ms(""), 0.0);
        assert_eq!(longest_transition_ms("inherit"), 0.0);
        assert_eq!(longest_transition_ms("1s, 250ms"), 1000.0);
    }

    #[core::prelude::v1::test]
    fn resolves_starts_and_ignores_stale_revisions() {
        let mut state = LayoutTransitionState::new();
        let first = state.start_begin();
        let second = state.start_begin();
        assert!(state.moving);
        assert_eq!(
            state.start_resolve(first, Some((1, 200.0)), "width"),
            LayoutTransitionStart::Ignore
        );
        let LayoutTransitionStart::Wait { target, timeout_ms } =
            state.start_resolve(second, Some((7, 120.0)), "height")
        else {
            panic!("expected wait");
        };
        assert_eq!(timeout_ms, 170.0);
        assert_eq!(target.element_id, 7);
        assert!(!state.transition_end(8, "height"));
        assert!(state.moving);
        assert!(state.transition_end(7, "height"));
        assert!(!state.moving);
        assert!(state.target().is_none());
    }

    #[core::prelude::v1::test]
    fn finishes_immediately_for_short_or_missing_elements() {
        let mut state = LayoutTransitionState::new();
        let token = state.start_begin();
        assert_eq!(
            state.start_resolve(token, Some((1, 1.0)), "width"),
            LayoutTransitionStart::Finish
        );
        assert!(!state.moving);
        let token = state.start_begin();
        assert_eq!(
            state.start_resolve(token, None, "width"),
            LayoutTransitionStart::Finish
        );
        assert!(!state.moving);
    }
}