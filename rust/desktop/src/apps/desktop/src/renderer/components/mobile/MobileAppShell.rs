//! Port of `apps/desktop/src/renderer/components/mobile/MobileAppShell.vue` (1477 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileAppShell.vue";
pub const TS_LINES: usize = 1477;
pub const WIDE_MOBILE_MIN_WIDTH: f64 = 700.0;
pub const WIDE_MOBILE_MIN_HEIGHT: f64 = 520.0;

pub fn mobile_app_shell_el(header: AnyElement, body: AnyElement, tab_bar: AnyElement, th: Theme) -> Div {
    div()
        .size_full()
        .bg(th.bg)
        .flex()
        .flex_col()
        .child(header)
        .child(div().flex_1().child(body))
        .child(tab_bar)
}

pub const TS_FUNCTIONS: &[&str] = &[
    "isMobileDeviceFamily",
    "rootTitleKey",
    "chatHeaderTitle",
    "chatHeaderSubtitle",
    "overlayTitle",
    "sanitizeViewportContent",
    "isWideMobile",
    "targetNarrowForUrl",
    "writeMobileUrl",
    "onPopState",
    "currentDeviceLabel",
    "rootTitle",
    "chatHeaderTitle",
    "chatHeaderSubtitle",
    "onSelectTab",
    "backToList",
    "onPickSession",
    "onCreateSession",
    "onCreateInWorkspace",
    "onOpenProject",
    "onOpenDevice",
    "openAddProject",
    "closeOverlay",
    "openProjectMenu",
    "closeProjectMenu",
    "onProjectMenuCreateSession",
    "togglePinProjectMenu",
    "openProjectRename",
    "submitProjectRename",
    "copyProjectPath",
    "removeProject",
    "activeOverlay",
    "overlayTitle",
    "filteredProjectName",
    "onAddProjects",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub groups: Vec<Value>,
    pub flatSessions: Vec<Value>,
    pub pinnedSessions: Vec<Value>,
    pub flatHasMore: bool,
    pub flatLoadingMore: bool,
    pub activeWorkspaceId: Option<String>,
    pub activeId: String,
    pub mainView: String,
    pub attentionBySession: Value,
    pub unreadBySession: Value,
    pub pinnedIds: Vec<String>,
    pub pinnedEntries: Vec<Value>,
    pub status: Value,
    pub sessionTitle: String,
    pub workspaceName: String,
    pub userAvatar: String,
    pub addProjectError: Option<String>,
}

pub fn is_mobile_device_family(
    user_agent: &str,
    max_touch_points: u32,
    has_desktop_bridge: bool,
) -> bool {
    if has_desktop_bridge {
        return false;
    }
    let lower = user_agent.to_ascii_lowercase();
    if lower.contains("ipad") {
        return false;
    }
    if lower.contains("macintosh") && max_touch_points > 1 {
        return false;
    }
    if lower.contains("iphone") || lower.contains("ipod") {
        return true;
    }
    lower.contains("android") && lower.contains("mobile")
}

pub fn is_wide_mobile_viewport(width: f64, height: f64, is_mobile_family: bool) -> bool {
    is_mobile_family && width >= WIDE_MOBILE_MIN_WIDTH && height >= WIDE_MOBILE_MIN_HEIGHT
}

pub fn root_title_key(active_tab: &str) -> &'static str {
    match active_tab {
        "projects" => "mobile.tabProjects",
        "devices" => "mobile.tabDevices",
        _ => "mobile.tabSessions",
    }
}

pub fn chat_header_subtitle(workspace_name: &str, device_label: &str) -> String {
    [workspace_name, device_label]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn lock_viewport_content(current: Option<&str>) -> String {
    let raw = current.unwrap_or("width=device-width, initial-scale=1");
    let parts: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|part| {
            let lower = part.to_ascii_lowercase();
            !part.is_empty()
                && !lower.starts_with("user-scalable=")
                && !lower.starts_with("maximum-scale=")
        })
        .collect();
    if parts.is_empty() {
        "maximum-scale=1, user-scalable=no".to_string()
    } else {
        format!("{}, maximum-scale=1, user-scalable=no", parts.join(", "))
    }
}


use crate::packages::app_core::src::api::types::RemoteControlStatus;
use crate::packages::app_core::src::lib::format_zoned_date_time::format_zoned_date_time;
use crate::packages::app_core::src::lib::rcDevicesApi::RcDevice;
use crate::packages::app_i18n::src::i18n::t;
use super::mobile_route::{
    build_mobile_url, parse_mobile_location, MobileRouteLocation, MobileRouteState,
    MobileTabKey, NarrowDetail,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WideOverlay {
    DeviceDetail { device_id: String },
    AddProject,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileOverlayPage {
    ProjectSessions { workspace_id: String },
    DeviceDetail { device_id: String },
    AddProject,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MobileAppShellEvent {
    UpdateChatVisible(bool),
    SelectSession(String),
    NewSession,
    CreateInWorkspace(String),
    RenameSession { id: String, title: String },
    ArchiveSession(String),
    DeleteSession(String),
    DeleteWorkspace(String),
    RenameWorkspace { id: String, name: String },
    LoadMore(String),
    EnsureFlatSessions,
    LoadMoreFlatSessions,
    OpenSettings,
    SetPermission(String),
    TogglePin(String),
    ToggleUnread(String),
    TogglePinWorkspace(String),
    Fork,
    OpenSideChat,
    Toast { title: String },
    OpenRemoteControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileUrlWrite {
    pub mode: &'static str,
    pub target: String,
}

#[derive(Clone, Debug)]
pub struct MobileAppShellState {
    pub props: Props,
    pub locale: Locale,
    pub is_wide_mobile: bool,
    pub active_tab: MobileTabKey,
    pub narrow_detail: Option<NarrowDetail>,
    pub wide_project_filter_id: Option<String>,
    pub wide_overlay: Option<WideOverlay>,
    pub location: MobileRouteLocation,
    pub current_url: String,
    pub skip_next_url_sync: bool,
    pub restoring_history: bool,
    pub saved_viewport_content: Option<Option<String>>,
    pub viewport_locked_content: Option<String>,
    pub disable_zoom: bool,
    pub duo_wide: bool,
    pub mounted: bool,
    pub ws_menu_id: Option<String>,
    pub ws_menu_mode: String,
    pub ws_rename_value: String,
    pub adding: bool,
    pub chat_visible: Option<bool>,
    pub events: Vec<MobileAppShellEvent>,
}

impl Default for MobileAppShellState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            is_wide_mobile: false,
            active_tab: MobileTabKey::Sessions,
            narrow_detail: None,
            wide_project_filter_id: None,
            wide_overlay: None,
            location: MobileRouteLocation::default(),
            current_url: String::new(),
            skip_next_url_sync: false,
            restoring_history: false,
            saved_viewport_content: None,
            viewport_locked_content: None,
            disable_zoom: false,
            duo_wide: false,
            mounted: false,
            ws_menu_id: None,
            ws_menu_mode: "menu".into(),
            ws_rename_value: String::new(),
            adding: false,
            chat_visible: None,
            events: Vec::new(),
        }
    }
}

impl MobileAppShellState {
    pub fn new(
        props: Props,
        locale: Locale,
        is_wide_mobile: bool,
        location: MobileRouteLocation,
    ) -> Self {
        let parsed = parse_mobile_location(&location);
        let current_url = format_location(&location);
        let mut state = Self {
            props,
            locale,
            is_wide_mobile,
            active_tab: parsed.active_tab,
            narrow_detail: parsed.narrow,
            location,
            current_url,
            duo_wide: is_wide_mobile,
            ..Self::default()
        };
        state.sync_chat_visible();
        state
    }

    pub fn set_wide_mobile(&mut self, wide: bool) -> bool {
        if self.is_wide_mobile == wide {
            return false;
        }
        self.is_wide_mobile = wide;
        self.duo_wide = wide;
        self.sync_chat_visible();
        true
    }

    pub fn narrow_in_chat(&self) -> bool {
        !self.is_wide_mobile
            && matches!(self.narrow_detail, Some(NarrowDetail::Chat { .. }))
    }

    pub fn narrow_at_root(&self) -> bool {
        !self.is_wide_mobile && self.narrow_detail.is_none()
    }

    pub fn chat_visible_in_shell(&self) -> bool {
        self.is_wide_mobile || matches!(self.narrow_detail, Some(NarrowDetail::Chat { .. }))
    }

    pub fn sync_chat_visible(&mut self) -> bool {
        let visible = self.chat_visible_in_shell();
        if self.chat_visible == Some(visible) {
            return false;
        }
        self.chat_visible = Some(visible);
        self.events.push(MobileAppShellEvent::UpdateChatVisible(visible));
        true
    }

    pub fn target_narrow_for_url(&self) -> Option<NarrowDetail> {
        if self.is_wide_mobile {
            return if self.props.activeId.is_empty() {
                None
            } else {
                Some(NarrowDetail::Chat {
                    session_id: Some(self.props.activeId.clone()),
                })
            };
        }
        if let Some(NarrowDetail::Chat { session_id }) = &self.narrow_detail {
            let id = session_id
                .clone()
                .filter(|id| !id.is_empty())
                .or_else(|| (!self.props.activeId.is_empty()).then(|| self.props.activeId.clone()));
            return Some(NarrowDetail::Chat { session_id: id });
        }
        self.narrow_detail.clone()
    }

    pub fn target_url(&self) -> String {
        let narrow = self.target_narrow_for_url();
        build_mobile_url(&self.location, narrow.as_ref(), self.active_tab)
    }

    pub fn write_mobile_url(&mut self, mode: &'static str) -> Option<MobileUrlWrite> {
        let target = self.target_url();
        if self.current_url == target {
            return None;
        }
        self.current_url = target.clone();
        Some(MobileUrlWrite { mode, target })
    }

    pub fn on_pop_state(&mut self, loc: MobileRouteLocation) {
        self.current_url = format_location(&loc);
        self.skip_next_url_sync = true;
        self.restoring_history = true;
        let parsed: MobileRouteState = parse_mobile_location(&loc);
        self.active_tab = parsed.active_tab;
        self.narrow_detail = parsed.narrow;
        self.location = loc;
        self.sync_chat_visible();
    }

    pub fn finish_restoring_history(&mut self) {
        self.restoring_history = false;
    }

    pub fn on_narrow_or_tab_watch(&mut self) -> Option<MobileUrlWrite> {
        if self.skip_next_url_sync {
            self.skip_next_url_sync = false;
            return None;
        }
        self.write_mobile_url("replace")
    }

    pub fn on_main_view_active_watch(
        &mut self,
        main_view: &str,
        active_id: &str,
        prev_active_id: &str,
    ) {
        if let Some(NarrowDetail::Chat { session_id }) = &self.narrow_detail {
            if !active_id.is_empty() && session_id.as_deref() != Some(active_id) {
                self.narrow_detail = Some(NarrowDetail::Chat {
                    session_id: Some(active_id.to_string()),
                });
            }
        }
        if matches!(self.narrow_detail, Some(NarrowDetail::Chat { .. }))
            && active_id.is_empty()
            && !prev_active_id.is_empty()
            && main_view == "chat"
            && !self.restoring_history
        {
            self.narrow_detail = Some(NarrowDetail::Chat { session_id: None });
        }
        if self.is_wide_mobile || self.narrow_detail.is_some() || main_view != "chat" {
            self.sync_chat_visible();
            return;
        }
        if !active_id.is_empty() && active_id != prev_active_id {
            self.active_tab = MobileTabKey::Sessions;
            self.narrow_detail = Some(NarrowDetail::Chat {
                session_id: Some(active_id.to_string()),
            });
        } else if active_id.is_empty() && !prev_active_id.is_empty() && !self.restoring_history {
            self.active_tab = MobileTabKey::Sessions;
            self.narrow_detail = Some(NarrowDetail::Chat { session_id: None });
        }
        self.sync_chat_visible();
    }

    pub fn on_mounted(&mut self, saved_viewport_content: Option<&str>) -> String {
        self.mounted = true;
        self.disable_zoom = true;
        self.duo_wide = self.is_wide_mobile;
        let locked = lock_viewport_content(saved_viewport_content);
        self.saved_viewport_content = Some(saved_viewport_content.map(str::to_string));
        self.viewport_locked_content = Some(locked.clone());
        self.events.push(MobileAppShellEvent::OpenRemoteControl);
        locked
    }

    pub fn on_unmounted(&mut self) -> Option<Option<String>> {
        self.mounted = false;
        self.disable_zoom = false;
        self.duo_wide = false;
        self.viewport_locked_content = None;
        self.saved_viewport_content.take()
    }

    pub fn on_zoom_gesture_start(&self) -> bool {
        true
    }

    pub fn on_multi_touch_move(&self, touch_count: usize) -> bool {
        touch_count > 1
    }

    pub fn current_device_label(
        status: Option<&RemoteControlStatus>,
        devices: &[RcDevice],
    ) -> String {
        if let Some(status) = status {
            if let Some(device) = devices
                .iter()
                .find(|device| device.device_id == status.device_id)
            {
                return device.alias.clone();
            }
        }
        if devices.len() == 1 {
            return devices[0].alias.clone();
        }
        status.map(|status| status.device_name.clone()).unwrap_or_default()
    }

    pub fn root_title(&self) -> String {
        t(self.locale, root_title_key(self.active_tab.as_str())).to_string()
    }

    pub fn chat_header_title(&self) -> String {
        if self.props.activeId.is_empty() {
            return t(self.locale, "mobile.newChatTitle").to_string();
        }
        if self.props.sessionTitle.is_empty() {
            t(self.locale, "mobile.tabSessions").to_string()
        } else {
            self.props.sessionTitle.clone()
        }
    }

    pub fn chat_header_subtitle(&self, device_label: &str) -> String {
        chat_header_subtitle(&self.props.workspaceName, device_label)
    }

    pub fn on_select_tab(&mut self, tab: MobileTabKey) -> Option<MobileUrlWrite> {
        self.active_tab = tab;
        self.wide_project_filter_id = None;
        self.narrow_detail = None;
        self.sync_chat_visible();
        self.write_mobile_url("replace")
    }

    pub fn back_to_list(&mut self, tab: Option<MobileTabKey>) -> Option<MobileUrlWrite> {
        if let Some(tab) = tab {
            self.active_tab = tab;
        }
        self.narrow_detail = None;
        self.sync_chat_visible();
        self.write_mobile_url("replace")
    }

    pub fn on_pick_session(&mut self, session_id: &str) -> Option<MobileUrlWrite> {
        self.events
            .push(MobileAppShellEvent::SelectSession(session_id.to_string()));
        if !self.is_wide_mobile {
            self.narrow_detail = Some(NarrowDetail::Chat {
                session_id: Some(session_id.to_string()),
            });
            self.sync_chat_visible();
            self.write_mobile_url("push")
        } else {
            self.wide_overlay = None;
            None
        }
    }

    pub fn on_create_session(&mut self) -> Option<MobileUrlWrite> {
        self.events.push(MobileAppShellEvent::NewSession);
        if !self.is_wide_mobile {
            self.narrow_detail = Some(NarrowDetail::Chat { session_id: None });
            self.sync_chat_visible();
            self.write_mobile_url("push")
        } else {
            self.wide_overlay = None;
            None
        }
    }

    pub fn on_create_in_workspace(&mut self, workspace_id: &str) -> Option<MobileUrlWrite> {
        self.events
            .push(MobileAppShellEvent::CreateInWorkspace(workspace_id.to_string()));
        if !self.is_wide_mobile {
            self.narrow_detail = Some(NarrowDetail::Chat { session_id: None });
            self.sync_chat_visible();
            self.write_mobile_url("push")
        } else {
            self.wide_project_filter_id = None;
            self.wide_overlay = None;
            None
        }
    }

    pub fn on_open_project(&mut self, workspace_id: &str) -> Option<MobileUrlWrite> {
        if self.is_wide_mobile {
            self.wide_project_filter_id = Some(workspace_id.to_string());
            self.active_tab = MobileTabKey::Projects;
            None
        } else {
            self.narrow_detail = Some(NarrowDetail::ProjectSessions {
                workspace_id: workspace_id.to_string(),
            });
            self.sync_chat_visible();
            self.write_mobile_url("push")
        }
    }

    pub fn on_open_device(&mut self, device_id: &str) -> Option<MobileUrlWrite> {
        if self.is_wide_mobile {
            self.wide_overlay = Some(WideOverlay::DeviceDetail {
                device_id: device_id.to_string(),
            });
            None
        } else {
            self.narrow_detail = Some(NarrowDetail::DeviceDetail {
                device_id: device_id.to_string(),
            });
            self.sync_chat_visible();
            self.write_mobile_url("push")
        }
    }

    pub fn open_add_project(&mut self) -> Option<MobileUrlWrite> {
        if self.is_wide_mobile {
            self.wide_overlay = Some(WideOverlay::AddProject);
            None
        } else {
            self.narrow_detail = Some(NarrowDetail::AddProject);
            self.sync_chat_visible();
            self.write_mobile_url("push")
        }
    }

    pub fn close_overlay(&mut self) -> Option<MobileUrlWrite> {
        if self.is_wide_mobile {
            self.wide_overlay = None;
            None
        } else {
            self.back_to_list(None)
        }
    }

    fn workspace_group(&self, id: &str) -> Option<Value> {
        self.props.groups.iter().find(|group| {
            group
                .get("workspace")
                .and_then(|workspace| workspace.get("id"))
                .and_then(Value::as_str)
                == Some(id)
        }).cloned()
    }

    pub fn ws_menu_target(&self) -> Option<Value> {
        let id = self.ws_menu_id.as_deref()?;
        self.workspace_group(id)
            .and_then(|group| group.get("workspace").cloned())
    }

    pub fn ws_menu_target_pinned(&self) -> bool {
        let Some(id) = self.ws_menu_id.as_deref() else {
            return false;
        };
        self.props.pinnedEntries.iter().any(|entry| {
            entry.get("kind").and_then(Value::as_str) == Some("workspace")
                && entry
                    .get("group")
                    .and_then(|group| group.get("workspace"))
                    .and_then(|workspace| workspace.get("id"))
                    .and_then(Value::as_str)
                    == Some(id)
        })
    }

    pub fn open_project_menu(&mut self, workspace_id: &str) {
        self.ws_menu_id = Some(workspace_id.to_string());
        self.ws_menu_mode = "menu".into();
        self.ws_rename_value = self
            .workspace_group(workspace_id)
            .and_then(|group| {
                group
                    .get("workspace")
                    .and_then(|workspace| workspace.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
    }

    pub fn close_project_menu(&mut self) {
        self.ws_menu_id = None;
    }

    pub fn on_project_menu_create_session(&mut self) -> Option<MobileUrlWrite> {
        let id = self.ws_menu_id.clone();
        self.close_project_menu();
        id.and_then(|id| self.on_create_in_workspace(&id))
    }

    pub fn toggle_pin_project_menu(&mut self) {
        let id = self.ws_menu_id.clone();
        self.close_project_menu();
        if let Some(id) = id {
            self.events.push(MobileAppShellEvent::TogglePinWorkspace(id));
        }
    }

    pub fn open_project_rename(&mut self) -> bool {
        let Some(name) = self.ws_menu_target().and_then(|workspace| {
            workspace
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string)
        }) else {
            return false;
        };
        self.ws_rename_value = name;
        self.ws_menu_mode = "rename".into();
        true
    }

    pub fn submit_project_rename(&mut self) -> Option<String> {
        let name = self.ws_rename_value.trim().to_string();
        let id = self.ws_menu_id.clone()?;
        if name.is_empty() {
            return None;
        }
        self.events.push(MobileAppShellEvent::RenameWorkspace {
            id,
            name: name.clone(),
        });
        self.close_project_menu();
        Some(name)
    }

    pub fn copy_project_path(&mut self, copy_ok: bool) -> Option<String> {
        let root = self
            .ws_menu_target()
            .and_then(|workspace| {
                workspace
                    .get("root")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .filter(|root| !root.is_empty())?;
        self.close_project_menu();
        if copy_ok {
            self.events.push(MobileAppShellEvent::Toast {
                title: t(self.locale, "remoteControl.copied").to_string(),
            });
        }
        Some(root)
    }

    pub fn remove_project(&mut self) -> Option<MobileUrlWrite> {
        let id = self.ws_menu_id.clone();
        self.close_project_menu();
        let id = id?;
        let mut url_write = None;
        if let Some(NarrowDetail::ProjectSessions { workspace_id }) = &self.narrow_detail {
            if workspace_id == &id {
                url_write = self.back_to_list(Some(MobileTabKey::Projects));
            }
        }
        self.events.push(MobileAppShellEvent::DeleteWorkspace(id));
        url_write
    }

    pub fn active_overlay(&self) -> Option<MobileOverlayPage> {
        if self.is_wide_mobile {
            return match &self.wide_overlay {
                Some(WideOverlay::DeviceDetail { device_id }) => Some(
                    MobileOverlayPage::DeviceDetail { device_id: device_id.clone() },
                ),
                Some(WideOverlay::AddProject) => Some(MobileOverlayPage::AddProject),
                None => None,
            };
        }
        match &self.narrow_detail {
            Some(NarrowDetail::ProjectSessions { workspace_id }) => Some(
                MobileOverlayPage::ProjectSessions { workspace_id: workspace_id.clone() },
            ),
            Some(NarrowDetail::DeviceDetail { device_id }) => Some(
                MobileOverlayPage::DeviceDetail { device_id: device_id.clone() },
            ),
            Some(NarrowDetail::AddProject) => Some(MobileOverlayPage::AddProject),
            _ => None,
        }
    }

    pub fn overlay_title(&self) -> String {
        match self.active_overlay() {
            None => String::new(),
            Some(MobileOverlayPage::AddProject) => t(self.locale, "workspace.addTitle").to_string(),
            Some(MobileOverlayPage::DeviceDetail { .. }) => {
                t(self.locale, "mobile.deviceDetailTitle").to_string()
            }
            Some(MobileOverlayPage::ProjectSessions { workspace_id }) => self
                .workspace_group(&workspace_id)
                .and_then(|group| {
                    group
                        .get("workspace")
                        .and_then(|workspace| workspace.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| t(self.locale, "mobile.tabProjects").to_string()),
        }
    }

    pub fn filtered_project_name(&self) -> String {
        let Some(id) = self.wide_project_filter_id.as_deref() else {
            return String::new();
        };
        self.workspace_group(id)
            .and_then(|group| {
                group
                    .get("workspace")
                    .and_then(|workspace| workspace.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    pub fn on_add_projects(&mut self, path_count: usize, result: Option<bool>) -> bool {
        if self.adding || path_count == 0 {
            return false;
        }
        self.adding = true;
        let ok = result == Some(true);
        if ok {
            self.wide_project_filter_id = None;
            let _ = self.close_overlay();
            self.active_tab = MobileTabKey::Projects;
        }
        self.adding = false;
        ok
    }
}

fn format_location(loc: &MobileRouteLocation) -> String {
    let mut out = format!("{}{}", loc.pathname, loc.search);
    if let Some(hash) = &loc.hash {
        out.push_str(hash);
    }
    out
}

/// `sanitizeViewportContent`: removes zoom-locking directives (`user-scalable=no`, `maximum-scale`)
/// and ensures standard `width=device-width, initial-scale=1` tokens remain intact.
pub fn sanitize_viewport_content(content: &str) -> String {
    let parts: Vec<String> = content
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter(|part| {
            let lower = part.to_ascii_lowercase();
            !lower.starts_with("user-scalable=") && !lower.starts_with("maximum-scale=")
        })
        .map(str::to_string)
        .collect();
    if parts.is_empty() {
        "width=device-width, initial-scale=1".to_string()
    } else {
        parts.join(", ")
    }
}

fn use_is_wide_mobile(is_mobile_device: bool, matches_wide_query: bool) -> bool {
    is_mobile_device && matches_wide_query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_mobile_family_and_formats_shell_headers() {
        assert!(is_mobile_device_family("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)", 5, false));
        assert!(is_mobile_device_family("Mozilla/5.0 (Linux; Android 15; Pixel) Mobile", 5, false));
        assert!(!is_mobile_device_family("Mozilla/5.0 (iPad; CPU OS 18_0)", 5, false));
        assert!(!is_mobile_device_family("Mozilla/5.0 (Macintosh; Intel Mac OS X)", 5, false));
        assert!(!is_mobile_device_family("Mozilla/5.0 (iPhone)", 5, true));
        assert!(is_wide_mobile_viewport(720.0, 540.0, true));
        assert!(!is_wide_mobile_viewport(720.0, 540.0, false));
        assert_eq!(root_title_key("projects"), "mobile.tabProjects");
        assert_eq!(root_title_key("sessions"), "mobile.tabSessions");
        assert_eq!(chat_header_subtitle("kimi-code", "Laptop"), "kimi-code · Laptop");
        assert_eq!(
            lock_viewport_content(Some("width=device-width, initial-scale=1, maximum-scale=5, user-scalable=yes")),
            "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no"
        );
    }

    #[core::prelude::v1::test]
    fn shell_state_tracks_routes_tabs_overlays_and_urls() {
        let props = Props::default();
        let loc = MobileRouteLocation { pathname: "/".into(), search: String::new(), hash: None };
        let mut s = MobileAppShellState::new(props, Locale::En, false, loc);
        assert!(s.chat_visible_in_shell() == false);
        assert!(s.narrow_at_root());
        assert_eq!(s.events[0], MobileAppShellEvent::UpdateChatVisible(false));

        let write = s.on_pick_session("s1").unwrap();
        assert_eq!(write.mode, "push");
        assert!(s.narrow_in_chat());
        assert!(s.chat_visible_in_shell());
        assert!(s.events.contains(&MobileAppShellEvent::SelectSession("s1".into())));
        assert!(s.on_narrow_or_tab_watch().is_none());
        s.narrow_detail = None;
        s.active_tab = MobileTabKey::Projects;
        s.sync_chat_visible();
        let write = s.on_narrow_or_tab_watch().unwrap();
        assert_eq!(write.mode, "replace");
        assert_eq!(write.target, "/?mTab=projects");

        assert!(s.back_to_list(Some(MobileTabKey::Projects)).is_none());
        assert!(s.narrow_detail.is_none());
        assert_eq!(s.active_tab, MobileTabKey::Projects);
        assert!(s.on_open_device("d1").is_some());
        assert_eq!(s.overlay_title(), t(Locale::En, "mobile.deviceDetailTitle"));
        assert!(matches!(s.active_overlay(), Some(MobileOverlayPage::DeviceDetail { .. })));

        s.set_wide_mobile(true);
        s.on_open_device("d2");
        assert!(matches!(s.wide_overlay, Some(WideOverlay::DeviceDetail { .. })));
        assert!(s.chat_visible_in_shell());
        assert!(s.close_overlay().is_none());
        assert!(s.wide_overlay.is_none());
    }

    #[core::prelude::v1::test]
    fn shell_state_manages_project_menu_and_add_projects() {
        let mut props = Props::default();
        props.groups = vec![json!({
            "workspace": { "id": "w1", "name": "Core", "root": "/repo" },
            "sessions": []
        })];
        props.pinnedEntries = vec![json!({
            "kind": "workspace",
            "group": { "workspace": { "id": "w1" } }
        })];
        let loc = MobileRouteLocation { pathname: "/".into(), search: String::new(), hash: None };
        let mut s = MobileAppShellState::new(props, Locale::En, true, loc);
        s.open_project_menu("w1");
        assert_eq!(s.ws_menu_target().unwrap()["name"], "Core");
        assert!(s.ws_menu_target_pinned());
        assert!(s.open_project_rename());
        assert_eq!(s.ws_menu_mode, "rename");
        s.ws_rename_value = "  Renamed  ".into();
        assert_eq!(s.submit_project_rename().as_deref(), Some("Renamed"));
        assert!(s.events.contains(&MobileAppShellEvent::RenameWorkspace { id: "w1".into(), name: "Renamed".into() }));

        s.open_project_menu("w1");
        assert_eq!(s.copy_project_path(true).as_deref(), Some("/repo"));
        assert!(matches!(s.events.last(), Some(MobileAppShellEvent::Toast { .. })));
        assert!(s.ws_menu_id.is_none());

        s.open_project_menu("w1");
        s.toggle_pin_project_menu();
        assert!(s.events.contains(&MobileAppShellEvent::TogglePinWorkspace("w1".into())));

        s.open_project_menu("w1");
        s.remove_project();
        assert!(s.events.contains(&MobileAppShellEvent::DeleteWorkspace("w1".into())));
        assert!(s.on_add_projects(2, Some(true)));
        assert_eq!(s.active_tab, MobileTabKey::Projects);
        assert!(!s.on_add_projects(0, Some(true)));
    }

    #[core::prelude::v1::test]
    fn shell_state_handles_pop_state_history_and_viewport_restore() {
        let props = Props::default();
        let loc = MobileRouteLocation { pathname: "/".into(), search: String::new(), hash: None };
        let mut s = MobileAppShellState::new(props, Locale::En, false, loc);
        let locked = s.on_mounted(Some("width=device-width, initial-scale=1, maximum-scale=5"));
        assert_eq!(locked, "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no");
        assert!(s.disable_zoom);
        assert!(s.mounted);

        s.on_pop_state(MobileRouteLocation {
            pathname: "/sessions/s9".into(),
            search: "?rc=1".into(),
            hash: None,
        });
        assert!(s.skip_next_url_sync);
        assert!(s.restoring_history);
        assert!(s.narrow_in_chat());
        assert!(s.on_narrow_or_tab_watch().is_none());
        assert!(!s.skip_next_url_sync);
        s.finish_restoring_history();

        let saved = s.on_unmounted();
        assert_eq!(saved, Some(Some("width=device-width, initial-scale=1, maximum-scale=5".into())));
        assert!(!s.mounted);
        assert!(!s.disable_zoom);
        assert!(s.on_multi_touch_move(2));
        assert!(!s.on_multi_touch_move(1));
    }

}
