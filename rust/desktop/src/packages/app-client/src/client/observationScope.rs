//! Port of packages/app-client/src/client/observationScope.ts.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservationOptions {
    pub background: bool,
    pub token: Option<u64>,
}

impl ObservationOptions {
    pub fn is_aborted(&self) -> bool {
        self.token.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ObservationScope {
    current: Option<(String, u64)>,
    offscreen: HashMap<String, u64>,
    next_token: u64,
}

impl ObservationScope {
    pub fn new() -> Self {
        Self::default()
    }

    fn allocate(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    pub fn reset(&mut self) {
        self.current = None;
        self.offscreen.clear();
    }

    pub fn activate(&mut self, key: Option<&str>) -> bool {
        if self.current.as_ref().map(|(current, _)| current.as_str()) == key {
            return false;
        }
        self.current = None;
        let Some(key) = key else {
            return false;
        };
        self.offscreen.remove(key);
        let token = self.allocate();
        self.current = Some((key.to_string(), token));
        true
    }

    pub fn options(&self, key: &str) -> ObservationOptions {
        let token = self
            .current
            .as_ref()
            .filter(|(current, _)| current == key)
            .map(|(_, token)| *token);
        ObservationOptions { background: true, token }
    }

    pub fn offscreen_options(&mut self, key: &str) -> ObservationOptions {
        if self.current.as_ref().map(|(current, _)| current.as_str()) == Some(key) {
            return self.options(key);
        }
        if let Some(token) = self.offscreen.get(key) {
            return ObservationOptions { background: true, token: Some(*token) };
        }
        let token = self.allocate();
        self.offscreen.insert(key.to_string(), token);
        ObservationOptions { background: true, token: Some(token) }
    }

    pub fn forget(&mut self, key: &str) {
        if self.current.as_ref().map(|(current, _)| current.as_str()) == Some(key) {
            self.current = None;
        }
        self.offscreen.remove(key);
    }

    pub fn current_key(&self) -> Option<&str> {
        self.current.as_ref().map(|(key, _)| key.as_str())
    }

    pub fn offscreen_key_count(&self) -> usize {
        self.offscreen.len()
    }
}

pub fn create_observation_scope() -> ObservationScope {
    ObservationScope::new()
}

pub fn reset_observation_scopes(scopes: &mut [&mut ObservationScope]) {
    for scope in scopes {
        scope.reset();
    }
}

pub fn session_observation_options(
    scope: &ObservationScope,
    session_id: Option<&str>,
) -> Option<ObservationOptions> {
    session_id.map(|id| scope.options(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn activates_switches_and_aborts_previous_tokens() {
        let mut scope = ObservationScope::new();
        assert!(!scope.activate(None));
        assert!(scope.activate(Some("s1")));
        assert!(!scope.activate(Some("s1")));
        let first = scope.options("s1");
        assert!(first.background);
        assert!(!first.is_aborted());
        assert!(scope.options("s2").is_aborted());
        assert!(scope.activate(Some("s2")));
        assert!(scope.options("s1").is_aborted());
        let second = scope.options("s2");
        assert_ne!(first.token, second.token);
        assert_eq!(scope.current_key(), Some("s2"));
        assert!(!scope.activate(None));
        assert_eq!(scope.current_key(), None);
    }

    #[core::prelude::v1::test]
    fn offscreen_reuses_controller_and_promotes_on_activate() {
        let mut scope = ObservationScope::new();
        let background = scope.offscreen_options("s1");
        assert!(background.token.is_some());
        assert_eq!(scope.offscreen_key_count(), 1);
        let again = scope.offscreen_options("s1");
        assert_eq!(background.token, again.token);
        assert!(scope.activate(Some("s1")));
        assert_eq!(scope.offscreen_key_count(), 0);
        let active = scope.offscreen_options("s1");
        let direct = scope.options("s1");
        assert_eq!(active.token, direct.token);
        assert_ne!(active.token, background.token);
    }

    #[core::prelude::v1::test]
    fn forget_resets_current_and_offscreen_and_reset_clears_all() {
        let mut scope = ObservationScope::new();
        scope.activate(Some("a"));
        scope.offscreen_options("b");
        scope.forget("a");
        assert!(scope.options("a").is_aborted());
        assert_eq!(scope.offscreen_key_count(), 1);
        scope.forget("b");
        assert_eq!(scope.offscreen_key_count(), 0);
        scope.activate(Some("c"));
        scope.offscreen_options("d");
        scope.reset();
        assert_eq!(scope.current_key(), None);
        assert_eq!(scope.offscreen_key_count(), 0);
        assert!(session_observation_options(&scope, None).is_none());
        assert!(session_observation_options(&scope, Some("c")).unwrap().is_aborted());
    }
}