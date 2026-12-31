//! Port of `apps/desktop/src/renderer/components/mobile/mobileRoute.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::rc_devices::stripRcDevicePrefix;
use crate::packages::app_core::src::lib::session_route::{encode_uri_component, readSessionIdFromLocation};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/mobileRoute.ts";
pub const TS_LINES: usize = 94;

pub const TS_FUNCTIONS: &[&str] = &["parseMobileLocation", "buildMobileUrl"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileTabKey {
    Sessions,
    Projects,
    Devices,
}

impl MobileTabKey {
    pub fn as_str(&self) -> &'static str {
        match self {
            MobileTabKey::Sessions => "sessions",
            MobileTabKey::Projects => "projects",
            MobileTabKey::Devices => "devices",
        }
    }

    fn from_param(value: Option<&str>) -> Option<Self> {
        match value {
            Some("sessions") => Some(MobileTabKey::Sessions),
            Some("projects") => Some(MobileTabKey::Projects),
            Some("devices") => Some(MobileTabKey::Devices),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NarrowDetail {
    Chat { session_id: Option<String> },
    ProjectSessions { workspace_id: String },
    DeviceDetail { device_id: String },
    AddProject,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MobileRouteLocation {
    pub pathname: String,
    pub search: String,
    pub hash: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileRouteState {
    pub narrow: Option<NarrowDetail>,
    pub active_tab: MobileTabKey,
}

fn form_decode(input: &str) -> String {
    let bytes_replace: String = input.replace('+', " ");
    crate::packages::app_core::src::api::pathEncoding::percent_decode(&bytes_replace)
}

fn form_encode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(*byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[derive(Default)]
struct SearchParams {
    entries: Vec<(String, String)>,
}

impl SearchParams {
    fn parse(search: &str) -> Self {
        let raw = search.strip_prefix('?').unwrap_or(search);
        let mut entries = Vec::new();
        for pair in raw.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = match pair.split_once('=') {
                Some((k, v)) => (k, v),
                None => (pair, ""),
            };
            entries.push((form_decode(key), form_decode(value)));
        }
        Self { entries }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn set(&mut self, key: &str, value: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|(k, _)| k == key) {
            entry.1 = value.to_string();
        } else {
            self.entries.push((key.to_string(), value.to_string()));
        }
    }

    fn delete(&mut self, key: &str) {
        self.entries.retain(|(k, _)| k != key);
    }

    fn to_string(&self) -> String {
        self.entries
            .iter()
            .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

fn root_pathname(loc: &MobileRouteLocation) -> String {
    let clean = stripRcDevicePrefix(&loc.pathname);
    if loc.pathname.starts_with("/devices/") {
        let rest = &loc.pathname["/devices/".len()..];
        if let Some(segment) = rest.split('/').next().filter(|s| !s.is_empty()) {
            if clean != loc.pathname {
                return format!("/devices/{segment}/");
            }
        }
    }
    "/".to_string()
}

pub fn parse_mobile_location(loc: &MobileRouteLocation) -> MobileRouteState {
    let pathname = stripRcDevicePrefix(&loc.pathname);
    let params = SearchParams::parse(&loc.search);
    if let Some(session_id) = readSessionIdFromLocation(&pathname) {
        return MobileRouteState {
            narrow: Some(NarrowDetail::Chat { session_id: Some(session_id) }),
            active_tab: MobileTabKey::Sessions,
        };
    }
    let m_view = params.get("mView");
    let m_id = params.get("mId").map(str::to_string);
    match m_view.unwrap_or("") {
        "chat" => MobileRouteState {
            narrow: Some(NarrowDetail::Chat { session_id: None }),
            active_tab: MobileTabKey::Sessions,
        },
        "project" => match m_id {
            Some(workspace_id) => MobileRouteState {
                narrow: Some(NarrowDetail::ProjectSessions { workspace_id }),
                active_tab: MobileTabKey::Sessions,
            },
            None => MobileRouteState { narrow: None, active_tab: MobileTabKey::Sessions },
        },
        "device" => match m_id {
            Some(device_id) => MobileRouteState {
                narrow: Some(NarrowDetail::DeviceDetail { device_id }),
                active_tab: MobileTabKey::Devices,
            },
            None => MobileRouteState { narrow: None, active_tab: MobileTabKey::Sessions },
        },
        "add" => MobileRouteState {
            narrow: Some(NarrowDetail::AddProject),
            active_tab: MobileTabKey::Projects,
        },
        _ => MobileRouteState {
            narrow: None,
            active_tab: MobileTabKey::from_param(params.get("mTab")).unwrap_or(MobileTabKey::Sessions),
        },
    }
}

pub fn build_mobile_url(
    loc: &MobileRouteLocation,
    narrow: Option<&NarrowDetail>,
    active_tab: MobileTabKey,
) -> String {
    let root = root_pathname(loc);
    let mut pathname = root.clone();
    let mut params = SearchParams::parse(&loc.search);
    params.delete("mView");
    params.delete("mId");
    params.delete("mTab");
    match narrow {
        None => {
            if active_tab != MobileTabKey::Sessions {
                params.set("mTab", active_tab.as_str());
            }
        }
        Some(NarrowDetail::Chat { session_id }) => match session_id {
            Some(session_id) => {
                let base = pathname.strip_suffix('/').unwrap_or(&pathname).to_string();
                pathname = format!("{base}/sessions/{}", encode_uri_component(session_id));
            }
            None => params.set("mView", "chat"),
        },
        Some(NarrowDetail::ProjectSessions { workspace_id }) => {
            params.set("mView", "project");
            params.set("mId", workspace_id);
        }
        Some(NarrowDetail::DeviceDetail { device_id }) => {
            params.set("mView", "device");
            params.set("mId", device_id);
        }
        Some(NarrowDetail::AddProject) => {
            params.set("mView", "add");
        }
    }
    let search = params.to_string();
    let mut out = pathname;
    if !search.is_empty() {
        out.push('?');
        out.push_str(&search);
    }
    if let Some(hash) = &loc.hash {
        out.push_str(hash);
    }
    out
}

fn is_mobile_tab(value: Option<&str>) -> bool {
    matches!(value, Some("sessions" | "projects" | "devices"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(pathname: &str, search: &str) -> MobileRouteLocation {
        MobileRouteLocation { pathname: pathname.into(), search: search.into(), hash: None }
    }

    #[core::prelude::v1::test]
    fn maps_session_detail_pathnames_and_back() {
        let location = loc("/sessions/s-1", "?rc=1");
        let state = parse_mobile_location(&location);
        assert_eq!(
            state,
            MobileRouteState {
                narrow: Some(NarrowDetail::Chat { session_id: Some("s-1".into()) }),
                active_tab: MobileTabKey::Sessions,
            }
        );
        assert_eq!(build_mobile_url(&location, state.narrow.as_ref(), state.active_tab), "/sessions/s-1?rc=1");
    }

    #[core::prelude::v1::test]
    fn keeps_rc_device_path_prefix() {
        let location = loc("/devices/dev-9/sessions/s-2", "?rc=1");
        let state = parse_mobile_location(&location);
        assert_eq!(state.narrow, Some(NarrowDetail::Chat { session_id: Some("s-2".into()) }));
        assert_eq!(build_mobile_url(&location, state.narrow.as_ref(), state.active_tab), "/devices/dev-9/sessions/s-2?rc=1");
    }

    #[core::prelude::v1::test]
    fn distinguishes_draft_detail_from_list_root() {
        let draft_url = build_mobile_url(&loc("/", "?rc=1"), Some(&NarrowDetail::Chat { session_id: None }), MobileTabKey::Sessions);
        assert_eq!(draft_url, "/?rc=1&mView=chat");
        assert_eq!(
            parse_mobile_location(&loc("/", "?rc=1&mView=chat")),
            MobileRouteState { narrow: Some(NarrowDetail::Chat { session_id: None }), active_tab: MobileTabKey::Sessions }
        );
        assert_eq!(
            parse_mobile_location(&loc("/", "?rc=1")),
            MobileRouteState { narrow: None, active_tab: MobileTabKey::Sessions }
        );
    }

    #[core::prelude::v1::test]
    fn round_trips_overlay_pages_and_tabs() {
        let cases = [
            (NarrowDetail::ProjectSessions { workspace_id: "w-1".into() }, MobileTabKey::Projects),
            (NarrowDetail::DeviceDetail { device_id: "dev-1".into() }, MobileTabKey::Devices),
            (NarrowDetail::AddProject, MobileTabKey::Projects),
        ];
        for (narrow, tab) in cases {
            let url = build_mobile_url(&loc("/", "?rc=1"), Some(&narrow), tab);
            let query = &url[url.find('?').unwrap()..];
            let parsed = parse_mobile_location(&loc("/", query));
            assert_eq!(parsed.narrow, Some(narrow));
        }
        for tab in [MobileTabKey::Devices, MobileTabKey::Projects] {
            let url = build_mobile_url(&loc("/", "?rc=1"), None, tab);
            let query = &url[url.find('?').unwrap()..];
            assert_eq!(parse_mobile_location(&loc("/", query)), MobileRouteState { narrow: None, active_tab: tab });
        }
    }
}
