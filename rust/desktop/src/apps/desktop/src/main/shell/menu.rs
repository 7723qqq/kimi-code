//! Port of `apps/desktop/src/main/shell/menu.ts` (903 lines).
//!
//! The Electron `MenuItemConstructorOptions` tree becomes [`MenuItem`], the
//! template builders are pure, and the Electron-bound parts (dispatching,
//! dialogs, popup) sit behind small host traits or return decision values.
//! `TrayLocale` is the crate's [`Locale`] and `WindowsMenuId` is the crate's
//! [`WINDOWS_MENU_IDS`].
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_client::src::composables::useUpdateStatus::UpdateCheckResult;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "apps/desktop/src/main/shell/menu.ts";
pub const TS_LINES: usize = 903;

pub const TS_FUNCTIONS: &[&str] = &["setMenuShortcuts", "setMenuSuspended", "onTerminalMenuFocus", "setTerminalMenuFocus", "getTerminalMenuFocus", "bindingToAccelerator", "menuTemplate", "windowsMenuTemplate", "normalizeMenuPopupPoint", "popupWindowsMenu", "buildMenu", "setMenuLocale"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MenuSuspension", "type"),
    ("setMenuShortcuts", "function"),
    ("setMenuSuspended", "function"),
    ("onTerminalMenuFocus", "function"),
    ("setTerminalMenuFocus", "function"),
    ("getTerminalMenuFocus", "function"),
    ("bindingToAccelerator", "function"),
    ("menuTemplate", "function"),
    ("windowsMenuTemplate", "function"),
    ("normalizeMenuPopupPoint", "function"),
    ("popupWindowsMenu", "function"),
    ("buildMenu", "function"),
    ("setMenuLocale", "function"),
];

// ---------------------------------------------------------------------------
// MenuStrings
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuStrings {
    pub window: String,
    pub closeWindow: String,
    pub closeTab: String,
    pub file: String,
    pub edit: String,
    pub undo: String,
    pub redo: String,
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub pasteAndMatchStyle: String,
    pub delete: String,
    pub selectAll: String,
    pub substitutions: String,
    pub speech: String,
    pub view: String,
    pub newChat: String,
    pub newBrowserTab: String,
    pub browserAddress: String,
    pub reloadPage: String,
    pub forceReload: String,
    pub toggleDevTools: String,
    pub resetZoom: String,
    pub zoomIn: String,
    pub zoomOut: String,
    pub togglefullscreen: String,
    pub openFolder: String,
    pub toggleTerminal: String,
    pub newTerminalTab: String,
    pub aboutApp: String,
    pub services: String,
    pub hideApp: String,
    pub hideOthers: String,
    pub showAll: String,
    pub quitApp: String,
    pub settings: String,
    pub checkForUpdates: String,
    pub retryConnection: String,
    pub updateCheckTitle: String,
    pub updateLatest: String,
    pub updateUnsupported: String,
    pub updateFailed: String,
    pub updateCheckTimedOut: String,
    pub ok: String,
    pub help: String,
    pub documentation: String,
    pub feedback: String,
    pub console: String,
    pub performanceTrace: String,
    pub stopPerformanceTrace: String,
    pub traceFailed: String,
    pub traceKeptAt: String,
    pub exportDiagnostics: String,
    pub openLogsFolder: String,
}

fn menu_strings_zh() -> MenuStrings {
    MenuStrings {
        window: "窗口".into(),
        closeWindow: "关闭窗口".into(),
        closeTab: "关闭标签页".into(),
        file: "文件".into(),
        edit: "编辑".into(),
        undo: "撤销".into(),
        redo: "重做".into(),
        cut: "剪切".into(),
        copy: "拷贝".into(),
        paste: "粘贴".into(),
        pasteAndMatchStyle: "粘贴并匹配样式".into(),
        delete: "删除".into(),
        selectAll: "全选".into(),
        substitutions: "替换".into(),
        speech: "语音".into(),
        view: "视图".into(),
        newChat: "新建会话".into(),
        newBrowserTab: "新建网页标签页".into(),
        browserAddress: "转到地址栏".into(),
        reloadPage: "刷新".into(),
        forceReload: "强制刷新".into(),
        toggleDevTools: "开发者工具".into(),
        resetZoom: "实际大小".into(),
        zoomIn: "放大".into(),
        zoomOut: "缩小".into(),
        togglefullscreen: "切换全屏".into(),
        openFolder: "打开文件夹…".into(),
        toggleTerminal: "切换终端".into(),
        newTerminalTab: "新建终端".into(),
        aboutApp: "关于 Kimi Code".into(),
        services: "服务".into(),
        hideApp: "隐藏 Kimi Code".into(),
        hideOthers: "隐藏其他".into(),
        showAll: "全部显示".into(),
        quitApp: "退出 Kimi Code".into(),
        settings: "设置…".into(),
        checkForUpdates: "检查更新…".into(),
        retryConnection: "重试连接".into(),
        updateCheckTitle: "检查更新".into(),
        updateLatest: "当前已是最新版本。".into(),
        updateUnsupported: "开发版本不支持检查更新。".into(),
        updateFailed: "检查更新失败:{message}".into(),
        updateCheckTimedOut: "检查更新超时,请检查网络后重试。".into(),
        ok: "好".into(),
        help: "帮助".into(),
        documentation: "使用文档".into(),
        feedback: "反馈".into(),
        console: "控制台".into(),
        performanceTrace: "性能录制".into(),
        stopPerformanceTrace: "停止性能录制".into(),
        traceFailed: "性能录制失败:{message}".into(),
        traceKeptAt: "录制文件已保留在 {path}".into(),
        exportDiagnostics: "导出诊断信息…".into(),
        openLogsFolder: "打开日志文件夹".into(),
    }
}

fn menu_strings_en() -> MenuStrings {
    MenuStrings {
        window: "Window".into(),
        closeWindow: "Close Window".into(),
        closeTab: "Close Tab".into(),
        file: "File".into(),
        edit: "Edit".into(),
        undo: "Undo".into(),
        redo: "Redo".into(),
        cut: "Cut".into(),
        copy: "Copy".into(),
        paste: "Paste".into(),
        pasteAndMatchStyle: "Paste and Match Style".into(),
        delete: "Delete".into(),
        selectAll: "Select All".into(),
        substitutions: "Substitutions".into(),
        speech: "Speech".into(),
        view: "View".into(),
        newChat: "New Session".into(),
        newBrowserTab: "New Browser Tab".into(),
        browserAddress: "Focus Browser Address".into(),
        reloadPage: "Reload Page".into(),
        forceReload: "Force Reload".into(),
        toggleDevTools: "Toggle Developer Tools".into(),
        resetZoom: "Actual Size".into(),
        zoomIn: "Zoom In".into(),
        zoomOut: "Zoom Out".into(),
        togglefullscreen: "Toggle Full Screen".into(),
        openFolder: "Open Folder…".into(),
        toggleTerminal: "Toggle Terminal".into(),
        newTerminalTab: "New Terminal Tab".into(),
        aboutApp: "About Kimi Code".into(),
        services: "Services".into(),
        hideApp: "Hide Kimi Code".into(),
        hideOthers: "Hide Others".into(),
        showAll: "Show All".into(),
        quitApp: "Quit Kimi Code".into(),
        settings: "Settings…".into(),
        checkForUpdates: "Check for Updates…".into(),
        retryConnection: "Retry Connection".into(),
        updateCheckTitle: "Check for Updates".into(),
        updateLatest: "You're on the latest version.".into(),
        updateUnsupported: "Update checks are unavailable in development builds.".into(),
        updateFailed: "Update check failed: {message}".into(),
        updateCheckTimedOut: "The update check timed out. Check your network and try again.".into(),
        ok: "OK".into(),
        help: "Help".into(),
        documentation: "Documentation".into(),
        feedback: "Feedback".into(),
        console: "Console".into(),
        performanceTrace: "Performance Trace".into(),
        stopPerformanceTrace: "Stop Performance Trace".into(),
        traceFailed: "Performance trace failed: {message}".into(),
        traceKeptAt: "Trace file kept at {path}".into(),
        exportDiagnostics: "Export Diagnostics…".into(),
        openLogsFolder: "Open Logs Folder".into(),
    }
}

/// `MENU_STRINGS: Record<TrayLocale, MenuStrings>`.
pub fn menu_strings(locale: Locale) -> MenuStrings {
    match locale {
        Locale::Zh => menu_strings_zh(),
        Locale::En => menu_strings_en(),
    }
}

/// A JS `.replace('{placeholder}', value)` for a template with one placeholder.
fn fill_placeholder(template: &str, placeholder: &str, value: &str) -> String {
    template.replace(placeholder, value)
}

// ---------------------------------------------------------------------------
// Help links
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelpLinks {
    pub docs: String,
    pub console: String,
}

/// `HELP_MENU_REGION_BUDGET_MS`.
pub const HELP_MENU_REGION_BUDGET_MS: u64 = 2_000;

/// `helpLinks()` for a known region: `${siteBase}/code/docs/` and
/// `${siteBase}/code/console?from=kimi_code_desktop`.
pub fn help_links_for(region: ServerRegion) -> HelpLinks {
    let site_base = server_region_profile(region).site_base;
    HelpLinks {
        docs: format!("{site_base}/code/docs/"),
        console: format!("{site_base}/code/console?from=kimi_code_desktop"),
    }
}

/// `helpLinks()` against the cached region.
pub fn help_links() -> HelpLinks {
    help_links_for(get_server_region())
}

// ---------------------------------------------------------------------------
// Platform / title bar
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Darwin,
    Win32,
    Linux,
}

impl Default for Platform {
    fn default() -> Self {
        Self::Linux
    }
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Darwin => "darwin",
            Self::Win32 => "win32",
            Self::Linux => "linux",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "darwin" => Self::Darwin,
            "win32" => Self::Win32,
            _ => Self::Linux,
        }
    }
}

pub fn platform_current() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Darwin
    } else if cfg!(windows) {
        Platform::Win32
    } else {
        Platform::Linux
    }
}

/// main-window.ts `usesCustomTitleBar`: win32, or linux without the native
/// title bar.
pub fn uses_custom_title_bar(platform: Platform, linux_native_title_bar: bool) -> bool {
    platform == Platform::Win32 || (platform == Platform::Linux && !linux_native_title_bar)
}

/// main-window.ts `devToolsMode`: docked right only on a Linux custom title bar.
pub fn dev_tools_mode(platform: Platform, linux_native_title_bar: bool) -> &'static str {
    if platform == Platform::Linux && uses_custom_title_bar(platform, linux_native_title_bar) {
        "right"
    } else {
        "detach"
    }
}

/// ui-state.ts `isLinuxNativeTitleBar`: `loadUiState(file).linuxNativeTitleBar
/// === true`; a missing or unparsable file reads as `{}`.
pub fn is_linux_native_title_bar_in(value: &Value) -> bool {
    value.as_object().and_then(|record| record.get("linuxNativeTitleBar")) == Some(&Value::Bool(true))
}

/// `isLinuxNativeTitleBar(file?)` on the desktop ui-state file.
pub fn is_linux_native_title_bar() -> bool {
    is_linux_native_title_bar_in(&read_ui_state_value())
}

// ---------------------------------------------------------------------------
// Menu locale
// ---------------------------------------------------------------------------

/// The menu locale override (`let menuLocale: TrayLocale | null = null`).
fn menu_locale_cell() -> &'static std::sync::Mutex<Option<Locale>> {
    static CELL: OnceLock<std::sync::Mutex<Option<Locale>>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(None))
}

fn menu_locale() -> Option<Locale> {
    *menu_locale_cell().lock().unwrap_or_else(|error| error.into_inner())
}

fn set_menu_locale_cell(locale: Option<Locale>) {
    *menu_locale_cell().lock().unwrap_or_else(|error| error.into_inner()) = locale;
}

/// `effectiveMenuLocale` with `app.getLocale()` as input: anything starting
/// with `zh` (lowercased) is Chinese, else English; a read failure is English.
pub fn effective_menu_locale_with(menu_locale: Option<Locale>, app_locale: Option<&str>) -> Locale {
    if let Some(locale) = menu_locale {
        return locale;
    }
    match app_locale {
        Some(value) if value.to_lowercase().starts_with("zh") => Locale::Zh,
        _ => Locale::En,
    }
}

/// `effectiveMenuLocale` against the override and `app.getLocale()`.
pub fn effective_menu_locale(app_locale: Option<&str>) -> Locale {
    effective_menu_locale_with(menu_locale(), app_locale)
}

/// `setMenuLocale(locale)`: sets the override and rebuilds only on change.
pub fn set_menu_locale(locale: Locale, rebuild: &mut dyn FnMut()) {
    if menu_locale() == Some(locale) {
        return;
    }
    set_menu_locale_cell(Some(locale));
    rebuild();
}

// ---------------------------------------------------------------------------
// Shortcut bindings
// ---------------------------------------------------------------------------

/// `MENU_SHORTCUT_DEFAULTS`.
pub const MENU_SHORTCUT_DEFAULTS: &[(&str, &str)] = &[
    ("openSettings", "mod+,"),
    ("newSession", "mod+n"),
    ("closeSessionView", "mod+w"),
    ("openFolder", "mod+o"),
    ("toggleTerminal", "ctrl+`"),
];

/// `menuShortcutOverrides` (`Record<string, string | null>`).
fn shortcut_overrides_cell() -> &'static std::sync::Mutex<BTreeMap<String, Option<String>>> {
    static CELL: OnceLock<std::sync::Mutex<BTreeMap<String, Option<String>>>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

pub fn menu_shortcut_overrides() -> BTreeMap<String, Option<String>> {
    shortcut_overrides_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// `setMenuShortcuts(bindings)`: replaces the overrides and rebuilds.
pub fn set_menu_shortcuts(bindings: BTreeMap<String, Option<String>>, rebuild: &mut dyn FnMut()) {
    *shortcut_overrides_cell().lock().unwrap_or_else(|error| error.into_inner()) = bindings;
    rebuild();
}

/// `menuBinding(overrides, id)`: an override (including `null`) wins over the
/// default.
pub fn menu_binding(overrides: &BTreeMap<String, Option<String>>, id: &str) -> Option<String> {
    if let Some(value) = overrides.get(id) {
        return value.clone();
    }
    MENU_SHORTCUT_DEFAULTS
        .iter()
        .find(|(default_id, _)| *default_id == id)
        .map(|(_, binding)| binding.to_string())
}

/// `menuBinding(overrides, id)` flattened to the table's `(id, binding)` pairs
/// for a given override set.
pub fn menu_shortcuts_for(overrides: &BTreeMap<String, Option<String>>) -> Vec<(&'static str, Option<String>)> {
    MENU_SHORTCUT_DEFAULTS
        .iter()
        .map(|(id, _)| (*id, menu_binding(overrides, id)))
        .collect()
}

// ---------------------------------------------------------------------------
// Menu suspension
// ---------------------------------------------------------------------------

/// `export type MenuSuspension = 'recording' | 'terminal' | false`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSuspension {
    None,
    Recording,
    Terminal,
}

impl Default for MenuSuspension {
    fn default() -> Self {
        Self::None
    }
}

impl MenuSuspension {
    pub fn as_value(self) -> Value {
        match self {
            Self::None => Value::Bool(false),
            Self::Recording => Value::String("recording".into()),
            Self::Terminal => Value::String("terminal".into()),
        }
    }
}

fn recording_suspended_cell() -> &'static std::sync::Mutex<bool> {
    static CELL: OnceLock<std::sync::Mutex<bool>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(false))
}

fn terminal_focused_cell() -> &'static std::sync::Mutex<bool> {
    static CELL: OnceLock<std::sync::Mutex<bool>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(false))
}

type TerminalFocusListener = Box<dyn FnMut(bool) + Send>;

fn terminal_focus_listener_cell() -> &'static std::sync::Mutex<Option<TerminalFocusListener>> {
    static CELL: OnceLock<std::sync::Mutex<Option<TerminalFocusListener>>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(None))
}

/// `currentSuspension`: recording wins over terminal focus.
pub fn current_suspension() -> MenuSuspension {
    if *recording_suspended_cell().lock().unwrap_or_else(|error| error.into_inner()) {
        MenuSuspension::Recording
    } else if *terminal_focused_cell().lock().unwrap_or_else(|error| error.into_inner()) {
        MenuSuspension::Terminal
    } else {
        MenuSuspension::None
    }
}

/// `setMenuSuspended(suspended)`: rebuilds only on change.
pub fn set_menu_suspended(suspended: bool, rebuild: &mut dyn FnMut()) {
    {
        let mut cell = recording_suspended_cell().lock().unwrap_or_else(|error| error.into_inner());
        if suspended == *cell {
            return;
        }
        *cell = suspended;
    }
    rebuild();
}

/// `onTerminalMenuFocus(listener)`: replaces the single listener.
pub fn on_terminal_menu_focus(listener: TerminalFocusListener) {
    *terminal_focus_listener_cell().lock().unwrap_or_else(|error| error.into_inner()) = Some(listener);
}

/// `setTerminalMenuFocus(focused)`: rebuilds and notifies on change.
pub fn set_terminal_menu_focus(focused: bool, rebuild: &mut dyn FnMut()) {
    {
        let mut cell = terminal_focused_cell().lock().unwrap_or_else(|error| error.into_inner());
        if focused == *cell {
            return;
        }
        *cell = focused;
    }
    rebuild();
    // Take the listener out while it runs so it may call back into this module.
    let mut listener = terminal_focus_listener_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    if let Some(listener) = listener.as_mut() {
        listener(focused);
    }
    *terminal_focus_listener_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = listener;
}

/// `getTerminalMenuFocus`.
pub fn get_terminal_menu_focus() -> bool {
    *terminal_focused_cell().lock().unwrap_or_else(|error| error.into_inner())
}

// ---------------------------------------------------------------------------
// Accelerators
// ---------------------------------------------------------------------------

/// `ACCELERATOR_KEYS` for a token: named keys, `f1`..`f12`, single
/// lowercase-letter/digit keys uppercased, and the punctuation set.
fn accelerator_key(key: &str) -> Option<String> {
    let named = |key: &str| -> Option<String> {
        let named = match key {
            "enter" => Some("Enter"),
            "escape" => Some("Esc"),
            "tab" => Some("Tab"),
            "space" => Some("Space"),
            "backspace" => Some("Backspace"),
            "delete" => Some("Delete"),
            "insert" => Some("Insert"),
            "home" => Some("Home"),
            "end" => Some("End"),
            "pageup" => Some("PageUp"),
            "pagedown" => Some("PageDown"),
            "arrowup" => Some("Up"),
            "arrowdown" => Some("Down"),
            "arrowleft" => Some("Left"),
            "arrowright" => Some("Right"),
            "plus" => Some("Plus"),
            _ => None,
        };
        named.map(str::to_string)
    };
    if let Some(named) = named(key) {
        return Some(named);
    }
    for i in 1..=12u32 {
        if key == format!("f{i}") {
            return Some(format!("F{i}"));
        }
    }
    let chars: Vec<char> = key.chars().collect();
    if chars.len() == 1 && (chars[0].is_ascii_lowercase() || chars[0].is_ascii_digit()) {
        return Some(chars[0].to_ascii_uppercase().to_string());
    }
    if [",", ".", "/", "\\", ";", "[", "]", "-", "=", "`"].contains(&key) {
        return Some(key.to_string());
    }
    None
}

/// `ACCELERATOR_MODS`.
fn accelerator_mod(token: &str) -> Option<&'static str> {
    match token {
        "mod" => Some("CommandOrControl"),
        "ctrl" => Some("Control"),
        "alt" => Some("Alt"),
        "shift" => Some("Shift"),
        _ => None,
    }
}

/// `bindingToAccelerator`: `null`, empty and inexpressible bindings have no
/// accelerator.
pub fn binding_to_accelerator(binding: Option<&str>) -> Option<String> {
    let binding = binding?;
    let tokens: Vec<&str> = binding.split('+').filter(|token| !token.is_empty()).collect();
    if tokens.is_empty() {
        return None;
    }
    let key = tokens[tokens.len() - 1];
    let mut parts: Vec<String> = Vec::new();
    for token in &tokens[..tokens.len() - 1] {
        parts.push(accelerator_mod(token)?.to_string());
    }
    parts.push(accelerator_key(key)?);
    Some(parts.join("+"))
}

// ---------------------------------------------------------------------------
// Menu item tree
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItemType {
    Normal,
    Separator,
}

impl Default for MenuItemType {
    fn default() -> Self {
        Self::Normal
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditingCommand {
    Undo,
    Redo,
    SelectAll,
}

impl EditingCommand {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::SelectAll => "select-all",
        }
    }
}

/// The decision half of a menu item's `click`; the Electron effects are the
/// caller's host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuClick {
    OpenSettings,
    CheckForUpdates,
    RetryConnection,
    CloseSessionView,
    BrowserReload,
    BrowserFocusAddress,
    ToggleDevTools,
    ToggleTerminal,
    NewTerminalTab,
    BrowserNewTab,
    NewChat,
    OpenFolder,
    OpenFeedback,
    HelpDocs,
    HelpConsole,
    PerformanceTrace,
    ExportDiagnostics,
    OpenLogsFolder,
    Editing(EditingCommand),
}

/// One `MenuItemConstructorOptions`. `id` and the other optional fields map to
/// the TS object's optional keys; `item_type` is the reserved-word `type`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    pub id: Option<String>,
    pub label: Option<String>,
    pub role: Option<String>,
    pub item_type: MenuItemType,
    pub accelerator: Option<String>,
    pub registerAccelerator: Option<bool>,
    pub submenu: Option<Vec<MenuItem>>,
    pub click: Option<MenuClick>,
}

impl MenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: Some(label.into()),
            ..Default::default()
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.role = Some(role.into());
        self
    }

    pub fn with_accelerator(mut self, accelerator: Option<String>) -> Self {
        self.accelerator = accelerator;
        self
    }

    pub fn with_click(mut self, click: MenuClick) -> Self {
        self.click = Some(click);
        self
    }

    pub fn with_submenu(mut self, submenu: Vec<MenuItem>) -> Self {
        self.submenu = Some(submenu);
        self
    }

    pub fn separator() -> Self {
        Self {
            item_type: MenuItemType::Separator,
            ..Default::default()
        }
    }

    pub fn is_separator(&self) -> bool {
        self.item_type == MenuItemType::Separator
    }

    /// `MenuItem.getMenuItemById` walks the whole tree.
    pub fn find_by_id(&self, id: &str) -> Option<&MenuItem> {
        if self.id.as_deref() == Some(id) {
            return Some(self);
        }
        self.submenu
            .as_deref()?
            .iter()
            .find_map(|item| item.find_by_id(id))
    }
}

/// `byId(items, id)`: a top-level `items.find` (not recursive).
pub fn find_menu_item_by_id<'a>(items: &'a [MenuItem], id: &str) -> Option<&'a MenuItem> {
    items.iter().find(|item| item.id.as_deref() == Some(id))
}

/// `getMenuItemById` on a top-level menu list: recursive.
pub fn find_menu_item_deep(items: &[MenuItem], id: &str) -> Option<MenuItem> {
    items.iter().find_map(|item| item.find_by_id(id)).cloned()
}

/// `trimSeparators`: drop leading and trailing separators.
pub fn trim_separators(items: &[MenuItem]) -> Vec<MenuItem> {
    let mut result: &[MenuItem] = items;
    while result.first().is_some_and(MenuItem::is_separator) {
        result = &result[1..];
    }
    while result.last().is_some_and(MenuItem::is_separator) {
        result = &result[..result.len() - 1];
    }
    result.to_vec()
}

/// The `silence` map shared by both templates: separators and the edit menu
/// stay, everything else becomes label + silenced submenu. The main template
/// drops the id; the Windows template keeps it.
fn silence(items: &[MenuItem], keep_id: bool) -> Vec<MenuItem> {
    items
        .iter()
        .map(|item| {
            if item.is_separator() || item.id.as_deref() == Some("edit-menu") {
                return item.clone();
            }
            MenuItem {
                id: if keep_id { item.id.clone() } else { None },
                label: item.label.clone(),
                submenu: item.submenu.as_deref().map(|submenu| silence(submenu, keep_id)),
                ..Default::default()
            }
        })
        .collect()
}

/// The `deregister` map shared by both templates. On macOS only role-less
/// Ctrl-only accelerators are deregistered (their accelerator is removed);
/// elsewhere every non-separator item is deregistered and role-less items lose
/// their accelerator.
fn deregister(items: &[MenuItem], is_mac: bool) -> Vec<MenuItem> {
    items
        .iter()
        .map(|item| {
            if item.is_separator() {
                return item.clone();
            }
            let mut next = item.clone();
            next.submenu = item.submenu.as_deref().map(|submenu| deregister(submenu, is_mac));
            if is_mac {
                let accel = item.accelerator.as_deref().unwrap_or("");
                if item.role.is_none() && accel.contains("Control") && !accel.contains("CommandOrControl") {
                    next.registerAccelerator = Some(false);
                    next.accelerator = None;
                }
            } else {
                next.registerAccelerator = Some(false);
                if item.role.is_none() {
                    next.accelerator = None;
                }
            }
            next
        })
        .collect()
}

// ---------------------------------------------------------------------------
// menuTemplate
// ---------------------------------------------------------------------------

/// `menuTemplate(isMac, locale, shortcutOverrides = {}, suspension = false,
/// tracing = false)`.
pub fn menu_template(
    is_mac: bool,
    locale: Locale,
    shortcut_overrides: &BTreeMap<String, Option<String>>,
    suspension: MenuSuspension,
    tracing: bool,
) -> Vec<MenuItem> {
    let strings = menu_strings(locale);
    let accelerator = |id: &str| binding_to_accelerator(menu_binding(shortcut_overrides, id).as_deref());

    let mut app_submenu: Vec<MenuItem> = Vec::new();
    if is_mac {
        app_submenu.push(MenuItem::new(strings.aboutApp.clone()).with_role("about"));
        app_submenu.push(MenuItem::separator());
    }
    app_submenu.push(
        MenuItem::new(strings.settings.clone())
            .with_id("open-settings")
            .with_accelerator(accelerator("openSettings"))
            .with_click(MenuClick::OpenSettings),
    );
    app_submenu.push(
        MenuItem::new(strings.checkForUpdates.clone())
            .with_id("check-for-updates")
            .with_click(MenuClick::CheckForUpdates),
    );
    app_submenu.push(MenuItem::separator());
    app_submenu.push(
        MenuItem::new(strings.retryConnection.clone())
            .with_id("retry-connection")
            .with_click(MenuClick::RetryConnection),
    );
    app_submenu.push(MenuItem::separator());
    if is_mac {
        app_submenu.push(MenuItem::new(strings.services.clone()).with_role("services"));
        app_submenu.push(MenuItem::separator());
        app_submenu.push(MenuItem::new(strings.hideApp.clone()).with_role("hide"));
        app_submenu.push(MenuItem::new(strings.hideOthers.clone()).with_role("hideOthers"));
        app_submenu.push(MenuItem::new(strings.showAll.clone()).with_role("unhide"));
        app_submenu.push(MenuItem::separator());
    }
    app_submenu.push(MenuItem::new(strings.quitApp.clone()).with_role("quit"));
    let app_menu = MenuItem::new("Kimi Code").with_submenu(app_submenu);

    let file_menu = MenuItem::new(strings.file.clone()).with_submenu(vec![
        MenuItem::new(strings.newTerminalTab.clone())
            .with_id("new-terminal-tab")
            .with_click(MenuClick::NewTerminalTab),
        MenuItem::new(strings.newBrowserTab.clone())
            .with_id("browser-new-tab")
            .with_accelerator(Some("CommandOrControl+T".to_string()))
            .with_click(MenuClick::BrowserNewTab),
        MenuItem::new(strings.newChat.clone())
            .with_id("new-chat")
            .with_accelerator(accelerator("newSession"))
            .with_click(MenuClick::NewChat),
        MenuItem::separator(),
        MenuItem::new(strings.openFolder.clone())
            .with_id("open-folder")
            .with_accelerator(accelerator("openFolder"))
            .with_click(MenuClick::OpenFolder),
        MenuItem::separator(),
        MenuItem::new(strings.closeWindow.clone())
            .with_id("close-session-view")
            .with_accelerator(accelerator("closeSessionView"))
            .with_click(MenuClick::CloseSessionView),
    ]);

    let view_menu = MenuItem::new(strings.view.clone()).with_submenu(vec![
        MenuItem::new(strings.reloadPage.clone())
            .with_id("browser-reload")
            .with_accelerator(Some("CommandOrControl+R".to_string()))
            .with_click(MenuClick::BrowserReload),
        MenuItem::new(strings.browserAddress.clone())
            .with_id("browser-focus-address")
            .with_accelerator(Some("CommandOrControl+L".to_string()))
            .with_click(MenuClick::BrowserFocusAddress),
        MenuItem::new(strings.forceReload.clone()).with_role("forceReload"),
        MenuItem::new(strings.toggleDevTools.clone())
            .with_id("toggle-dev-tools")
            .with_accelerator(Some(if is_mac {
                "Alt+Command+I".to_string()
            } else {
                "Ctrl+Shift+I".to_string()
            }))
            .with_click(MenuClick::ToggleDevTools),
        MenuItem::separator(),
        MenuItem::new(strings.resetZoom.clone()).with_role("resetZoom"),
        MenuItem::new(strings.zoomIn.clone()).with_role("zoomIn"),
        MenuItem::new(strings.zoomOut.clone()).with_role("zoomOut"),
        MenuItem::separator(),
        MenuItem::new(strings.toggleTerminal.clone())
            .with_id("toggle-terminal")
            .with_accelerator(accelerator("toggleTerminal"))
            .with_click(MenuClick::ToggleTerminal),
        MenuItem::separator(),
        MenuItem::new(strings.togglefullscreen.clone()).with_role("togglefullscreen"),
    ]);

    let window_menu = if is_mac {
        MenuItem::new(strings.window.clone()).with_submenu(vec![
            MenuItem::default().with_role("minimize"),
            MenuItem::default().with_role("zoom"),
            MenuItem::separator(),
            MenuItem::default().with_role("front"),
        ])
    } else {
        MenuItem::new(strings.window.clone()).with_submenu(vec![
            MenuItem::default().with_role("minimize"),
            MenuItem::default().with_role("zoom"),
        ])
    };

    let mut edit_submenu = vec![
        MenuItem::new(strings.undo.clone())
            .with_id("undo")
            .with_accelerator(Some("CommandOrControl+Z".to_string()))
            .with_click(MenuClick::Editing(EditingCommand::Undo)),
        MenuItem::new(strings.redo.clone())
            .with_id("redo")
            .with_accelerator(Some(if is_mac {
                "Shift+CommandOrControl+Z".to_string()
            } else {
                "Control+Y".to_string()
            }))
            .with_click(MenuClick::Editing(EditingCommand::Redo)),
        MenuItem::separator(),
        MenuItem::new(strings.cut.clone()).with_role("cut"),
        MenuItem::new(strings.copy.clone()).with_role("copy"),
        MenuItem::new(strings.paste.clone()).with_role("paste"),
    ];
    if is_mac {
        edit_submenu.push(MenuItem::new(strings.pasteAndMatchStyle.clone()).with_role("pasteAndMatchStyle"));
    }
    edit_submenu.push(MenuItem::new(strings.delete.clone()).with_role("delete"));
    if !is_mac {
        edit_submenu.push(MenuItem::separator());
    }
    edit_submenu.push(
        MenuItem::new(strings.selectAll.clone())
            .with_id("select-all")
            .with_accelerator(Some("CommandOrControl+A".to_string()))
            .with_click(MenuClick::Editing(EditingCommand::SelectAll)),
    );
    if is_mac {
        edit_submenu.push(MenuItem::separator());
        edit_submenu.push(MenuItem::new(strings.substitutions.clone()).with_submenu(vec![
            MenuItem::default().with_role("showSubstitutions"),
            MenuItem::separator(),
            MenuItem::default().with_role("toggleSmartQuotes"),
            MenuItem::default().with_role("toggleSmartDashes"),
            MenuItem::default().with_role("toggleTextReplacement"),
        ]));
        edit_submenu.push(MenuItem::new(strings.speech.clone()).with_submenu(vec![
            MenuItem::default().with_role("startSpeaking"),
            MenuItem::default().with_role("stopSpeaking"),
        ]));
    }
    let edit_menu = MenuItem::new(strings.edit.clone())
        .with_id("edit-menu")
        .with_submenu(edit_submenu);

    let help_menu = MenuItem::new(strings.help.clone()).with_submenu(vec![
        MenuItem::new(strings.documentation.clone())
            .with_id("help-docs")
            .with_click(MenuClick::HelpDocs),
        MenuItem::new(strings.feedback.clone())
            .with_id("open-feedback")
            .with_click(MenuClick::OpenFeedback),
        MenuItem::new(strings.console.clone())
            .with_id("help-console")
            .with_click(MenuClick::HelpConsole),
        MenuItem::separator(),
        MenuItem::new(if tracing {
            strings.stopPerformanceTrace.clone()
        } else {
            strings.performanceTrace.clone()
        })
        .with_id("performance-trace")
        .with_click(MenuClick::PerformanceTrace),
        MenuItem::separator(),
        MenuItem::new(strings.exportDiagnostics.clone())
            .with_id("export-diagnostics")
            .with_click(MenuClick::ExportDiagnostics),
        MenuItem::new(strings.openLogsFolder.clone())
            .with_id("open-logs-folder")
            .with_click(MenuClick::OpenLogsFolder),
    ]);

    let template = vec![app_menu, file_menu, edit_menu, view_menu, window_menu, help_menu];
    match suspension {
        MenuSuspension::None => template,
        MenuSuspension::Recording => silence(&template, false),
        MenuSuspension::Terminal => deregister(&template, is_mac),
    }
}

/// `menuTemplate` with the JS defaults (`{}` overrides, no suspension).
pub fn menu_template_default(is_mac: bool, locale: Locale) -> Vec<MenuItem> {
    menu_template(is_mac, locale, &BTreeMap::new(), MenuSuspension::None, false)
}

// ---------------------------------------------------------------------------
// windowsMenuTemplate
// ---------------------------------------------------------------------------

/// `WindowsMenuId`: the renderer's popup ids (`WINDOWS_MENU_IDS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsMenuId {
    File,
    Edit,
    View,
    Help,
}

impl WindowsMenuId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Edit => "edit",
            Self::View => "view",
            Self::Help => "help",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "file" => Some(Self::File),
            "edit" => Some(Self::Edit),
            "view" => Some(Self::View),
            "help" => Some(Self::Help),
            _ => None,
        }
    }
}

/// `windowsMenuTemplate(locale, shortcutOverrides = {}, suspension = false,
/// isDev = !app.isPackaged, tracing = false)`.
pub fn windows_menu_template(
    locale: Locale,
    shortcut_overrides: &BTreeMap<String, Option<String>>,
    suspension: MenuSuspension,
    is_dev: bool,
    tracing: bool,
) -> Vec<MenuItem> {
    let base = menu_template(false, locale, shortcut_overrides, MenuSuspension::None, tracing);
    let app_items = base.first().and_then(|item| item.submenu.clone()).unwrap_or_default();
    let file_items = base.get(1).and_then(|item| item.submenu.clone()).unwrap_or_default();
    let edit = base.get(2).cloned().unwrap_or_default();
    let view = base.get(3).cloned().unwrap_or_default();
    let help = base.get(5).cloned().unwrap_or_default();
    let strings = menu_strings(locale);

    let view_items: Vec<MenuItem> = view
        .submenu
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| {
            is_dev || (item.role.as_deref() != Some("forceReload") && item.id.as_deref() != Some("toggle-dev-tools"))
        })
        .collect();

    let mut file_submenu_input: Vec<MenuItem> = file_items;
    file_submenu_input.push(MenuItem::separator());
    file_submenu_input.push(find_menu_item_by_id(&app_items, "open-settings").cloned().unwrap_or_default());
    file_submenu_input.push(MenuItem::separator());
    file_submenu_input.push(MenuItem::new(strings.quitApp.clone()).with_role("quit"));
    let file_submenu = trim_separators(&file_submenu_input);

    let mut help_submenu_input: Vec<MenuItem> = vec![
        find_menu_item_by_id(&app_items, "check-for-updates").cloned().unwrap_or_default(),
        find_menu_item_by_id(&app_items, "retry-connection").cloned().unwrap_or_default(),
        MenuItem::separator(),
    ];
    help_submenu_input.extend(help.submenu.clone().unwrap_or_default());
    help_submenu_input.push(MenuItem::separator());
    help_submenu_input.push(MenuItem::new(strings.aboutApp.clone()).with_role("about"));
    let help_submenu = trim_separators(&help_submenu_input);

    let mut edit_item = edit;
    edit_item.id = Some("edit-menu".to_string());
    let mut view_item = view;
    view_item.id = Some("view-menu".to_string());
    view_item.label = Some(strings.view.clone());
    view_item.submenu = Some(view_items);
    let template = vec![
        MenuItem::new(strings.file.clone()).with_id("file-menu").with_submenu(file_submenu),
        edit_item,
        view_item,
        MenuItem::new(strings.help.clone()).with_id("help-menu").with_submenu(help_submenu),
    ];

    match suspension {
        MenuSuspension::None => template,
        MenuSuspension::Recording => silence(&template, true),
        MenuSuspension::Terminal => deregister(&template, false),
    }
}

/// `windowsMenuTemplate` with the JS defaults.
pub fn windows_menu_template_default(locale: Locale) -> Vec<MenuItem> {
    windows_menu_template(locale, &BTreeMap::new(), MenuSuspension::None, false, false)
}

// ---------------------------------------------------------------------------
// Popup coordinates and state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuPoint {
    pub x: f64,
    pub y: f64,
}

/// `Math.round` for finite inputs: halves round toward +∞.
pub fn round_half_up(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `normalizeMenuPopupPoint`: scale by the zoom factor, round and clamp at
/// zero; non-finite inputs or a non-positive zoom are rejected.
pub fn normalize_menu_popup_point(x: f64, y: f64, zoom_factor: f64) -> Option<MenuPoint> {
    if !x.is_finite() || !y.is_finite() || !zoom_factor.is_finite() || zoom_factor <= 0.0 {
        return None;
    }
    Some(MenuPoint {
        x: round_half_up(x * zoom_factor).max(0.0),
        y: round_half_up(y * zoom_factor).max(0.0),
    })
}

/// `{ opened: boolean }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopupResult {
    pub opened: bool,
}

/// The menu globals: `applicationMenu`, `activeWindowsMenu`,
/// `activeWindowsMenuId` and `windowsMenuRequest`.
#[derive(Default)]
pub struct MenuState {
    pub application_menu: Option<Vec<MenuItem>>,
    pub active_windows_menu: Option<Vec<MenuItem>>,
    pub active_windows_menu_id: Option<WindowsMenuId>,
    pub windows_menu_request: u64,
}

fn menu_state() -> &'static std::sync::Mutex<MenuState> {
    static STATE: OnceLock<std::sync::Mutex<MenuState>> = OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(MenuState::default()))
}

fn lock_menu_state() -> std::sync::MutexGuard<'static, MenuState> {
    menu_state().lock().unwrap_or_else(|error| error.into_inner())
}

/// What `popupWindowsMenu` decided once the guards passed.
#[derive(Clone, Debug, PartialEq)]
pub enum PopupPlan {
    /// A menu was open for the same id: it was closed and the promise
    /// resolves `{ opened: false }`.
    ClosedSameMenu { previous: Vec<MenuItem> },
    /// No menu was open: the active menu is recorded and the popup starts
    /// immediately.
    Open { request: u64, menu: Vec<MenuItem>, point: MenuPoint },
    /// Another menu was open: it is closed now and the new one opens on the
    /// next tick.
    Deferred { previous: Vec<MenuItem>, request: u64, id: WindowsMenuId, menu: Vec<MenuItem>, point: MenuPoint },
}

/// The stateful core of `popupWindowsMenu` after the platform/window/menu/zoom
/// guards: bumps the request, closes the previous menu and decides between the
/// immediate open, the same-menu close and the deferred open.
pub fn begin_windows_menu_popup(state: &mut MenuState, id: WindowsMenuId, menu: Vec<MenuItem>, point: MenuPoint) -> PopupPlan {
    let request = state.windows_menu_request + 1;
    state.windows_menu_request = request;
    let previous = state.active_windows_menu.take();
    let previous_id = state.active_windows_menu_id.take();
    match previous {
        Some(previous) => {
            if previous_id == Some(id) {
                PopupPlan::ClosedSameMenu { previous }
            } else {
                PopupPlan::Deferred { previous, request, id, menu, point }
            }
        }
        None => {
            state.active_windows_menu = Some(menu.clone());
            state.active_windows_menu_id = Some(id);
            PopupPlan::Open { request, menu, point }
        }
    }
}

/// The deferred `open()`: records the active menu only while its request is
/// still current.
pub fn open_deferred(state: &mut MenuState, request: u64, id: WindowsMenuId, menu: Vec<MenuItem>) -> bool {
    if request != state.windows_menu_request {
        return false;
    }
    state.active_windows_menu = Some(menu);
    state.active_windows_menu_id = Some(id);
    true
}

/// The popup `callback`: clears the active menu for the current request and
/// resolves `{ opened: true }`.
pub fn complete_popup(state: &mut MenuState, request: u64) -> PopupResult {
    if request == state.windows_menu_request {
        state.active_windows_menu = None;
        state.active_windows_menu_id = None;
    }
    PopupResult { opened: true }
}

/// The `open()` scheduled with `setImmediate`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredPopup {
    pub request: u64,
    pub id: WindowsMenuId,
    pub menu: Vec<MenuItem>,
    pub point: MenuPoint,
}

/// The promise resolution (`resolve({ opened })`).
pub type PopupResolve = Box<dyn FnOnce(PopupResult)>;

/// The Electron surface `popupWindowsMenu` touches.
pub trait WindowsMenuHost {
    fn platform(&self) -> Platform;
    fn is_linux_native_title_bar(&self) -> bool;
    fn main_window_present(&mut self) -> bool;
    fn zoom_factor(&mut self) -> f64;
    /// `previousMenu.closePopup(win)`.
    fn close_popup(&mut self, menu: &[MenuItem]);
    /// `submenu.popup({ window, x, y, callback })`.
    fn popup_submenu(&mut self, menu: Vec<MenuItem>, point: MenuPoint, callback: Box<dyn FnOnce()>);
    /// `setImmediate(open)`.
    fn defer_open(&mut self, deferred: DeferredPopup, resolve: PopupResolve);
}

#[derive(Default)]
pub struct DesktopWindowsMenuHost {
    pub platform: Option<Platform>,
    pub linux_native_title_bar: bool,
    pub main_window_open: bool,
    pub zoom: f64,
    pub closed_menus: usize,
}

impl WindowsMenuHost for DesktopWindowsMenuHost {
    fn platform(&self) -> Platform {
        self.platform.unwrap_or(if cfg!(target_os = "macos") {
            Platform::Darwin
        } else if cfg!(target_os = "windows") {
            Platform::Win32
        } else {
            Platform::Linux
        })
    }
    fn is_linux_native_title_bar(&self) -> bool {
        self.linux_native_title_bar
    }
    fn main_window_present(&mut self) -> bool {
        self.main_window_open
    }
    fn zoom_factor(&mut self) -> f64 {
        if self.zoom > 0.0 { self.zoom } else { 1.0 }
    }
    fn close_popup(&mut self, _menu: &[MenuItem]) {
        self.closed_menus += 1;
    }
    fn popup_submenu(&mut self, _menu: Vec<MenuItem>, _point: MenuPoint, callback: Box<dyn FnOnce()>) {
        callback();
    }
    fn defer_open(&mut self, _deferred: DeferredPopup, resolve: PopupResolve) {
        resolve(PopupResult { opened: false });
    }
}

/// `popupWindowsMenu(id, x, y)`: the platform guard, the window/menu/zoom
/// reads in TS order, then the state machine. The promise resolves through
/// `resolve`.
pub fn popup_windows_menu<H: WindowsMenuHost>(host: &mut H, id: WindowsMenuId, x: f64, y: f64, resolve: PopupResolve) {
    let platform = host.platform();
    if !uses_custom_title_bar(platform, host.is_linux_native_title_bar()) {
        resolve(PopupResult { opened: false });
        return;
    }
    if !host.main_window_present() {
        resolve(PopupResult { opened: false });
        return;
    }
    let menu = lock_menu_state()
        .application_menu
        .as_ref()
        .and_then(|items| find_menu_item_deep(items, &format!("{}-menu", id.as_str())))
        .and_then(|item| item.submenu);
    let Some(menu) = menu else {
        resolve(PopupResult { opened: false });
        return;
    };
    let zoom = host.zoom_factor();
    let Some(point) = normalize_menu_popup_point(x, y, zoom) else {
        resolve(PopupResult { opened: false });
        return;
    };
    let plan = begin_windows_menu_popup(&mut lock_menu_state(), id, menu, point);
    match plan {
        PopupPlan::Open { request, menu, point } => {
            host.popup_submenu(menu, point, Box::new(move || {
                let result = complete_popup(&mut lock_menu_state(), request);
                resolve(result);
            }));
        }
        PopupPlan::ClosedSameMenu { previous } => {
            host.close_popup(&previous);
            resolve(PopupResult { opened: false });
        }
        PopupPlan::Deferred { previous, request, id, menu, point } => {
            host.close_popup(&previous);
            host.defer_open(DeferredPopup { request, id, menu, point }, resolve);
        }
    }
}

/// Runs the deferred `open()`: a stale request resolves `{ opened: false }`,
/// otherwise the menu opens and its callback resolves `{ opened: true }`.
pub fn resume_deferred_popup<H: WindowsMenuHost>(host: &mut H, deferred: DeferredPopup, resolve: PopupResolve) {
    let opened = open_deferred(&mut lock_menu_state(), deferred.request, deferred.id, deferred.menu.clone());
    if !opened {
        resolve(PopupResult { opened: false });
        return;
    }
    let request = deferred.request;
    host.popup_submenu(deferred.menu, deferred.point, Box::new(move || {
        let result = complete_popup(&mut lock_menu_state(), request);
        resolve(result);
    }));
}

// ---------------------------------------------------------------------------
// Editing dispatch and window routes
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditingRoute {
    /// `focused.selectAll()` / `.undo()` / `.redo()`.
    Focused,
    /// `sendToRenderer(IPC.menuAction, command)`.
    Renderer,
}

pub fn dispatch_editing_command(focused_present_and_live: bool, focused_is_main: bool) -> EditingRoute {
    editing_command_route(focused_present_and_live, focused_is_main)
}

pub fn run_menu_update_check(result: &UpdateCheckResult, strings: &MenuStrings) -> UpdateCheckMenuStep {
    update_check_menu_step(result, strings)
}

pub fn run_trace_toggle(result: &TraceToggleResult, strings: &MenuStrings) -> Option<MessageBoxOptions> {
    trace_toggle_menu_step(result, strings)
}

/// `dispatchEditingCommand` routing: a focused, live contents that is not the
/// main window's gets the native command; otherwise the renderer handles it.
pub fn editing_command_route(focused_present_and_live: bool, focused_is_main: bool) -> EditingRoute {
    if focused_present_and_live && !focused_is_main {
        EditingRoute::Focused
    } else {
        EditingRoute::Renderer
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseSessionViewRoute {
    /// `focusedWindow.close()`.
    CloseFocused,
    /// `Menu.sendActionToFirstResponder('performClose:')`.
    FirstResponder,
    /// Nothing to close.
    Noop,
    /// `sendToRenderer(IPC.menuAction, 'close-session-view')`.
    Renderer,
}

/// The `close-session-view` click: with no focused window macOS closes the
/// first responder and other platforms do nothing; any other window closes
/// natively; the main window forwards the two-step close to the renderer.
pub fn close_session_view_route(platform: Platform, focused_window: bool, focused_is_main: bool) -> CloseSessionViewRoute {
    if !focused_window {
        if platform == Platform::Darwin {
            CloseSessionViewRoute::FirstResponder
        } else {
            CloseSessionViewRoute::Noop
        }
    } else if !focused_is_main {
        CloseSessionViewRoute::CloseFocused
    } else {
        CloseSessionViewRoute::Renderer
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserReloadRoute {
    /// `focused.webContents.reload()`.
    Focused,
    /// `sendToRenderer(IPC.menuAction, 'browser-reload')`.
    Renderer,
}

/// The `browser-reload` click: a focused window that is not the main one and
/// has webContents reloads itself.
pub fn browser_reload_route(focused_window: bool, focused_is_main: bool, has_web_contents: bool) -> BrowserReloadRoute {
    if focused_window && !focused_is_main && has_web_contents {
        BrowserReloadRoute::Focused
    } else {
        BrowserReloadRoute::Renderer
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevToolsToggle {
    Open,
    Close,
}

/// The `toggle-dev-tools` click: `isDevToolsOpened()` decides between
/// `openDevTools({ mode: devToolsMode() })` and `closeDevTools()` on the main
/// window's host webContents only.
pub fn dev_tools_toggle(is_open: bool) -> DevToolsToggle {
    if is_open {
        DevToolsToggle::Close
    } else {
        DevToolsToggle::Open
    }
}

// ---------------------------------------------------------------------------
// Update check / trace toggle dialogs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageBoxType {
    None,
    Info,
    Error,
    Question,
    Warning,
}

impl Default for MessageBoxType {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageBoxOptions {
    pub message_type: MessageBoxType,
    pub message: String,
    pub detail: Option<String>,
    pub buttons: Vec<String>,
}

/// `UPDATE_CHECK_TIMED_OUT` (updater.ts).
pub const UPDATE_CHECK_TIMED_OUT: &str = "update check timed out";

/// The `runMenuUpdateCheck` tail: an available update opens the renderer
/// dialog; everything else shows a message box.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateCheckMenuStep {
    OpenUpdateDialog,
    Show(MessageBoxOptions),
}

pub fn update_check_menu_step(result: &UpdateCheckResult, strings: &MenuStrings) -> UpdateCheckMenuStep {
    let show = |message_type: MessageBoxType, detail: String| {
        UpdateCheckMenuStep::Show(MessageBoxOptions {
            message_type,
            message: strings.updateCheckTitle.clone(),
            detail: Some(detail),
            buttons: vec![strings.ok.clone()],
        })
    };
    match result {
        UpdateCheckResult::Available { .. } => UpdateCheckMenuStep::OpenUpdateDialog,
        UpdateCheckResult::Latest => show(MessageBoxType::Info, strings.updateLatest.clone()),
        UpdateCheckResult::Unsupported => show(MessageBoxType::Info, strings.updateUnsupported.clone()),
        UpdateCheckResult::Error { message } if message == UPDATE_CHECK_TIMED_OUT => {
            show(MessageBoxType::Error, strings.updateCheckTimedOut.clone())
        }
        UpdateCheckResult::Error { message } => {
            show(MessageBoxType::Error, fill_placeholder(&strings.updateFailed, "{message}", message))
        }
    }
}

/// The `runTraceToggle` tail after `getTraceRecorder().toggle()`: only errors
/// show a message box, appended with the kept trace path when present.
pub fn trace_toggle_menu_step(result: &TraceToggleResult, strings: &MenuStrings) -> Option<MessageBoxOptions> {
    let (message, kept_at) = match result {
        TraceToggleResult::Error { message, kept_at } => (message, kept_at),
        _ => return None,
    };
    let failed = fill_placeholder(&strings.traceFailed, "{message}", message);
    let message = match kept_at {
        None => failed,
        Some(path) => format!("{failed}\n{}", fill_placeholder(&strings.traceKeptAt, "{path}", path)),
    };
    Some(MessageBoxOptions {
        message_type: MessageBoxType::Error,
        message,
        detail: None,
        buttons: vec![strings.ok.clone()],
    })
}

// ---------------------------------------------------------------------------
// buildMenu
// ---------------------------------------------------------------------------

/// What `buildMenu` chose before calling Electron.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuBuildPlan {
    pub custom_title_bar: bool,
    pub template: Vec<MenuItem>,
}

/// `buildMenu` template selection: the Windows title-bar template on a custom
/// title bar, else the macOS/Linux one.
pub fn menu_build_plan(
    platform: Platform,
    linux_native_title_bar: bool,
    locale: Locale,
    shortcut_overrides: &BTreeMap<String, Option<String>>,
    suspension: MenuSuspension,
    is_packaged: bool,
    tracing: bool,
) -> MenuBuildPlan {
    let custom_title_bar = uses_custom_title_bar(platform, linux_native_title_bar);
    let template = if custom_title_bar {
        windows_menu_template(locale, shortcut_overrides, suspension, !is_packaged, tracing)
    } else {
        menu_template(platform == Platform::Darwin, locale, shortcut_overrides, suspension, tracing)
    };
    MenuBuildPlan { custom_title_bar, template }
}

/// The Electron `app`/window surface `buildMenu` needs.
pub trait MenuBuildHost {
    fn platform(&self) -> Platform;
    fn is_linux_native_title_bar(&self) -> bool;
    /// `app.getLocale()`; `None` models a throwing read.
    fn app_locale(&mut self) -> Option<String>;
    fn is_packaged(&mut self) -> bool;
    fn tracing(&mut self) -> bool;
    /// `Menu.buildFromTemplate(template)` + `Menu.setApplicationMenu(menu)`.
    fn install_application_menu(&mut self, template: Vec<MenuItem>);
    /// `getMainWindow()?.setMenuBarVisibility(false)`.
    fn hide_menu_bar(&mut self) {}
}

#[derive(Default)]
pub struct DesktopMenuBuildHost {
    pub linux_native_title_bar: bool,
    pub tracing_enabled: bool,
    pub installed_template: Vec<MenuItem>,
    pub menu_bar_hidden: bool,
}

impl MenuBuildHost for DesktopMenuBuildHost {
    fn platform(&self) -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Darwin
        } else if cfg!(target_os = "windows") {
            Platform::Win32
        } else {
            Platform::Linux
        }
    }
    fn is_linux_native_title_bar(&self) -> bool {
        self.linux_native_title_bar
    }
    fn app_locale(&mut self) -> Option<String> {
        Some(crate::apps::desktop::src::main::app::ui_state::initial_locale().as_str().to_string())
    }
    fn is_packaged(&mut self) -> bool {
        !cfg!(debug_assertions)
    }
    fn tracing(&mut self) -> bool {
        self.tracing_enabled
    }
    fn install_application_menu(&mut self, template: Vec<MenuItem>) {
        self.installed_template = template;
    }
    fn hide_menu_bar(&mut self) {
        self.menu_bar_hidden = true;
    }
}

/// `buildMenu`: choose the template from the module state and the host,
/// install it and hide the menu bar when the title bar is custom.
pub fn build_menu<H: MenuBuildHost>(host: &mut H) -> MenuBuildPlan {
    let locale = effective_menu_locale(host.app_locale().as_deref());
    let overrides = menu_shortcut_overrides();
    let plan = menu_build_plan(
        host.platform(),
        host.is_linux_native_title_bar(),
        locale,
        &overrides,
        current_suspension(),
        host.is_packaged(),
        host.tracing(),
    );
    lock_menu_state().application_menu = Some(plan.template.clone());
    host.install_application_menu(plan.template.clone());
    if plan.custom_title_bar {
        host.hide_menu_bar();
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::main::ipc::handlers::windowShellIpc::WINDOWS_MENU_IDS;

    fn test_lock<T>(cell: &'static std::sync::Mutex<T>) -> std::sync::MutexGuard<'static, T> {
        cell.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn overrides(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
        pairs.iter().map(|(id, value)| (id.to_string(), value.map(str::to_string))).collect()
    }

    fn walk(items: &[MenuItem]) -> Vec<MenuItem> {
        let mut result = Vec::new();
        for item in items {
            result.push(item.clone());
            if let Some(submenu) = &item.submenu {
                result.extend(walk(submenu));
            }
        }
        result
    }

    fn submenu_of(items: &[MenuItem], label: &str) -> Vec<MenuItem> {
        items
            .iter()
            .find(|item| item.label.as_deref() == Some(label))
            .and_then(|item| item.submenu.clone())
            .expect("menu with label")
    }

    #[core::prelude::v1::test]
    fn string_tables_match_the_ts() {
        let zh = menu_strings(Locale::Zh);
        let en = menu_strings(Locale::En);
        assert_eq!(zh.window, "窗口");
        assert_eq!(zh.closeWindow, "关闭窗口");
        assert_eq!(zh.updateFailed, "检查更新失败:{message}");
        assert_eq!(zh.traceKeptAt, "录制文件已保留在 {path}");
        assert_eq!(zh.pasteAndMatchStyle, "粘贴并匹配样式");
        assert_eq!(en.window, "Window");
        assert_eq!(en.updateLatest, "You're on the latest version.");
        assert_eq!(en.traceFailed, "Performance trace failed: {message}");
        assert_eq!(en.openLogsFolder, "Open Logs Folder");
        assert_eq!(en.substitutions, "Substitutions");
        assert_eq!(en.browserAddress, "Focus Browser Address");
    }

    #[core::prelude::v1::test]
    fn help_links_follow_the_site_base() {
        let cn = help_links_for(ServerRegion::MainlandCn);
        assert_eq!(cn.docs, "https://www.kimi.com/code/docs/");
        assert_eq!(cn.console, "https://www.kimi.com/code/console?from=kimi_code_desktop");
        let global = help_links_for(ServerRegion::Global);
        assert_eq!(global.docs, "https://www.kimi.ai/code/docs/");
        assert_eq!(global.console, "https://www.kimi.ai/code/console?from=kimi_code_desktop");
        assert_eq!(HELP_MENU_REGION_BUDGET_MS, 2_000);
    }

    #[core::prelude::v1::test]
    fn effective_locale_prefers_the_override_then_zh_prefix() {
        assert_eq!(effective_menu_locale_with(Some(Locale::Zh), Some("en-US")), Locale::Zh);
        assert_eq!(effective_menu_locale_with(Some(Locale::En), Some("zh-CN")), Locale::En);
        assert_eq!(effective_menu_locale_with(None, Some("zh-CN")), Locale::Zh);
        assert_eq!(effective_menu_locale_with(None, Some("ZH-hans")), Locale::Zh);
        assert_eq!(effective_menu_locale_with(None, Some("en-US")), Locale::En);
        assert_eq!(effective_menu_locale_with(None, None), Locale::En);
    }

    #[core::prelude::v1::test]
    fn locale_suspension_and_shortcuts_rebuild_only_on_change() {
        *test_lock(menu_locale_cell()) = None;
        *test_lock(recording_suspended_cell()) = false;
        *test_lock(terminal_focused_cell()) = false;
        *test_lock(terminal_focus_listener_cell()) = None;
        *test_lock(shortcut_overrides_cell()) = BTreeMap::new();

        let mut rebuilds = 0u32;
        {
            let mut rebuild = || rebuilds += 1;
            set_menu_locale(Locale::En, &mut rebuild);
            set_menu_locale(Locale::En, &mut rebuild);
            set_menu_locale(Locale::Zh, &mut rebuild);
            set_menu_suspended(true, &mut rebuild);
            set_menu_suspended(true, &mut rebuild);
            assert_eq!(current_suspension(), MenuSuspension::Recording);
            set_menu_suspended(false, &mut rebuild);
            assert_eq!(current_suspension(), MenuSuspension::None);
            set_terminal_menu_focus(true, &mut rebuild);
            set_terminal_menu_focus(true, &mut rebuild);
            assert_eq!(current_suspension(), MenuSuspension::Terminal);
            set_terminal_menu_focus(false, &mut rebuild);
            set_menu_shortcuts(overrides(&[("openFolder", None)]), &mut rebuild);
        }
        // locale en, locale zh, suspended on, off, terminal on, off, shortcuts.
        assert_eq!(rebuilds, 7);
        assert_eq!(menu_binding(&menu_shortcut_overrides(), "openFolder"), None);
        assert_eq!(menu_binding(&menu_shortcut_overrides(), "newSession"), Some("mod+n".to_string()));
        assert!(!get_terminal_menu_focus());

        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<bool>::new()));
        let log = seen.clone();
        on_terminal_menu_focus(Box::new(move |focused| log.lock().unwrap().push(focused)));
        let mut rebuild = || {};
        set_terminal_menu_focus(true, &mut rebuild);
        set_terminal_menu_focus(false, &mut rebuild);
        assert_eq!(*seen.lock().unwrap(), vec![true, false]);

        *test_lock(menu_locale_cell()) = None;
        *test_lock(terminal_focus_listener_cell()) = None;
        *test_lock(shortcut_overrides_cell()) = BTreeMap::new();
    }

    #[core::prelude::v1::test]
    fn bindings_default_and_override() {
        let all = menu_shortcuts_for(&BTreeMap::new());
        assert_eq!(all[0], ("openSettings", Some("mod+,".to_string())));
        assert_eq!(all[1], ("newSession", Some("mod+n".to_string())));
        assert_eq!(all[2], ("closeSessionView", Some("mod+w".to_string())));
        assert_eq!(all[3], ("openFolder", Some("mod+o".to_string())));
        assert_eq!(all[4], ("toggleTerminal", Some("ctrl+`".to_string())));
        let map = overrides(&[("openFolder", None), ("newSession", Some("alt+n"))]);
        let custom = menu_shortcuts_for(&map);
        assert_eq!(custom[1], ("newSession", Some("alt+n".to_string())));
        assert_eq!(custom[3], ("openFolder", None));
        assert_eq!(menu_binding(&map, "unknown"), None);
    }

    #[core::prelude::v1::test]
    fn converts_canonical_bindings_to_electron_accelerators() {
        assert_eq!(binding_to_accelerator(Some("mod+,")).as_deref(), Some("CommandOrControl+,"));
        assert_eq!(binding_to_accelerator(Some("shift+mod+a")).as_deref(), Some("Shift+CommandOrControl+A"));
        assert_eq!(binding_to_accelerator(Some("alt+mod+s")).as_deref(), Some("Alt+CommandOrControl+S"));
        assert_eq!(binding_to_accelerator(Some("ctrl+shift+f5")).as_deref(), Some("Control+Shift+F5"));
        assert_eq!(binding_to_accelerator(Some("mod+arrowup")).as_deref(), Some("CommandOrControl+Up"));
        assert_eq!(binding_to_accelerator(Some("ctrl+plus")).as_deref(), Some("Control+Plus"));
        assert_eq!(binding_to_accelerator(Some("mod+;")).as_deref(), Some("CommandOrControl+;"));
        assert_eq!(binding_to_accelerator(Some("escape")).as_deref(), Some("Esc"));
        assert_eq!(binding_to_accelerator(Some("f12")).as_deref(), Some("F12"));
        assert_eq!(binding_to_accelerator(Some("enter")).as_deref(), Some("Enter"));
        assert_eq!(binding_to_accelerator(Some("space")).as_deref(), Some("Space"));
        assert_eq!(binding_to_accelerator(Some("pageup")).as_deref(), Some("PageUp"));
        assert_eq!(binding_to_accelerator(Some("pagedown")).as_deref(), Some("PageDown"));
        assert_eq!(binding_to_accelerator(Some("backspace")).as_deref(), Some("Backspace"));
        assert_eq!(binding_to_accelerator(Some("insert")).as_deref(), Some("Insert"));
        assert_eq!(binding_to_accelerator(Some("home")).as_deref(), Some("Home"));
        assert_eq!(binding_to_accelerator(Some("end")).as_deref(), Some("End"));
        assert_eq!(binding_to_accelerator(Some("tab")).as_deref(), Some("Tab"));
        assert_eq!(binding_to_accelerator(Some("delete")).as_deref(), Some("Delete"));
        assert_eq!(binding_to_accelerator(Some("arrowdown")).as_deref(), Some("Down"));
        assert_eq!(binding_to_accelerator(Some("arrowleft")).as_deref(), Some("Left"));
        assert_eq!(binding_to_accelerator(Some("arrowright")).as_deref(), Some("Right"));
        assert_eq!(binding_to_accelerator(Some("mod+[")).as_deref(), Some("CommandOrControl+["));
        assert_eq!(binding_to_accelerator(Some("mod+]")).as_deref(), Some("CommandOrControl+]"));
        assert_eq!(binding_to_accelerator(Some("mod+-")).as_deref(), Some("CommandOrControl+-"));
        assert_eq!(binding_to_accelerator(Some("mod+=")).as_deref(), Some("CommandOrControl+="));
        assert_eq!(binding_to_accelerator(Some("mod+`")).as_deref(), Some("CommandOrControl+`"));
        assert_eq!(binding_to_accelerator(Some("mod+\\")).as_deref(), Some("CommandOrControl+\\"));
        assert_eq!(binding_to_accelerator(Some("mod+.")).as_deref(), Some("CommandOrControl+."));
        assert_eq!(binding_to_accelerator(Some("mod+/")).as_deref(), Some("CommandOrControl+/"));
        assert_eq!(binding_to_accelerator(Some("mod+1")).as_deref(), Some("CommandOrControl+1"));
    }

    #[core::prelude::v1::test]
    fn rejects_null_and_inexpressible_bindings() {
        assert_eq!(binding_to_accelerator(None), None);
        assert_eq!(binding_to_accelerator(Some("")), None);
        assert_eq!(binding_to_accelerator(Some("mod")), None);
        assert_eq!(binding_to_accelerator(Some("mod+unknownkey")), None);
        assert_eq!(binding_to_accelerator(Some("hyper+k")), None);
        assert_eq!(binding_to_accelerator(Some("mod+'")), None);
        assert_eq!(binding_to_accelerator(Some("++mod++a")), Some("CommandOrControl+A".to_string()));
    }

    #[core::prelude::v1::test]
    fn menu_template_has_six_top_level_menus_in_order() {
        let template = menu_template_default(true, Locale::En);
        let labels: Vec<Option<&str>> = template.iter().map(|item| item.label.as_deref()).collect();
        assert_eq!(
            labels,
            vec![Some("Kimi Code"), Some("File"), Some("Edit"), Some("View"), Some("Window"), Some("Help")]
        );
        assert_eq!(template[2].id.as_deref(), Some("edit-menu"));
        assert_eq!(template[5].submenu.as_ref().unwrap().last().unwrap().id.as_deref(), Some("open-logs-folder"));
    }

    #[core::prelude::v1::test]
    fn browser_shortcuts_use_native_accelerators() {
        let template = menu_template_default(true, Locale::Zh);
        for (id, key) in [("browser-reload", "R"), ("browser-new-tab", "T"), ("browser-focus-address", "L")] {
            let item = find_menu_item_deep(&template, id).expect(id);
            assert_eq!(item.accelerator, Some(format!("CommandOrControl+{key}")));
            assert_eq!(item.role, None);
        }
    }

    #[core::prelude::v1::test]
    fn mac_app_menu_roles_and_labels_are_bilingual() {
        for (locale, labels) in [
            (Locale::Zh, ["服务", "隐藏 Kimi Code", "隐藏其他", "全部显示"]),
            (Locale::En, ["Services", "Hide Kimi Code", "Hide Others", "Show All"]),
        ] {
            let app_items = menu_template_default(true, locale)[0].submenu.clone().unwrap();
            for (role, label) in ["services", "hide", "hideOthers", "unhide"].iter().zip(labels) {
                let item = app_items.iter().find(|item| item.role.as_deref() == Some(*role)).expect(role);
                assert_eq!(item.label.as_deref(), Some(label));
            }
        }
        let non_mac = menu_template_default(false, Locale::En)[0].submenu.clone().unwrap();
        for role in ["services", "hide", "hideOthers", "unhide"] {
            assert!(!non_mac.iter().any(|item| item.role.as_deref() == Some(role)));
        }
    }

    #[core::prelude::v1::test]
    fn about_and_quit_roles_are_labelled() {
        for (locale, about, quit) in [
            (Locale::Zh, "关于 Kimi Code", "退出 Kimi Code"),
            (Locale::En, "About Kimi Code", "Quit Kimi Code"),
        ] {
            let app_items = menu_template_default(true, locale)[0].submenu.clone().unwrap();
            assert_eq!(app_items.iter().find(|item| item.role.as_deref() == Some("about")).unwrap().label.as_deref(), Some(about));
            assert_eq!(app_items.iter().find(|item| item.role.as_deref() == Some("quit")).unwrap().label.as_deref(), Some(quit));
        }
    }

    #[core::prelude::v1::test]
    fn close_item_is_renderer_wired_and_not_a_role() {
        let template = menu_template_default(true, Locale::Zh);
        let file_items = submenu_of(&template, "文件");
        let close = file_items.iter().find(|item| item.id.as_deref() == Some("close-session-view")).unwrap();
        assert_eq!(close.label.as_deref(), Some("关闭窗口"));
        assert_eq!(close.accelerator.as_deref(), Some("CommandOrControl+W"));
        assert_eq!(close.role, None);
        assert_eq!(close.click, Some(MenuClick::CloseSessionView));
        let window_items = submenu_of(&template, "窗口");
        assert!(!window_items.iter().any(|item| item.role.as_deref() == Some("close")));
    }

    #[core::prelude::v1::test]
    fn file_menu_localizes_and_wires_new_chat_and_open_folder() {
        let file_items = submenu_of(&menu_template_default(true, Locale::En), "File");
        let close = file_items.iter().find(|item| item.id.as_deref() == Some("close-session-view")).unwrap();
        assert_eq!(close.label.as_deref(), Some("Close Window"));
        assert_eq!(close.accelerator.as_deref(), Some("CommandOrControl+W"));
        assert!(!file_items.iter().any(|item| item.id.as_deref() == Some("new-window")));
        let new_chat = file_items.iter().find(|item| item.id.as_deref() == Some("new-chat")).unwrap();
        assert_eq!(new_chat.label.as_deref(), Some("New Session"));
        assert_eq!(new_chat.accelerator.as_deref(), Some("CommandOrControl+N"));
        assert_eq!(new_chat.click, Some(MenuClick::NewChat));
        let open_folder = file_items.iter().find(|item| item.id.as_deref() == Some("open-folder")).unwrap();
        assert_eq!(open_folder.label.as_deref(), Some("Open Folder…"));
        assert_eq!(open_folder.accelerator.as_deref(), Some("CommandOrControl+O"));
        assert_eq!(open_folder.click, Some(MenuClick::OpenFolder));
    }

    #[core::prelude::v1::test]
    fn app_menu_carries_settings_and_check_for_updates() {
        let app_items = menu_template_default(true, Locale::Zh)[0].submenu.clone().unwrap();
        let settings = app_items.iter().find(|item| item.id.as_deref() == Some("open-settings")).unwrap();
        assert_eq!(settings.label.as_deref(), Some("设置…"));
        assert_eq!(settings.accelerator.as_deref(), Some("CommandOrControl+,"));
        assert_eq!(settings.click, Some(MenuClick::OpenSettings));
        let check = app_items.iter().find(|item| item.id.as_deref() == Some("check-for-updates")).unwrap();
        assert_eq!(check.label.as_deref(), Some("检查更新…"));
        assert_eq!(check.click, Some(MenuClick::CheckForUpdates));
        let en_app = menu_template_default(true, Locale::En)[0].submenu.clone().unwrap();
        assert_eq!(en_app.iter().find(|item| item.id.as_deref() == Some("open-settings")).unwrap().label.as_deref(), Some("Settings…"));
        assert_eq!(en_app.iter().find(|item| item.id.as_deref() == Some("check-for-updates")).unwrap().label.as_deref(), Some("Check for Updates…"));
        let non_mac = menu_template_default(false, Locale::Zh)[0].submenu.clone().unwrap();
        assert!(non_mac.iter().any(|item| item.id.as_deref() == Some("open-settings")));
        assert!(non_mac.iter().any(|item| item.id.as_deref() == Some("check-for-updates")));
    }

    #[core::prelude::v1::test]
    fn accelerators_follow_pushed_bindings_and_null_hides_them() {
        let map = overrides(&[
            ("openSettings", Some("shift+mod+p")),
            ("newSession", Some("alt+mod+n")),
            ("closeSessionView", Some("alt+mod+w")),
            ("openFolder", None),
        ]);
        let template = menu_template(true, Locale::En, &map, MenuSuspension::None, false);
        let app_items = template[0].submenu.clone().unwrap();
        assert_eq!(
            app_items.iter().find(|item| item.id.as_deref() == Some("open-settings")).unwrap().accelerator.as_deref(),
            Some("Shift+CommandOrControl+P")
        );
        let file_items = submenu_of(&template, "File");
        assert_eq!(file_items.iter().find(|item| item.id.as_deref() == Some("new-chat")).unwrap().accelerator.as_deref(), Some("Alt+CommandOrControl+N"));
        assert_eq!(file_items.iter().find(|item| item.id.as_deref() == Some("close-session-view")).unwrap().accelerator.as_deref(), Some("Alt+CommandOrControl+W"));
        assert_eq!(file_items.iter().find(|item| item.id.as_deref() == Some("open-folder")).unwrap().accelerator, None);
    }

    #[core::prelude::v1::test]
    fn view_menu_toggle_terminal_follows_the_binding() {
        let zh_view = submenu_of(&menu_template_default(true, Locale::Zh), "视图");
        let toggle = zh_view.iter().find(|item| item.id.as_deref() == Some("toggle-terminal")).unwrap();
        assert_eq!(toggle.label.as_deref(), Some("切换终端"));
        assert_eq!(toggle.accelerator.as_deref(), Some("Control+`"));
        assert_eq!(toggle.click, Some(MenuClick::ToggleTerminal));
        let en_view = submenu_of(&menu_template_default(true, Locale::En), "View");
        assert_eq!(en_view.iter().find(|item| item.id.as_deref() == Some("toggle-terminal")).unwrap().label.as_deref(), Some("Toggle Terminal"));
        let zh_file = submenu_of(&menu_template_default(true, Locale::Zh), "文件");
        let new_tab = zh_file.iter().find(|item| item.id.as_deref() == Some("new-terminal-tab")).unwrap();
        assert_eq!(new_tab.label.as_deref(), Some("新建终端"));
        assert_eq!(new_tab.accelerator, None);
        assert_eq!(new_tab.click, Some(MenuClick::NewTerminalTab));

        let rebound = menu_template(true, Locale::En, &overrides(&[("toggleTerminal", Some("shift+mod+t"))]), MenuSuspension::None, false);
        assert_eq!(
            submenu_of(&rebound, "View").iter().find(|item| item.id.as_deref() == Some("toggle-terminal")).unwrap().accelerator.as_deref(),
            Some("Shift+CommandOrControl+T")
        );
        let unassigned = menu_template(true, Locale::En, &overrides(&[("toggleTerminal", None)]), MenuSuspension::None, false);
        assert_eq!(submenu_of(&unassigned, "View").iter().find(|item| item.id.as_deref() == Some("toggle-terminal")).unwrap().accelerator, None);
    }

    #[core::prelude::v1::test]
    fn recording_suspension_silences_everything_outside_the_edit_menu() {
        let template = menu_template(true, Locale::En, &BTreeMap::new(), MenuSuspension::Recording, false);
        let edit = template.iter().find(|item| item.id.as_deref() == Some("edit-menu")).unwrap().clone();
        let edit_walk = walk(&edit.submenu.clone().unwrap());
        for item in walk(&template) {
            if item == edit || edit_walk.contains(&item) {
                continue;
            }
            assert_eq!(item.role, None, "{:?}", item.label);
            assert_eq!(item.accelerator, None, "{:?}", item.label);
            assert_eq!(item.id, None, "{:?}", item.label);
        }
        assert!(edit_walk.iter().any(|item| item.role.is_some()));
        assert!(edit_walk.iter().any(|item| item.accelerator.is_some()));
        assert!(walk(&menu_template_default(true, Locale::En)).iter().any(|item| item.accelerator.is_some()));
    }

    #[core::prelude::v1::test]
    fn recording_suspension_keeps_ids_in_the_windows_template() {
        let template = windows_menu_template(Locale::En, &BTreeMap::new(), MenuSuspension::Recording, false, false);
        let edit_walk = walk(&template[1].submenu.clone().unwrap_or_default());
        for item in walk(&template) {
            if item == template[1] || edit_walk.contains(&item) || item.is_separator() {
                continue;
            }
            assert_eq!(item.role, None);
            assert_eq!(item.accelerator, None);
            assert_eq!(item.click, None);
        }
        assert_eq!(template[0].id.as_deref(), Some("file-menu"));
        assert_eq!(template[0].label.as_deref(), Some("File"));
        assert_eq!(template[1].id.as_deref(), Some("edit-menu"));
        assert!(template[1].submenu.as_ref().unwrap().iter().any(|item| item.role.is_some()));
    }

    #[core::prelude::v1::test]
    fn mac_terminal_suspension_deregisters_only_custom_ctrl_only_accelerators() {
        let template = menu_template(true, Locale::En, &overrides(&[("openSettings", Some("ctrl+c"))]), MenuSuspension::Terminal, false);
        let app_items = template[0].submenu.clone().unwrap();
        let settings = app_items.iter().find(|item| item.id.as_deref() == Some("open-settings")).unwrap();
        assert_eq!(settings.accelerator, None);
        assert_eq!(settings.registerAccelerator, Some(false));
        let view_items = submenu_of(&template, "View");
        let toggle = view_items.iter().find(|item| item.id.as_deref() == Some("toggle-terminal")).unwrap();
        assert_eq!(toggle.accelerator, None);
        assert_eq!(toggle.registerAccelerator, Some(false));
        let file_items = submenu_of(&template, "File");
        assert_eq!(file_items.iter().find(|item| item.id.as_deref() == Some("new-chat")).unwrap().accelerator.as_deref(), Some("CommandOrControl+N"));
        assert!(walk(&template).iter().any(|item| item.role.is_some()));
    }

    #[core::prelude::v1::test]
    fn terminal_suspension_keeps_roles_and_clicks_but_clears_accelerators_off_mac() {
        let mac_template = menu_template(true, Locale::En, &BTreeMap::new(), MenuSuspension::Terminal, false);
        let mac_normal = menu_template_default(true, Locale::En);
        assert!(walk(&mac_template).iter().any(|item| item.accelerator.is_some()));
        assert!(walk(&mac_template).iter().any(|item| item.role.is_some()));
        assert_eq!(walk(&mac_template).len(), walk(&mac_normal).len());

        let windows_template = windows_menu_template(Locale::En, &BTreeMap::new(), MenuSuspension::Terminal, false, false);
        for template in [
            menu_template(false, Locale::En, &BTreeMap::new(), MenuSuspension::Terminal, false),
            windows_template,
        ] {
            let items = walk(&template);
            for item in &items {
                assert_eq!(item.accelerator, None, "{:?}", item.label);
                if item.role.is_none() && !item.is_separator() {
                    assert_eq!(item.registerAccelerator, Some(false), "{:?}", item.label);
                }
            }
            assert!(items.iter().any(|item| item.role.is_some()));
            assert!(items.iter().any(|item| item.click.is_some()));
        }
    }

    #[core::prelude::v1::test]
    fn edit_menu_replaces_select_all_and_undo_redo_roles() {
        for (locale, menu_label, undo_label, redo_label) in [
            (Locale::Zh, "编辑", "撤销", "重做"),
            (Locale::En, "Edit", "Undo", "Redo"),
        ] {
            for is_mac in [true, false] {
                let edit = menu_template(is_mac, locale, &BTreeMap::new(), MenuSuspension::None, false)
                    .into_iter()
                    .find(|item| item.id.as_deref() == Some("edit-menu"))
                    .unwrap();
                assert_eq!(edit.label.as_deref(), Some(menu_label));
                let items = edit.submenu.clone().unwrap();
                assert!(!items.iter().any(|item| item.role.as_deref() == Some("selectAll")));
                assert!(!items.iter().any(|item| item.role.as_deref() == Some("undo")));
                assert!(!items.iter().any(|item| item.role.as_deref() == Some("redo")));
                let select_all = items.iter().find(|item| item.id.as_deref() == Some("select-all")).unwrap();
                assert_eq!(select_all.label.as_deref(), Some(if locale == Locale::Zh { "全选" } else { "Select All" }));
                assert_eq!(select_all.accelerator.as_deref(), Some("CommandOrControl+A"));
                assert_eq!(select_all.click, Some(MenuClick::Editing(EditingCommand::SelectAll)));
                let undo = items.iter().find(|item| item.id.as_deref() == Some("undo")).unwrap();
                assert_eq!(undo.label.as_deref(), Some(undo_label));
                assert_eq!(undo.accelerator.as_deref(), Some("CommandOrControl+Z"));
                assert_eq!(undo.click, Some(MenuClick::Editing(EditingCommand::Undo)));
                let redo = items.iter().find(|item| item.id.as_deref() == Some("redo")).unwrap();
                assert_eq!(redo.label.as_deref(), Some(redo_label));
                assert_eq!(redo.accelerator.as_deref(), Some(if is_mac { "Shift+CommandOrControl+Z" } else { "Control+Y" }));
                assert_eq!(redo.click, Some(MenuClick::Editing(EditingCommand::Redo)));
            }
        }
    }

    #[core::prelude::v1::test]
    fn edit_menu_keeps_delete_and_mac_only_roles() {
        for is_mac in [true, false] {
            let edit = menu_template(is_mac, Locale::En, &BTreeMap::new(), MenuSuspension::None, false)
                .into_iter()
                .find(|item| item.id.as_deref() == Some("edit-menu"))
                .unwrap();
            let items = walk(&edit.submenu.clone().unwrap());
            assert!(items.iter().any(|item| item.role.as_deref() == Some("delete")));
            for role in ["cut", "copy", "paste"] {
                assert!(items.iter().any(|item| item.role.as_deref() == Some(role)));
            }
            for role in ["pasteAndMatchStyle", "showSubstitutions", "startSpeaking", "stopSpeaking"] {
                assert_eq!(items.iter().any(|item| item.role.as_deref() == Some(role)), is_mac, "{role}");
            }
            assert_eq!(items.iter().any(|item| item.label.as_deref() == Some("Substitutions")), is_mac);
            assert_eq!(items.iter().any(|item| item.label.as_deref() == Some("Speech")), is_mac);
        }
    }

    #[core::prelude::v1::test]
    fn help_menu_entries_are_ordered_and_bilingual() {
        let zh_template = menu_template_default(true, Locale::Zh);
        let zh_help = zh_template.last().unwrap();
        assert_eq!(zh_help.label.as_deref(), Some("帮助"));
        let zh_items = zh_help.submenu.clone().unwrap();
        let index = |id: &str| zh_items.iter().position(|item| item.id.as_deref() == Some(id)).unwrap();
        assert_eq!(index("open-feedback"), index("help-docs") + 1);
        assert_eq!(index("help-console"), index("open-feedback") + 1);
        assert_eq!(zh_items[index("help-docs")].label.as_deref(), Some("使用文档"));
        assert_eq!(zh_items[index("open-feedback")].label.as_deref(), Some("反馈"));
        assert_eq!(zh_items[index("help-console")].label.as_deref(), Some("控制台"));
        assert_eq!(zh_items[index("open-feedback")].click, Some(MenuClick::OpenFeedback));

        let en_items = menu_template_default(true, Locale::En).last().unwrap().submenu.clone().unwrap();
        assert_eq!(en_items.iter().find(|item| item.id.as_deref() == Some("help-docs")).unwrap().label.as_deref(), Some("Documentation"));
        assert_eq!(en_items.iter().find(|item| item.id.as_deref() == Some("open-feedback")).unwrap().label.as_deref(), Some("Feedback"));
        assert_eq!(en_items.iter().find(|item| item.id.as_deref() == Some("help-console")).unwrap().label.as_deref(), Some("Console"));
    }

    #[core::prelude::v1::test]
    fn help_menu_diagnostics_entries_are_localized() {
        let zh_items = submenu_of(&menu_template_default(true, Locale::Zh), "帮助");
        assert_eq!(zh_items.iter().find(|item| item.id.as_deref() == Some("export-diagnostics")).unwrap().label.as_deref(), Some("导出诊断信息…"));
        assert_eq!(zh_items.iter().find(|item| item.id.as_deref() == Some("open-logs-folder")).unwrap().label.as_deref(), Some("打开日志文件夹"));
        let en_items = submenu_of(&menu_template_default(false, Locale::En), "Help");
        assert_eq!(en_items.iter().find(|item| item.id.as_deref() == Some("export-diagnostics")).unwrap().label.as_deref(), Some("Export Diagnostics…"));
        assert_eq!(en_items.iter().find(|item| item.id.as_deref() == Some("open-logs-folder")).unwrap().label.as_deref(), Some("Open Logs Folder"));
    }

    #[core::prelude::v1::test]
    fn help_menu_performance_trace_label_follows_tracing() {
        for (locale, is_mac, help_label, label, recording) in [
            (Locale::Zh, true, "帮助", "性能录制", "停止性能录制"),
            (Locale::En, true, "Help", "Performance Trace", "Stop Performance Trace"),
        ] {
            let normal = submenu_of(&menu_template(is_mac, locale, &BTreeMap::new(), MenuSuspension::None, false), help_label);
            assert_eq!(normal.iter().find(|item| item.id.as_deref() == Some("performance-trace")).unwrap().label.as_deref(), Some(label));
            let tracing = submenu_of(&menu_template(is_mac, locale, &BTreeMap::new(), MenuSuspension::None, true), help_label);
            assert_eq!(tracing.iter().find(|item| item.id.as_deref() == Some("performance-trace")).unwrap().label.as_deref(), Some(recording));
        }
    }

    #[core::prelude::v1::test]
    fn windows_template_exposes_the_four_approved_menus() {
        let template = windows_menu_template_default(Locale::Zh);
        let top: Vec<(Option<&str>, Option<&str>)> = template.iter().map(|item| (item.id.as_deref(), item.label.as_deref())).collect();
        assert_eq!(
            top,
            vec![
                (Some("file-menu"), Some("文件")),
                (Some("edit-menu"), Some("编辑")),
                (Some("view-menu"), Some("视图")),
                (Some("help-menu"), Some("帮助")),
            ]
        );
        assert_eq!(walk(&template).iter().filter(|item| item.role.as_deref() == Some("close")).count(), 0);
        let file_items = submenu_of(&template, "文件");
        let close = file_items.iter().find(|item| item.id.as_deref() == Some("close-session-view")).unwrap();
        assert_eq!(close.label.as_deref(), Some("关闭窗口"));
        assert_eq!(close.accelerator.as_deref(), Some("CommandOrControl+W"));
        assert!(!walk(&template).iter().any(|item| item.id.as_deref() == Some("toggle-dev-tools")));
        assert!(file_items.iter().any(|item| item.role.as_deref() == Some("quit")));
        assert!(file_items.iter().any(|item| item.id.as_deref() == Some("open-settings")));
    }

    #[core::prelude::v1::test]
    fn windows_template_keeps_development_actions_in_development() {
        let dev = walk(&windows_menu_template(Locale::En, &BTreeMap::new(), MenuSuspension::None, true, false));
        assert!(dev.iter().any(|item| item.role.as_deref() == Some("forceReload")));
        assert!(dev.iter().any(|item| item.id.as_deref() == Some("toggle-dev-tools")));
        let prod = walk(&windows_menu_template(Locale::En, &BTreeMap::new(), MenuSuspension::None, false, false));
        assert!(!prod.iter().any(|item| item.role.as_deref() == Some("forceReload")));
        assert!(!prod.iter().any(|item| item.id.as_deref() == Some("toggle-dev-tools")));
    }

    #[core::prelude::v1::test]
    fn windows_help_keeps_feedback_and_diagnostics_reachable() {
        let help = submenu_of(&windows_menu_template_default(Locale::Zh), "帮助");
        let index = |id: &str| help.iter().position(|item| item.id.as_deref() == Some(id)).unwrap();
        assert_eq!(index("open-feedback"), index("help-docs") + 1);
        assert_eq!(help[index("open-feedback")].label.as_deref(), Some("反馈"));
        assert_eq!(help.iter().find(|item| item.id.as_deref() == Some("export-diagnostics")).unwrap().label.as_deref(), Some("导出诊断信息…"));
        assert_eq!(help.iter().find(|item| item.id.as_deref() == Some("open-logs-folder")).unwrap().label.as_deref(), Some("打开日志文件夹"));
        assert!(help.iter().any(|item| item.role.as_deref() == Some("about")));
        assert_eq!(help.first().unwrap().id.as_deref(), Some("check-for-updates"));
        assert_eq!(help[1].id.as_deref(), Some("retry-connection"));
    }

    #[core::prelude::v1::test]
    fn windows_help_reflects_the_performance_trace_state() {
        let items = walk(&windows_menu_template(Locale::En, &BTreeMap::new(), MenuSuspension::None, true, true));
        assert_eq!(items.iter().find(|item| item.id.as_deref() == Some("performance-trace")).unwrap().label.as_deref(), Some("Stop Performance Trace"));
    }

    #[core::prelude::v1::test]
    fn windows_menu_ids_match_the_ipc_allowed_values() {
        for id in [WindowsMenuId::File, WindowsMenuId::Edit, WindowsMenuId::View, WindowsMenuId::Help] {
            assert!(WINDOWS_MENU_IDS.contains(&id.as_str()));
            assert_eq!(WindowsMenuId::parse(id.as_str()), Some(id));
        }
        assert_eq!(WindowsMenuId::parse("tools"), None);
    }

    #[core::prelude::v1::test]
    fn normalizes_popup_coordinates_for_zoom_and_rejects_invalid_input() {
        assert_eq!(normalize_menu_popup_point(12.4, 40.0, 1.25), Some(MenuPoint { x: 16.0, y: 50.0 }));
        assert_eq!(normalize_menu_popup_point(-2.0, -3.0, 1.0), Some(MenuPoint { x: 0.0, y: 0.0 }));
        assert_eq!(normalize_menu_popup_point(f64::NAN, 1.0, 1.0), None);
        assert_eq!(normalize_menu_popup_point(1.0, 1.0, 0.0), None);
        assert_eq!(normalize_menu_popup_point(1.0, 1.0, -1.0), None);
        assert_eq!(normalize_menu_popup_point(f64::INFINITY, 1.0, 1.0), None);
        assert_eq!(normalize_menu_popup_point(1.0, f64::NAN, 1.0), None);
        assert_eq!(normalize_menu_popup_point(1.0, 1.0, f64::NAN), None);
        // JS Math.round(2.5) === 3 and Math.round(-2.5) === -2.
        assert_eq!(normalize_menu_popup_point(2.5, 0.5, 1.0), Some(MenuPoint { x: 3.0, y: 1.0 }));
        assert_eq!(round_half_up(-2.5), -2.0);
    }

    fn file_menu_tree() -> Vec<MenuItem> {
        vec![MenuItem::new("File")
            .with_id("file-menu")
            .with_submenu(vec![MenuItem::new("One").with_id("one")])]
    }

    fn edit_menu_tree() -> Vec<MenuItem> {
        vec![MenuItem::new("Edit")
            .with_id("edit-menu")
            .with_submenu(vec![MenuItem::new("Two").with_id("two")])]
    }

    #[core::prelude::v1::test]
    fn popup_state_machine_toggles_and_defers() {
        let mut state = MenuState::default();
        let file = vec![MenuItem::new("file")];
        let edit = vec![MenuItem::new("edit")];
        let point = MenuPoint { x: 1.0, y: 2.0 };
        assert_eq!(
            begin_windows_menu_popup(&mut state, WindowsMenuId::File, file.clone(), point),
            PopupPlan::Open { request: 1, menu: file.clone(), point }
        );
        assert_eq!(state.active_windows_menu_id, Some(WindowsMenuId::File));
        assert_eq!(
            begin_windows_menu_popup(&mut state, WindowsMenuId::File, file.clone(), point),
            PopupPlan::ClosedSameMenu { previous: file.clone() }
        );
        assert_eq!(state.active_windows_menu, None);
        assert_eq!(
            begin_windows_menu_popup(&mut state, WindowsMenuId::File, file.clone(), point),
            PopupPlan::Open { request: 3, menu: file.clone(), point }
        );
        assert_eq!(
            begin_windows_menu_popup(&mut state, WindowsMenuId::Edit, edit.clone(), point),
            PopupPlan::Deferred { previous: file, request: 4, id: WindowsMenuId::Edit, menu: edit.clone(), point }
        );
        assert_eq!(state.active_windows_menu, None);
        assert!(!open_deferred(&mut state, 3, WindowsMenuId::Edit, edit.clone()));
        assert!(open_deferred(&mut state, 4, WindowsMenuId::Edit, edit));
        assert_eq!(state.active_windows_menu_id, Some(WindowsMenuId::Edit));
        // A stale callback does not clear the newer menu.
        assert_eq!(complete_popup(&mut state, 3), PopupResult { opened: true });
        assert_eq!(state.active_windows_menu_id, Some(WindowsMenuId::Edit));
        assert_eq!(complete_popup(&mut state, 4), PopupResult { opened: true });
        assert_eq!(state.active_windows_menu_id, None);
    }

    struct FakeWindowsHost {
        platform: Platform,
        native_title_bar: bool,
        window_present: bool,
        zoom: f64,
        popups: Vec<(Vec<MenuItem>, MenuPoint)>,
        callbacks: Vec<Box<dyn FnOnce()>>,
        closed: Vec<Vec<MenuItem>>,
        deferred: Vec<(DeferredPopup, PopupResolve)>,
    }

    impl FakeWindowsHost {
        fn new(platform: Platform, native_title_bar: bool, window_present: bool, zoom: f64) -> Self {
            Self {
                platform,
                native_title_bar,
                window_present,
                zoom,
                popups: Vec::new(),
                callbacks: Vec::new(),
                closed: Vec::new(),
                deferred: Vec::new(),
            }
        }
    }

    impl WindowsMenuHost for FakeWindowsHost {
        fn platform(&self) -> Platform {
            self.platform
        }
        fn is_linux_native_title_bar(&self) -> bool {
            self.native_title_bar
        }
        fn main_window_present(&mut self) -> bool {
            self.window_present
        }
        fn zoom_factor(&mut self) -> f64 {
            self.zoom
        }
        fn close_popup(&mut self, menu: &[MenuItem]) {
            self.closed.push(menu.to_vec());
            self.callbacks.clear();
        }
        fn popup_submenu(&mut self, menu: Vec<MenuItem>, point: MenuPoint, callback: Box<dyn FnOnce()>) {
            self.popups.push((menu, point));
            self.callbacks.push(callback);
        }
        fn defer_open(&mut self, deferred: DeferredPopup, resolve: PopupResolve) {
            self.deferred.push((deferred, resolve));
        }
    }

    fn resolutions() -> (std::rc::Rc<std::cell::RefCell<Vec<PopupResult>>>, std::rc::Rc<std::cell::RefCell<Vec<PopupResult>>>) {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<PopupResult>::new()));
        (seen.clone(), seen)
    }

    #[core::prelude::v1::test]
    fn popup_windows_menu_guards_opens_and_toggles() {
        *lock_menu_state() = MenuState::default();
        lock_menu_state().application_menu = Some([file_menu_tree(), edit_menu_tree()].concat());

        let mut host = FakeWindowsHost::new(Platform::Darwin, false, true, 1.0);
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 12.0, 40.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: false }]);

        host.platform = Platform::Linux;
        host.native_title_bar = true;
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 12.0, 40.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: false }]);

        host.native_title_bar = false;
        host.window_present = false;
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 12.0, 40.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: false }]);

        host.window_present = true;
        host.zoom = 2.0;
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 6.0, 20.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(host.popups.len(), 1);
        assert_eq!(host.popups[0].0, file_menu_tree()[0].submenu.clone().unwrap());
        assert_eq!(host.popups[0].1, MenuPoint { x: 12.0, y: 40.0 });
        assert!(seen.borrow().is_empty());
        (host.callbacks.remove(0))();
        host.popups.clear();
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: true }]);
        assert_eq!(lock_menu_state().active_windows_menu_id, None);

        // Reopen, then a second popup for the same id closes it.
        let (_, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 6.0, 20.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(host.popups.len(), 1);
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 6.0, 20.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: false }]);
        assert_eq!(host.closed.len(), 1);

        // Reopen, then another id defers until the next tick.
        let (_, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::File, 6.0, 20.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert_eq!(host.popups.len(), 2);
        let (seen, out) = resolutions();
        popup_windows_menu(&mut host, WindowsMenuId::Edit, 6.0, 20.0, Box::new(move |result| out.borrow_mut().push(result)));
        assert!(seen.borrow().is_empty());
        assert_eq!(host.deferred.len(), 1);
        let (deferred, resolve) = host.deferred.remove(0);
        assert_eq!(deferred.id, WindowsMenuId::Edit);
        resume_deferred_popup(&mut host, deferred, resolve);
        assert_eq!(host.popups.len(), 3);
        assert_eq!(host.popups[2].0, edit_menu_tree()[0].submenu.clone().unwrap());
        (host.callbacks.remove(0))();
        assert_eq!(*seen.borrow(), vec![PopupResult { opened: true }]);

        *lock_menu_state() = MenuState::default();
    }

    #[core::prelude::v1::test]
    fn editing_routes_to_the_focused_contents_unless_it_is_the_main_window() {
        assert_eq!(editing_command_route(true, false), EditingRoute::Focused);
        assert_eq!(editing_command_route(true, true), EditingRoute::Renderer);
        assert_eq!(editing_command_route(false, false), EditingRoute::Renderer);
        assert_eq!(EditingCommand::Undo.as_str(), "undo");
        assert_eq!(EditingCommand::Redo.as_str(), "redo");
        assert_eq!(EditingCommand::SelectAll.as_str(), "select-all");
    }

    #[core::prelude::v1::test]
    fn close_session_view_routes() {
        assert_eq!(close_session_view_route(Platform::Darwin, false, false), CloseSessionViewRoute::FirstResponder);
        assert_eq!(close_session_view_route(Platform::Win32, false, false), CloseSessionViewRoute::Noop);
        assert_eq!(close_session_view_route(Platform::Linux, false, false), CloseSessionViewRoute::Noop);
        assert_eq!(close_session_view_route(Platform::Darwin, true, false), CloseSessionViewRoute::CloseFocused);
        assert_eq!(close_session_view_route(Platform::Win32, true, true), CloseSessionViewRoute::Renderer);
    }

    #[core::prelude::v1::test]
    fn browser_reload_routes_and_devtools_toggle() {
        assert_eq!(browser_reload_route(true, false, true), BrowserReloadRoute::Focused);
        assert_eq!(browser_reload_route(true, true, true), BrowserReloadRoute::Renderer);
        assert_eq!(browser_reload_route(false, false, true), BrowserReloadRoute::Renderer);
        assert_eq!(browser_reload_route(true, false, false), BrowserReloadRoute::Renderer);
        assert_eq!(dev_tools_toggle(true), DevToolsToggle::Close);
        assert_eq!(dev_tools_toggle(false), DevToolsToggle::Open);
        assert_eq!(dev_tools_mode(Platform::Linux, false), "right");
        assert_eq!(dev_tools_mode(Platform::Linux, true), "detach");
        assert_eq!(dev_tools_mode(Platform::Darwin, false), "detach");
        assert_eq!(dev_tools_mode(Platform::Win32, false), "detach");
    }

    #[core::prelude::v1::test]
    fn update_check_step_opens_the_dialog_or_shows_a_message() {
        let strings = menu_strings(Locale::En);
        assert_eq!(
            update_check_menu_step(&UpdateCheckResult::Available { version: Some("1.2.3".into()) }, &strings),
            UpdateCheckMenuStep::OpenUpdateDialog
        );
        match update_check_menu_step(&UpdateCheckResult::Latest, &strings) {
            UpdateCheckMenuStep::Show(options) => {
                assert_eq!(options.message_type, MessageBoxType::Info);
                assert_eq!(options.message, "Check for Updates");
                assert_eq!(options.detail.as_deref(), Some("You're on the latest version."));
                assert_eq!(options.buttons, vec!["OK".to_string()]);
            }
            other => panic!("{other:?}"),
        }
        match update_check_menu_step(&UpdateCheckResult::Unsupported, &strings) {
            UpdateCheckMenuStep::Show(options) => {
                assert_eq!(options.message_type, MessageBoxType::Info);
                assert_eq!(options.detail.as_deref(), Some("Update checks are unavailable in development builds."));
            }
            other => panic!("{other:?}"),
        }
        match update_check_menu_step(&UpdateCheckResult::Error { message: UPDATE_CHECK_TIMED_OUT.into() }, &strings) {
            UpdateCheckMenuStep::Show(options) => {
                assert_eq!(options.message_type, MessageBoxType::Error);
                assert_eq!(options.detail.as_deref(), Some("The update check timed out. Check your network and try again."));
            }
            other => panic!("{other:?}"),
        }
        match update_check_menu_step(&UpdateCheckResult::Error { message: "boom".into() }, &strings) {
            UpdateCheckMenuStep::Show(options) => assert_eq!(options.detail.as_deref(), Some("Update check failed: boom")),
            other => panic!("{other:?}"),
        }
        assert_eq!(UPDATE_CHECK_TIMED_OUT, "update check timed out");
    }

    #[core::prelude::v1::test]
    fn trace_toggle_step_reports_failures_with_the_kept_path() {
        let strings = menu_strings(Locale::Zh);
        assert_eq!(trace_toggle_menu_step(&TraceToggleResult::Started, &strings), None);
        assert_eq!(trace_toggle_menu_step(&TraceToggleResult::Discarded, &strings), None);
        assert_eq!(trace_toggle_menu_step(&TraceToggleResult::Busy, &strings), None);
        assert_eq!(trace_toggle_menu_step(&TraceToggleResult::Saved { path: "a".into() }, &strings), None);
        let options = trace_toggle_menu_step(&TraceToggleResult::Error { message: "bad".into(), kept_at: None }, &strings).unwrap();
        assert_eq!(options.message_type, MessageBoxType::Error);
        assert_eq!(options.message, "性能录制失败:bad");
        assert_eq!(options.buttons, vec!["好".to_string()]);
        let kept = trace_toggle_menu_step(&TraceToggleResult::Error { message: "bad".into(), kept_at: Some("C:/x.pftrace".into()) }, &strings).unwrap();
        assert_eq!(kept.message, "性能录制失败:bad\n录制文件已保留在 C:/x.pftrace");
    }

    #[core::prelude::v1::test]
    fn linux_native_title_bar_reads_exactly_true() {
        assert!(!is_linux_native_title_bar_in(&Value::Null));
        assert!(!is_linux_native_title_bar_in(&json!({})));
        assert!(is_linux_native_title_bar_in(&json!({ "linuxNativeTitleBar": true })));
        assert!(!is_linux_native_title_bar_in(&json!({ "linuxNativeTitleBar": "true" })));
        assert!(!is_linux_native_title_bar_in(&json!({ "linuxNativeTitleBar": 1 })));
        assert!(!is_linux_native_title_bar_in(&json!([])));
        assert!(uses_custom_title_bar(Platform::Win32, false));
        assert!(uses_custom_title_bar(Platform::Win32, true));
        assert!(uses_custom_title_bar(Platform::Linux, false));
        assert!(!uses_custom_title_bar(Platform::Linux, true));
        assert!(!uses_custom_title_bar(Platform::Darwin, false));
        assert_eq!(Platform::from_str("win32"), Platform::Win32);
        assert_eq!(Platform::from_str("darwin"), Platform::Darwin);
        assert_eq!(Platform::from_str("linux"), Platform::Linux);
        assert_eq!(Platform::Win32.as_str(), "win32");
    }

    #[core::prelude::v1::test]
    fn mac_terminal_suspension_leaves_other_items_untouched() {
        let template = menu_template(true, Locale::En, &BTreeMap::new(), MenuSuspension::Terminal, false);
        // Only Ctrl-only role-less accelerators are deregistered; plain mod accelerators stay armed.
        let new_chat = find_menu_item_deep(&template, "new-chat").unwrap();
        assert_eq!(new_chat.accelerator.as_deref(), Some("CommandOrControl+N"));
        assert_eq!(new_chat.registerAccelerator, None);
        // The toggle-terminal default is `ctrl+`` → Control, so it is deregistered.
        let toggle = find_menu_item_deep(&template, "toggle-terminal").unwrap();
        assert_eq!(toggle.accelerator, None);
        assert_eq!(toggle.registerAccelerator, Some(false));
        // Role items keep their role and metadata.
        let force_reload = walk(&template)
            .into_iter()
            .find(|item| item.role.as_deref() == Some("forceReload"))
            .unwrap();
        assert_eq!(force_reload.registerAccelerator, None);
    }

    struct FakeBuildHost {
        platform: Platform,
        native_title_bar: bool,
        locale: Option<String>,
        packaged: bool,
        tracing: bool,
        installed: Vec<Vec<MenuItem>>,
        hidden: u32,
    }

    impl MenuBuildHost for FakeBuildHost {
        fn platform(&self) -> Platform {
            self.platform
        }
        fn is_linux_native_title_bar(&self) -> bool {
            self.native_title_bar
        }
        fn app_locale(&mut self) -> Option<String> {
            self.locale.clone()
        }
        fn is_packaged(&mut self) -> bool {
            self.packaged
        }
        fn tracing(&mut self) -> bool {
            self.tracing
        }
        fn install_application_menu(&mut self, template: Vec<MenuItem>) {
            self.installed.push(template);
        }
        fn hide_menu_bar(&mut self) {
            self.hidden += 1;
        }
    }

    fn build_host(platform: Platform, native_title_bar: bool) -> FakeBuildHost {
        FakeBuildHost {
            platform,
            native_title_bar,
            locale: Some("en-US".into()),
            packaged: true,
            tracing: false,
            installed: Vec::new(),
            hidden: 0,
        }
    }

    #[core::prelude::v1::test]
    fn build_menu_platform_selection() {
        *test_lock(menu_locale_cell()) = Some(Locale::En);
        *lock_menu_state() = MenuState::default();

        let mut linux = build_host(Platform::Linux, false);
        build_menu(&mut linux);
        let ids: Vec<Option<String>> = linux.installed[0].iter().map(|item| item.id.clone()).collect();
        assert_eq!(
            ids,
            vec![
                Some("file-menu".to_string()),
                Some("edit-menu".to_string()),
                Some("view-menu".to_string()),
                Some("help-menu".to_string())
            ]
        );
        assert_eq!(linux.hidden, 1);

        let mut opt_out = build_host(Platform::Linux, true);
        build_menu(&mut opt_out);
        assert!(!opt_out.installed[0].iter().any(|item| item.id.as_deref() == Some("file-menu")));
        assert_eq!(opt_out.hidden, 0);

        let mut darwin = build_host(Platform::Darwin, false);
        build_menu(&mut darwin);
        assert_eq!(darwin.installed[0][0].label.as_deref(), Some("Kimi Code"));
        assert_eq!(darwin.hidden, 0);

        // The installed template is kept as the application menu for popups.
        assert!(lock_menu_state().application_menu.is_some());
        *test_lock(menu_locale_cell()) = None;
        *lock_menu_state() = MenuState::default();
    }
}
