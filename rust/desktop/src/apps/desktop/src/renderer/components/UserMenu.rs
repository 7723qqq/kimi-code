//! Port of `apps/desktop/src/renderer/components/UserMenu.vue` (909 lines).
//!
//! Full state and interaction model: primary/overflow workspace partitioning,
//! search filtering, submenu lifecycle and placement math, theme/language
//! selection, menu positioning, usage rows, and logout/upgrade/login actions.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::HashSet;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/UserMenu.vue";
pub const TS_LINES: usize = 909;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SubmenuTarget", "type"),
];

pub const INLINE_WORKSPACE_LIMIT: usize = 3;
pub const USER_MENU_GAP_PX: f64 = 4.0;
pub const USER_MENU_MARGIN_PX: f64 = 8.0;
pub const SUBMENU_CLOSE_DELAY_MS: u64 = 250;

pub type SubmenuTarget = String;
pub const SUBMENU_TARGET_VALUES: &[&str] = &["workspaces", "usage", "theme", "language"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserSubmenuTarget {
    Workspaces,
    Usage,
    Theme,
    Language,
}

impl UserSubmenuTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Workspaces => "workspaces",
            Self::Usage => "usage",
            Self::Theme => "theme",
            Self::Language => "language",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "workspaces" => Some(Self::Workspaces),
            "usage" => Some(Self::Usage),
            "theme" => Some(Self::Theme),
            "language" => Some(Self::Language),
            _ => None,
        }
    }

    pub fn role(self) -> &'static str {
        match self {
            Self::Workspaces | Self::Usage => "dialog",
            Self::Theme | Self::Language => "menu",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
    System,
}

impl ColorScheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Light => "light-mode",
            Self::Dark => "dark-mode",
            Self::System => "follow-system",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Light => "theme.light",
            Self::Dark => "theme.dark",
            Self::System => "theme.system",
        }
    }
}

pub const THEME_OPTIONS: &[(ColorScheme, &str, &str)] = &[
    (ColorScheme::Light, "theme.light", "light-mode"),
    (ColorScheme::Dark, "theme.dark", "dark-mode"),
    (ColorScheme::System, "theme.system", "follow-system"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedWorkspaceKind {
    Personal,
    Business,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedWorkspaceItem {
    pub key: String,
    pub kind: ManagedWorkspaceKind,
    pub business_id: Option<String>,
    pub name: String,
    pub current: bool,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePartition {
    pub primary: Vec<ManagedWorkspaceItem>,
    pub overflow: Vec<ManagedWorkspaceItem>,
}

/// Mirrors `primaryWorkspaces` and `overflowWorkspaces`:
/// picks the current workspace first, then recent keys, then remaining order,
/// capped at `INLINE_WORKSPACE_LIMIT`.
pub fn partition_managed_workspaces(
    all: &[ManagedWorkspaceItem],
    recent_keys: &[String],
) -> WorkspacePartition {
    if all.len() <= INLINE_WORKSPACE_LIMIT {
        return WorkspacePartition {
            primary: all.to_vec(),
            overflow: Vec::new(),
        };
    }

    let mut primary = Vec::with_capacity(INLINE_WORKSPACE_LIMIT);
    let mut picked_keys = HashSet::new();
    let mut try_add = |entry: &ManagedWorkspaceItem| {
        if primary.len() < INLINE_WORKSPACE_LIMIT && picked_keys.insert(entry.key.clone()) {
            primary.push(entry.clone());
        }
    };

    if let Some(current) = all.iter().find(|e| e.current) {
        try_add(current);
    }
    for key in recent_keys {
        if let Some(entry) = all.iter().find(|e| &e.key == key) {
            try_add(entry);
        }
    }
    for entry in all {
        try_add(entry);
    }

    let overflow = all
        .iter()
        .filter(|e| !picked_keys.contains(&e.key))
        .cloned()
        .collect();

    WorkspacePartition { primary, overflow }
}

pub fn filter_overflow_workspaces(
    overflow: &[ManagedWorkspaceItem],
    query: &str,
    display_name: impl Fn(&ManagedWorkspaceItem) -> String,
) -> Vec<ManagedWorkspaceItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return overflow.to_vec();
    }
    overflow
        .iter()
        .filter(|entry| display_name(entry).to_lowercase().contains(&q))
        .cloned()
        .collect()
}

pub fn workspace_initial(name: &str) -> String {
    let trimmed = name.trim();
    match trimmed.chars().next() {
        Some(ch) => ch.to_uppercase().collect(),
        None => "W".to_string(),
    }
}

pub fn workspace_subtitle_key(ws: &ManagedWorkspaceItem) -> &'static str {
    if ws.kind == ManagedWorkspaceKind::Personal {
        "account.personalWorkspace"
    } else if ws.disabled {
        "account.workspaceDisabledHint"
    } else {
        "account.businessWorkspace"
    }
}

pub fn workspace_tooltip(
    ws: &ManagedWorkspaceItem,
    display_name: &str,
    personal_label: &str,
    business_label: &str,
    disabled_title: &str,
    disabled_hint: &str,
) -> String {
    let kind_text = if ws.kind == ManagedWorkspaceKind::Personal {
        personal_label
    } else {
        business_label
    };
    if ws.kind == ManagedWorkspaceKind::Business && ws.disabled {
        format!("{display_name} · {disabled_title} ({disabled_hint})")
    } else {
        format!("{display_name} · {kind_text}")
    }
}

pub fn should_show_upgrade(membership: &str, user_level_shows_upgrade: bool) -> bool {
    membership == "free" || user_level_shows_upgrade
}

pub fn should_show_usage_row(membership: &str) -> bool {
    membership != "free"
}

pub fn should_show_logout(signed_in: bool, rc_mode: bool) -> bool {
    signed_in && !rc_mode
}

pub fn is_switching_overflow_workspace(
    switching_key: Option<&str>,
    overflow: &[ManagedWorkspaceItem],
) -> bool {
    let Some(key) = switching_key else {
        return false;
    };
    overflow.iter().any(|entry| entry.key == key)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuPlacement {
    pub left: i64,
    pub width: i64,
    pub top: Option<i64>,
    pub bottom: Option<i64>,
    pub transform_origin: &'static str,
    pub pop_shift: &'static str,
}

/// Mirrors `positionMenu`: opens upward above the trigger unless there is not
/// enough room, in which case it opens downward clamped to the viewport.
pub fn position_user_menu(trigger: Rect, menu_height: f64, viewport_height: f64) -> MenuPlacement {
    let left = trigger.left.round() as i64;
    let width = trigger.width.round() as i64;
    if trigger.top - menu_height - USER_MENU_GAP_PX < USER_MENU_MARGIN_PX {
        let top = (trigger.bottom + USER_MENU_GAP_PX)
            .min(viewport_height - menu_height - USER_MENU_MARGIN_PX)
            .round() as i64;
        MenuPlacement {
            left,
            width,
            top: Some(top),
            bottom: None,
            transform_origin: "top left",
            pop_shift: "-2px",
        }
    } else {
        let bottom = (viewport_height - trigger.top + USER_MENU_GAP_PX).round() as i64;
        MenuPlacement {
            left,
            width,
            top: None,
            bottom: Some(bottom),
            transform_origin: "bottom left",
            pop_shift: "2px",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmenuPlacement {
    pub top: i64,
    pub left: i64,
    pub max_width: i64,
    pub flipped: bool,
    pub transform_origin: &'static str,
}

/// Mirrors `positionSubmenu` horizontal flipping and vertical clamping.
pub fn position_user_submenu(
    submenu_width: f64,
    submenu_height: f64,
    menu: Rect,
    row_top: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> SubmenuPlacement {
    let space_right = viewport_width - menu.right - USER_MENU_GAP_PX - USER_MENU_MARGIN_PX;
    let space_left = menu.left - USER_MENU_GAP_PX - USER_MENU_MARGIN_PX;
    let (left, max_width, flipped) = if space_right >= submenu_width || space_right >= space_left {
        (
            menu.right + USER_MENU_GAP_PX,
            space_right.max(0.0),
            false,
        )
    } else {
        let avail = space_left.max(0.0);
        let actual_w = submenu_width.min(avail);
        (menu.left - USER_MENU_GAP_PX - actual_w, avail, true)
    };
    let top = row_top
        .min(viewport_height - submenu_height - USER_MENU_MARGIN_PX)
        .max(USER_MENU_MARGIN_PX);
    SubmenuPlacement {
        top: top.round() as i64,
        left: left.round() as i64,
        max_width: max_width.round() as i64,
        flipped,
        transform_origin: if flipped { "top right" } else { "top left" },
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuStyle {
    pub left: i64,
    pub width: i64,
    pub top: Option<i64>,
    pub bottom: Option<i64>,
    pub transform_origin: &'static str,
    pub pop_shift: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmenuStyle {
    pub top: i64,
    pub left: i64,
    pub max_width: i64,
    pub flipped: bool,
    pub transform_origin: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UsageFetchResult {
    Ok(Value),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceSwitchOutcome {
    Ok { warning: Option<String> },
    Failed { message: String },
}

pub trait UserMenuHost {
    fn translate(&self, key: &str, arg: Option<&str>) -> String;
    fn current_locale(&self) -> String;
    fn set_locale(&mut self, code: &str);
    fn set_color_scheme(&mut self, scheme: ColorScheme);
    fn track(&mut self, event: &str, payload: Value);
    fn toast(&mut self, variant: &str, position: &str, title: &str);
    fn notify_warning(&mut self, title: &str);
    fn show_workspace_switch_failure(&mut self, outcome: &WorkspaceSwitchOutcome);
    fn switch_managed_workspace(
        &mut self,
        kind: ManagedWorkspaceKind,
        business_id: Option<&str>,
        name: &str,
    ) -> WorkspaceSwitchOutcome;
    fn get_usage(&mut self) -> UsageFetchResult;
    fn open_upgrade(&mut self);
    fn emit_login(&mut self);
    fn emit_open_settings(&mut self);
    fn confirm_logout(&mut self, title: &str, message: &str) -> bool;
    fn logout(&mut self);
    fn focus_workspace_search(&mut self);
    fn focus_row(&mut self, target: UserSubmenuTarget);
    fn focus_menu_container_item(&mut self, key: &str, shift_key: bool) -> bool;
    fn active_input_has_value(&self) -> bool;
}

#[derive(Clone, Debug)]
pub struct DesktopUserMenuHost {
    pub locale: String,
    pub ui_state_path: std::path::PathBuf,
    pub toasts: Vec<(String, String, String)>,
    pub warnings: Vec<String>,
}

impl Default for DesktopUserMenuHost {
    fn default() -> Self {
        Self {
            locale: crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string(),
            ui_state_path: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            toasts: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

impl UserMenuHost for DesktopUserMenuHost {
    fn translate(&self, key: &str, arg: Option<&str>) -> String {
        let app_locale = match self.locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        let base = crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string();
        if let Some(a) = arg { base.replace("{value}", a) } else { base }
    }
    fn current_locale(&self) -> String {
        self.locale.clone()
    }
    fn set_locale(&mut self, code: &str) {
        self.locale = code.to_string();
        crate::apps::desktop::src::main::app::ui_state::write_ui_state_patch(
            &[("locale".to_string(), Some(json!(code)))],
            &self.ui_state_path,
        );
    }
    fn set_color_scheme(&mut self, scheme: ColorScheme) {
        let val = match scheme {
            ColorScheme::Light => "light",
            ColorScheme::Dark => "dark",
            ColorScheme::System => "system",
        };
        crate::apps::desktop::src::main::app::ui_state::write_ui_state_patch(
            &[("colorScheme".to_string(), Some(json!(val)))],
            &self.ui_state_path,
        );
    }
    fn track(&mut self, event: &str, payload: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
    fn toast(&mut self, variant: &str, position: &str, title: &str) {
        self.toasts.push((variant.to_string(), position.to_string(), title.to_string()));
    }
    fn notify_warning(&mut self, title: &str) {
        self.warnings.push(title.to_string());
    }
    fn show_workspace_switch_failure(&mut self, outcome: &WorkspaceSwitchOutcome) {
        if let WorkspaceSwitchOutcome::Failed { message } = outcome {
            self.warnings.push(message.clone());
        }
    }
    fn switch_managed_workspace(
        &mut self,
        _kind: ManagedWorkspaceKind,
        _business_id: Option<&str>,
        _name: &str,
    ) -> WorkspaceSwitchOutcome {
        WorkspaceSwitchOutcome::Failed {
            message: "workspace switch requires active daemon client".to_string(),
        }
    }
    fn get_usage(&mut self) -> UsageFetchResult {
        UsageFetchResult::Error("usage fetch requires active daemon client".to_string())
    }
    fn open_upgrade(&mut self) {}
    fn emit_login(&mut self) {}
    fn emit_open_settings(&mut self) {}
    fn confirm_logout(&mut self, _title: &str, _message: &str) -> bool { false }
    fn logout(&mut self) {}
    fn focus_workspace_search(&mut self) {}
    fn focus_row(&mut self, _target: UserSubmenuTarget) {}
    fn focus_menu_container_item(&mut self, _key: &str, _shift_key: bool) -> bool { false }
    fn active_input_has_value(&self) -> bool { false }
}

impl Desktop {
    pub fn load_user_menu_usage(&mut self, cx: &mut Context<Self>) {
        if self.auth_signed_in != Some(true) || self.managed_switching_key.is_some() {
            return;
        }
        let generation = self.user_menu_usage.start_usage_fetch();
        if self.cmd_tx.send(UiCmd::SettingsFetch(format!("{USER_MENU_USAGE_SECTION_PREFIX}{generation}"))).is_err() {
            self.user_menu_usage.receive_usage(generation, UsageFetchResult::Error(t(self.locale(), "settings.planUsage.loadFailed").to_string()));
        }
        cx.notify();
    }

    pub fn receive_user_menu_usage(&mut self, section: &str, result: Result<Value, String>) -> bool {
        let Some(generation) = section.strip_prefix(USER_MENU_USAGE_SECTION_PREFIX) else {
            return false;
        };
        if self.auth_signed_in == Some(true) && self.managed_switching_key.is_none() {
            if let Ok(generation) = generation.parse::<u64>() {
                let result = match result {
                    Ok(value) if value.get("kind").and_then(Value::as_str) == Some("error") => {
                        UsageFetchResult::Error(value.get("message").and_then(Value::as_str).unwrap_or(t(self.locale(), "settings.planUsage.loadFailed")).to_string())
                    }
                    Ok(value) => UsageFetchResult::Ok(value),
                    Err(error) => UsageFetchResult::Error(error),
                };
                self.user_menu_usage.receive_usage(generation, result);
            }
        }
        true
    }

    pub fn user_menu_usage_content_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_2();
        if self.user_menu_usage.usage_loading {
            content = content.child(div().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "common.loading")));
        } else if let Some(UsageFetchResult::Ok(usage)) = &self.user_menu_usage.usage_result {
            if let Some(card) = self.plan_usage_card_el(th, &json!({ "usage": usage }), cx) {
                content = content.child(card);
            }
        } else {
            let message = match &self.user_menu_usage.usage_result {
                Some(UsageFetchResult::Error(message)) => message.clone(),
                _ => t(self.locale(), "settings.planUsage.loadFailed").to_string(),
            };
            content = content
                .child(div().text_size(px(12.)).text_color(th.danger).child(message))
                .child(div().id("user-menu-usage-retry").px_2().py_1().rounded(px(6.)).text_size(px(12.)).text_color(th.accent).cursor_pointer().hover(|d| d.bg(th.hover))
                    .child(t(self.locale(), "settings.planUsage.retry"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.load_user_menu_usage(cx);
                    })));
        }
        content.into_any_element()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserMenuState {
    pub menu_open: bool,
    pub open_submenu: Option<UserSubmenuTarget>,
    pub workspace_query: String,
    pub usage_loading: bool,
    pub usage_fetch_generation: u64,
    pub usage_result: Option<UsageFetchResult>,
    pub switching_key: Option<String>,
    pub menu_style: MenuStyle,
    pub submenu_style: SubmenuStyle,
    pub submenu_close_timer_ms: Option<u64>,
    pub row_refs: std::collections::BTreeMap<&'static str, String>,
    pub listeners_attached: bool,
}

impl UserMenuState {
    pub fn toggle_menu(&mut self) -> bool {
        if self.menu_open {
            self.close_menu();
            false
        } else {
            self.menu_open = true;
            self.listeners_attached = true;
            true
        }
    }

    pub fn close_menu(&mut self) {
        self.menu_open = false;
        self.open_submenu = None;
        self.workspace_query.clear();
        self.cancel_submenu_close();
        self.listeners_attached = false;
    }

    pub fn open_submenu_for(&mut self, target: UserSubmenuTarget) {
        self.cancel_submenu_close();
        self.open_submenu = Some(target);
    }

    pub fn close_workspaces_submenu(&mut self) {
        if self.open_submenu == Some(UserSubmenuTarget::Workspaces) {
            self.open_submenu = None;
            self.workspace_query.clear();
        }
    }

    pub fn handle_escape(&mut self) {
        if self.open_submenu == Some(UserSubmenuTarget::Workspaces) {
            self.close_workspaces_submenu();
        } else {
            self.close_menu();
        }
    }

    pub fn should_schedule_submenu_close(&self) -> bool {
        !(self.switching_key.is_some() && self.open_submenu == Some(UserSubmenuTarget::Workspaces))
    }

    pub fn start_usage_fetch(&mut self) -> u64 {
        self.usage_fetch_generation += 1;
        self.usage_loading = true;
        self.usage_fetch_generation
    }

    pub fn finish_usage_fetch(&mut self, generation: u64) -> bool {
        if generation != self.usage_fetch_generation {
            return false;
        }
        self.usage_loading = false;
        true
    }

    pub fn receive_usage(&mut self, generation: u64, result: UsageFetchResult) -> bool {
        if !self.usage_loading || !self.finish_usage_fetch(generation) {
            return false;
        }
        self.usage_result = Some(result);
        true
    }

    pub fn invalidate_usage(&mut self) {
        self.usage_fetch_generation = self.usage_fetch_generation.wrapping_add(1);
        self.usage_loading = false;
        self.usage_result = None;
    }

    /// 1. `cancelSubmenuClose`
    pub fn cancel_submenu_close(&mut self) {
        self.submenu_close_timer_ms = None;
    }

    /// 2. `scheduleSubmenuClose`
    pub fn schedule_submenu_close(&mut self) -> bool {
        self.cancel_submenu_close();
        if !self.should_schedule_submenu_close() {
            return false;
        }
        self.submenu_close_timer_ms = Some(SUBMENU_CLOSE_DELAY_MS);
        true
    }

    /// 3. `chooseColorScheme`
    pub fn choose_color_scheme(&self, host: &mut dyn UserMenuHost, scheme: ColorScheme) {
        host.set_color_scheme(scheme);
        host.track(
            "settings_changed",
            serde_json::json!({
                "key": "theme",
                "value": scheme.as_str(),
                "source_panel": "user_menu",
            }),
        );
    }

    /// 4. `chooseLanguage`
    pub fn choose_language(&self, host: &mut dyn UserMenuHost, code: &str) {
        if host.current_locale() != code {
            host.set_locale(code);
            host.track(
                "settings_changed",
                serde_json::json!({
                    "key": "language",
                    "value": code,
                    "source_panel": "user_menu",
                }),
            );
        }
    }

    /// 5. `clearWorkspaceSearch`
    pub fn clear_workspace_search(&mut self, host: &mut dyn UserMenuHost) {
        self.workspace_query.clear();
        host.focus_workspace_search();
    }

    /// 6. `loadUsage`
    pub fn load_usage(&mut self, host: &mut dyn UserMenuHost) {
        let generation = self.start_usage_fetch();
        let result = host.get_usage();
        if generation == self.usage_fetch_generation {
            self.usage_result = Some(result);
            self.usage_loading = false;
        }
    }

    /// 7. `onDocKeydown`
    pub fn on_doc_keydown(&mut self, host: &mut dyn UserMenuHost, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        if self.open_submenu == Some(UserSubmenuTarget::Workspaces) {
            self.close_workspaces_submenu();
            host.focus_row(UserSubmenuTarget::Workspaces);
        } else {
            self.close_menu();
        }
        true
    }

    /// 8. `onDocMousedown`
    pub fn on_doc_mousedown(&mut self, inside_menu: bool, inside_trigger: bool, inside_submenu: bool) -> bool {
        if inside_menu || inside_trigger || inside_submenu {
            return false;
        }
        self.close_menu();
        true
    }

    /// 9. `onLogin`
    pub fn on_login(&mut self, host: &mut dyn UserMenuHost) {
        self.close_menu();
        host.emit_login();
    }

    /// 10. `onLogout`
    pub fn on_logout(&mut self, host: &mut dyn UserMenuHost) -> bool {
        self.close_menu();
        let title = host.translate("sidebar.logoutConfirmTitle", None);
        let message = host.translate("sidebar.logoutConfirmMessage", None);
        if host.confirm_logout(&title, &message) {
            host.logout();
            true
        } else {
            false
        }
    }

    /// 11. `onOpenSettings`
    pub fn on_open_settings(&mut self, host: &mut dyn UserMenuHost) {
        self.close_menu();
        host.emit_open_settings();
    }

    /// 12. `onParentRowKeydown`
    pub fn on_parent_row_keydown(&mut self, host: &mut dyn UserMenuHost, key: &str, target: UserSubmenuTarget) -> bool {
        if !matches!(key, "Enter" | " " | "ArrowRight") {
            return false;
        }
        self.open_submenu_for(target);
        if target == UserSubmenuTarget::Workspaces {
            host.focus_workspace_search();
        }
        true
    }

    /// 13. `onSelectWorkspace`
    pub fn on_select_workspace(&mut self, host: &mut dyn UserMenuHost, ws: &ManagedWorkspaceItem) -> bool {
        if ws.disabled || self.switching_key.is_some() {
            return false;
        }
        if ws.current {
            self.close_menu();
            return true;
        }
        self.switching_key = Some(ws.key.clone());
        let outcome = host.switch_managed_workspace(ws.kind, ws.business_id.as_deref(), &ws.name);
        self.switching_key = None;
        match outcome {
            WorkspaceSwitchOutcome::Ok { warning } => {
                self.usage_result = None;
                self.close_menu();
                let toast_title = host.translate("account.switchSuccessToast", Some(&ws.name));
                host.toast("success", "bottom-right", &toast_title);
                if let Some(w) = warning {
                    host.notify_warning(&w);
                }
                true
            }
            failed @ WorkspaceSwitchOutcome::Failed { .. } => {
                host.show_workspace_switch_failure(&failed);
                false
            }
        }
    }

    /// 14. `onSubmenuFocusOut`
    pub fn on_submenu_focus_out(&mut self, target_in_submenu: bool, related_in_submenu: bool) -> bool {
        if !target_in_submenu || related_in_submenu {
            return false;
        }
        self.schedule_submenu_close()
    }

    /// 15. `onUpgrade`
    pub fn on_upgrade(&mut self, host: &mut dyn UserMenuHost) {
        self.close_menu();
        host.open_upgrade();
        host.track("upgrade_clicked", serde_json::json!({}));
    }

    /// 16. `onWorkspacesSubmenuKeydown`
    pub fn on_workspaces_submenu_keydown(&mut self, host: &mut dyn UserMenuHost, key: &str, shift_key: bool) -> bool {
        if key == "ArrowLeft" {
            if host.active_input_has_value() {
                return false;
            }
            self.close_workspaces_submenu();
            host.focus_row(UserSubmenuTarget::Workspaces);
            return true;
        }
        if key == "Tab" {
            return false;
        }
        host.focus_menu_container_item(key, shift_key)
    }

    /// 17. `positionMenu`
    pub fn position_menu(&mut self, trigger: Rect, menu_height: f64, viewport_height: f64) -> MenuPlacement {
        let placement = position_user_menu(trigger, menu_height, viewport_height);
        self.menu_style = MenuStyle {
            left: placement.left,
            width: placement.width,
            top: placement.top,
            bottom: placement.bottom,
            transform_origin: placement.transform_origin,
            pop_shift: placement.pop_shift,
        };
        placement
    }

    /// 18. `positionSubmenu`
    pub fn position_submenu(
        &mut self,
        submenu_width: f64,
        submenu_height: f64,
        menu: Rect,
        row_top: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<SubmenuPlacement> {
        let _target = self.open_submenu?;
        let placed = crate::packages::app_core::src::lib::submenu_placement::resolve_submenu_placement(
            submenu_width,
            menu.left,
            menu.right,
            viewport_width,
            USER_MENU_GAP_PX,
            USER_MENU_MARGIN_PX,
        );
        let top = row_top
            .min(viewport_height - submenu_height - USER_MENU_MARGIN_PX)
            .max(USER_MENU_MARGIN_PX);
        let placement = SubmenuPlacement {
            top: top.round() as i64,
            left: placed.left.round() as i64,
            max_width: placed.max_width.round() as i64,
            flipped: placed.flipped,
            transform_origin: if placed.flipped { "top right" } else { "top left" },
        };
        self.submenu_style = SubmenuStyle {
            top: placement.top,
            left: placement.left,
            max_width: placement.max_width,
            flipped: placement.flipped,
            transform_origin: placement.transform_origin,
        };
        Some(placement)
    }

    /// 19. `resetHint`
    pub fn reset_hint(&self, reset_at: Option<&str>, host: &dyn UserMenuHost) -> String {
        let Some(reset_at) = reset_at else {
            return String::new();
        };
        crate::packages::app_core::src::lib::plan_usage::formatResetAt(
            reset_at,
            &|key, _params| host.translate(key, None),
        )
    }

    /// 20. `setRowRef`
    pub fn set_row_ref(&mut self, target: UserSubmenuTarget, element_id: Option<String>) {
        match element_id {
            Some(id) => {
                self.row_refs.insert(target.as_str(), id);
            }
            None => {
                self.row_refs.remove(target.as_str());
            }
        }
    }

    /// 21. `syncMenuBox`
    pub fn sync_menu_box(&mut self, trigger: Rect) {
        self.open_submenu = None;
        self.menu_style.left = trigger.left.round() as i64;
        self.menu_style.width = trigger.width.round() as i64;
    }

    /// 22. `workspaceSubtitle`
    pub fn workspace_subtitle(&self, ws: &ManagedWorkspaceItem, host: &dyn UserMenuHost) -> String {
        host.translate(workspace_subtitle_key(ws), None)
    }
}

pub fn workspace_subtitle(ws: &ManagedWorkspaceItem, host: &dyn UserMenuHost) -> String {
    host.translate(workspace_subtitle_key(ws), None)
}

pub fn reset_hint(reset_at: Option<&str>, host: &dyn UserMenuHost) -> String {
    let Some(reset_at) = reset_at else {
        return String::new();
    };
    crate::packages::app_core::src::lib::plan_usage::formatResetAt(
        reset_at,
        &|key, _params| host.translate(key, None),
    )
}

pub fn user_menu_el(
    state: &UserMenuState,
    workspaces: &[ManagedWorkspaceItem],
    recent_keys: &[String],
    membership: &str,
    signed_in: bool,
    rc_mode: bool,
) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !state.menu_open {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let part = partition_managed_workspaces(workspaces, recent_keys);
    let mut panel = div()
        .w(px(260.0))
        .p(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(4.0));
    for ws in &part.primary {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(if ws.current { th.accent_soft } else { th.bg })
                .text_xs()
                .text_color(if ws.disabled { th.faint } else { th.text })
                .child(format!("{} · {}", workspace_initial(&ws.name), ws.name)),
        );
    }
    if !part.overflow.is_empty() {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_xs()
                .text_color(th.muted)
                .child(format!("+{} workspaces", part.overflow.len())),
        );
    }
    if should_show_usage_row(membership) {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_xs()
                .text_color(th.text)
                .child(if state.usage_loading { "Usage…" } else { "Usage" }),
        );
    }
    if should_show_upgrade(membership, false) {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_xs()
                .text_color(th.accent)
                .child("Upgrade"),
        );
    }
    if should_show_logout(signed_in, rc_mode) {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_xs()
                .text_color(th.danger)
                .child("Log out"),
        );
    }
    panel.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(key: &str, name: &str, kind: ManagedWorkspaceKind, current: bool, disabled: bool) -> ManagedWorkspaceItem {
        ManagedWorkspaceItem {
            key: key.into(),
            kind,
            business_id: if kind == ManagedWorkspaceKind::Business { Some(key.into()) } else { None },
            name: name.into(),
            current,
            disabled,
        }
    }

    #[core::prelude::v1::test]
    fn usage_responses_are_scoped_to_current_workspace_and_request() {
        let mut state = UserMenuState::default();
        let old = state.start_usage_fetch();
        state.invalidate_usage();
        assert!(!state.receive_usage(old, UsageFetchResult::Ok(json!({"quota": {"usages": {}}}))));
        assert_eq!(state.usage_result, None);
        let current = state.start_usage_fetch();
        assert!(!state.receive_usage(old, UsageFetchResult::Error("late".into())));
        assert!(state.usage_loading);
        let quota = json!({"quota": {"usages": {"limit5h": {"usedRatio": 0.456}}}});
        assert!(state.receive_usage(current, UsageFetchResult::Ok(quota.clone())));
        assert!(!state.usage_loading);
        let rows = crate::packages::app_core::src::lib::plan_usage::quotaUsageRows(&quota["quota"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(crate::packages::app_core::src::lib::plan_usage::usagePercent(rows[0].entry["usedRatio"].as_f64().unwrap()), 46);
        assert!(!state.receive_usage(current, UsageFetchResult::Error("duplicate".into())));
        let retry = state.start_usage_fetch();
        assert!(state.receive_usage(retry, UsageFetchResult::Error("offline".into())));
        assert_eq!(state.usage_result, Some(UsageFetchResult::Error("offline".into())));
    }

    #[core::prelude::v1::test]
    fn partitions_and_filters_workspaces() {
        let all = vec![
            ws("p", "Personal", ManagedWorkspaceKind::Personal, false, false),
            ws("b1", "Alpha", ManagedWorkspaceKind::Business, false, false),
            ws("b2", "Beta", ManagedWorkspaceKind::Business, true, false),
            ws("b3", "Gamma", ManagedWorkspaceKind::Business, false, true),
            ws("b4", "Delta", ManagedWorkspaceKind::Business, false, false),
        ];
        let part = partition_managed_workspaces(&all, &["b4".into(), "b1".into()]);
        let primary_keys: Vec<&str> = part.primary.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(primary_keys, vec!["b2", "b4", "b1"]);
        let overflow_keys: Vec<&str> = part.overflow.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(overflow_keys, vec!["p", "b3"]);
        assert!(is_switching_overflow_workspace(Some("b3"), &part.overflow));
        assert!(!is_switching_overflow_workspace(Some("b2"), &part.overflow));

        let filtered = filter_overflow_workspaces(&part.overflow, "gam", |w| w.name.clone());
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].key, "b3");
        assert_eq!(workspace_initial("  alpha"), "A");
        assert_eq!(workspace_initial(""), "W");
    }

    #[core::prelude::v1::test]
    fn positions_menu_and_submenu_and_handles_escape() {
        let low_trigger = Rect { left: 10.0, top: 600.0, right: 210.0, bottom: 640.0, width: 200.0 };
        let up = position_user_menu(low_trigger, 200.0, 720.0);
        assert_eq!(up.bottom, Some(124));
        assert_eq!(up.transform_origin, "bottom left");

        let high_trigger = Rect { left: 10.0, top: 20.0, right: 210.0, bottom: 60.0, width: 200.0 };
        let down = position_user_menu(high_trigger, 200.0, 720.0);
        assert_eq!(down.top, Some(64));
        assert_eq!(down.transform_origin, "top left");

        let menu = Rect { left: 400.0, top: 100.0, right: 600.0, bottom: 400.0, width: 200.0 };
        let sub_flipped = position_user_submenu(220.0, 180.0, menu, 120.0, 640.0, 500.0);
        assert!(sub_flipped.flipped);
        assert_eq!(sub_flipped.transform_origin, "top right");

        let mut state = UserMenuState::default();
        assert!(state.toggle_menu());
        state.open_submenu_for(UserSubmenuTarget::Workspaces);
        state.workspace_query = "abc".into();
        state.switching_key = Some("b3".into());
        assert!(!state.should_schedule_submenu_close());
        state.handle_escape();
        assert!(state.menu_open);
        assert_eq!(state.open_submenu, None);
        assert!(state.workspace_query.is_empty());
        state.handle_escape();
        assert!(!state.menu_open);

        let g1 = state.start_usage_fetch();
        let g2 = state.start_usage_fetch();
        assert!(!state.finish_usage_fetch(g1));
        assert!(state.usage_loading);
        assert!(state.finish_usage_fetch(g2));
        assert!(!state.usage_loading);
    }
}
