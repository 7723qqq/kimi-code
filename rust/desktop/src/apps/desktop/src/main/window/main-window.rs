//! Port of `apps/desktop/src/main/window/main-window.ts` (810 lines).
//!
//! The Electron surface (BaseWindow/WebContentsView construction, native
//! theme, screen, dialogs, event registration) is injected through
//! [`MainWindowHost`], so the bounds persistence, the title-bar/vibrancy
//! option builders, the quit flags, the renderer-ready/launch-action gating,
//! the startup screen and the per-window event state machine are plain logic
//! exercisable without Electron.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::apps::desktop::src::main::app::lifecycle::LaunchActionRequest;
use crate::apps::desktop::src::main::ipc::bridge::windowBridge::SESSION_LINKS_ARG;
use crate::apps::desktop::src::main::window::window_diagnostics::redact_url_for_log;
use crate::apps::desktop::src::shared::identity::DESKTOP_DISPLAY_NAME;

pub const TS_SOURCE: &str = "apps/desktop/src/main/window/main-window.ts";
pub const TS_LINES: usize = 810;

pub const TS_FUNCTIONS: &[&str] = &["createMainWindow", "getMainWindow", "windowForWebContents", "focusedWindowWebContents", "focusMainRendererOnWindowFocus", "showMainWindow", "markQuitting", "isMarkedQuitting", "reportIfStillRunning", "isQuitConfirmSkipped", "cancelQuitting", "shouldHideOnClose", "installWindowsSessionEndWatch", "isRendererReady", "onMainWindowGone", "addMainWindowCloseInterceptor", "isAppRendererUrl", "selectSessionInRenderer", "drainLaunchActions", "sendLaunchAction", "sendMenuActionWhenReady", "markRendererUiMounted", "sendToRenderer", "looksMaximizedBounds", "clampBoundsToWorkArea", "shouldPersistBounds", "usesCustomTitleBar", "titleBarWindowOptions", "applyTitleBarOverlay", "devToolsMode", "vibrancyWindowOptions", "windowsWindowOptions", "windowsAppDetails", "applyWindowVibrancy", "setScreenActionHandler", "showStartupScreen", "createWindow"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MainWindow", "interface"),
    ("createMainWindow", "function"),
    ("getMainWindow", "function"),
    ("windowForWebContents", "function"),
    ("focusedWindowWebContents", "function"),
    ("focusMainRendererOnWindowFocus", "function"),
    ("showMainWindow", "function"),
    ("markQuitting", "function"),
    ("isMarkedQuitting", "function"),
    ("reportIfStillRunning", "function"),
    ("isQuitConfirmSkipped", "function"),
    ("cancelQuitting", "function"),
    ("shouldHideOnClose", "function"),
    ("installWindowsSessionEndWatch", "function"),
    ("isRendererReady", "function"),
    ("onMainWindowGone", "function"),
    ("addMainWindowCloseInterceptor", "function"),
    ("isAppRendererUrl", "function"),
    ("selectSessionInRenderer", "function"),
    ("drainLaunchActions", "function"),
    ("sendLaunchAction", "function"),
    ("sendMenuActionWhenReady", "function"),
    ("markRendererUiMounted", "function"),
    ("sendToRenderer", "function"),
    ("looksMaximizedBounds", "function"),
    ("clampBoundsToWorkArea", "function"),
    ("shouldPersistBounds", "function"),
    ("usesCustomTitleBar", "function"),
    ("titleBarWindowOptions", "function"),
    ("applyTitleBarOverlay", "function"),
    ("devToolsMode", "function"),
    ("vibrancyWindowOptions", "function"),
    ("windowsWindowOptions", "function"),
    ("windowsAppDetails", "function"),
    ("applyWindowVibrancy", "function"),
    ("setScreenActionHandler", "function"),
    ("showStartupScreen", "function"),
    ("createWindow", "function"),
];

// ---------------------------------------------------------------------------
// Constants.
// ---------------------------------------------------------------------------

/// main-window.ts: HOST_VIEW_RESIZE_EVENTS.
pub const HOST_VIEW_RESIZE_EVENTS: [WindowEvent; 6] = [
    WindowEvent::Resize,
    WindowEvent::Maximize,
    WindowEvent::Unmaximize,
    WindowEvent::EnterFullScreen,
    WindowEvent::LeaveFullScreen,
    WindowEvent::Restore,
];

/// main-window.ts: DEFAULT_BOUNDS.
pub const DEFAULT_BOUNDS_WIDTH: f64 = 1440.0;
pub const DEFAULT_BOUNDS_HEIGHT: f64 = 900.0;

/// main-window.ts: MIN_VISIBLE_PX.
pub const MIN_VISIBLE_PX: f64 = 100.0;

/// main-window.ts: TRAFFIC_LIGHT_POSITION.
pub const TRAFFIC_LIGHT_X: f64 = 16.0;
pub const TRAFFIC_LIGHT_Y: f64 = 17.0;

/// main-window.ts: WINDOWS_TITLEBAR_HEIGHT.
pub const WINDOWS_TITLEBAR_HEIGHT: f64 = 40.0;

/// The transparent overlay/background colour used across this module.
pub const TRANSPARENT_BACKGROUND: &str = "#00000000";
pub const TITLEBAR_SYMBOL_DARK: &str = "#f2f2f2";
pub const TITLEBAR_SYMBOL_LIGHT: &str = "#202020";
pub const MAIN_WINDOW_TITLE: &str = "Kimi Code";
pub const MAIN_WINDOW_MIN_WIDTH: f64 = 900.0;
pub const MAIN_WINDOW_MIN_HEIGHT: f64 = 480.0;
pub const NATIVE_OVERLAY_HOST_ARG: &str = "--kimi-native-overlay-host";
pub const PRELOAD_FILE: &str = "preload.cjs";
pub const WINDOW_STATE_FILE: &str = "window-state.json";

/// createWindow's renderer recovery budget.
pub const MAX_RENDERER_RECOVERY_ATTEMPTS: u32 = 2;
/// createWindow's delay before the recovery budget resets.
pub const RENDERER_RECOVERY_RESET_MS: u64 = 60_000;

/// The `showQuietWindow` position on win32 is `{0, 0}`; elsewhere the window
/// is parked off-screen at `-32000`.
pub const QUIET_OFFSCREEN_POSITION: f64 = -32000.0;

/// The one-shot startup phase names.
pub const STARTUP_PHASE_WINDOW_SHOWN: &str = "window_shown";
pub const STARTUP_PHASE_RENDERER_LOADED: &str = "renderer_loaded";
pub const STARTUP_PHASE_RENDERER_READY: &str = "renderer_ready";

/// The `pendingHideReason` values.
pub const HIDE_REASON_CLOSE_TO_TRAY: &str = "close_to_tray";
pub const HIDE_REASON_DEACTIVATE: &str = "deactivate";

// IPC channel names (ipc-channels.ts); the Rust ipc_channels module owns the
// same protocol strings.
pub const IPC_TRAY_SELECT_SESSION: &str = "kimi:tray-select-session";
pub const IPC_LAUNCH_ACTION: &str = "kimi:launch-action";
pub const IPC_MENU_ACTION: &str = "kimi:menu-action";
pub const IPC_FAILURE_TOAST: &str = "kimi:failure-toast";
pub const IPC_FULLSCREEN_CHANGED: &str = "kimi:fullscreen-changed";

// ---------------------------------------------------------------------------
// Window events and handlers.
// ---------------------------------------------------------------------------

/// The window and webContents events this module subscribes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowEvent {
    Resize,
    Maximize,
    Unmaximize,
    EnterFullScreen,
    LeaveFullScreen,
    Restore,
    Closed,
    Focus,
    Show,
    Hide,
    Minimize,
    Close,
    WillNavigate,
    PageTitleUpdated,
    DidStartNavigation,
    DidNavigate,
    DidStopLoading,
    DidFailLoad,
    DidFailProvisionalLoad,
    RenderProcessGone,
    DidFinishLoad,
}

impl WindowEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resize => "resize",
            Self::Maximize => "maximize",
            Self::Unmaximize => "unmaximize",
            Self::EnterFullScreen => "enter-full-screen",
            Self::LeaveFullScreen => "leave-full-screen",
            Self::Restore => "restore",
            Self::Closed => "closed",
            Self::Focus => "focus",
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Minimize => "minimize",
            Self::Close => "close",
            Self::WillNavigate => "will-navigate",
            Self::PageTitleUpdated => "page-title-updated",
            Self::DidStartNavigation => "did-start-navigation",
            Self::DidNavigate => "did-navigate",
            Self::DidStopLoading => "did-stop-loading",
            Self::DidFailLoad => "did-fail-load",
            Self::DidFailProvisionalLoad => "did-fail-provisional-load",
            Self::RenderProcessGone => "render-process-gone",
            Self::DidFinishLoad => "did-finish-load",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "resize" => Self::Resize,
            "maximize" => Self::Maximize,
            "unmaximize" => Self::Unmaximize,
            "enter-full-screen" => Self::EnterFullScreen,
            "leave-full-screen" => Self::LeaveFullScreen,
            "restore" => Self::Restore,
            "closed" => Self::Closed,
            "focus" => Self::Focus,
            "show" => Self::Show,
            "hide" => Self::Hide,
            "minimize" => Self::Minimize,
            "close" => Self::Close,
            "will-navigate" => Self::WillNavigate,
            "page-title-updated" => Self::PageTitleUpdated,
            "did-start-navigation" => Self::DidStartNavigation,
            "did-navigate" => Self::DidNavigate,
            "did-stop-loading" => Self::DidStopLoading,
            "did-fail-load" => Self::DidFailLoad,
            "did-fail-provisional-load" => Self::DidFailProvisionalLoad,
            "render-process-gone" => Self::RenderProcessGone,
            "did-finish-load" => Self::DidFinishLoad,
            _ => return None,
        })
    }
}

/// What a subscribed handler asks the event loop to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandlerOutcome {
    #[default]
    Continue,
    PreventDefault,
}

/// The Electron `event` object handed to a listener: the prevented flag plus
/// the event arguments as data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventRecord {
    pub prevented: bool,
    pub payload: Value,
}

impl EventRecord {
    pub fn new(payload: Value) -> Self {
        Self { prevented: false, payload }
    }

    pub fn prevent_default(&mut self) {
        self.prevented = true;
    }
}

/// A window/webContents listener registered on the host.
pub type HostWindowHandler = Box<dyn FnMut(&mut dyn MainWindowHost, &mut EventRecord) -> HandlerOutcome>;

// ---------------------------------------------------------------------------
// MainWindow shape (BaseWindow + host view + web contents).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContentSize {
    pub width: i64,
    pub height: i64,
}

/// `MainWindow extends BaseWindow` with `hostView` / `webContents` /
/// `loadURL` added by `createMainWindow`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MainWindow {
    pub id: u64,
    pub host_view_id: u64,
    pub web_contents_id: u64,
}

/// The `WebContentsView` `createMainWindow` adds to `contentView`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebContentsViewInfo {
    pub id: u64,
    pub web_contents_id: u64,
}

/// The `webPreferences` handed to the host view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebPreferences {
    pub preload: String,
    pub additional_arguments: Vec<String>,
    pub context_isolation: bool,
    pub node_integration: bool,
    pub sandbox: bool,
    pub background_throttling: Option<bool>,
}

/// The constructor options `createWindow` assembles.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseWindowOptions {
    pub bounds: WindowBoundsSpec,
    pub show: Option<bool>,
    pub enable_larger_than_screen: Option<bool>,
    pub min_width: f64,
    pub min_height: f64,
    pub vibrancy: Option<Vibrancy>,
    pub visual_effect_state: Option<VisualEffectState>,
    pub background_color: String,
    pub icon: Option<String>,
    pub title: String,
    pub title_bar: TitleBarWindowOptions,
}

impl Default for BaseWindowOptions {
    fn default() -> Self {
        Self {
            bounds: WindowBoundsSpec::default(),
            show: None,
            enable_larger_than_screen: None,
            min_width: MAIN_WINDOW_MIN_WIDTH,
            min_height: MAIN_WINDOW_MIN_HEIGHT,
            vibrancy: None,
            visual_effect_state: None,
            background_color: TRANSPARENT_BACKGROUND.to_string(),
            icon: None,
            title: MAIN_WINDOW_TITLE.to_string(),
            title_bar: TitleBarWindowOptions::default(),
        }
    }
}

/// The `{width,height,x?,y?}` bounds a window is constructed with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowBoundsSpec {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

impl Default for WindowBoundsSpec {
    fn default() -> Self {
        Self { width: DEFAULT_BOUNDS_WIDTH, height: DEFAULT_BOUNDS_HEIGHT, x: None, y: None }
    }
}

// ---------------------------------------------------------------------------
// Bounds.
// ---------------------------------------------------------------------------

/// The `WindowBounds` interface: `{width, height, x?, y?}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowBounds {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self { width: DEFAULT_BOUNDS_WIDTH, height: DEFAULT_BOUNDS_HEIGHT, x: None, y: None }
    }
}

impl WindowBounds {
    pub fn to_spec(self) -> WindowBoundsSpec {
        WindowBoundsSpec { width: self.width, height: self.height, x: self.x, y: self.y }
    }

    /// The TS `JSON.stringify({ width, height, x, y })` shape; absent
    /// coordinates are dropped exactly like `undefined` object values.
    pub fn to_state_value(self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("width".into(), json!(self.width));
        map.insert("height".into(), json!(self.height));
        if let Some(x) = self.x {
            map.insert("x".into(), json!(x));
        }
        if let Some(y) = self.y {
            map.insert("y".into(), json!(y));
        }
        Value::Object(map)
    }
}

/// A display work area `{x, y, width, height}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for WorkArea {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, width: DEFAULT_BOUNDS_WIDTH, height: DEFAULT_BOUNDS_HEIGHT }
    }
}

/// A `{width, height}` pair (the `workArea` only needs these two fields).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
}

impl From<WorkArea> for WindowSize {
    fn from(area: WorkArea) -> Self {
        Self { width: area.width, height: area.height }
    }
}

/// main-window.ts: looksMaximizedBounds.
pub fn looks_maximized_bounds(bounds: &WindowBoundsSpec, work_area: &WindowSize) -> bool {
    bounds.width >= work_area.width * 0.95 && bounds.height >= work_area.height * 0.95
}

/// main-window.ts: clampBoundsToWorkArea.
pub fn clamp_bounds_to_work_area(bounds: &WindowBoundsSpec, work_area: &WorkArea) -> WindowBoundsSpec {
    let (Some(x0), Some(y0)) = (bounds.x, bounds.y) else {
        return *bounds;
    };
    let x = (x0.max(work_area.x - bounds.width + MIN_VISIBLE_PX)).min(work_area.x + work_area.width - MIN_VISIBLE_PX);
    let y = (y0.max(work_area.y)).min(work_area.y + work_area.height - MIN_VISIBLE_PX);
    if x == x0 && y == y0 {
        *bounds
    } else {
        WindowBoundsSpec { x: Some(x), y: Some(y), ..*bounds }
    }
}

/// main-window.ts: shouldPersistBounds.
pub fn should_persist_bounds(maximized: bool, fullscreen: bool) -> bool {
    !maximized && !fullscreen
}

/// main-window.ts: the `loadBounds` parse: a saved JSON object where
/// `width`/`height` are numbers; `x`/`y` are kept only when they are numbers.
pub fn parse_saved_bounds(text: &str) -> Option<WindowBounds> {
    let parsed: Value = serde_json::from_str(text).ok()?;
    let width = parsed.get("width").and_then(Value::as_f64)?;
    let height = parsed.get("height").and_then(Value::as_f64)?;
    Some(WindowBounds {
        width,
        height,
        x: parsed.get("x").and_then(Value::as_f64),
        y: parsed.get("y").and_then(Value::as_f64),
    })
}

/// main-window.ts: the `loadBounds` decision once the saved bounds and the
/// matching display work area are known. A saved size that fills the work
/// area is a maximized leftover, so the defaults are used instead.
pub fn restore_bounds(saved: WindowBounds, work_area: &WorkArea) -> WindowBoundsSpec {
    let spec = saved.to_spec();
    if looks_maximized_bounds(&spec, &WindowSize::from(*work_area)) {
        return WindowBoundsSpec::default();
    }
    clamp_bounds_to_work_area(&spec, work_area)
}

/// main-window.ts: saveBounds chooses the live or the normal bounds from the
/// window state.
pub fn bounds_to_save(maximized: bool, fullscreen: bool, current: WindowBounds, normal: WindowBounds) -> WindowBounds {
    if should_persist_bounds(maximized, fullscreen) {
        current
    } else {
        normal
    }
}

/// main-window.ts: saveBounds writes the JSON state file (mkdir -p first).
pub fn save_bounds_file(state_path: &Path, bounds: WindowBounds) -> std::io::Result<()> {
    if let Some(parent) = state_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(state_path, bounds.to_state_value().to_string())
}

/// main-window.ts: loadBounds. The state file is read; the display is the
/// primary one when no x was saved, otherwise the display matching the saved
/// bounds (`y ?? 0`). A missing or unparsable file falls back to the defaults.
pub fn load_bounds(screen: &mut dyn MainWindowHost, state_path: &Path) -> WindowBoundsSpec {
    let saved = std::fs::read_to_string(state_path)
        .ok()
        .and_then(|text| parse_saved_bounds(&text));
    let Some(saved) = saved else {
        return WindowBoundsSpec::default();
    };
    let work_area = if saved.x.is_none() {
        screen.primary_work_area()
    } else {
        screen.work_area_matching(WindowBoundsSpec {
            x: saved.x,
            y: Some(saved.y.unwrap_or(0.0)),
            width: saved.width,
            height: saved.height,
        })
    };
    restore_bounds(saved, &work_area)
}

// ---------------------------------------------------------------------------
// Title bar / vibrancy / window options.
// ---------------------------------------------------------------------------

/// main-window.ts: usesCustomTitleBar.
pub fn uses_custom_title_bar(platform: &str, linux_native_title_bar: bool) -> bool {
    platform == "win32" || (platform == "linux" && !linux_native_title_bar)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleBarStyle {
    #[default]
    Default,
    Hidden,
}

impl TitleBarStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Hidden => "hidden",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TitleBarOverlay {
    pub color: String,
    pub symbol_color: String,
    pub height: f64,
}

impl Default for TitleBarOverlay {
    fn default() -> Self {
        Self {
            color: TRANSPARENT_BACKGROUND.to_string(),
            symbol_color: TITLEBAR_SYMBOL_LIGHT.to_string(),
            height: WINDOWS_TITLEBAR_HEIGHT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TrafficLightPosition {
    pub x: f64,
    pub y: f64,
}

/// The `Partial<Pick<BaseWindowConstructorOptions, 'frame' | 'titleBarStyle'
/// | 'titleBarOverlay' | 'trafficLightPosition'>>` returned by
/// `titleBarWindowOptions`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TitleBarWindowOptions {
    pub frame: Option<bool>,
    pub title_bar_style: TitleBarStyle,
    pub title_bar_overlay: Option<TitleBarOverlay>,
    pub traffic_light_position: Option<TrafficLightPosition>,
}

/// main-window.ts: titleBarWindowOptions.
pub fn title_bar_window_options(platform: &str, dark: bool, linux_native_title_bar: bool) -> TitleBarWindowOptions {
    if platform == "darwin" {
        return TitleBarWindowOptions {
            title_bar_style: TitleBarStyle::Hidden,
            traffic_light_position: Some(TrafficLightPosition { x: TRAFFIC_LIGHT_X, y: TRAFFIC_LIGHT_Y }),
            ..Default::default()
        };
    }
    if platform == "win32" {
        return TitleBarWindowOptions {
            title_bar_style: TitleBarStyle::Hidden,
            title_bar_overlay: Some(title_bar_overlay(dark)),
            ..Default::default()
        };
    }
    if platform == "linux" && !linux_native_title_bar {
        return TitleBarWindowOptions {
            frame: Some(false),
            title_bar_style: TitleBarStyle::Hidden,
            title_bar_overlay: Some(title_bar_overlay(dark)),
            ..Default::default()
        };
    }
    TitleBarWindowOptions { title_bar_style: TitleBarStyle::Default, ..Default::default() }
}

fn title_bar_overlay(dark: bool) -> TitleBarOverlay {
    TitleBarOverlay {
        color: TRANSPARENT_BACKGROUND.to_string(),
        symbol_color: if dark { TITLEBAR_SYMBOL_DARK } else { TITLEBAR_SYMBOL_LIGHT }.to_string(),
        height: WINDOWS_TITLEBAR_HEIGHT,
    }
}

/// main-window.ts: the `setTitleBarOverlay` payload `applyTitleBarOverlay`
/// sends for the current native-theme colour.
pub fn title_bar_overlay_for(dark: bool) -> TitleBarOverlay {
    title_bar_overlay(dark)
}

/// main-window.ts: devToolsMode.
pub fn dev_tools_mode(platform: &str, linux_native_title_bar: bool) -> &'static str {
    if platform == "linux" && uses_custom_title_bar(platform, linux_native_title_bar) {
        "right"
    } else {
        "detach"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vibrancy {
    Menu,
}

impl Vibrancy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Menu => "menu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualEffectState {
    Active,
}

impl VisualEffectState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
        }
    }
}

/// The return shape of `vibrancyWindowOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VibrancyWindowOptions {
    pub vibrancy: Option<Vibrancy>,
    pub visual_effect_state: Option<VisualEffectState>,
    pub background_color: String,
}

/// main-window.ts: vibrancyWindowOptions.
pub fn vibrancy_window_options(platform: &str, dark: bool) -> VibrancyWindowOptions {
    if platform == "darwin" {
        return VibrancyWindowOptions {
            vibrancy: Some(Vibrancy::Menu),
            visual_effect_state: Some(VisualEffectState::Active),
            background_color: TRANSPARENT_BACKGROUND.to_string(),
        };
    }
    VibrancyWindowOptions {
        vibrancy: None,
        visual_effect_state: None,
        background_color: screen_background_color(dark).to_string(),
    }
}

/// `Pick<BaseWindowConstructorOptions, 'icon'>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowsWindowOptions {
    pub icon: Option<String>,
}

/// `win32path.join(a, b, ...)`: join with backslashes and normalize `.` /
/// `..` segments and repeated separators.
pub fn win32_join(segments: &[&str]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut prefix = String::new();
    for (index, segment) in segments.iter().enumerate() {
        if index == 0 && segment.starts_with(['/', '\\']) {
            // `win32path` normalizes a root separator to a backslash.
            prefix = "\\".to_string();
        }
        for part in segment.split(['/', '\\']) {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.last().is_some_and(|last| last != "..") {
                        parts.pop();
                    } else if prefix.is_empty() {
                        parts.push("..".to_string());
                    }
                }
                other => parts.push(other.to_string()),
            }
        }
    }
    let mut out = prefix;
    out.push_str(&parts.join("\\"));
    out
}

/// main-window.ts: windowsWindowOptions.
pub fn windows_window_options(platform: &str, is_packaged: bool, bundle_dir: &str, resources_path: &str) -> WindowsWindowOptions {
    if platform != "win32" {
        return WindowsWindowOptions::default();
    }
    WindowsWindowOptions {
        icon: Some(if is_packaged {
            win32_join(&[resources_path, "build", "icon.ico"])
        } else {
            win32_join(&[bundle_dir, "..", "build", "icon.ico"])
        }),
    }
}

/// `AppDetailsOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDetails {
    pub app_id: String,
    pub app_icon_path: String,
    pub app_icon_index: i64,
    pub relaunch_command: String,
    pub relaunch_display_name: String,
}

/// main-window.ts: windowsAppDetails.
pub fn windows_app_details(
    platform: &str,
    is_packaged: bool,
    icon_path: Option<&str>,
    exec_path: &str,
    app_path: &str,
    version: &str,
) -> Option<AppDetails> {
    if platform != "win32" {
        return None;
    }
    let icon_path = icon_path?;
    let relaunch_args: Vec<&str> = if is_packaged { vec![exec_path] } else { vec![exec_path, app_path] };
    let relaunch_command = relaunch_args
        .iter()
        .map(|arg| quote_windows_command_line_arg(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let relaunch_display_name = if is_packaged {
        if is_preview_version(version) {
            format!("{DESKTOP_DISPLAY_NAME} Preview")
        } else {
            DESKTOP_DISPLAY_NAME.to_string()
        }
    } else {
        format!("{DESKTOP_DISPLAY_NAME} Dev")
    };
    Some(AppDetails {
        app_id: windows_app_id(is_packaged, version),
        app_icon_path: icon_path.to_string(),
        app_icon_index: 0,
        relaunch_command,
        relaunch_display_name,
    })
}

// ---------------------------------------------------------------------------
// Quit flags.
// ---------------------------------------------------------------------------

/// The module-level quit flags (`isQuitting`, `quitConfirmSkipped`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuitFlags {
    pub is_quitting: bool,
    pub quit_confirm_skipped: bool,
}

impl QuitFlags {
    pub fn mark_quitting(&mut self) {
        self.is_quitting = true;
        self.quit_confirm_skipped = true;
    }

    pub fn cancel_quitting(&mut self) {
        self.is_quitting = false;
    }

    /// isQuitConfirmSkipped: also skipped in any e2e window mode.
    pub fn is_quit_confirm_skipped(&self, e2e_mode: Option<E2eWindowMode>) -> bool {
        self.quit_confirm_skipped || e2e_mode.is_some()
    }
}

/// main-window.ts: shouldHideOnClose.
pub fn should_hide_on_close(platform: &str, quitting: bool) -> bool {
    (platform == "darwin" || platform == "win32") && !quitting
}

/// The `session-end` event payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionEndEvent {
    pub reasons: Vec<String>,
}

/// main-window.ts: installWindowsSessionEndWatch.
pub fn install_windows_session_end_watch(platform: &str, win: &mut dyn BaseWindowLike, mark_ending: &mut dyn FnMut(&[String])) {
    if platform != "win32" {
        return;
    }
    win.on_session_end(&mut |event| mark_ending(&event.reasons));
}

/// main-window.ts: the `session-end` callback body (log, mark quitting, mark
/// a clean exit), drained from the state by the host.
pub fn handle_session_end(host: &mut dyn MainWindowHost, reasons: &[String]) {
    host.log_info(&format!("[power] session-end reasons={}", reasons.join(",")));
    mark_quitting();
    host.mark_clean_exit();
}

// ---------------------------------------------------------------------------
// Renderer ready / actions gating.
// ---------------------------------------------------------------------------

/// The web contents state `sendToRenderer` and the flush guard read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RendererContentsState {
    pub destroyed: bool,
    pub crashed: bool,
    pub loading_main_frame: bool,
}

/// main-window.ts: isAppRendererUrl.
pub fn is_app_renderer_url(url: &str) -> bool {
    url.starts_with("app://") || url.starts_with("http://") || url.starts_with("https://")
}

// The TS `url.startsWith('https://')` is covered above.

/// The renderer gating flags and pending actions `flushRendererActions`
/// drains (module-level in the TS).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RendererActions {
    pub renderer_ready: bool,
    pub renderer_actions_ready: bool,
    pub pending_tray_session_select: Option<String>,
    pub pending_launch_actions: Vec<LaunchActionRequest>,
    pub pending_menu_actions: Vec<String>,
}

impl RendererActions {
    /// drainLaunchActions.
    pub fn drain_launch_actions(pending: &mut Vec<LaunchActionRequest>) -> Vec<LaunchActionRequest> {
        std::mem::take(pending)
    }

    pub fn select_session(&mut self, session_id: &str) {
        self.pending_tray_session_select = Some(session_id.to_string());
    }

    pub fn send_launch_action(&mut self, action: LaunchActionRequest) {
        self.pending_launch_actions.push(action);
    }

    pub fn send_menu_action(&mut self, action: &str) {
        self.pending_menu_actions.push(action.to_string());
    }

    /// markRendererUiMounted: only an app renderer URL marks the UI mounted.
    pub fn mark_ui_mounted(&mut self, url: &str) -> bool {
        if !is_app_renderer_url(url) {
            return false;
        }
        self.renderer_actions_ready = true;
        true
    }

    /// The `flushRendererActions` guard: the window is live and the renderer
    /// is ready, mounted and not destroyed/crashed/loading.
    pub fn can_flush(&self, window_live: bool, contents: &RendererContentsState) -> bool {
        window_live
            && self.renderer_ready
            && self.renderer_actions_ready
            && !contents.destroyed
            && !contents.crashed
            && !contents.loading_main_frame
    }

    /// flushRendererActions: drains the tray selection, the launch actions
    /// and the menu actions in that order through `send`.
    pub fn flush(&mut self, window_live: bool, contents: &RendererContentsState, send: &mut dyn FnMut(&str, Option<Value>)) {
        if !self.can_flush(window_live, contents) {
            return;
        }
        if let Some(session_id) = self.pending_tray_session_select.take() {
            send(IPC_TRAY_SELECT_SESSION, Some(json!(session_id)));
        }
        for action in Self::drain_launch_actions(&mut self.pending_launch_actions) {
            send(IPC_LAUNCH_ACTION, Some(action.to_value()));
        }
        for action in std::mem::take(&mut self.pending_menu_actions) {
            send(IPC_MENU_ACTION, Some(json!(action)));
        }
    }
}

/// main-window.ts: sendToRenderer's decision: a non-live window or dead
/// contents is dropped; otherwise the channel and args are delivered.
pub fn send_to_renderer_decision(
    window_live: bool,
    contents: &RendererContentsState,
    channel: &str,
    args: Vec<Value>,
) -> Option<(String, Vec<Value>)> {
    if !window_live || contents.destroyed || contents.crashed {
        return None;
    }
    Some((channel.to_string(), args))
}

/// The failure-toast sender condition: the renderer must be ready and the
/// window live, visible and not minimized; dead contents are refused too.
pub fn failure_toast_allowed(
    renderer_ready: bool,
    window_live: bool,
    visible: bool,
    minimized: bool,
    contents: &RendererContentsState,
) -> bool {
    renderer_ready && window_live && visible && !minimized && !contents.destroyed && !contents.crashed
}

// ---------------------------------------------------------------------------
// Window lookups.
// ---------------------------------------------------------------------------

/// windowForWebContents: the main window wins when it owns the contents.
pub fn main_window_owns_contents(main: Option<&MainWindow>, main_window_destroyed: bool, contents_id: u64) -> bool {
    match main {
        Some(win) => !main_window_destroyed && win.web_contents_id == contents_id,
        None => false,
    }
}

/// `BrowserWindow.fromWebContents(contents)`: the browser window whose
/// webContents is `contents_id`.
pub fn browser_window_from_web_contents(contents_id: u64, windows: &[MainWindow]) -> Option<MainWindow> {
    windows.iter().find(|window| window.web_contents_id == contents_id).cloned()
}

/// main-window.ts: windowForWebContents.
pub fn window_for_web_contents(
    main: Option<&MainWindow>,
    main_window_destroyed: bool,
    contents_id: u64,
    browser_windows: &[MainWindow],
) -> Option<MainWindow> {
    if main_window_owns_contents(main, main_window_destroyed, contents_id) {
        return main.cloned();
    }
    browser_window_from_web_contents(contents_id, browser_windows)
}

/// The focused window as `BaseWindow.getFocusedWindow()` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedWindowKind {
    Main,
    Browser { web_contents_id: u64 },
    Other,
}

/// What `focusedWindowWebContents` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedContents {
    /// The main window's renderer (`mainWindow.webContents`).
    MainRenderer,
    /// Another BrowserWindow's web contents id.
    Browser(u64),
}

/// main-window.ts: focusedWindowWebContents.
pub fn focused_window_contents(focused: Option<(FocusedWindowKind, bool)>) -> Option<FocusedContents> {
    let (kind, destroyed) = focused?;
    if destroyed {
        return None;
    }
    match kind {
        FocusedWindowKind::Main => Some(FocusedContents::MainRenderer),
        FocusedWindowKind::Browser { web_contents_id } => Some(FocusedContents::Browser(web_contents_id)),
        FocusedWindowKind::Other => None,
    }
}

pub fn focused_window_web_contents(focused: Option<(FocusedWindowKind, bool)>) -> Option<FocusedContents> {
    focused_window_contents(focused)
}

/// focusMainRendererOnWindowFocus: `ownsFocus` - the focused contents is a
/// visible child of this window other than the main renderer itself.
pub fn main_renderer_owns_focus(focused_contents: Option<u64>, main_contents: u64, children: &[(u64, bool)]) -> bool {
    match focused_contents {
        Some(focused) => {
            focused != main_contents && children.iter().any(|(contents, visible)| *contents == focused && *visible)
        }
        None => false,
    }
}

/// main-window.ts: the `focusRenderer` closure shared by the focus listener
/// and the initial call: no destroyed contents; focus unless a visible child
/// owns the focus already while the page renders.
pub fn focus_main_renderer(
    host: &mut dyn MainWindowHost,
    web_contents_id: u64,
    occluded: bool,
) {
    if host.is_contents_destroyed() {
        return;
    }
    let owns_focus = main_renderer_owns_focus(host.focused_web_contents_id(), web_contents_id, &host.host_view_children());
    if should_focus_main_renderer(occluded, owns_focus) {
        host.focus_contents();
    }
}

/// focusMainRendererOnWindowFocus: the window is focused once at install.
pub fn focus_main_renderer_on_window_focus(host: &mut dyn MainWindowHost, web_contents_id: u64) {
    let occluded = host.is_browser_occluded();
    focus_main_renderer(host, web_contents_id, occluded);
}

/// focusMainRendererOnWindowFocus: focus the main renderer when the window is
/// occluded or another child owns the focus.
pub fn should_focus_main_renderer(occluded: bool, owns_focus: bool) -> bool {
    occluded || !owns_focus
}

// ---------------------------------------------------------------------------
// Startup screen.
// ---------------------------------------------------------------------------

/// main-window.ts: the `startupPhaseSent` set and `reportStartupPhase`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupPhases {
    sent: HashSet<&'static str>,
}

impl StartupPhases {
    /// Returns the phase to report once, or `None` when it was already sent.
    pub fn report(&mut self, phase: &'static str) -> Option<&'static str> {
        if self.sent.contains(phase) {
            return None;
        }
        self.sent.insert(phase);
        Some(phase)
    }
}

/// `Math.round(process.uptime() * 1000)`.
pub fn startup_duration_ms(uptime_seconds: f64) -> i64 {
    (uptime_seconds * 1000.0).round() as i64
}

/// main-window.ts: the startup-screen stage tracker. The stage text is applied
/// in the page only while it still shows this screen and the stage changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupScreen {
    pub url: String,
    pub stage: StartupStage,
}

impl StartupScreen {
    pub fn new(url: String) -> Self {
        Self { url, stage: StartupStage::Preparing }
    }

    /// The `onStartupStep` listener body. Returns the stage text to apply.
    pub fn on_step(&mut self, step: &str, current_url: &str, window_destroyed: bool) -> Option<&'static str> {
        let next = startup_stage_for_step(step)?;
        if next == self.stage {
            return None;
        }
        self.stage = next;
        self.apply_stage_text(current_url, window_destroyed)
    }

    /// applyStage: only while the page is still the startup page.
    pub fn apply_stage_text(&self, current_url: &str, window_destroyed: bool) -> Option<&'static str> {
        if window_destroyed || current_url != self.url {
            return None;
        }
        Some(startup_stage_text(self.stage, ScreenLocale::En))
    }

    /// The `executeJavaScript` expression for a stage text.
    pub fn stage_script(text: &str) -> String {
        format!("window.__kimiStartupStage?.({})", json!(text))
    }

    /// The startup HTML this screen navigates to.
    pub fn html(&self, locale: ScreenLocale, dark: bool, icon: Option<&str>, slow_after_ms: f64) -> String {
        startup_html(locale, dark, icon, self.stage, slow_after_ms)
    }

    pub fn data_url(&self, locale: ScreenLocale, dark: bool, icon: Option<&str>, slow_after_ms: f64) -> String {
        data_url(&self.html(locale, dark, icon, slow_after_ms))
    }
}

/// The live startup-screen session: the stage tracker plus the stopped flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupScreenSession {
    pub screen: StartupScreen,
    pub locale: ScreenLocale,
    pub stopped: bool,
}

impl StartupScreenSession {
    pub fn new(url: String, locale: ScreenLocale) -> Self {
        Self { screen: StartupScreen::new(url), locale, stopped: false }
    }

    /// applyStage: the script to run, or `None` when the window is gone or the
    /// page is no longer the startup page.
    pub fn apply_script(&self, host: &dyn MainWindowHost) -> Option<String> {
        if self.stopped || host.is_destroyed() || host.get_url() != self.screen.url {
            return None;
        }
        Some(StartupScreen::stage_script(startup_stage_text(self.screen.stage, self.locale)))
    }

    /// The `onStartupStep` listener: a new mapped stage updates the page.
    pub fn on_step(&mut self, host: &mut dyn MainWindowHost, step: &str) {
        let Some(next) = startup_stage_for_step(step) else {
            return;
        };
        if next == self.screen.stage {
            return;
        }
        self.screen.stage = next;
        if let Some(script) = self.apply_script(host) {
            host.execute_javascript(&script);
        }
    }

    /// The `did-finish-load` listener.
    pub fn on_did_finish_load(&mut self, host: &mut dyn MainWindowHost) {
        if let Some(script) = self.apply_script(host) {
            host.execute_javascript(&script);
        }
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }
}

/// One startup-screen registration: the step listener to unregister, the
/// contents listener to drop, and the session to stop.
#[derive(Clone)]
pub struct StartupScreenStop {
    pub step_listener: usize,
    pub contents_listener: usize,
    pub session: Rc<RefCell<StartupScreenSession>>,
}

/// main-window.ts: the startup icon candidates in order - the dock icon, then
/// `<base>/build/icon.ico` (`path.join`, platform-native).
pub fn startup_icon_candidates(is_packaged: bool, resources_path: &str, app_path: &str, is_dark: bool) -> Vec<String> {
    let base = if is_packaged { resources_path } else { app_path };
    vec![
        dock_icon_path(&DockIconEnv {
            is_packaged,
            resources_path: resources_path.to_string(),
            app_path: app_path.to_string(),
            is_dark,
        }),
        join_path(&join_path(base, "build"), "icon.ico"),
    ]
}

/// main-window.ts: startupIcon's pick: the first non-empty image, resized to
/// 128px wide and returned as a data URL. `load` performs
/// `nativeImage.createFromPath(path)` + `isEmpty()` + `resize({width:128})`
/// + `toDataURL()` and returns `None` for an empty image.
pub fn first_available_icon(candidates: &[String], mut load: impl FnMut(&str) -> Option<String>) -> Option<String> {
    for path in candidates {
        if let Some(data_url) = load(path) {
            return Some(data_url);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Renderer crash recovery.
// ---------------------------------------------------------------------------

/// The `render-process-gone` details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererGoneDetails {
    pub reason: String,
    pub exit_code: i64,
}

/// The crash telemetry payload (`memory-eviction` is reported as `oom`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererCrash {
    pub reason: String,
    pub exit_code: i64,
}

impl RendererGoneDetails {
    pub fn from_value(value: &Value) -> Option<Self> {
        Some(Self {
            reason: value.get("reason")?.as_str()?.to_string(),
            exit_code: value.get("exitCode")?.as_i64()?,
        })
    }

    pub fn crash(&self) -> RendererCrash {
        RendererCrash {
            reason: if self.reason == "memory-eviction" { "oom".to_string() } else { self.reason.clone() },
            exit_code: self.exit_code,
        }
    }

    pub fn is_clean_exit(&self) -> bool {
        self.reason == "clean-exit"
    }

    pub fn to_value(&self) -> Value {
        json!({ "reason": self.crash().reason, "exit_code": self.exit_code })
    }
}

/// The recovery attempt budget with its delayed reset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RendererRecovery {
    pub attempts: u32,
    pub reset_scheduled: bool,
}

impl RendererRecovery {
    /// A new gone event clears the pending reset timer.
    pub fn on_gone(&mut self) {
        self.reset_scheduled = false;
    }

    /// Whether one more recovery reload is allowed; increments on `true`.
    pub fn take_attempt(&mut self) -> bool {
        if self.attempts >= MAX_RENDERER_RECOVERY_ATTEMPTS {
            return false;
        }
        self.attempts += 1;
        true
    }

    /// did-finish-load on an app URL: schedule the 60 s reset when attempts
    /// remain. Returns whether the reset timer is (re)armed.
    pub fn on_app_load(&mut self) -> bool {
        if self.attempts == 0 {
            return false;
        }
        self.reset_scheduled = true;
        true
    }

    /// The reset timer fired.
    pub fn on_reset_timer(&mut self) {
        self.attempts = 0;
        self.reset_scheduled = false;
    }
}

/// The `reportIfStillRunning` decision: the report runs after the grace
/// period only when the app is not quitting.
pub fn should_report_after_grace(is_quitting: bool) -> bool {
    !is_quitting
}

// ---------------------------------------------------------------------------
// Navigation state.
// ---------------------------------------------------------------------------

/// The per-window navigation bookkeeping `createWindow` keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavigationState {
    pub aborted_nav_terminal_focus: bool,
    pub clear_startup_history_after_load: bool,
}

/// did-start-navigation on a main-frame, cross-document navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartNavigationDetails {
    pub is_main_frame: bool,
    pub is_same_document: bool,
    pub url: String,
}

impl StartNavigationDetails {
    pub fn from_value(value: &Value) -> Option<Self> {
        Some(Self {
            is_main_frame: value.get("isMainFrame")?.as_bool()?,
            is_same_document: value.get("isSameDocument")?.as_bool()?,
            url: value.get("url")?.as_str()?.to_string(),
        })
    }
}

/// The effects of `did-start-navigation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartNavigationEffects {
    pub clear_startup_history_after_load: bool,
    pub restore_terminal_focus_to: bool,
    pub bump_terminal_generation: bool,
    pub set_terminal_focus: bool,
}

/// main-window.ts: the `did-start-navigation` listener body.
pub fn start_navigation_effects(
    details: &StartNavigationDetails,
    current_url: &str,
    terminal_menu_focus: bool,
) -> Option<StartNavigationEffects> {
    if !details.is_main_frame || details.is_same_document {
        return None;
    }
    Some(StartNavigationEffects {
        clear_startup_history_after_load: current_url.starts_with("data:") && is_app_renderer_url(&details.url),
        restore_terminal_focus_to: terminal_menu_focus,
        bump_terminal_generation: true,
        set_terminal_focus: false,
    })
}

/// settleRendererReady / restoreTerminalFocusOnAbort share this guard.
pub fn abort_settle_allowed(window_destroyed: bool, is_main_frame: bool, current_url: &str) -> bool {
    !window_destroyed && is_main_frame && is_app_renderer_url(current_url)
}

/// The `did-fail-provisional-load` frame check: the main frame's ids must
/// match the reported ones to drop the mounted-UI flag.
pub fn provisional_load_clears_actions(
    is_main_frame: bool,
    window_destroyed: bool,
    contents_destroyed: bool,
    frame_process_id: i64,
    frame_routing_id: i64,
    reported_process_id: i64,
    reported_routing_id: i64,
) -> bool {
    is_main_frame
        && !window_destroyed
        && !contents_destroyed
        && frame_process_id == reported_process_id
        && frame_routing_id == reported_routing_id
}

/// A `did-fail-load` / `did-fail-provisional-load` payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadFailure {
    pub code: i64,
    pub description: String,
    pub url: String,
    pub is_main_frame: bool,
    pub frame_process_id: i64,
    pub frame_routing_id: i64,
}

impl LoadFailure {
    pub fn from_value(value: &Value) -> Self {
        Self {
            code: value.get("errorCode").and_then(Value::as_i64).unwrap_or(0),
            description: value.get("errorDescription").and_then(Value::as_str).unwrap_or("").to_string(),
            url: value.get("validatedURL").and_then(Value::as_str).unwrap_or("").to_string(),
            is_main_frame: value.get("isMainFrame").and_then(Value::as_bool).unwrap_or(false),
            frame_process_id: value.get("frameProcessId").and_then(Value::as_i64).unwrap_or(0),
            frame_routing_id: value.get("frameRoutingId").and_then(Value::as_i64).unwrap_or(0),
        }
    }
}

// ---------------------------------------------------------------------------
// Window close.
// ---------------------------------------------------------------------------

/// What the `close` handler does once the interceptors and the hide-on-close
/// check have run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOutcome {
    /// No interception: the window closes.
    Close,
    /// An interceptor returned true: `event.preventDefault()`.
    Intercepted,
    /// Hidden to the tray instead of closing.
    HiddenToTray,
    /// Fullscreen: leave fullscreen first, then hide.
    LeaveFullScreenThenHide,
}

/// main-window.ts: the `close` listener decision (bounds are saved first,
/// which the caller does).
pub fn close_decision(interceptor_results: &[bool], platform: &str, is_quitting: bool, is_full_screen: bool) -> CloseOutcome {
    if interceptor_results.iter().any(|result| *result) {
        return CloseOutcome::Intercepted;
    }
    if should_hide_on_close(platform, is_quitting) {
        return if is_full_screen { CloseOutcome::LeaveFullScreenThenHide } else { CloseOutcome::HiddenToTray };
    }
    CloseOutcome::Close
}

/// The `hide` listener body: consume the pending reason, then record.
pub fn take_hide_reason(pending: &mut Option<String>) -> Option<String> {
    pending.take()
}

/// main-window.ts: the leave-full-screen handler after a fullscreen close.
pub fn leave_fullscreen_hide(pending_fullscreen_hide: &mut bool, window_destroyed: bool) -> bool {
    let should_hide = *pending_fullscreen_hide && !window_destroyed;
    *pending_fullscreen_hide = false;
    should_hide
}

// ---------------------------------------------------------------------------
// The Electron surface.
// ---------------------------------------------------------------------------

/// The window methods `createWindow` drives. Every method has a no-op
/// default so a test host only implements what it observes.
pub trait BaseWindowLike {
    fn is_destroyed(&self) -> bool {
        false
    }
    fn content_bounds(&self) -> ContentSize {
        ContentSize::default()
    }
    fn set_host_view_background_color(&mut self, _color: &str) {}
    fn set_host_view_bounds(&mut self, _bounds: ContentSize) {}
    fn add_child_view(&mut self, _view: &WebContentsViewInfo) {}
    fn host_view_contents_destroyed(&self) -> bool {
        false
    }
    fn close_host_view_contents(&mut self) {}
    fn host_view_children(&self) -> Vec<(u64, bool)> {
        Vec::new()
    }
    fn is_focused(&self) -> bool {
        false
    }
    fn is_visible(&self) -> bool {
        false
    }
    fn is_minimized(&self) -> bool {
        false
    }
    fn is_maximized(&self) -> bool {
        false
    }
    fn is_full_screen(&self) -> bool {
        false
    }
    fn show(&mut self) {}
    fn show_inactive(&mut self) {}
    fn focus(&mut self) {}
    fn restore(&mut self) {}
    fn hide(&mut self) {}
    fn set_opacity(&mut self, _opacity: f64) {}
    fn set_ignore_mouse_events(&mut self, _ignore: bool) {}
    fn set_skip_taskbar(&mut self, _skip: bool) {}
    fn set_position(&mut self, _x: f64, _y: f64) {}
    fn set_full_screen(&mut self, _fullscreen: bool) {}
    fn set_menu_bar_visibility(&mut self, _visible: bool) {}
    fn set_background_color(&mut self, _color: &str) {}
    fn set_vibrancy(&mut self, _vibrancy: Option<Vibrancy>) {}
    fn set_title_bar_overlay(&mut self, _overlay: TitleBarOverlay) {}
    fn set_window_button_position(&mut self, _position: TrafficLightPosition) {}
    fn set_window_button_visibility(&mut self, _visible: bool) {}
    fn set_app_details(&mut self, _details: &AppDetails) {}
    fn get_bounds(&self) -> WindowBounds {
        WindowBounds::default()
    }
    fn get_normal_bounds(&self) -> WindowBounds {
        WindowBounds::default()
    }
    /// `win.on('session-end', handler)` (Windows powerMonitor bridge).
    fn on_session_end(&mut self, _handler: &mut dyn FnMut(&SessionEndEvent)) {}
}

/// A window's own `on` (BaseWindow) versus its webContents `on`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventSource {
    Window,
    Contents,
}

/// The web contents of the host view.
pub trait MainContentsLike {
    fn is_contents_destroyed(&self) -> bool {
        false
    }
    fn is_crashed(&self) -> bool {
        false
    }
    fn is_loading_main_frame(&self) -> bool {
        false
    }
    fn get_url(&self) -> String {
        String::new()
    }
    fn load_url(&mut self, _url: &str) {}
    /// `contents.send(channel, ...args)`: the trailing arguments are data.
    fn send(&mut self, _channel: &str, _args: Option<Value>) {}
    fn focus_contents(&mut self) {}
    fn close_contents(&mut self) {}
    fn execute_javascript(&mut self, _script: &str) {}
    /// `executeJavaScript('window.devicePixelRatio')`: the resolved value, or
    /// `None` when the promise rejects.
    fn execute_javascript_for_number(&mut self, _script: &str) -> Option<f64> {
        None
    }
    fn reload(&mut self) {}
    fn is_dev_tools_opened(&self) -> bool {
        false
    }
    fn close_dev_tools(&mut self) {}
    fn clear_navigation_history(&mut self) {}
    fn get_zoom_factor(&self) -> f64 {
        1.0
    }
    fn get_zoom_level(&self) -> f64 {
        0.0
    }
    fn main_frame_ids(&self) -> (i64, i64) {
        (0, 0)
    }
}

/// The `screen` module.
pub trait ScreenApi {
    fn primary_work_area(&self) -> WorkArea;
    fn work_area_matching(&self, _bounds: WindowBoundsSpec) -> WorkArea {
        self.primary_work_area()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DesktopScreenApi {
    pub work_area: WorkArea,
}

impl Default for DesktopScreenApi {
    fn default() -> Self {
        Self { work_area: WorkArea { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 } }
    }
}

impl ScreenApi for DesktopScreenApi {
    fn primary_work_area(&self) -> WorkArea { self.work_area }
}

/// The `app`/`nativeTheme`/`dialog` facts createWindow reads.
pub trait ElectronAppLike {
    fn is_packaged(&self) -> bool {
        false
    }
    fn platform(&self) -> &str {
        "win32"
    }
    fn version(&self) -> String {
        crate::release::pr_preview_launcher::host_identity().0
    }
    fn resources_path(&self) -> String {
        String::new()
    }
    fn bundle_dir(&self) -> String {
        String::new()
    }
    fn app_path(&self) -> String {
        String::new()
    }
    fn exec_path(&self) -> String {
        String::new()
    }
    fn downloads_path(&self) -> String {
        String::new()
    }
    fn user_data_path(&self) -> String {
        String::new()
    }
    fn app_locale(&self) -> Option<String> {
        None
    }
    fn should_use_dark_colors(&self) -> bool {
        false
    }
    fn is_vibrancy_enabled(&self) -> bool {
        false
    }
    fn is_linux_native_title_bar(&self) -> bool {
        false
    }
    fn e2e_mode(&self) -> Option<E2eWindowMode> {
        None
    }
    /// `process.uptime()` in seconds.
    fn uptime_seconds(&self) -> f64 {
        0.0
    }
    /// `webContents.getFocusedWebContents()`.
    fn focused_web_contents_id(&self) -> Option<u64> {
        None
    }
    fn on_before_quit(&mut self, _handler: &mut dyn FnMut()) {}
    fn on_native_theme_updated(&mut self, _handler: Box<dyn FnMut(&mut dyn MainWindowHost)>) -> usize {
        0
    }
    fn off_native_theme_updated(&mut self, _subscription: usize) {}
}

/// The remaining createWindow collaborators.
pub trait MainWindowHostExt {
    // Event registration.
    fn on_window_event(&mut self, _event: WindowEvent, _handler: HostWindowHandler, _once: bool) -> usize {
        0
    }
    fn off_window_event(&mut self, _id: usize) {}
    fn on_contents_event(&mut self, _event: WindowEvent, _handler: HostWindowHandler) -> usize {
        0
    }
    fn off_contents_event(&mut self, _id: usize) {}
    fn on_content_bounds_changed(&mut self, _handler: HostWindowHandler) {}
    fn on_startup_step(&mut self, _listener: Box<dyn FnMut(&str, &mut dyn MainWindowHost)>) -> usize {
        0
    }
    fn off_startup_step(&mut self, _id: usize) {}

    // Window construction.
    fn create_window_host(&mut self, _options: BaseWindowOptions, _web_preferences: WebPreferences) -> MainWindow {
        MainWindow::default()
    }

    // Browser windows attached to the main window.
    fn attach_browser_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_annotation_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_automation_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_overlay_window(&mut self, _win: &MainWindow) {}

    // Installed handlers.
    fn install_embedded_server_auth_injection(&mut self) {}
    fn register_app_web_contents(&mut self, _win: &MainWindow) {}
    fn attach_window_diagnostics(&mut self, _win: &MainWindow) {}
    fn attach_white_screen_watchdog(&mut self, _win: &MainWindow) {}
    fn install_external_link_guard(&mut self, _win: &MainWindow) {}
    fn install_permission_handler(&mut self, _win: &MainWindow) {}
    fn install_editable_context_menu(&mut self, _win: &MainWindow) {}
    fn install_download_handler(&mut self, _win: &MainWindow) {}
    fn open_external(&mut self, _url: &str) {}
    fn open_dev_tools(&mut self, _mode: &str) {}
    fn connect(&mut self, _win: &MainWindow) {}

    // Dialogs.
    /// showSaveDialogSync with no window, or with the main window when it is
    /// live.
    fn show_save_dialog(&mut self, _owner: Option<&MainWindow>, _default_path: &str) -> Option<String> {
        None
    }

    // Terminals and menus.
    fn bump_terminal_generation(&mut self) {}
    fn kill_all_terminals(&mut self) {}
    fn kill_stale_terminals(&mut self) {}
    fn set_terminal_menu_focus(&mut self, _focused: bool) {}
    fn get_terminal_menu_focus(&self) -> bool {
        false
    }
    fn is_browser_occluded(&self) -> bool {
        false
    }

    /// Logging and telemetry.
    fn log_startup(&mut self, _step: &str) {}
    fn log_info(&mut self, _line: &str) {}
    fn log_warn(&mut self, _line: &str) {}
    fn log_error(&mut self, _line: &str, _error: Option<&str>) {}
    /// trackDesktopEvent, routed to the diagnostics telemetry.
    fn track_event(&mut self, event: &str, properties: Value) {
        track_desktop_event(event, properties);
    }
    /// launch-state.ts markCleanExit, called on a Windows session end.
    fn mark_clean_exit(&mut self) {
        crate::apps::desktop::src::main::app::launch_state::mark_clean_exit();
    }
    /// `setTimeout(ms)` for the recovery reset (unref'd in Electron).
    fn schedule_recovery_reset(&mut self, _ms: u64, _callback: Box<dyn FnOnce(&mut dyn MainWindowHost)>) -> usize {
        0
    }
    fn cancel_recovery_reset(&mut self, _timer: usize) {}

    // Timers.
    fn schedule_grace_timer(&mut self, _ms: u64, _callback: Box<dyn FnOnce(&mut dyn MainWindowHost)>) {}

    // Native images.
    /// `nativeImage.createFromPath(path)` + `isEmpty()` + `resize({width})` +
    /// `toDataURL()`, `None` for an empty image.
    fn load_resized_icon_data_url(&mut self, _path: &str, _width: u32) -> Option<String> {
        None
    }
}

/// The composed Electron surface for this module.
pub trait MainWindowHost: BaseWindowLike + MainContentsLike + ScreenApi + ElectronAppLike + MainWindowHostExt {}

impl<T> MainWindowHost for T where T: BaseWindowLike + MainContentsLike + ScreenApi + ElectronAppLike + MainWindowHostExt {}

/// The contents state the renderer gates read from the host.
pub fn contents_state(host: &dyn MainWindowHost) -> RendererContentsState {
    RendererContentsState {
        destroyed: host.is_contents_destroyed(),
        crashed: host.is_crashed(),
        loading_main_frame: host.is_loading_main_frame(),
    }
}

/// main-window.ts: fitHostView.
pub fn fit_host_view(host: &mut dyn MainWindowHost) {
    if host.is_destroyed() {
        return;
    }
    let bounds = host.content_bounds();
    host.set_host_view_bounds(ContentSize { width: bounds.width, height: bounds.height });
}

/// main-window.ts: createMainWindow.
pub fn create_main_window(host: &mut dyn MainWindowHost, options: BaseWindowOptions, web_preferences: WebPreferences) -> MainWindow {
    let win = host.create_window_host(options, web_preferences);
    host.set_host_view_background_color(TRANSPARENT_BACKGROUND);
    host.add_child_view(&WebContentsViewInfo { id: win.host_view_id, web_contents_id: win.web_contents_id });
    fit_host_view(host);
    host.on_content_bounds_changed(Box::new(|host, _event| {
        fit_host_view(host);
        HandlerOutcome::Continue
    }));
    for event in HOST_VIEW_RESIZE_EVENTS {
        host.on_window_event(
            event,
            Box::new(|host, _event| {
                fit_host_view(host);
                HandlerOutcome::Continue
            }),
            false,
        );
    }
    host.on_window_event(
        WindowEvent::Closed,
        Box::new(|host, _event| {
            if !host.host_view_contents_destroyed() {
                host.close_host_view_contents();
            }
            HandlerOutcome::Continue
        }),
        true,
    );
    win
}

// ---------------------------------------------------------------------------
// Module state.
// ---------------------------------------------------------------------------

pub type ScreenActionHandler = Rc<RefCell<Box<dyn FnMut(ScreenAction, &MainWindow)>>>;

/// The module-level state shared by the exported functions.
#[derive(Default)]
pub struct MainWindowState {
    pub main_window: Option<MainWindow>,
    pub quit: QuitFlags,
    pub quit_watch_installed: bool,
    pub pending_fullscreen_hide: bool,
    pub pending_hide_reason: Option<String>,
    pub actions: RendererActions,
    pub startup_phases: StartupPhases,
    pub main_window_gone_listeners: Vec<Box<dyn FnMut()>>,
    pub main_window_close_interceptors: Vec<Box<dyn FnMut() -> bool>>,
    pub renderer_unresponsive: bool,
    pub manual_renderer_reload: bool,
    pub renderer_unresponsive_listeners: Vec<Box<dyn FnMut()>>,
    pub screen_action_handler: Option<ScreenActionHandler>,
    pub stop_startup_screen: Option<StartupScreenStop>,
    /// Session-end reasons recorded by the listener, drained by
    /// [`handle_session_end`].
    pub pending_session_end_reasons: Vec<Vec<String>>,
}

std::thread_local! {
    static MAIN_WINDOW_STATE: RefCell<MainWindowState> = RefCell::new(MainWindowState::default());
}

/// Runs `f` against the module state.
pub fn with_main_window_state<R>(f: impl FnOnce(&mut MainWindowState) -> R) -> R {
    MAIN_WINDOW_STATE.with(|state| f(&mut state.borrow_mut()))
}

/// Test helper: clear the module state.
pub fn reset_main_window_state() {
    MAIN_WINDOW_STATE.with(|state| *state.borrow_mut() = MainWindowState::default());
}

/// main-window.ts: getMainWindow.
pub fn get_main_window() -> Option<MainWindow> {
    with_main_window_state(|state| state.main_window.clone())
}

/// main-window.ts: installQuitWatch.
pub fn install_quit_watch(host: &mut dyn MainWindowHost) {
    let already = with_main_window_state(|state| std::mem::replace(&mut state.quit_watch_installed, true));
    if already {
        return;
    }
    host.on_before_quit(&mut || {
        with_main_window_state(|state| state.quit.is_quitting = true);
    });
}

/// main-window.ts: markQuitting.
pub fn mark_quitting() {
    with_main_window_state(|state| state.quit.mark_quitting());
}

/// main-window.ts: isMarkedQuitting.
pub fn is_marked_quitting() -> bool {
    with_main_window_state(|state| state.quit.is_quitting)
}

/// main-window.ts: cancelQuitting.
pub fn cancel_quitting() {
    with_main_window_state(|state| state.quit.cancel_quitting());
}

/// main-window.ts: isQuitConfirmSkipped.
pub fn is_quit_confirm_skipped(e2e_mode: Option<E2eWindowMode>) -> bool {
    with_main_window_state(|state| state.quit.is_quit_confirm_skipped(e2e_mode))
}

/// main-window.ts: reportIfStillRunning. The host arms an unref'd timer; when
/// it fires the report runs only if the app is not quitting.
pub fn report_if_still_running(host: &mut dyn MainWindowHost, report: Box<dyn FnOnce(&mut dyn MainWindowHost)>) {
    host.schedule_grace_timer(
        RENDERER_GONE_GRACE_MS,
        Box::new(move |host| {
            if !should_report_after_grace(is_marked_quitting()) {
                return;
            }
            report(host);
        }),
    );
}

/// main-window.ts: onMainWindowGone.
pub fn on_main_window_gone(listener: Box<dyn FnMut()>) {
    with_main_window_state(|state| state.main_window_gone_listeners.push(listener));
}

/// main-window.ts: notifyMainWindowGone. The listeners run outside the state
/// borrow, in registration order.
pub fn notify_main_window_gone() {
    let mut listeners = with_main_window_state(|state| std::mem::take(&mut state.main_window_gone_listeners));
    for listener in listeners.iter_mut() {
        listener();
    }
    with_main_window_state(|state| state.main_window_gone_listeners = listeners);
}

/// main-window.ts: addMainWindowCloseInterceptor.
pub fn add_main_window_close_interceptor(interceptor: Box<dyn FnMut() -> bool>) {
    with_main_window_state(|state| state.main_window_close_interceptors.push(interceptor));
}

/// Runs the registered interceptors in registration order until one returns
/// true (the TS `for ... if (!interceptor()) continue; preventDefault; return`).
pub fn run_close_interceptors() -> bool {
    let mut interceptors = with_main_window_state(|state| std::mem::take(&mut state.main_window_close_interceptors));
    let intercepted = interceptors.iter_mut().any(|interceptor| interceptor());
    with_main_window_state(|state| state.main_window_close_interceptors = interceptors);
    intercepted
}

/// main-window.ts: setScreenActionHandler.
pub fn set_screen_action_handler(handler: Option<ScreenActionHandler>) {
    with_main_window_state(|state| state.screen_action_handler = handler);
}

/// main-window.ts: selectSessionInRenderer.
pub fn select_session_in_renderer(host: &mut dyn MainWindowHost, session_id: &str) {
    with_main_window_state(|state| state.actions.select_session(session_id));
    flush_renderer_actions(host);
}

/// main-window.ts: sendLaunchAction.
pub fn send_launch_action(host: &mut dyn MainWindowHost, action: LaunchActionRequest) {
    with_main_window_state(|state| state.actions.send_launch_action(action));
    flush_renderer_actions(host);
}

/// main-window.ts: sendMenuActionWhenReady.
pub fn send_menu_action_when_ready(host: &mut dyn MainWindowHost, action: &str) {
    with_main_window_state(|state| state.actions.send_menu_action(action));
    flush_renderer_actions(host);
}

/// main-window.ts: markRendererUiMounted.
pub fn mark_renderer_ui_mounted(host: &mut dyn MainWindowHost, url: &str) {
    let mounted = with_main_window_state(|state| state.actions.mark_ui_mounted(url));
    if mounted {
        flush_renderer_actions(host);
    }
}

/// main-window.ts: isRendererReady.
pub fn is_renderer_ready() -> bool {
    with_main_window_state(|state| state.actions.renderer_ready)
}

pub fn is_renderer_unresponsive() -> bool {
    with_main_window_state(|state| state.renderer_unresponsive)
}

pub fn on_renderer_unresponsive(listener: Box<dyn FnMut()>) -> usize {
    with_main_window_state(|state| {
        let index = state.renderer_unresponsive_listeners.len();
        state.renderer_unresponsive_listeners.push(listener);
        index
    })
}

pub fn reload_main_window(host: &mut dyn MainWindowHost) {
    show_main_window(host);
    if get_main_window().is_none() || host.is_destroyed() || host.is_contents_destroyed() {
        return;
    }
    let unresponsive = is_renderer_unresponsive();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if unresponsive && !host.is_crashed() {
            with_main_window_state(|state| state.manual_renderer_reload = true);
        }
        host.reload();
    }));
    if result.is_err() {
        with_main_window_state(|state| state.manual_renderer_reload = false);
        host.log_error("[proc] manual renderer reload failed", None);
    }
}

pub fn state_file(user_data_path: &str) -> PathBuf {
    PathBuf::from(join_path(user_data_path, WINDOW_STATE_FILE))
}

/// main-window.ts: flushRendererActions.
pub fn flush_renderer_actions(host: &mut dyn MainWindowHost) {
    let window_live = !host.is_destroyed();
    let contents = contents_state(host);
    let mut sends: Vec<(String, Option<Value>)> = Vec::new();
    with_main_window_state(|state| {
        if state.main_window.is_none() {
            return;
        }
        state.actions.flush(window_live, &contents, &mut |channel, args| {
            sends.push((channel.to_string(), args));
        });
    });
    for (channel, args) in sends {
        deliver_to_renderer(host, &channel, args);
    }
}

/// `contents.send(...)` inside the TS try/catch: a failing send is swallowed.
pub fn deliver_to_renderer(host: &mut dyn MainWindowHost, channel: &str, args: Option<Value>) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.send(channel, args)));
}

/// main-window.ts: sendToRenderer.
pub fn send_to_renderer(host: &mut dyn MainWindowHost, channel: &str, args: Vec<Value>) {
    let window_live = get_main_window().is_some() && !host.is_destroyed();
    let contents = contents_state(host);
    if let Some((channel, args)) = send_to_renderer_decision(window_live, &contents, channel, args) {
        deliver_to_renderer(host, &channel, Some(Value::Array(args)));
    }
}

/// main-window.ts: the failure-toast sender body.
pub fn deliver_failure_toast(host: &mut dyn MainWindowHost, kind: &str, url: Option<&str>) -> bool {
    let allowed = failure_toast_allowed(
        is_renderer_ready(),
        get_main_window().is_some() && !host.is_destroyed(),
        host.is_visible(),
        host.is_minimized(),
        &contents_state(host),
    );
    if !allowed {
        return false;
    }
    let mut args = vec![json!(kind)];
    if let Some(url) = url {
        args.push(json!(url));
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.send(IPC_FAILURE_TOAST, Some(Value::Array(args)))
    }))
    .is_ok()
}

/// main-window.ts: reportStartupPhase - each phase is tracked once.
pub fn report_startup_phase(host: &mut dyn MainWindowHost, phase: &'static str) {
    let first = with_main_window_state(|state| state.startup_phases.report(phase).is_some());
    if !first {
        return;
    }
    let duration_ms = startup_duration_ms(host.uptime_seconds());
    host.track_event("startup_timing", json!({ "phase": phase, "duration_ms": duration_ms }));
}

/// window-lifecycle.ts `trackDesktopEvent('window_lifecycle', ...)`.
pub fn track_window_lifecycle(properties: &Value) {
    track_desktop_event("window_lifecycle", properties.clone());
}

/// main-window.ts: saveBounds (the Electron bounds are host state).
pub fn save_bounds(host: &mut dyn MainWindowHost) {
    let state_path = state_file(&host.user_data_path());
    let bounds = bounds_to_save(host.is_maximized(), host.is_full_screen(), host.get_bounds(), host.get_normal_bounds());
    let _ = save_bounds_file(&state_path, bounds);
}

/// main-window.ts: applyTitleBarOverlay.
pub fn apply_title_bar_overlay(host: &mut dyn MainWindowHost) {
    if !uses_custom_title_bar(host.platform(), host.is_linux_native_title_bar()) || host.is_destroyed() {
        return;
    }
    host.set_title_bar_overlay(title_bar_overlay_for(host.should_use_dark_colors()));
}

/// main-window.ts: syncBackground in createWindow.
pub fn sync_background_color(host: &mut dyn MainWindowHost) {
    if host.is_destroyed() || (host.platform() == "darwin" && host.is_vibrancy_enabled()) {
        return;
    }
    host.set_background_color(screen_background_color(host.should_use_dark_colors()));
}

/// main-window.ts: applyWindowVibrancy.
pub fn apply_window_vibrancy(host: &mut dyn MainWindowHost, enabled: bool) {
    if host.platform() != "darwin" {
        return;
    }
    if get_main_window().is_none() || host.is_destroyed() {
        return;
    }
    host.set_vibrancy(if enabled { Some(Vibrancy::Menu) } else { None });
    host.set_background_color(if enabled {
        TRANSPARENT_BACKGROUND
    } else {
        screen_background_color(host.should_use_dark_colors())
    });
}

/// main-window.ts: showTrafficLights (darwin only).
pub fn show_traffic_lights(host: &mut dyn MainWindowHost) {
    if host.is_destroyed() {
        return;
    }
    host.set_window_button_position(TrafficLightPosition { x: TRAFFIC_LIGHT_X, y: TRAFFIC_LIGHT_Y });
    host.set_window_button_visibility(true);
}

/// main-window.ts: the `will-navigate` outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WillNavigateOutcome {
    /// Not a screen action: the navigation proceeds.
    Ignore,
    /// A screen action: prevent the navigation, and run the handler only when
    /// the current page is the startup page and a handler is registered.
    Prevent { action: Option<ScreenAction> },
}

/// main-window.ts: the `will-navigate` listener body.
pub fn will_navigate_outcome(url: &str, current_url: &str, handler_registered: bool) -> WillNavigateOutcome {
    let Some(action) = screen_action_from_url(url) else {
        return WillNavigateOutcome::Ignore;
    };
    if !current_url.starts_with("data:") || !handler_registered {
        return WillNavigateOutcome::Prevent { action: None };
    }
    WillNavigateOutcome::Prevent { action: Some(action) }
}

// ---------------------------------------------------------------------------
// The per-window runtime: the listeners createWindow installs.
// ---------------------------------------------------------------------------

/// The per-window locals `createWindow` keeps across its listeners.
pub struct MainWindowRuntime {
    pub window: MainWindow,
    pub navigation: NavigationState,
    pub recovery: Rc<RefCell<RendererRecovery>>,
    pub recovery_reset_timer: Option<usize>,
}

impl MainWindowRuntime {
    pub fn new(window: MainWindow) -> Self {
        Self {
            window,
            navigation: NavigationState::default(),
            recovery: Rc::new(RefCell::new(RendererRecovery::default())),
            recovery_reset_timer: None,
        }
    }

    /// The `focus` listener (also run once when the window is already
    /// focused): focus the renderer when the window is occluded or a visible
    /// child owns the focus.
    pub fn focus_renderer(&mut self, host: &mut dyn MainWindowHost) {
        if host.is_contents_destroyed() {
            return;
        }
        let owns_focus = main_renderer_owns_focus(
            host.focused_web_contents_id(),
            self.window.web_contents_id,
            &host.host_view_children(),
        );
        if should_focus_main_renderer(host.is_browser_occluded(), owns_focus) {
            host.focus_contents();
        }
    }

    /// The `will-navigate` listener.
    pub fn will_navigate(&mut self, host: &mut dyn MainWindowHost, url: &str) -> WillNavigateOutcome {
        let handler = with_main_window_state(|state| state.screen_action_handler.clone());
        let outcome = will_navigate_outcome(url, &host.get_url(), handler.is_some());
        if let WillNavigateOutcome::Prevent { action: Some(action) } = outcome {
            if let Some(handler) = handler {
                (handler.borrow_mut())(action, &self.window);
            }
        }
        outcome
    }

    /// The `page-title-updated` listener.
    pub fn page_title_updated(&mut self, event: &mut EventRecord) -> HandlerOutcome {
        event.prevent_default();
        HandlerOutcome::PreventDefault
    }

    /// The `show` listener.
    pub fn shown(&mut self, host: &mut dyn MainWindowHost) {
        report_startup_phase(host, STARTUP_PHASE_WINDOW_SHOWN);
        record_window_lifecycle("shown", None, telemetry_now_ms(), track_window_lifecycle);
    }

    /// The `hide` listener: the pending reason is consumed.
    pub fn hidden(&mut self, _host: &mut dyn MainWindowHost) {
        let reason = with_main_window_state(|state| take_hide_reason(&mut state.pending_hide_reason));
        record_window_lifecycle("hidden", reason.as_deref(), telemetry_now_ms(), track_window_lifecycle);
    }

    /// The `minimize` listener.
    pub fn minimized(&mut self, _host: &mut dyn MainWindowHost) {
        record_window_lifecycle("hidden", Some(HIDE_REASON_DEACTIVATE), telemetry_now_ms(), track_window_lifecycle);
    }

    /// The `restore` listener.
    pub fn restored(&mut self, _host: &mut dyn MainWindowHost) {
        record_window_lifecycle("shown", None, telemetry_now_ms(), track_window_lifecycle);
    }

    /// The `close` listener: returns whether `event.preventDefault()` ran.
    pub fn close(&mut self, host: &mut dyn MainWindowHost) -> bool {
        save_bounds(host);
        if run_close_interceptors() {
            return true;
        }
        if !should_hide_on_close(host.platform(), is_marked_quitting()) {
            return false;
        }
        if host.is_dev_tools_opened() {
            host.close_dev_tools();
        }
        with_main_window_state(|state| state.pending_hide_reason = Some(HIDE_REASON_CLOSE_TO_TRAY.to_string()));
        if host.is_full_screen() {
            with_main_window_state(|state| state.pending_fullscreen_hide = true);
            host.set_full_screen(false);
            host.on_window_event(
                WindowEvent::LeaveFullScreen,
                Box::new(|host, _event| {
                    let hide = with_main_window_state(|state| {
                        leave_fullscreen_hide(&mut state.pending_fullscreen_hide, host.is_destroyed())
                    });
                    if hide {
                        host.hide();
                    }
                    HandlerOutcome::Continue
                }),
                true,
            );
        } else {
            host.hide();
        }
        true
    }

    /// The `closed` listener.
    pub fn closed(&mut self, host: &mut dyn MainWindowHost) {
        record_window_lifecycle("closed", None, telemetry_now_ms(), track_window_lifecycle);
        let is_main = with_main_window_state(|state| state.main_window.as_ref() == Some(&self.window));
        if is_main {
            with_main_window_state(|state| {
                state.main_window = None;
                state.actions.renderer_actions_ready = false;
            });
        }
        notify_main_window_gone();
        stop_startup_screen(host);
    }

    /// The `did-start-navigation` listener.
    pub fn did_start_navigation(&mut self, host: &mut dyn MainWindowHost, details: &StartNavigationDetails) {
        let current_url = host.get_url();
        let Some(effects) = start_navigation_effects(details, &current_url, host.get_terminal_menu_focus()) else {
            return;
        };
        self.navigation.clear_startup_history_after_load = effects.clear_startup_history_after_load;
        with_main_window_state(|state| state.actions.renderer_ready = false);
        notify_main_window_gone();
        self.navigation.aborted_nav_terminal_focus = host.get_terminal_menu_focus();
        if effects.bump_terminal_generation {
            host.bump_terminal_generation();
        }
        host.set_terminal_menu_focus(effects.set_terminal_focus);
    }

    /// The `did-navigate` listener.
    pub fn did_navigate(&mut self, _host: &mut dyn MainWindowHost) {
        with_main_window_state(|state| state.actions.renderer_actions_ready = false);
    }

    /// The `did-stop-loading` listener.
    pub fn did_stop_loading(&mut self, host: &mut dyn MainWindowHost) {
        flush_renderer_actions(host);
    }

    /// settleRendererReady.
    pub fn settle_renderer_ready(&mut self, host: &mut dyn MainWindowHost, is_main_frame: bool) {
        let url = host.get_url();
        if !abort_settle_allowed(host.is_destroyed(), is_main_frame, &url) {
            return;
        }
        with_main_window_state(|state| state.actions.renderer_ready = true);
        report_startup_phase(host, STARTUP_PHASE_RENDERER_READY);
        flush_renderer_actions(host);
    }

    /// restoreTerminalFocusOnAbort.
    pub fn restore_terminal_focus_on_abort(&mut self, host: &mut dyn MainWindowHost, is_main_frame: bool) {
        let url = host.get_url();
        if !abort_settle_allowed(host.is_destroyed(), is_main_frame, &url) {
            return;
        }
        host.set_terminal_menu_focus(self.navigation.aborted_nav_terminal_focus);
    }

    /// The `did-fail-load` listener.
    pub fn did_fail_load(&mut self, host: &mut dyn MainWindowHost, failure: &LoadFailure) {
        self.settle_renderer_ready(host, failure.is_main_frame);
        self.restore_terminal_focus_on_abort(host, failure.is_main_frame);
    }

    /// The `did-fail-provisional-load` listener.
    pub fn did_fail_provisional_load(&mut self, host: &mut dyn MainWindowHost, failure: &LoadFailure) {
        let (frame_process_id, frame_routing_id) = host.main_frame_ids();
        if provisional_load_clears_actions(
            failure.is_main_frame,
            host.is_destroyed(),
            host.is_contents_destroyed(),
            frame_process_id,
            frame_routing_id,
            failure.frame_process_id,
            failure.frame_routing_id,
        ) {
            with_main_window_state(|state| state.actions.renderer_actions_ready = false);
        }
        self.settle_renderer_ready(host, failure.is_main_frame);
        self.restore_terminal_focus_on_abort(host, failure.is_main_frame);
    }

    /// The `render-process-gone` listener.
    pub fn render_process_gone(&mut self, host: &mut dyn MainWindowHost, details: &RendererGoneDetails) {
        if let Some(timer) = self.recovery_reset_timer.take() {
            host.cancel_recovery_reset(timer);
        }
        self.recovery.borrow_mut().on_gone();
        with_main_window_state(|state| {
            state.actions.renderer_ready = false;
            state.actions.renderer_actions_ready = false;
        });
        notify_main_window_gone();
        host.bump_terminal_generation();
        host.kill_all_terminals();
        host.set_terminal_menu_focus(false);
        if details.is_clean_exit() {
            return;
        }
        let crash = details.to_value();
        report_if_still_running(
            host,
            Box::new(move |_host| track_desktop_event("renderer_crashed", crash.clone())),
        );
        let Some(attempt) = take_recovery_attempt(&self.recovery) else {
            host.log_error("[proc] renderer recovery attempts exhausted", None);
            return;
        };
        report_if_still_running(
            host,
            Box::new(move |host| {
                if host.is_destroyed() || host.is_contents_destroyed() {
                    return;
                }
                host.log_warn(&format!(
                    "[proc] reloading renderer after crash attempt={attempt}/{MAX_RENDERER_RECOVERY_ATTEMPTS}"
                ));
                let reloaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.reload())).is_ok();
                if !reloaded {
                    host.log_error("[proc] renderer recovery reload failed", None);
                }
            }),
        );
    }

    /// The `did-finish-load` listener.
    pub fn did_finish_load(&mut self, host: &mut dyn MainWindowHost) {
        let should_clear_startup_history = std::mem::take(&mut self.navigation.clear_startup_history_after_load);
        if is_app_renderer_url(&host.get_url()) {
            if should_clear_startup_history {
                host.clear_navigation_history();
            }
            report_startup_phase(host, STARTUP_PHASE_RENDERER_LOADED);
            let mut recovery = self.recovery.borrow_mut();
            if recovery.on_app_load() {
                drop(recovery);
                if let Some(timer) = self.recovery_reset_timer.take() {
                    host.cancel_recovery_reset(timer);
                }
                let shared = self.recovery.clone();
                self.recovery_reset_timer = Some(host.schedule_recovery_reset(
                    RENDERER_RECOVERY_RESET_MS,
                    Box::new(move |_host| shared.borrow_mut().on_reset_timer()),
                ));
            }
        }
        self.settle_renderer_ready(host, true);
        if host.is_destroyed() {
            return;
        }
        host.kill_stale_terminals();
        log_zoom_diagnostics(host);
    }
}

fn take_recovery_attempt(recovery: &Rc<RefCell<RendererRecovery>>) -> Option<u32> {
    let mut recovery = recovery.borrow_mut();
    if !recovery.take_attempt() {
        return None;
    }
    Some(recovery.attempts)
}

/// The `did-finish-load` zoom diagnostics:
/// `[kimi-desktop diag] zoom factor=… level=… devicePixelRatio=… url=…`.
pub fn log_zoom_diagnostics(host: &mut dyn MainWindowHost) {
    let factor = host.get_zoom_factor();
    let level = host.get_zoom_level();
    let Some(dpr) = host.execute_javascript_for_number("window.devicePixelRatio") else {
        return;
    };
    if host.is_destroyed() {
        return;
    }
    let url = redact_url_for_log(&host.get_url());
    host.log_info(&format!(
        "[kimi-desktop diag] zoom factor={factor} level={level} devicePixelRatio={dpr} url={url}"
    ));
}

// ---------------------------------------------------------------------------
// showStartupScreen.
// ---------------------------------------------------------------------------

/// main-window.ts: showStartupScreen. `win` is the host's window.
pub fn show_startup_screen(host: &mut dyn MainWindowHost) {
    stop_startup_screen(host);
    if host.is_destroyed() {
        return;
    }
    let icon = startup_icon(host);
    let locale = match host.app_locale() {
        Some(tag) => ScreenLocale::from_locale_tag(&tag),
        None => ScreenLocale::En,
    };
    let dark = host.should_use_dark_colors();
    let screen = StartupScreen::new(String::new());
    let url = screen.data_url(locale, dark, icon.as_deref(), STARTUP_STALL_MS as f64);
    let session = Rc::new(RefCell::new(StartupScreenSession::new(url.clone(), locale)));
    let step_session = session.clone();
    let step_listener = host.on_startup_step(Box::new(move |step, host| step_session.borrow_mut().on_step(host, step)));
    let load_session = session.clone();
    let contents_listener = host.on_contents_event(
        WindowEvent::DidFinishLoad,
        Box::new(move |host, _event| {
            load_session.borrow_mut().on_did_finish_load(host);
            HandlerOutcome::Continue
        }),
    );
    with_main_window_state(|state| {
        state.stop_startup_screen = Some(StartupScreenStop { step_listener, contents_listener, session })
    });
    host.load_url(&url);
}

/// main-window.ts: the `stop` closure of showStartupScreen: unsubscribe the
/// step listener, drop the did-finish-load listener and clear the slot.
pub fn stop_startup_screen(host: &mut dyn MainWindowHost) {
    let registration = with_main_window_state(|state| state.stop_startup_screen.take());
    if let Some(registration) = registration {
        registration.session.borrow_mut().stop();
        host.off_startup_step(registration.step_listener);
        host.off_contents_event(registration.contents_listener);
    }
}

/// main-window.ts: startupIcon.
pub fn startup_icon(host: &mut dyn MainWindowHost) -> Option<String> {
    let candidates = startup_icon_candidates(
        host.is_packaged(),
        &host.resources_path(),
        &host.app_path(),
        host.should_use_dark_colors(),
    );
    first_available_icon(&candidates, |path| host.load_resized_icon_data_url(path, 128))
}

// ---------------------------------------------------------------------------
// showMainWindow / createWindow.
// ---------------------------------------------------------------------------

/// main-window.ts: showQuietWindow.
pub fn show_quiet_window(host: &mut dyn MainWindowHost) {
    host.set_opacity(0.0);
    host.set_ignore_mouse_events(true);
    host.set_skip_taskbar(true);
    host.show_inactive();
    let position = if host.platform() == "win32" { 0.0 } else { QUIET_OFFSCREEN_POSITION };
    host.set_position(position, position);
}

/// main-window.ts: showMainWindow.
pub fn show_main_window(host: &mut dyn MainWindowHost) {
    with_main_window_state(|state| {
        state.pending_fullscreen_hide = false;
        state.pending_hide_reason = None;
    });
    if get_main_window().is_some() && !host.is_destroyed() {
        if host.e2e_mode() == Some(E2eWindowMode::Quiet) {
            show_quiet_window(host);
            return;
        }
        if host.is_minimized() {
            host.restore();
        }
        host.show();
        host.focus();
    } else {
        create_window(host);
    }
}

/// main-window.ts: the window options createWindow assembles.
pub fn main_window_options(host: &mut dyn MainWindowHost, windows_options: &WindowsWindowOptions) -> BaseWindowOptions {
    let platform = host.platform().to_string();
    let quiet = host.e2e_mode() == Some(E2eWindowMode::Quiet);
    let dark = host.should_use_dark_colors();
    let linux_native_title_bar = host.is_linux_native_title_bar();
    let state_path = PathBuf::from(join_path(&host.user_data_path(), WINDOW_STATE_FILE));
    let bounds = load_bounds(host, &state_path);
    let vibrancy = vibrancy_window_options(&platform, dark);
    BaseWindowOptions {
        bounds,
        show: if quiet { Some(false) } else { None },
        enable_larger_than_screen: if quiet { Some(true) } else { None },
        min_width: MAIN_WINDOW_MIN_WIDTH,
        min_height: MAIN_WINDOW_MIN_HEIGHT,
        vibrancy: vibrancy.vibrancy,
        visual_effect_state: vibrancy.visual_effect_state,
        background_color: vibrancy.background_color,
        icon: windows_options.icon.clone(),
        title: MAIN_WINDOW_TITLE.to_string(),
        title_bar: title_bar_window_options(&platform, dark, linux_native_title_bar),
    }
}

/// createWindow's `webPreferences`.
pub fn main_web_preferences(host: &mut dyn MainWindowHost) -> WebPreferences {
    let quiet = host.e2e_mode() == Some(E2eWindowMode::Quiet);
    let platform = host.platform().to_string();
    let e2e_active = host.e2e_mode().is_some();
    let scheme_available =
        active_protocol_scheme(&host.version(), host.is_packaged(), &platform, e2e_active) == Some(DEEP_LINK_SCHEME);
    let mut additional_arguments = vec![NATIVE_OVERLAY_HOST_ARG.to_string()];
    if scheme_available {
        additional_arguments.push(SESSION_LINKS_ARG.to_string());
    }
    WebPreferences {
        preload: join_path(&host.bundle_dir(), PRELOAD_FILE),
        additional_arguments,
        context_isolation: true,
        node_integration: false,
        sandbox: true,
        background_throttling: if quiet { Some(false) } else { None },
    }
}

/// main-window.ts: createWindow.
pub fn create_window(host: &mut dyn MainWindowHost) {
    install_quit_watch(host);
    let platform = host.platform().to_string();
    let windows_options = windows_window_options(&platform, host.is_packaged(), &host.bundle_dir(), &host.resources_path());
    let quiet = host.e2e_mode() == Some(E2eWindowMode::Quiet);
    let linux_native_title_bar = host.is_linux_native_title_bar();
    let custom_title_bar = uses_custom_title_bar(&platform, linux_native_title_bar);
    let options = main_window_options(host, &windows_options);
    let web_preferences = main_web_preferences(host);
    let win = create_main_window(host, options, web_preferences);
    with_main_window_state(|state| state.main_window = Some(win.clone()));
    host.log_startup("window-created");
    if quiet {
        show_quiet_window(host);
    }
    // focusMainRendererOnWindowFocus(win, isBrowserOccluded)
    host.on_window_event(
        WindowEvent::Focus,
        Box::new(|host, _event| {
            let owns_focus = main_renderer_owns_focus(
                host.focused_web_contents_id(),
                get_main_window().map(|window| window.web_contents_id).unwrap_or(0),
                &host.host_view_children(),
            );
            if should_focus_main_renderer(host.is_browser_occluded(), owns_focus) && !host.is_contents_destroyed() {
                host.focus_contents();
            }
            HandlerOutcome::Continue
        }),
        false,
    );
    if host.is_focused() {
        let owns_focus = main_renderer_owns_focus(
            host.focused_web_contents_id(),
            win.web_contents_id,
            &host.host_view_children(),
        );
        if should_focus_main_renderer(host.is_browser_occluded(), owns_focus) && !host.is_contents_destroyed() {
            host.focus_contents();
        }
    }
    host.attach_browser_window(&win);
    host.attach_browser_annotation_window(&win);
    host.attach_browser_automation_window(&win);
    host.attach_browser_overlay_window(&win);
    if platform == "win32" {
        let details = windows_app_details(
            &platform,
            host.is_packaged(),
            windows_options.icon.as_deref(),
            &host.exec_path(),
            &host.app_path(),
            &host.version(),
        );
        if let Some(details) = details {
            host.set_app_details(&details);
        }
    }
    if custom_title_bar {
        host.set_menu_bar_visibility(false);
        let sync_title_bar = host.on_native_theme_updated(Box::new(|host| apply_title_bar_overlay(host)));
        host.on_window_event(
            WindowEvent::Closed,
            Box::new(move |host, _event| {
                host.off_native_theme_updated(sync_title_bar);
                HandlerOutcome::Continue
            }),
            true,
        );
    }
    if !host.is_vibrancy_enabled() {
        apply_window_vibrancy(host, false);
    }
    let sync_background = host.on_native_theme_updated(Box::new(|host| sync_background_color(host)));
    host.on_window_event(
        WindowEvent::Closed,
        Box::new(move |host, _event| {
            host.off_native_theme_updated(sync_background);
            HandlerOutcome::Continue
        }),
        true,
    );
    with_main_window_state(|state| {
        state.actions.renderer_ready = false;
        state.actions.renderer_actions_ready = false;
    });
    host.install_embedded_server_auth_injection();
    host.register_app_web_contents(&win);
    host.attach_window_diagnostics(&win);
    host.attach_white_screen_watchdog(&win);
    host.install_external_link_guard(&win);
    host.install_permission_handler(&win);
    install_main_window_events(host, Rc::new(RefCell::new(MainWindowRuntime::new(win.clone()))));
    host.install_editable_context_menu(&win);
    host.install_download_handler(&win);
    if platform == "darwin" {
        for event in [WindowEvent::EnterFullScreen, WindowEvent::LeaveFullScreen, WindowEvent::Focus] {
            host.on_window_event(
                event,
                Box::new(|host, _event| {
                    show_traffic_lights(host);
                    HandlerOutcome::Continue
                }),
                false,
            );
        }
    }
    host.on_window_event(
        WindowEvent::EnterFullScreen,
        Box::new(|host, _event| {
            send_to_renderer(host, IPC_FULLSCREEN_CHANGED, vec![json!(true)]);
            HandlerOutcome::Continue
        }),
        false,
    );
    host.on_window_event(
        WindowEvent::LeaveFullScreen,
        Box::new(|host, _event| {
            send_to_renderer(host, IPC_FULLSCREEN_CHANGED, vec![json!(false)]);
            HandlerOutcome::Continue
        }),
        false,
    );
    install_windows_session_end_watch(&platform, host, &mut |reasons| {
        let reasons = reasons.to_vec();
        with_main_window_state(|state| state.pending_session_end_reasons.push(reasons));
    });
    // The host fires the session-end event through the callback; its body runs
    // here with full host access.
    let pending: Vec<Vec<String>> = with_main_window_state(|state| std::mem::take(&mut state.pending_session_end_reasons));
    for reasons in pending {
        handle_session_end(host, &reasons);
    }
    // show / hide / minimize / restore.
    host.on_window_event(
        WindowEvent::Show,
        Box::new(|host, _event| {
            report_startup_phase(host, STARTUP_PHASE_WINDOW_SHOWN);
            record_window_lifecycle("shown", None, telemetry_now_ms(), track_window_lifecycle);
            HandlerOutcome::Continue
        }),
        false,
    );
    host.on_window_event(
        WindowEvent::Hide,
        Box::new(|_host, _event| {
            let reason = with_main_window_state(|state| take_hide_reason(&mut state.pending_hide_reason));
            record_window_lifecycle("hidden", reason.as_deref(), telemetry_now_ms(), track_window_lifecycle);
            HandlerOutcome::Continue
        }),
        false,
    );
    host.on_window_event(
        WindowEvent::Minimize,
        Box::new(|_host, _event| {
            record_window_lifecycle("hidden", Some(HIDE_REASON_DEACTIVATE), telemetry_now_ms(), track_window_lifecycle);
            HandlerOutcome::Continue
        }),
        false,
    );
    host.on_window_event(
        WindowEvent::Restore,
        Box::new(|_host, _event| {
            record_window_lifecycle("shown", None, telemetry_now_ms(), track_window_lifecycle);
            HandlerOutcome::Continue
        }),
        false,
    );
    if host.is_visible() {
        report_startup_phase(host, STARTUP_PHASE_WINDOW_SHOWN);
        record_window_lifecycle("shown", None, telemetry_now_ms(), track_window_lifecycle);
    }
    if !host.is_packaged() && host.e2e_mode().is_none() {
        let mode = dev_tools_mode(&platform, linux_native_title_bar);
        host.open_dev_tools(mode);
    }
    show_startup_screen(host);
    host.connect(&win);
}

/// The listeners from `did-start-navigation` through `did-finish-load` plus the
/// close/closed pair, exactly as the TS registers them.
pub fn install_main_window_events(host: &mut dyn MainWindowHost, runtime: Rc<RefCell<MainWindowRuntime>>) {
    // will-navigate.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::WillNavigate,
            Box::new(move |host, event| {
                let url = event.payload.get("url").and_then(Value::as_str).unwrap_or("").to_string();
                let outcome = runtime.borrow_mut().will_navigate(host, &url);
                match outcome {
                    WillNavigateOutcome::Ignore => HandlerOutcome::Continue,
                    WillNavigateOutcome::Prevent { .. } => {
                        event.prevent_default();
                        HandlerOutcome::PreventDefault
                    }
                }
            }),
        );
    }
    // page-title-updated.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::PageTitleUpdated,
            Box::new(move |_host, event| runtime.borrow_mut().page_title_updated(event)),
        );
    }
    // close / closed.
    {
        let runtime = runtime.clone();
        host.on_window_event(
            WindowEvent::Close,
            Box::new(move |host, event| {
                if runtime.borrow_mut().close(host) {
                    event.prevent_default();
                    HandlerOutcome::PreventDefault
                } else {
                    HandlerOutcome::Continue
                }
            }),
            false,
        );
    }
    {
        let runtime = runtime.clone();
        host.on_window_event(
            WindowEvent::Closed,
            Box::new(move |host, _event| {
                runtime.borrow_mut().closed(host);
                HandlerOutcome::Continue
            }),
            false,
        );
    }
    // did-start-navigation.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidStartNavigation,
            Box::new(move |host, event| {
                if let Some(details) = StartNavigationDetails::from_value(&event.payload) {
                    runtime.borrow_mut().did_start_navigation(host, &details);
                }
                HandlerOutcome::Continue
            }),
        );
    }
    // did-navigate.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidNavigate,
            Box::new(move |host, _event| {
                runtime.borrow_mut().did_navigate(host);
                HandlerOutcome::Continue
            }),
        );
    }
    // did-stop-loading.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidStopLoading,
            Box::new(move |host, _event| {
                runtime.borrow_mut().did_stop_loading(host);
                HandlerOutcome::Continue
            }),
        );
    }
    // did-fail-load.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidFailLoad,
            Box::new(move |host, event| {
                let failure = LoadFailure::from_value(&event.payload);
                runtime.borrow_mut().did_fail_load(host, &failure);
                HandlerOutcome::Continue
            }),
        );
    }
    // did-fail-provisional-load.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidFailProvisionalLoad,
            Box::new(move |host, event| {
                let failure = LoadFailure::from_value(&event.payload);
                runtime.borrow_mut().did_fail_provisional_load(host, &failure);
                HandlerOutcome::Continue
            }),
        );
    }
    // render-process-gone.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::RenderProcessGone,
            Box::new(move |host, event| {
                if let Some(details) = RendererGoneDetails::from_value(&event.payload) {
                    runtime.borrow_mut().render_process_gone(host, &details);
                }
                HandlerOutcome::Continue
            }),
        );
    }
    // did-finish-load.
    {
        let runtime = runtime.clone();
        host.on_contents_event(
            WindowEvent::DidFinishLoad,
            Box::new(move |host, _event| {
                runtime.borrow_mut().did_finish_load(host);
                HandlerOutcome::Continue
            }),
        );
    }
}

// ---------------------------------------------------------------------------
// Small helpers shared with the TS module.
// ---------------------------------------------------------------------------

/// `path.join(a, b)` with the host platform's path semantics.
pub fn join_path(dir: &str, name: &str) -> String {
    Path::new(dir).join(name).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        platform: &'static str,
        packaged: bool,
        dark: bool,
        vibrancy: bool,
        native_title_bar: bool,
        e2e: Option<E2eWindowMode>,
        destroyed: bool,
        contents_destroyed: bool,
        crashed: bool,
        loading: bool,
        minimized: bool,
        visible: bool,
        focused: bool,
        full_screen: bool,
        maximized: bool,
        devtools: bool,
        url: String,
        occluded: bool,
        focused_contents: Option<u64>,
        children: Vec<(u64, bool)>,
        uptime: f64,
        work_area: WorkArea,
        matching_area: Option<WorkArea>,
        user_data: String,
        bundle_dir: String,
        resources: String,
        app_path: String,
        exec_path: String,
        version: String,
        created: Vec<BaseWindowOptions>,
        created_prefs: Vec<WebPreferences>,
        sent: Vec<(String, Option<Value>)>,
        window_events: Vec<(WindowEvent, bool, usize)>,
        contents_events: Vec<(WindowEvent, usize)>,
        next_id: usize,
        offed: Vec<usize>,
        loaded_urls: Vec<String>,
        executed: Vec<String>,
        startup: Vec<(String, Value)>,
        logs: Vec<String>,
        tracked: Vec<(String, Value)>,
        reloads: usize,
        cleared_history: usize,
        killed_all: usize,
        killed_stale: usize,
        bumps: usize,
        terminal_focus: bool,
        focused_renderer: usize,
        hide_calls: usize,
    }

    impl BaseWindowLike for Host {
        fn is_destroyed(&self) -> bool { self.destroyed }
        fn is_minimized(&self) -> bool { self.minimized }
        fn is_maximized(&self) -> bool { self.maximized }
        fn is_full_screen(&self) -> bool { self.full_screen }
        fn is_focused(&self) -> bool { self.focused }
        fn is_visible(&self) -> bool { self.visible }
        fn host_view_children(&self) -> Vec<(u64, bool)> { self.children.clone() }
        fn hide(&mut self) { self.hide_calls += 1; }
        fn set_full_screen(&mut self, fullscreen: bool) { self.full_screen = fullscreen; }
        fn on_session_end(&mut self, handler: &mut dyn FnMut(&SessionEndEvent)) {
            handler(&SessionEndEvent { reasons: vec!["shutdown".into(), "critical".into()] });
        }
    }

    impl MainContentsLike for Host {
        fn is_contents_destroyed(&self) -> bool { self.contents_destroyed }
        fn is_crashed(&self) -> bool { self.crashed }
        fn is_loading_main_frame(&self) -> bool { self.loading }
        fn get_url(&self) -> String { self.url.clone() }
        fn load_url(&mut self, url: &str) { self.loaded_urls.push(url.to_string()); }
        fn send(&mut self, channel: &str, args: Option<Value>) { self.sent.push((channel.to_string(), args)); }
        fn focus_contents(&mut self) { self.focused_renderer += 1; }
        fn reload(&mut self) { self.reloads += 1; }
        fn clear_navigation_history(&mut self) { self.cleared_history += 1; }
        fn execute_javascript(&mut self, script: &str) { self.executed.push(script.to_string()); }
        fn is_dev_tools_opened(&self) -> bool { self.devtools }
        fn close_dev_tools(&mut self) { self.devtools = false; }
    }

    impl ScreenApi for Host {
        fn primary_work_area(&self) -> WorkArea { self.work_area }
        fn work_area_matching(&self, _bounds: WindowBoundsSpec) -> WorkArea {
            self.matching_area.unwrap_or(self.work_area)
        }
    }

    impl ElectronAppLike for Host {
        fn is_packaged(&self) -> bool { self.packaged }
        fn platform(&self) -> &str { self.platform }
        fn version(&self) -> String { self.version.clone() }
        fn resources_path(&self) -> String { self.resources.clone() }
        fn bundle_dir(&self) -> String { self.bundle_dir.clone() }
        fn app_path(&self) -> String { self.app_path.clone() }
        fn exec_path(&self) -> String { self.exec_path.clone() }
        fn user_data_path(&self) -> String { self.user_data.clone() }
        fn should_use_dark_colors(&self) -> bool { self.dark }
        fn is_vibrancy_enabled(&self) -> bool { self.vibrancy }
        fn is_linux_native_title_bar(&self) -> bool { self.native_title_bar }
        fn e2e_mode(&self) -> Option<E2eWindowMode> { self.e2e }
        fn uptime_seconds(&self) -> f64 { self.uptime }
        fn focused_web_contents_id(&self) -> Option<u64> { self.focused_contents }
        fn on_native_theme_updated(&mut self, _handler: Box<dyn FnMut(&mut dyn MainWindowHost)>) -> usize {
            self.next_id += 1;
            self.next_id
        }
        fn off_native_theme_updated(&mut self, subscription: usize) { self.offed.push(subscription); }
    }

    impl MainWindowHostExt for Host {
        fn on_window_event(&mut self, event: WindowEvent, _handler: HostWindowHandler, once: bool) -> usize {
            self.next_id += 1;
            let id = self.next_id;
            self.window_events.push((event, once, id));
            id
        }
        fn off_window_event(&mut self, id: usize) { self.offed.push(id); }
        fn on_contents_event(&mut self, event: WindowEvent, _handler: HostWindowHandler) -> usize {
            self.next_id += 1;
            let id = self.next_id;
            self.contents_events.push((event, id));
            id
        }
        fn off_contents_event(&mut self, id: usize) { self.offed.push(id); }
        fn on_startup_step(&mut self, _listener: Box<dyn FnMut(&str, &mut dyn MainWindowHost)>) -> usize {
            self.next_id += 1;
            self.next_id
        }
        fn off_startup_step(&mut self, id: usize) { self.offed.push(id); }
        fn create_window_host(&mut self, options: BaseWindowOptions, prefs: WebPreferences) -> MainWindow {
            self.created.push(options);
            self.created_prefs.push(prefs);
            MainWindow { id: 1, host_view_id: 2, web_contents_id: 3 }
        }
        fn bump_terminal_generation(&mut self) { self.bumps += 1; }
        fn kill_all_terminals(&mut self) { self.killed_all += 1; }
        fn kill_stale_terminals(&mut self) { self.killed_stale += 1; }
        fn set_terminal_menu_focus(&mut self, focused: bool) { self.terminal_focus = focused; }
        fn get_terminal_menu_focus(&self) -> bool { self.terminal_focus }
        fn is_browser_occluded(&self) -> bool { self.occluded }
        fn log_startup(&mut self, step: &str) { self.logs.push(format!("startup:{step}")); }
        fn log_info(&mut self, line: &str) { self.logs.push(format!("info:{line}")); }
        fn log_warn(&mut self, line: &str) { self.logs.push(format!("warn:{line}")); }
        fn log_error(&mut self, line: &str, error: Option<&str>) { self.logs.push(format!("error:{line}{}", error.map(|e| format!(" {e}")).unwrap_or_default())); }
        fn track_event(&mut self, event: &str, properties: Value) { self.tracked.push((event.to_string(), properties)); }
        fn schedule_grace_timer(&mut self, _ms: u64, callback: Box<dyn FnOnce(&mut dyn MainWindowHost)>) {
            callback(self);
        }
        fn schedule_recovery_reset(&mut self, _ms: u64, callback: Box<dyn FnOnce(&mut dyn MainWindowHost)>) -> usize {
            callback(self);
            self.next_id += 1;
            self.next_id
        }
        fn load_resized_icon_data_url(&mut self, path: &str, _width: u32) -> Option<String> {
            if path.ends_with("icon-dark.png") { Some("data:image/png;base64,DARK".into()) } else { None }
        }
    }

    fn host() -> Host {
        Host {
            platform: "win32",
            version: "1.2.3".into(),
            work_area: WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 },
            user_data: "/tmp/kimi-user-data-unused".into(),
            ..Default::default()
        }
    }

    fn bounds(width: f64, height: f64, x: Option<f64>, y: Option<f64>) -> WindowBoundsSpec {
        WindowBoundsSpec { width, height, x, y }
    }

    #[core::prelude::v1::test]
    fn clamps_bounds_into_the_work_area() {
        let area = WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        assert_eq!(clamp_bounds_to_work_area(&bounds(800.0, 600.0, Some(100.0), Some(100.0)), &area), bounds(800.0, 600.0, Some(100.0), Some(100.0)));
        // Missing coordinates: returned as-is.
        assert_eq!(clamp_bounds_to_work_area(&bounds(800.0, 600.0, None, Some(1.0)), &area), bounds(800.0, 600.0, None, Some(1.0)));
        // Off the left/top edge: at least MIN_VISIBLE_PX stays visible.
        assert_eq!(clamp_bounds_to_work_area(&bounds(800.0, 600.0, Some(-1000.0), Some(-50.0)), &area), bounds(800.0, 600.0, Some(-700.0), Some(0.0)));
        // Off the right/bottom edge.
        assert_eq!(clamp_bounds_to_work_area(&bounds(800.0, 600.0, Some(5000.0), Some(5000.0)), &area), bounds(800.0, 600.0, Some(1820.0), Some(980.0)));
    }

    #[core::prelude::v1::test]
    fn detects_maximized_bounds() {
        let size = WindowSize { width: 1920.0, height: 1080.0 };
        assert!(looks_maximized_bounds(&bounds(1920.0, 1080.0, None, None), &size));
        assert!(looks_maximized_bounds(&bounds(1824.0, 1026.0, None, None), &size));
        assert!(!looks_maximized_bounds(&bounds(1823.0, 1080.0, None, None), &size));
        assert!(!looks_maximized_bounds(&bounds(1440.0, 900.0, None, None), &size));
    }

    #[core::prelude::v1::test]
    fn restores_bounds_like_load_bounds() {
        let area = WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        // Maximized leftover -> defaults.
        assert_eq!(restore_bounds(WindowBounds { width: 1920.0, height: 1080.0, x: Some(0.0), y: Some(0.0) }, &area), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        // A missing x or y leaves the bounds unclamped (the TS clamp returns them as-is).
        assert_eq!(restore_bounds(WindowBounds { width: 800.0, height: 600.0, x: Some(5000.0), y: None }, &area), bounds(800.0, 600.0, Some(5000.0), None));
        // With both present, x clamps into the work area.
        assert_eq!(restore_bounds(WindowBounds { width: 800.0, height: 600.0, x: Some(5000.0), y: Some(10.0) }, &area), bounds(800.0, 600.0, Some(1820.0), Some(10.0)));
        // Inside the work area: unchanged.
        assert_eq!(restore_bounds(WindowBounds { width: 800.0, height: 600.0, x: Some(10.0), y: Some(20.0) }, &area), bounds(800.0, 600.0, Some(10.0), Some(20.0)));
    }

    #[core::prelude::v1::test]
    fn parses_saved_state_and_chooses_bounds_to_save() {
        assert_eq!(parse_saved_bounds(r#"{"width":800,"height":600,"x":5}"#), Some(WindowBounds { width: 800.0, height: 600.0, x: Some(5.0), y: None }));
        assert_eq!(parse_saved_bounds(r#"{"width":"800","height":600}"#), None);
        assert_eq!(parse_saved_bounds("not json"), None);
        assert!(should_persist_bounds(false, false));
        assert!(!should_persist_bounds(true, false));
        assert!(!should_persist_bounds(false, true));
        let normal = WindowBounds { width: 1440.0, height: 900.0, x: Some(1.0), y: Some(2.0) };
        let current = WindowBounds { width: 1920.0, height: 1080.0, x: Some(0.0), y: Some(0.0) };
        assert_eq!(bounds_to_save(false, false, current, normal), current);
        assert_eq!(bounds_to_save(true, false, current, normal), normal);
        assert_eq!(bounds_to_save(false, true, current, normal), normal);
        assert_eq!(WindowBounds { width: 1.0, height: 2.0, x: None, y: Some(3.0) }.to_state_value(), json!({ "width": 1.0, "height": 2.0, "y": 3.0 }));
    }

    #[core::prelude::v1::test]
    fn saves_and_loads_bounds_through_the_state_file() {
        let mut h = host();
        h.user_data = std::env::temp_dir().join(format!("kimi-main-window-load-{}", uuid_v4_string())).to_string_lossy().into_owned();
        let state_path = Path::new(&h.user_data).join(WINDOW_STATE_FILE);
        // Missing file: defaults.
        assert_eq!(load_bounds(&mut h, &state_path), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        save_bounds_file(&state_path, WindowBounds { width: 800.0, height: 600.0, x: Some(10.0), y: Some(20.0) }).unwrap();
        assert_eq!(load_bounds(&mut h, &state_path), bounds(800.0, 600.0, Some(10.0), Some(20.0)));
        // A saved x selects the matching display's work area.
        h.matching_area = Some(WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 });
        assert_eq!(load_bounds(&mut h, &state_path), bounds(800.0, 600.0, Some(10.0), Some(20.0)));
        std::fs::write(&state_path, "garbage").unwrap();
        assert_eq!(load_bounds(&mut h, &state_path), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        let _ = std::fs::remove_dir_all(&h.user_data);
    }

    #[core::prelude::v1::test]
    fn joins_paths_with_the_host_separator() {
        let joined = join_path("/home/me/.config", WINDOW_STATE_FILE);
        assert!(joined.ends_with("window-state.json"));
        // A trailing separator is not doubled.
        assert_eq!(join_path("/a", "b"), Path::new("/a").join("b").to_string_lossy());
    }

    #[core::prelude::v1::test]
    fn joins_win32_paths_like_node() {
        assert_eq!(win32_join(&["C:/app", "build", "icon.ico"]), "C:\\app\\build\\icon.ico");
        assert_eq!(win32_join(&["C:\\app\\resources\\", "build", "icon.ico"]), "C:\\app\\resources\\build\\icon.ico");
        assert_eq!(win32_join(&["/bundle/out", "..", "build", "icon.ico"]), "\\bundle\\build\\icon.ico");
        assert_eq!(win32_join(&["a", ".", "b"]), "a\\b");
    }

    #[core::prelude::v1::test]
    fn chooses_title_bar_options_per_platform() {
        assert!(uses_custom_title_bar("win32", false));
        assert!(uses_custom_title_bar("linux", false));
        assert!(!uses_custom_title_bar("linux", true));
        assert!(!uses_custom_title_bar("darwin", true));

        let mac = title_bar_window_options("darwin", true, true);
        assert_eq!(mac.title_bar_style, TitleBarStyle::Hidden);
        assert_eq!(mac.traffic_light_position, Some(TrafficLightPosition { x: 16.0, y: 17.0 }));
        assert_eq!(mac.title_bar_overlay, None);

        let windows = title_bar_window_options("win32", true, true);
        assert_eq!(windows.title_bar_style, TitleBarStyle::Hidden);
        let overlay = windows.title_bar_overlay.unwrap();
        assert_eq!(overlay.symbol_color, "#f2f2f2");
        assert_eq!(overlay.height, 40.0);
        assert_eq!(overlay.color, "#00000000");
        assert_eq!(title_bar_window_options("win32", false, true).title_bar_overlay.unwrap().symbol_color, "#202020");

        let linux = title_bar_window_options("linux", false, false);
        assert_eq!(linux.frame, Some(false));
        assert_eq!(linux.title_bar_style, TitleBarStyle::Hidden);
        assert!(linux.title_bar_overlay.is_some());
        assert_eq!(title_bar_window_options("linux", false, true).title_bar_style, TitleBarStyle::Default);
    }

    #[core::prelude::v1::test]
    fn chooses_devtools_mode() {
        assert_eq!(dev_tools_mode("linux", false), "right");
        assert_eq!(dev_tools_mode("linux", true), "detach");
        assert_eq!(dev_tools_mode("win32", false), "detach");
        assert_eq!(dev_tools_mode("darwin", false), "detach");
    }

    #[core::prelude::v1::test]
    fn builds_vibrancy_options() {
        let mac = vibrancy_window_options("darwin", false);
        assert_eq!(mac.vibrancy, Some(Vibrancy::Menu));
        assert_eq!(mac.visual_effect_state, Some(VisualEffectState::Active));
        assert_eq!(mac.background_color, "#00000000");
        let dark = vibrancy_window_options("win32", true);
        assert_eq!(dark.vibrancy, None);
        assert_eq!(dark.background_color, "#121212");
        assert_eq!(vibrancy_window_options("linux", false).background_color, "#ffffff");
    }

    #[core::prelude::v1::test]
    fn builds_windows_window_options_and_app_details() {
        assert_eq!(windows_window_options("darwin", true, "/b", "/r"), WindowsWindowOptions::default());
        assert_eq!(windows_window_options("win32", true, "/bundle/out", "C:/res").icon.as_deref(), Some("C:\\res\\build\\icon.ico"));
        assert_eq!(windows_window_options("win32", false, "/bundle/out", "C:/res").icon.as_deref(), Some("\\bundle\\build\\icon.ico"));

        assert_eq!(windows_app_details("darwin", true, Some("/i.ico"), "/e", "/a", "1.0.0"), None);
        assert_eq!(windows_app_details("win32", true, None, "/e", "/a", "1.0.0"), None);
        let packaged = windows_app_details("win32", true, Some("C:\\i.ico"), "C:\\app.exe", "C:\\app", "1.2.3").unwrap();
        assert_eq!(packaged.app_id, "com.kimi.code.desktop");
        assert_eq!(packaged.app_icon_path, "C:\\i.ico");
        assert_eq!(packaged.app_icon_index, 0);
        assert_eq!(packaged.relaunch_command, "\"C:\\app.exe\"");
        assert_eq!(packaged.relaunch_display_name, "Kimi Code");
        let preview = windows_app_details("win32", true, Some("i"), "app", "a", "1.2.3-preview.1").unwrap();
        assert_eq!(preview.relaunch_display_name, "Kimi Code Preview");
        assert_eq!(preview.app_id, "com.kimi.code.desktop.preview");
        let dev = windows_app_details("win32", false, Some("i"), "C:\\app.exe", "C:\\repo", "").unwrap();
        assert_eq!(dev.relaunch_command, "\"C:\\app.exe\" \"C:\\repo\"");
        assert_eq!(dev.relaunch_display_name, "Kimi Code Dev");
        assert_eq!(dev.app_id, "com.kimi.code.desktop.dev");
    }

    #[core::prelude::v1::test]
    fn tracks_quit_flags() {
        reset_main_window_state();
        assert!(!is_marked_quitting());
        assert!(!is_quit_confirm_skipped(None));
        assert!(is_quit_confirm_skipped(Some(E2eWindowMode::Quiet)));
        mark_quitting();
        assert!(is_marked_quitting());
        assert!(is_quit_confirm_skipped(None));
        cancel_quitting();
        assert!(!is_marked_quitting());
        // The confirm skip survives the cancel (only isQuitting is reset).
        assert!(is_quit_confirm_skipped(None));
        let mut flags = QuitFlags::default();
        flags.mark_quitting();
        assert!(!should_hide_on_close("win32", flags.is_quitting));
        assert!(should_hide_on_close("darwin", false));
        assert!(should_hide_on_close("win32", false));
        assert!(!should_hide_on_close("linux", false));
        assert!(should_report_after_grace(false));
        assert!(!should_report_after_grace(true));
        reset_main_window_state();
    }

    #[core::prelude::v1::test]
    fn watches_windows_session_end_only_on_windows() {
        #[derive(Default)]
        struct Win {
            ends: Vec<SessionEndEvent>,
        }
        impl BaseWindowLike for Win {
            fn on_session_end(&mut self, handler: &mut dyn FnMut(&SessionEndEvent)) {
                let event = SessionEndEvent { reasons: vec!["shutdown".into(), "critical".into()] };
                handler(&event);
                self.ends.push(event);
            }
        }
        let reasons = std::cell::RefCell::new(Vec::<Vec<String>>::new());
        let mut mark = |r: &[String]| reasons.borrow_mut().push(r.to_vec());
        let mut win = Win::default();
        install_windows_session_end_watch("darwin", &mut win, &mut mark);
        assert!(reasons.borrow().is_empty());
        install_windows_session_end_watch("win32", &mut win, &mut mark);
        assert_eq!(*reasons.borrow(), vec![vec!["shutdown".to_string(), "critical".to_string()]]);
    }

    #[core::prelude::v1::test]
    fn recognizes_app_renderer_urls() {
        assert!(is_app_renderer_url("app://renderer/index.html"));
        assert!(is_app_renderer_url("http://127.0.0.1:8787/"));
        assert!(is_app_renderer_url("https://localhost/"));
        assert!(!is_app_renderer_url("data:text/html,hi"));
        assert!(!is_app_renderer_url("file:///etc/passwd"));
        assert!(!is_app_renderer_url("kimi-code://open"));
    }

    #[core::prelude::v1::test]
    fn looks_up_windows_and_focused_contents() {
        let main = MainWindow { id: 1, host_view_id: 2, web_contents_id: 3 };
        let other = MainWindow { id: 4, host_view_id: 5, web_contents_id: 6 };
        assert_eq!(window_for_web_contents(Some(&main), false, 3, &[other.clone()]), Some(main.clone()));
        // A destroyed main window no longer owns its contents, and no browser window has them.
        assert_eq!(window_for_web_contents(Some(&main), true, 3, &[other.clone()]), None);
        assert_eq!(window_for_web_contents(Some(&main), false, 6, &[other.clone()]), Some(other.clone()));
        assert_eq!(window_for_web_contents(Some(&main), false, 99, &[]), None);
        assert_eq!(window_for_web_contents(None, false, 3, &[]), None);

        assert_eq!(focused_window_contents(None), None);
        assert_eq!(focused_window_contents(Some((FocusedWindowKind::Main, true))), None);
        assert_eq!(focused_window_contents(Some((FocusedWindowKind::Main, false))), Some(FocusedContents::MainRenderer));
        assert_eq!(focused_window_contents(Some((FocusedWindowKind::Browser { web_contents_id: 9 }, false))), Some(FocusedContents::Browser(9)));
        assert_eq!(focused_window_contents(Some((FocusedWindowKind::Other, false))), None);
    }

    #[core::prelude::v1::test]
    fn decides_when_to_focus_the_main_renderer() {
        // A visible child (not the renderer itself) owns the focus.
        assert!(main_renderer_owns_focus(Some(9), 3, &[(9, true)]));
        // Hidden child: not owned.
        assert!(!main_renderer_owns_focus(Some(9), 3, &[(9, false)]));
        // The renderer itself is focused: not a child owner.
        assert!(!main_renderer_owns_focus(Some(3), 3, &[(3, true)]));
        // No focused contents.
        assert!(!main_renderer_owns_focus(None, 3, &[(9, true)]));
        // Focus the renderer when occluded or no child owns focus.
        assert!(should_focus_main_renderer(true, true));
        assert!(should_focus_main_renderer(false, false));
        assert!(!should_focus_main_renderer(false, true));
    }

    #[core::prelude::v1::test]
    fn drains_launch_actions_in_order() {
        let mut pending = vec![LaunchActionRequest::NewChat, LaunchActionRequest::OpenSession { sessionId: "s1".into() }];
        assert_eq!(RendererActions::drain_launch_actions(&mut pending), vec![LaunchActionRequest::NewChat, LaunchActionRequest::OpenSession { sessionId: "s1".into() }]);
        assert!(pending.is_empty());
        assert!(RendererActions::drain_launch_actions(&mut pending).is_empty());
    }

    #[core::prelude::v1::test]
    fn flushes_actions_only_when_ready() {
        let live = RendererContentsState::default();
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, Option<Value>)>::new()));
        let collect = sent.clone();
        let mut send = move |channel: &str, args: Option<Value>| collect.borrow_mut().push((channel.to_string(), args));
        let mut actions = RendererActions::default();
        actions.send_launch_action(LaunchActionRequest::NewChat);
        actions.send_menu_action("settings");
        actions.select_session("s1");

        // Not ready yet: nothing is drained.
        actions.flush(true, &live, &mut send);
        assert!(sent.borrow().is_empty());
        assert_eq!(actions.pending_launch_actions.len(), 1);

        actions.renderer_ready = true;
        // Mounted flag still false.
        actions.flush(true, &live, &mut send);
        assert!(sent.borrow().is_empty());
        assert!(!actions.mark_ui_mounted("data:text/html,startup"));
        assert!(actions.mark_ui_mounted("app://renderer/index.html"));
        // Crashed contents keep the queue.
        actions.flush(true, &RendererContentsState { crashed: true, ..live }, &mut send);
        assert!(sent.borrow().is_empty());
        // A loading main frame keeps the queue.
        actions.flush(true, &RendererContentsState { loading_main_frame: true, ..live }, &mut send);
        assert!(sent.borrow().is_empty());
        // Window gone keeps the queue.
        actions.flush(false, &live, &mut send);
        assert!(sent.borrow().is_empty());

        actions.flush(true, &live, &mut send);
        assert_eq!(
            *sent.borrow(),
            vec![
                (IPC_TRAY_SELECT_SESSION.to_string(), Some(json!("s1"))),
                (IPC_LAUNCH_ACTION.to_string(), Some(json!({ "action": "new-chat" }))),
                (IPC_MENU_ACTION.to_string(), Some(json!("settings"))),
            ]
        );
        assert!(actions.pending_tray_session_select.is_none());
        assert!(actions.pending_launch_actions.is_empty());
        assert!(actions.pending_menu_actions.is_empty());
    }

    #[core::prelude::v1::test]
    fn sends_to_renderer_through_live_contents_only() {
        let live = RendererContentsState::default();
        assert_eq!(send_to_renderer_decision(true, &live, IPC_FULLSCREEN_CHANGED, vec![json!(true)]), Some((IPC_FULLSCREEN_CHANGED.to_string(), vec![json!(true)])));
        assert_eq!(send_to_renderer_decision(false, &live, "c", vec![]), None);
        assert_eq!(send_to_renderer_decision(true, &RendererContentsState { destroyed: true, ..live }, "c", vec![]), None);
        assert_eq!(send_to_renderer_decision(true, &RendererContentsState { crashed: true, ..live }, "c", vec![]), None);
    }

    #[core::prelude::v1::test]
    fn gates_the_failure_toast() {
        let live = RendererContentsState::default();
        assert!(failure_toast_allowed(true, true, true, false, &live));
        assert!(!failure_toast_allowed(false, true, true, false, &live));
        assert!(!failure_toast_allowed(true, false, true, false, &live));
        assert!(!failure_toast_allowed(true, true, false, false, &live));
        assert!(!failure_toast_allowed(true, true, true, true, &live));
        assert!(!failure_toast_allowed(true, true, true, false, &RendererContentsState { crashed: true, ..live }));
    }

    #[core::prelude::v1::test]
    fn reports_startup_phases_once() {
        let mut phases = StartupPhases::default();
        assert_eq!(phases.report(STARTUP_PHASE_WINDOW_SHOWN), Some("window_shown"));
        assert_eq!(phases.report(STARTUP_PHASE_WINDOW_SHOWN), None);
        assert_eq!(phases.report(STARTUP_PHASE_RENDERER_LOADED), Some("renderer_loaded"));
        assert_eq!(phases.report(STARTUP_PHASE_RENDERER_READY), Some("renderer_ready"));
        assert_eq!(startup_duration_ms(1.2345), 1235);
        assert_eq!(startup_duration_ms(0.0), 0);
        assert_eq!(startup_duration_ms(1.2344), 1234);
    }

    #[core::prelude::v1::test]
    fn advances_the_startup_screen_stage() {
        let mut screen = StartupScreen::new("data:url".to_string());
        assert_eq!(screen.stage, StartupStage::Preparing);
        // Same stage: no update.
        assert_eq!(screen.on_step("window-created", "data:url", false), None);
        // New stage applies only while the startup page is still current.
        assert_eq!(screen.on_step("server-start", "app://renderer", false), None);
        assert_eq!(screen.stage, StartupStage::Server);
        assert_eq!(screen.on_step("server-ready", "data:url", false), Some("Loading the interface"));
        assert_eq!(screen.stage, StartupStage::Loading);
        // Unknown steps are ignored.
        assert_eq!(screen.on_step("other", "data:url", false), None);
        // A destroyed window never applies.
        assert_eq!(screen.apply_stage_text("data:url", true), None);
        assert_eq!(StartupScreen::stage_script("Loading the interface"), "window.__kimiStartupStage?.(\"Loading the interface\")");
    }

    #[core::prelude::v1::test]
    fn startup_session_applies_scripts_only_on_its_page() {
        let mut h = host();
        h.url = "data:startup".into();
        let mut session = StartupScreenSession::new("data:startup".into(), ScreenLocale::En);
        session.on_step(&mut h, "server-start");
        assert_eq!(h.executed, vec![StartupScreen::stage_script("Starting the local server")]);
        // Same stage again: nothing runs.
        session.on_step(&mut h, "server-start");
        assert_eq!(h.executed.len(), 1);
        // A different page: nothing runs.
        h.url = "app://renderer".into();
        session.on_step(&mut h, "server-ready");
        assert_eq!(h.executed.len(), 1);
        // did-finish-load re-applies the current stage while on the page.
        h.url = "data:startup".into();
        session.on_did_finish_load(&mut h);
        assert_eq!(h.executed.len(), 2);
        // Stopped: nothing runs.
        session.stop();
        session.on_did_finish_load(&mut h);
        assert_eq!(h.executed.len(), 2);
    }

    #[core::prelude::v1::test]
    fn picks_the_first_available_startup_icon() {
        let candidates = startup_icon_candidates(true, "C:/res", "C:/app", true);
        assert_eq!(candidates[0], "C:/res/build/icon-dark.png");
        assert!(candidates[1].ends_with("icon.ico"));
        let unpacked = startup_icon_candidates(false, "C:/res", "C:/app", false);
        assert_eq!(unpacked[0], "C:/app/build/icon.png");
        assert!(unpacked[1].starts_with("C:/app"));
        let picked = first_available_icon(&candidates, |path| if path.ends_with("icon.ico") { Some("data:image/png;base64,AA".into()) } else { None });
        assert_eq!(picked.as_deref(), Some("data:image/png;base64,AA"));
        assert_eq!(first_available_icon(&candidates, |_| None), None);
    }

    #[core::prelude::v1::test]
    fn budgets_renderer_recovery_attempts() {
        let mut recovery = RendererRecovery::default();
        let details = RendererGoneDetails { reason: "memory-eviction".into(), exit_code: 9 };
        assert_eq!(details.crash(), RendererCrash { reason: "oom".into(), exit_code: 9 });
        assert_eq!(details.to_value(), json!({ "reason": "oom", "exit_code": 9 }));
        assert!(!details.is_clean_exit());
        assert!(RendererGoneDetails { reason: "clean-exit".into(), exit_code: 0 }.is_clean_exit());
        assert_eq!(RendererGoneDetails::from_value(&json!({ "reason": "crashed", "exitCode": 1 })), Some(RendererGoneDetails { reason: "crashed".into(), exit_code: 1 }));
        assert_eq!(RendererGoneDetails::from_value(&json!({ "reason": "crashed" })), None);
        assert!(recovery.take_attempt());
        assert!(recovery.take_attempt());
        assert!(!recovery.take_attempt());
        assert_eq!(recovery.attempts, MAX_RENDERER_RECOVERY_ATTEMPTS);
        assert!(recovery.on_app_load());
        assert!(recovery.reset_scheduled);
        recovery.on_reset_timer();
        assert_eq!(recovery.attempts, 0);
        assert!(!recovery.reset_scheduled);
        // A new gone event clears a pending reset.
        assert!(recovery.take_attempt());
        recovery.reset_scheduled = true;
        recovery.on_gone();
        assert!(!recovery.reset_scheduled);
        // A load with no attempts schedules nothing.
        let mut fresh = RendererRecovery::default();
        assert!(!fresh.on_app_load());
        assert!(!fresh.reset_scheduled);
        assert_eq!(RENDERER_RECOVERY_RESET_MS, 60_000);
    }

    #[core::prelude::v1::test]
    fn tracks_navigation_effects() {
        let detail = StartNavigationDetails { is_main_frame: true, is_same_document: false, url: "app://renderer/index.html".into() };
        assert_eq!(StartNavigationDetails::from_value(&json!({ "isMainFrame": true, "isSameDocument": false, "url": "app://x" })), Some(StartNavigationDetails { is_main_frame: true, is_same_document: false, url: "app://x".into() }));
        let effects = start_navigation_effects(&detail, "data:text/html,startup", true).unwrap();
        assert!(effects.clear_startup_history_after_load);
        assert!(effects.restore_terminal_focus_to);
        assert!(effects.bump_terminal_generation);
        assert!(!effects.set_terminal_focus);
        // Not from the startup page: nothing to clear.
        assert!(!start_navigation_effects(&detail, "app://renderer", false).unwrap().clear_startup_history_after_load);
        // Same-document or non-main-frame navigations are ignored.
        assert_eq!(start_navigation_effects(&StartNavigationDetails { is_same_document: true, ..detail.clone() }, "data:", false), None);
        assert_eq!(start_navigation_effects(&StartNavigationDetails { is_main_frame: false, ..detail }, "data:", false), None);
        assert!(abort_settle_allowed(false, true, "app://renderer"));
        assert!(!abort_settle_allowed(true, true, "app://renderer"));
        assert!(!abort_settle_allowed(false, false, "app://renderer"));
        assert!(!abort_settle_allowed(false, true, "data:text/html"));
    }

    #[core::prelude::v1::test]
    fn matches_provisional_load_frames() {
        assert!(provisional_load_clears_actions(true, false, false, 10, 20, 10, 20));
        assert!(!provisional_load_clears_actions(true, false, false, 10, 20, 10, 21));
        assert!(!provisional_load_clears_actions(false, false, false, 10, 20, 10, 20));
        assert!(!provisional_load_clears_actions(true, true, false, 10, 20, 10, 20));
        assert!(!provisional_load_clears_actions(true, false, true, 10, 20, 10, 20));
        let failure = LoadFailure::from_value(&json!({ "errorCode": -3, "errorDescription": "aborted", "validatedURL": "app://x", "isMainFrame": true, "frameProcessId": 7, "frameRoutingId": 8 }));
        assert_eq!(failure.code, -3);
        assert_eq!(failure.description, "aborted");
        assert_eq!(failure.url, "app://x");
        assert!(failure.is_main_frame);
        assert_eq!((failure.frame_process_id, failure.frame_routing_id), (7, 8));
    }

    #[core::prelude::v1::test]
    fn decides_the_close_handler() {
        assert_eq!(close_decision(&[false, false], "win32", false, false), CloseOutcome::HiddenToTray);
        assert_eq!(close_decision(&[false, true], "win32", false, false), CloseOutcome::Intercepted);
        assert_eq!(close_decision(&[false], "win32", false, true), CloseOutcome::LeaveFullScreenThenHide);
        assert_eq!(close_decision(&[], "win32", true, false), CloseOutcome::Close);
        assert_eq!(close_decision(&[], "linux", false, false), CloseOutcome::Close);
        assert_eq!(close_decision(&[], "darwin", false, false), CloseOutcome::HiddenToTray);
        let mut pending = Some(HIDE_REASON_CLOSE_TO_TRAY.to_string());
        assert_eq!(take_hide_reason(&mut pending).as_deref(), Some(HIDE_REASON_CLOSE_TO_TRAY));
        assert_eq!(take_hide_reason(&mut pending), None);
        let mut pending_fullscreen = true;
        assert!(leave_fullscreen_hide(&mut pending_fullscreen, false));
        assert!(!pending_fullscreen);
        let mut pending_fullscreen = true;
        assert!(!leave_fullscreen_hide(&mut pending_fullscreen, true));
        assert!(!pending_fullscreen);
    }

    #[core::prelude::v1::test]
    fn decides_screen_action_navigation() {
        assert_eq!(will_navigate_outcome("https://example.com", "data:", true), WillNavigateOutcome::Ignore);
        assert_eq!(will_navigate_outcome("kimi-screen-action:restart-app", "data:text/html", true), WillNavigateOutcome::Prevent { action: Some(ScreenAction::RestartApp) });
        // Outside the startup page the handler is not run.
        assert_eq!(will_navigate_outcome("kimi-screen-action:restart-app", "app://renderer", true), WillNavigateOutcome::Prevent { action: None });
        // No registered handler: prevented but not dispatched.
        assert_eq!(will_navigate_outcome("kimi-screen-action:restart-app", "data:", false), WillNavigateOutcome::Prevent { action: None });
    }

    #[core::prelude::v1::test]
    fn positions_the_quiet_window() {
        #[derive(Default)]
        struct Rec {
            calls: Vec<String>,
            platform: &'static str,
        }
        impl BaseWindowLike for Rec {
            fn set_opacity(&mut self, opacity: f64) { self.calls.push(format!("opacity={opacity}")); }
            fn set_ignore_mouse_events(&mut self, ignore: bool) { self.calls.push(format!("ignore={ignore}")); }
            fn set_skip_taskbar(&mut self, skip: bool) { self.calls.push(format!("skip={skip}")); }
            fn show_inactive(&mut self) { self.calls.push("showInactive".into()); }
            fn set_position(&mut self, x: f64, y: f64) { self.calls.push(format!("position={x},{y}")); }
        }
        impl MainContentsLike for Rec {}
        impl ScreenApi for Rec {
            fn primary_work_area(&self) -> WorkArea { WorkArea::default() }
        }
        impl ElectronAppLike for Rec {
            fn platform(&self) -> &str { self.platform }
        }
        impl MainWindowHostExt for Rec {}
        let mut win = Rec { platform: "win32", ..Default::default() };
        show_quiet_window(&mut win);
        assert_eq!(win.calls, vec!["opacity=0", "ignore=true", "skip=true", "showInactive", "position=0,0"]);
        let mut win = Rec { platform: "darwin", ..Default::default() };
        show_quiet_window(&mut win);
        assert_eq!(win.calls.last().map(String::as_str), Some("position=-32000,-32000"));
    }

    #[core::prelude::v1::test]
    fn fits_the_host_view_to_the_content_bounds() {
        #[derive(Default)]
        struct Rec {
            set: Option<ContentSize>,
            background: Option<String>,
            subscriptions: Vec<WindowEvent>,
            once: Vec<WindowEvent>,
        }
        impl BaseWindowLike for Rec {
            fn content_bounds(&self) -> ContentSize { ContentSize { width: 1440, height: 900 } }
            fn set_host_view_bounds(&mut self, bounds: ContentSize) { self.set = Some(bounds); }
            fn set_host_view_background_color(&mut self, color: &str) { self.background = Some(color.to_string()); }
        }
        impl MainContentsLike for Rec {}
        impl ScreenApi for Rec {
            fn primary_work_area(&self) -> WorkArea { WorkArea::default() }
        }
        impl ElectronAppLike for Rec {}
        impl MainWindowHostExt for Rec {
            fn on_window_event(&mut self, event: WindowEvent, _handler: HostWindowHandler, once: bool) -> usize {
                if once { self.once.push(event) } else { self.subscriptions.push(event) }
                0
            }
        }
        let mut rec = Rec::default();
        fit_host_view(&mut rec);
        assert_eq!(rec.set, Some(ContentSize { width: 1440, height: 900 }));
        let win = create_main_window(&mut rec, BaseWindowOptions::default(), WebPreferences::default());
        assert_eq!(win, MainWindow::default());
        assert_eq!(rec.background.as_deref(), Some("#00000000"));
        assert_eq!(rec.subscriptions, HOST_VIEW_RESIZE_EVENTS.to_vec());
        assert_eq!(rec.once, vec![WindowEvent::Closed]);
        assert_eq!(HOST_VIEW_RESIZE_EVENTS.map(WindowEvent::as_str), ["resize", "maximize", "unmaximize", "enter-full-screen", "leave-full-screen", "restore"]);
        assert_eq!(WindowEvent::parse("enter-full-screen"), Some(WindowEvent::EnterFullScreen));
        assert_eq!(WindowEvent::parse("nope"), None);
        // A destroyed window never resizes the host view.
        let mut destroyed = DestroyedHost { destroyed: true, set: None };
        fit_host_view(&mut destroyed);
        assert_eq!(destroyed.set, None);
    }

    struct DestroyedHost {
        destroyed: bool,
        set: Option<ContentSize>,
    }
    impl BaseWindowLike for DestroyedHost {
        fn is_destroyed(&self) -> bool { self.destroyed }
        fn set_host_view_bounds(&mut self, bounds: ContentSize) { self.set = Some(bounds); }
    }
    impl MainContentsLike for DestroyedHost {}
    impl ScreenApi for DestroyedHost {
        fn primary_work_area(&self) -> WorkArea { WorkArea::default() }
    }
    impl ElectronAppLike for DestroyedHost {}
    impl MainWindowHostExt for DestroyedHost {}

    #[core::prelude::v1::test]
    fn assembles_the_main_window_options() {
        reset_main_window_state();
        let mut h = host();
        h.platform = "win32";
        h.bundle_dir = "C:/bundle/out".into();
        h.resources = "C:/res".into();
        let windows_options = windows_window_options("win32", false, &h.bundle_dir, &h.resources);
        let options = main_window_options(&mut h, &windows_options);
        assert_eq!(options.title, "Kimi Code");
        assert_eq!(options.min_width, 900.0);
        assert_eq!(options.min_height, 480.0);
        assert_eq!(options.bounds, WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        assert_eq!(options.show, None);
        assert_eq!(options.icon, windows_options.icon);
        let prefs = main_web_preferences(&mut h);
        assert!(prefs.preload.ends_with("preload.cjs"));
        assert_eq!(prefs.additional_arguments, vec!["--kimi-native-overlay-host".to_string(), "--kimi-session-links".to_string()]);
        assert!(prefs.context_isolation && prefs.sandbox && !prefs.node_integration);
        assert_eq!(prefs.background_throttling, None);

        // Quiet e2e mode: hidden, larger-than-screen, throttling off.
        h.e2e = Some(E2eWindowMode::Quiet);
        let options = main_window_options(&mut h, &windows_options);
        assert_eq!(options.show, Some(false));
        assert_eq!(options.enable_larger_than_screen, Some(true));
        assert_eq!(main_web_preferences(&mut h).background_throttling, Some(false));

        // A preview build has no deep-link scheme, so no session-links arg.
        h.e2e = None;
        h.version = "1.2.3-preview.1".into();
        assert_eq!(main_web_preferences(&mut h).additional_arguments, vec!["--kimi-native-overlay-host".to_string()]);
        reset_main_window_state();
    }

    #[core::prelude::v1::test]
    fn applies_title_bar_overlay_and_background() {
        #[derive(Default)]
        struct Rec {
            overlay: Option<TitleBarOverlay>,
            background: Option<String>,
            vibrancy: Option<Option<Vibrancy>>,
            buttons: Option<(TrafficLightPosition, bool)>,
        }
        impl BaseWindowLike for Rec {
            fn set_title_bar_overlay(&mut self, overlay: TitleBarOverlay) { self.overlay = Some(overlay); }
            fn set_background_color(&mut self, color: &str) { self.background = Some(color.to_string()); }
            fn set_vibrancy(&mut self, vibrancy: Option<Vibrancy>) { self.vibrancy = Some(vibrancy); }
            fn set_window_button_position(&mut self, position: TrafficLightPosition) { self.buttons = Some((position, self.buttons.map(|b| b.1).unwrap_or(false))); }
            fn set_window_button_visibility(&mut self, visible: bool) { let p = self.buttons.map(|b| b.0).unwrap_or_default(); self.buttons = Some((p, visible)); }
        }
        impl MainContentsLike for Rec {}
        impl ScreenApi for Rec {
            fn primary_work_area(&self) -> WorkArea { WorkArea::default() }
        }
        impl ElectronAppLike for Rec {
            fn platform(&self) -> &str { "win32" }
            fn should_use_dark_colors(&self) -> bool { true }
        }
        impl MainWindowHostExt for Rec {}
        let mut rec = Rec::default();
        apply_title_bar_overlay(&mut rec);
        assert_eq!(rec.overlay.as_ref().unwrap().symbol_color, "#f2f2f2");
        sync_background_color(&mut rec);
        assert_eq!(rec.background.as_deref(), Some("#121212"));
        show_traffic_lights(&mut rec);
        assert_eq!(rec.buttons, Some((TrafficLightPosition { x: 16.0, y: 17.0 }, true)));
    }

    #[core::prelude::v1::test]
    fn delivers_renderer_messages_and_toasts() {
        reset_main_window_state();
        let mut h = host();
        // No main window: dropped.
        send_to_renderer(&mut h, IPC_FULLSCREEN_CHANGED, vec![json!(true)]);
        assert!(h.sent.is_empty());
        with_main_window_state(|state| state.main_window = Some(MainWindow { id: 1, host_view_id: 2, web_contents_id: 3 }));
        send_to_renderer(&mut h, IPC_FULLSCREEN_CHANGED, vec![json!(true)]);
        assert_eq!(h.sent, vec![(IPC_FULLSCREEN_CHANGED.to_string(), Some(json!([true])))]);
        // Dead contents: dropped.
        h.sent.clear();
        h.crashed = true;
        send_to_renderer(&mut h, "c", vec![]);
        assert!(h.sent.is_empty());
        h.crashed = false;
        // The failure toast needs a ready renderer and a visible window.
        assert!(!deliver_failure_toast(&mut h, "startup", None));
        with_main_window_state(|state| state.actions.renderer_ready = true);
        assert!(!deliver_failure_toast(&mut h, "startup", None));
        h.visible = true;
        assert!(deliver_failure_toast(&mut h, "startup", Some("https://help")));
        assert_eq!(h.sent.last(), Some(&(IPC_FAILURE_TOAST.to_string(), Some(json!(["startup", "https://help"])))));
        h.minimized = true;
        assert!(!deliver_failure_toast(&mut h, "startup", None));
        reset_main_window_state();
    }

    #[core::prelude::v1::test]
    fn queues_actions_until_the_renderer_is_ready() {
        reset_main_window_state();
        let mut h = host();
        send_launch_action(&mut h, LaunchActionRequest::NewChat);
        assert!(h.sent.is_empty());
        with_main_window_state(|state| state.main_window = Some(MainWindow { id: 1, host_view_id: 2, web_contents_id: 3 }));
        mark_renderer_ui_mounted(&mut h, "app://renderer");
        assert!(h.sent.is_empty());
        with_main_window_state(|state| state.actions.renderer_ready = true);
        flush_renderer_actions(&mut h);
        assert_eq!(h.sent, vec![(IPC_LAUNCH_ACTION.to_string(), Some(json!({ "action": "new-chat" })))]);
        send_menu_action_when_ready(&mut h, "settings");
        assert_eq!(h.sent.last(), Some(&(IPC_MENU_ACTION.to_string(), Some(json!("settings")))));
        select_session_in_renderer(&mut h, "s1");
        assert_eq!(h.sent.last(), Some(&(IPC_TRAY_SELECT_SESSION.to_string(), Some(json!("s1")))));
        assert!(is_renderer_ready());
        reset_main_window_state();
        assert!(!is_renderer_ready());
    }

    #[core::prelude::v1::test]
    fn reports_each_startup_phase_once_through_telemetry() {
        reset_main_window_state();
        let mut h = host();
        h.uptime = 1.5;
        report_startup_phase(&mut h, STARTUP_PHASE_WINDOW_SHOWN);
        report_startup_phase(&mut h, STARTUP_PHASE_WINDOW_SHOWN);
        assert_eq!(h.tracked.len(), 1);
        assert_eq!(h.tracked[0].0, "startup_timing");
        assert_eq!(h.tracked[0].1, json!({ "phase": "window_shown", "duration_ms": 1500 }));
        reset_main_window_state();
    }

    #[core::prelude::v1::test]
    fn runs_gone_and_close_callbacks() {
        reset_main_window_state();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(0));
        let counter = calls.clone();
        on_main_window_gone(Box::new(move || *counter.borrow_mut() += 1));
        notify_main_window_gone();
        assert_eq!(*calls.borrow(), 1);
        // Listeners are kept after notifying (the TS Set is not cleared).
        notify_main_window_gone();
        assert_eq!(*calls.borrow(), 2);
        add_main_window_close_interceptor(Box::new(|| false));
        add_main_window_close_interceptor(Box::new(|| true));
        assert!(run_close_interceptors());
        reset_main_window_state();
        assert!(!run_close_interceptors());
    }

    #[core::prelude::v1::test]
    fn installs_the_quit_watch_once() {
        reset_main_window_state();
        let mut h = host();
        install_quit_watch(&mut h);
        install_quit_watch(&mut h);
        // The watch registers one before-quit listener; the flag guards it.
        assert!(with_main_window_state(|state| state.quit_watch_installed));
        reset_main_window_state();
    }

    #[core::prelude::v1::test]
    fn creates_the_window_and_wires_its_events() {
        reset_main_window_state();
        let mut h = host();
        h.platform = "win32";
        h.bundle_dir = "C:/bundle/out".into();
        h.resources = "C:/res".into();
        h.visible = false;
        h.dark = true;
        create_window(&mut h);
        assert_eq!(get_main_window(), Some(MainWindow { id: 1, host_view_id: 2, web_contents_id: 3 }));
        assert_eq!(h.created.len(), 1);
        assert_eq!(h.created_prefs.len(), 1);
        assert!(h.logs.contains(&"startup:window-created".to_string()));
        // The events from the TS body are registered.
        for event in [
            WindowEvent::Focus,
            WindowEvent::Close,
            WindowEvent::Closed,
            WindowEvent::EnterFullScreen,
            WindowEvent::LeaveFullScreen,
            WindowEvent::Show,
            WindowEvent::Hide,
            WindowEvent::Minimize,
            WindowEvent::Restore,
        ] {
            assert!(h.window_events.iter().any(|(registered, _, _)| *registered == event), "missing {event:?}");
        }
        for event in [
            WindowEvent::WillNavigate,
            WindowEvent::PageTitleUpdated,
            WindowEvent::DidStartNavigation,
            WindowEvent::DidNavigate,
            WindowEvent::DidStopLoading,
            WindowEvent::DidFailLoad,
            WindowEvent::DidFailProvisionalLoad,
            WindowEvent::RenderProcessGone,
            WindowEvent::DidFinishLoad,
        ] {
            assert!(h.contents_events.iter().any(|(registered, _)| *registered == event), "missing {event:?}");
        }
        // The startup screen loaded a data URL and left a stop registration.
        assert_eq!(h.loaded_urls.len(), 1);
        assert!(h.loaded_urls[0].starts_with("data:text/html"));
        // The first icon candidate (the dark dock icon) was embedded.
        assert!(h.loaded_urls[0].contains("data%3Aimage%2Fpng%3Bbase64%2CDARK"));
        assert!(with_main_window_state(|state| state.stop_startup_screen.is_some()));
        stop_startup_screen(&mut h);
        assert!(with_main_window_state(|state| state.stop_startup_screen.is_none()));
        assert!(!h.offed.is_empty());
        reset_main_window_state();
    }
}
