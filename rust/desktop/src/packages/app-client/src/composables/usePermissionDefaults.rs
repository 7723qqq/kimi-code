//! Port of `packages/app-client/src/composables/usePermissionDefaults.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::lib::permission_mode::permission_mode_from_config;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePermissionDefaults.ts";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &["usePermissionDefaults"];

/// `observeDaemonPermissionDefault`'s watch callback: `config === null` skips
/// the update (`None`), otherwise the daemon default is replaced (possibly
/// clearing it when the config has no valid `defaultPermissionMode`).
pub fn observe_daemon_permission_default(config: Option<&Value>) -> Option<Option<String>> {
    let config = config?;
    let mode = config
        .get("defaultPermissionMode")
        .and_then(permission_mode_from_config)
        .map(|mode| mode.as_str().to_string());
    Some(mode)
}

pub fn apply_daemon_permission_default(
    config: Option<&Value>,
    mut set_daemon_default: impl FnMut(Option<String>),
) -> bool {
    match observe_daemon_permission_default(config) {
        Some(mode) => {
            set_daemon_default(mode);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn maps_config_default_permission_mode() {
        assert_eq!(observe_daemon_permission_default(None), None);
        assert_eq!(observe_daemon_permission_default(Some(&json!({}))), Some(None));
        assert_eq!(
            observe_daemon_permission_default(Some(&json!({"defaultPermissionMode": "auto"}))),
            Some(Some("auto".to_string()))
        );
        assert_eq!(
            observe_daemon_permission_default(Some(&json!({"defaultPermissionMode": "bogus"}))),
            Some(None)
        );
        let mut seen: Vec<Option<String>> = Vec::new();
        assert!(!apply_daemon_permission_default(None, |mode| seen.push(mode)));
        assert!(seen.is_empty());
        assert!(apply_daemon_permission_default(Some(&json!({"defaultPermissionMode": "yolo"})), |mode| seen.push(mode)));
        assert_eq!(seen, vec![Some("yolo".to_string())]);
    }
}
