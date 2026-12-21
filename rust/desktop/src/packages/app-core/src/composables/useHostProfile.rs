//! Port of `packages/app-core/src/composables/useHostProfile.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useHostProfile.ts";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &["setServerHostProfile", "useHostProfile"];

static SERVER_HOST_PROFILE: Mutex<Option<String>> = Mutex::new(None);

pub fn set_server_host_profile(profile: Option<&str>) {
    *SERVER_HOST_PROFILE.lock().unwrap() = profile.map(str::to_string);
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostProfileView {
    pub server_host_profile: Option<String>,
    pub is_desktop_host: bool,
    pub visibility_kind: &'static str,
}

pub fn use_host_profile(is_desktop: bool, has_desktop_bridge: bool) -> HostProfileView {
    let profile = SERVER_HOST_PROFILE.lock().unwrap().clone();
    let is_desktop_host = is_desktop || has_desktop_bridge || profile.as_deref() == Some("desktop");
    HostProfileView {
        server_host_profile: profile,
        is_desktop_host,
        visibility_kind: if is_desktop_host { "desktop" } else { "cli" },
    }
}

#[cfg(test)]
mod tests {
    use super::{set_server_host_profile, use_host_profile};

    #[test]
    fn derives_desktop_host_from_flags_or_profile() {
        set_server_host_profile(None);
        assert_eq!(use_host_profile(false, false).visibility_kind, "cli");
        assert_eq!(use_host_profile(true, false).visibility_kind, "desktop");
        set_server_host_profile(Some("desktop"));
        let view = use_host_profile(false, false);
        assert!(view.is_desktop_host);
        assert_eq!(view.server_host_profile.as_deref(), Some("desktop"));
        set_server_host_profile(None);
    }
}