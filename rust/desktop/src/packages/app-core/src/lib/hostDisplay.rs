#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostDisplayState {
    Local,
    Missing,
    Disabled,
    Ready,
    Connecting,
    Failed,
    Idle,
}

impl HostDisplayState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Missing => "missing",
            Self::Disabled => "disabled",
            Self::Ready => "ready",
            Self::Connecting => "connecting",
            Self::Failed => "failed",
            Self::Idle => "idle",
        }
    }
}

pub struct HostLike {
    pub enabled: Option<bool>,
    pub status: String,
    pub connect_error: Option<String>,
}

pub fn host_display_state(
    host_id: Option<&str>,
    host: Option<&HostLike>,
    loaded: bool,
    connecting: bool,
) -> HostDisplayState {
    if host_id.is_none() {
        return HostDisplayState::Local;
    }
    let Some(host) = host else {
        return if loaded { HostDisplayState::Missing } else { HostDisplayState::Idle };
    };
    if host.enabled == Some(false) {
        return HostDisplayState::Disabled;
    }
    if host.status == "ready" {
        return HostDisplayState::Ready;
    }
    if host.status == "connecting" || connecting {
        return HostDisplayState::Connecting;
    }
    if host.status == "disconnected" && host.connect_error.is_some() {
        return HostDisplayState::Failed;
    }
    HostDisplayState::Idle
}

pub fn is_host_blocked(state: HostDisplayState) -> bool {
    matches!(state, HostDisplayState::Disabled | HostDisplayState::Missing | HostDisplayState::Failed)
}

pub fn host_display_name<'a>(id: &'a str, name: Option<&'a str>) -> &'a str {
    name.unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(status: &str) -> HostLike {
        HostLike { enabled: Some(true), status: status.to_string(), connect_error: None }
    }

    #[core::prelude::v1::test]
    fn derives_display_state_transitions() {
        assert_eq!(host_display_state(None, None, true, false), HostDisplayState::Local);
        assert_eq!(host_display_state(Some("h"), None, true, false), HostDisplayState::Missing);
        assert_eq!(host_display_state(Some("h"), None, false, false), HostDisplayState::Idle);
        assert_eq!(host_display_state(Some("h"), Some(&host("ready")), true, false), HostDisplayState::Ready);
        assert_eq!(host_display_state(Some("h"), Some(&host("connecting")), true, false), HostDisplayState::Connecting);
        assert_eq!(host_display_state(Some("h"), Some(&host("idle")), true, true), HostDisplayState::Connecting);
        let mut disconnected = host("disconnected");
        assert_eq!(host_display_state(Some("h"), Some(&disconnected), true, false), HostDisplayState::Idle);
        disconnected.connect_error = Some("boom".to_string());
        assert_eq!(host_display_state(Some("h"), Some(&disconnected), true, false), HostDisplayState::Failed);
        let mut disabled = host("ready");
        disabled.enabled = Some(false);
        assert_eq!(host_display_state(Some("h"), Some(&disabled), true, false), HostDisplayState::Disabled);
    }

    #[core::prelude::v1::test]
    fn reports_blocked_states_and_name_fallback() {
        assert!(is_host_blocked(HostDisplayState::Disabled));
        assert!(is_host_blocked(HostDisplayState::Missing));
        assert!(is_host_blocked(HostDisplayState::Failed));
        assert!(!is_host_blocked(HostDisplayState::Ready));
        assert_eq!(host_display_name("host-1", None), "host-1");
        assert_eq!(host_display_name("host-1", Some("Laptop")), "Laptop");
    }
}