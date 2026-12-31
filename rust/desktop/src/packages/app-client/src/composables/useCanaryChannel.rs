//! Port of `packages/app-client/src/composables/useCanaryChannel.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useCanaryChannel.ts";
pub const TS_LINES: usize = 70;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanaryInfo {
    pub enabled: bool,
    pub is_canary_build: bool,
    pub is_real_canary_build: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanaryStableImportResult {
    pub status: String,
    pub error: Option<String>,
}

pub trait CanaryBridge {
    fn get_canary_info(&self) -> Result<CanaryInfo, String>;
    fn canary_import_stable_settings(&self) -> Option<Result<CanaryStableImportResult, String>>;
}

#[derive(Default)]
pub struct DesktopCanaryBridge;

impl CanaryBridge for DesktopCanaryBridge {
    fn get_canary_info(&self) -> Result<CanaryInfo, String> {
        Err("canary channel bridge unavailable".to_string())
    }
    fn canary_import_stable_settings(&self) -> Option<Result<CanaryStableImportResult, String>> {
        None
    }
}

pub struct CanaryTracker {
    pub enabled: bool,
    pub is_canary_build: bool,
    pub is_real_canary_build: bool,
    bridge: Option<Box<dyn CanaryBridge>>,
}

fn has_bridge(available: bool) -> bool {
    available
}

pub fn create_canary_tracker(bridge: Option<Box<dyn CanaryBridge>>) -> CanaryTracker {
    CanaryTracker::create(bridge)
}

pub fn use_canary_channel(bridge: Option<Box<dyn CanaryBridge>>) -> CanaryTracker {
    create_canary_tracker(bridge)
}

impl CanaryTracker {
    pub fn create(bridge: Option<Box<dyn CanaryBridge>>) -> Self {
        let mut tracker = Self { enabled: false, is_canary_build: false, is_real_canary_build: false, bridge: None };
        if let Some(b) = bridge {
            if let Ok(info) = b.get_canary_info() {
                tracker.enabled = info.enabled;
                tracker.is_canary_build = info.is_canary_build;
                tracker.is_real_canary_build = info.is_real_canary_build;
            }
            tracker.bridge = Some(b);
        }
        tracker
    }

    pub fn import_stable_settings(&self) -> CanaryStableImportResult {
        let Some(bridge) = self.bridge.as_ref() else {
            return CanaryStableImportResult { status: "unavailable".into(), error: None };
        };
        match bridge.canary_import_stable_settings() {
            None => CanaryStableImportResult { status: "unavailable".into(), error: None },
            Some(Ok(result)) => result,
            Some(Err(_)) => CanaryStableImportResult { status: "error".into(), error: Some("bridge call failed".into()) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge;
    impl CanaryBridge for Bridge {
        fn get_canary_info(&self) -> Result<CanaryInfo, String> {
            Ok(CanaryInfo { enabled: true, is_canary_build: true, is_real_canary_build: false })
        }
        fn canary_import_stable_settings(&self) -> Option<Result<CanaryStableImportResult, String>> {
            Some(Err("x".into()))
        }
    }

    #[core::prelude::v1::test]
    fn reads_info_and_maps_import_errors() {
        let none = CanaryTracker::create(None);
        assert!(!none.enabled);
        assert_eq!(none.import_stable_settings().status, "unavailable");
        let tracker = CanaryTracker::create(Some(Box::new(Bridge)));
        assert!(tracker.enabled);
        assert!(tracker.is_canary_build);
        let res = tracker.import_stable_settings();
        assert_eq!(res.status, "error");
        assert_eq!(res.error.as_deref(), Some("bridge call failed"));
    }
}