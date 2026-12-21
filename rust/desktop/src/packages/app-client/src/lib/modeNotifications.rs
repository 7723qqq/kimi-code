//! Port of packages/app-client/src/lib/modeNotifications.ts.

use crate::packages::app_client::src::client::session_occupancy::SessionWarning;
use crate::packages::app_core::src::contracts::{translate, Translator};

pub fn notify_swarm_mode_enabled(t: &Translator<'_>) -> SessionWarning {
    SessionWarning {
        severity: "warning",
        title: translate(t, "workspace.swarmEnabledTitle", &[]),
        message: translate(t, "workspace.swarmEnabledMessage", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::notify_swarm_mode_enabled;
    use serde_json::{Map, Value};

    fn t(key: &str, _params: Option<&Map<String, Value>>) -> String {
        format!("T:{key}")
    }

    #[core::prelude::v1::test]
    fn builds_swarm_enabled_warning() {
        let warning = notify_swarm_mode_enabled(&t);
        assert_eq!(warning.severity, "warning");
        assert_eq!(warning.title, "T:workspace.swarmEnabledTitle");
        assert_eq!(warning.message, "T:workspace.swarmEnabledMessage");
    }
}