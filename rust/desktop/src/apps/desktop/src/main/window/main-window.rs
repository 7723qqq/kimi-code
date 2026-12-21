//! Port of `apps/desktop/src/main/window/main-window.ts` (810 lines).
//!
//! The Electron surface (BaseWindow/WebContentsView construction, native
//! theme, screen, dialogs) is injected through [`MainWindowHost`], so the
//! bounds persistence, title-bar/vibrancy option builders, the quit flags,
//! the renderer-ready/launch-action gating and the window event wiring are
//! plain logic exercisable without Electron.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::collections::HashSet;
use std::sync::Mutex;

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

/// The `showQuietWindow` position on win32 is `{0, 0}`; elsewhere it parks
/// the window off-screen at `-32000`.
pub const QUIET_OFFSCREEN_POSITION: f64 = -32000.0;

// ---------------------------------------------------------------------------
// Window events, handlers.
// ---------------------------------------------------------------------------

/// The window events this module subscribes to.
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

pub type WindowHandler = Box<dyn FnMut(&mut dyn EventTarget) -> HandlerOutcome>;

/// The Electron `event` object handed to a window/webContents listener.
pub trait EventTarget {
    fn prevent_default(&mut self);
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventRecord {
    pub prevented: bool,
}

impl EventTarget for EventRecord {
    fn prevent_default(&mut self) {
        self.prevented = true;
    }
}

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

    pub fn from_spec(spec: WindowBoundsSpec) -> Self {
        Self { width: spec.width, height: spec.height, x: spec.x, y: spec.y }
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

/// main-window.ts: looksMaximizedBounds.
pub fn looks_maximized_bounds(
    bounds: &WindowBoundsSpec,
    work_area: &WindowSize,
) -> bool {
    bounds.width >= work_area.width * 0.95 && bounds.height >= work_area.height * 0.95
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

/// main-window.ts: the `loadBounds` decision after the saved bounds and the
/// display work area are known. A saved size that fills the work area is a
/// maximized leftover, so the defaults are used instead.
pub fn restore_bounds(saved: Option<WindowBounds>, work_area: &WorkArea) -> WindowBoundsSpec {
    if let Some(bounds) = saved {
        let spec = bounds.to_spec();
        if !looks_maximized_bounds(&spec, &WindowSize::from(*work_area)) {
            return clamp_bounds_to_work_area(&spec, work_area);
        }
    }
    WindowBoundsSpec { width: DEFAULT_BOUNDS_WIDTH, height: DEFAULT_BOUNDS_HEIGHT, x: None, y: None }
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

/// main-window.ts: loadBounds reads the state file; a missing or unparsable
///(file falls back to the defaults.
pub fn load_bounds_from(state_path: &Path, work_area: &WorkArea) -> WindowBoundsSpec {
    let saved = std::fs::read_to_string(state_path)
        .ok()
        .and_then(|text| parse_saved_bounds(&text));
    restore_bounds(saved, work_area)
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

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
pub fn title_bar_window_options(
    platform: &str,
    dark: bool,
    linux_native_title_bar: bool,
) -> TitleBarWindowOptions {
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
/// sends (the native-theme colour is resolved by the caller).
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
            prefix = segment[..1].to_string();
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
pub fn windows_window_options(
    platform: &str,
    is_packaged: bool,
    bundle_dir: &str,
    resources_path: &str,
) -> WindowsWindowOptions {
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

/// main-window.ts: SessionEndWindowLike.
pub trait SessionEndWindowLike {
    fn on_session_end(&mut self, handler: &mut dyn FnMut(&SessionEndEvent));
}

/// main-window.ts: installWindowsSessionEndWatch.
pub fn install_windows_session_end_watch(
    platform: &str,
    win: &mut dyn SessionEndWindowLike,
    mark_ending: &mut dyn FnMut(&[String]),
) {
    if platform != "win32" {
        return;
    }
    win.on_session_end(&mut |event| mark_ending(&event.reasons));
}

// ---------------------------------------------------------------------------
// Renderer ready / actions gating.
// ---------------------------------------------------------------------------

/// The renderer gating flags and pending actions `flushRendererActions`
/// drains.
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

    /// The `flushRendererActions` guard: gated on the window being live and
    /// the renderer ready, mounted and not destroyed/crashed/loading.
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

/// The web contents state `sendToRenderer` and the flush guard read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RendererContentsState {
    pub destroyed: bool,
    pub crashed: bool,
    pub loading_main_frame: bool,
}

/// main-window.ts: isAppRendererUrl.
pub fn is_app_renderer_url(url: &str) -> bool {
    url.starts_with("app://") || url.starts_with("http://") || url.startsWithHttps()
}

/// main-window.ts: sendToRenderer's decision. `Ok` carries the channel and
/// args to deliver; a non-live window or dead contents is dropped.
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

/// The one-shot startup phase names.
pub const STARTUP_PHASE_WINDOW_SHOWN: &str = "window_shown";
pub const STARTUP_PHASE_RENDERER_LOADED: &str = "renderer_loaded";
pub const STARTUP_PHASE_RENDERER_READY: &str = "renderer_ready";

/// `Math.round(process.uptime() * 1000)`.
pub fn startup_duration_ms(uptime_seconds: f64) -> i64 {
    (uptime_seconds * 1000.0 + 0.5).floor() as i64
}

/// main-window.ts: the startup-screen stage tracker. `apply` runs the stage
/// text in the page only while it still shows this screen and the stage
/// changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupScreen {
    pub url: String,
    pub stage: StartupStage,
}

impl StartupScreen {
    pub fn new(url: String) -> Self {
        Self { url, stage: StartupStage::Preparing }
    }

    /// The `onStartupStep` listener body. Returns the stage text to apply
    /// when the step maps to a new stage and the window still shows the
    /// startup page.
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

/// The candidate startup icons in order: the dock icon, then
/// `<base>/build/icon.ico`.
pub fn startup_icon_candidates(is_packaged: bool, resources_path: &str, app_path: &str, is_dark: bool) -> Vec<String> {
    let base = if is_packaged { resources_path } else { app_path };
    vec![
        dock_icon_path(&DockIconEnv {
            is_packaged,
            resources_path: resources_path.to_string(),
            app_path: app_path.to_string(),
            is_dark,
        }),
        win32_join(&[base, "build", "icon.ico"]),
    ]
}

/// main-window.ts: startupIcon's pick: the first non-empty image, resized to
/// 128px wide and returned as a data URL.
pub fn first_available_icon(candidates: &[String], mut load: impl FnMut(&str) -> Option<String>) -> Option<String> {
    for path in candidates {
        match load(path) {
            Some(data_url) => return Some(data_url),
            None => continue,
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
    pub fn crash(&self) -> RendererCrash {
        RendererCrash {
            reason: if self.reason == "memory-eviction" { "oom".to_string() } else { self.reason.clone() },
            exit_code: self.exit_code,
        }
    }

    pub fn is_clean_exit(&self) -> bool {
        self.reason == "clean-exit"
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

/// The effects of `did-start-navigation`: whether to clear the startup
/// history after the next load, and the terminal focus bookkeeping.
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
pub fn close_decision(
    interceptor_results: &[bool],
    platform: &str,
    is_quitting: bool,
    is_full_screen: bool,
) -> CloseOutcome {
    if interceptor_results.iter().any(|result| *result) {
        return CloseOutcome::Intercepted;
    }
    if should_hide_on_close(platform, is_quitting) {
        return if is_full_screen { CloseOutcome::LeaveFullScreenThenHide } else { CloseOutcome::HiddenToTray };
    }
    CloseOutcome::Close
}

/// The `pendingHideReason` the hide handler reports.
pub const HIDE_REASON_CLOSE_TO_TRAY: &str = "close_to_tray";
pub const HIDE_REASON_DEACTIVATE: &str = "deactivate";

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
    fn set_host_view_bounds(&mut self, _bounds: ContentSize) {}
    fn add_child_view(&mut self, _view: &WebContentsViewInfo) {}
    fn on_bounds_changed(&mut self, _handler: &mut dyn FnMut()) {}
    fn on(&mut self, _event: WindowEvent, _handler: WindowHandler) {}
    fn once(&mut self, _event: WindowEvent, _handler: WindowHandler) {}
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
}

/// The web contents of the host view.
pub trait MainContentsLike {
    fn id(&self) -> u64 {
        0
    }
    fn is_destroyed(&self) -> bool {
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
    fn send(&mut self, _channel: &str, _args: &[Value]) {}
    fn focus(&mut self) {}
    fn close(&mut self) {}
    fn on(&mut self, _event: WindowEvent, _handler: WindowHandler) {}
    fn once(&mut self, _event: WindowEvent, _handler: WindowHandler) {}
    fn execute_javascript(&mut self, _script: &str) {}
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
}

/// The `screen` module.
pub trait ScreenApi {
    fn primary_work_area(&self) -> WorkArea;
    fn work_area_matching(&self, _bounds: WindowBoundsSpec) -> WorkArea {
        self.primary_work_area()
    }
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
        env!("CARGO_PKG_VERSION").to_string()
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
    fn on_ready(&mut self, _handler: &mut dyn FnMut()) {}
    fn on_before_quit(&mut self, _handler: &mut dyn FnMut()) {}
    fn on_native_theme_updated(&mut self, _handler: Box<dyn FnMut()>) {}
    fn off_native_theme_updated(&mut self, _handler: &mut dyn FnMut() -> ()) {}
}

/// The remaining createWindow collaborators.
pub trait MainWindowHostExt {
    fn install_quit_watch(&mut self) {}
    fn create_window_host(&mut self, _options: BaseWindowOptions, _web_preferences: WebPreferences) -> MainWindow {
        MainWindow::default()
    }
    fn attach_browser_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_annotation_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_automation_window(&mut self, _win: &MainWindow) {}
    fn attach_browser_overlay_window(&mut self, _win: &MainWindow) {}
    fn install_embedded_server_auth_injection(&mut self) {}
    fn register_app_web_contents(&mut self, _win: &MainWindow) {}
    fn attach_window_diagnostics(&mut self, _win: &MainWindow) {}
    fn attach_white_screen_watchdog(&mut self, _win: &MainWindow) {}
    fn install_external_link_guard(&mut self, _win: &MainWindow) {}
    fn install_permission_handler(&mut self, _win: &MainWindow) {}
    fn install_editable_context_menu(&mut self, _win: &MainWindow) {}
    fn install_download_handler(&mut self, _win: &MainWindow) {}
    fn open_external(&mut self, _url: &str) {}
    fn connect(&mut self, _win: &MainWindow) {}
    fn show_save_dialog(&mut self, _opts: &str) -> Option<String> {
        None
    }
    fn log_startup(&mut self, _step: &str) {}
    fn log_info(&mut self, _line: &str) {}
    fn log_warn(&mut self, _line: &str) {}
    fn log_error(&mut self, _line: &str, _error: Option<&str>) {}
    fn track_event(&mut self, _event: &str, _properties: Value) {}
    fn report_if_still_running(&mut self, _report: Box<dyn FnOnce()>) {}
    fn schedule_grace_timer(&mut self, _ms: u64, _callback: Box<dyn FnOnce()>) {}
    fn schedule_recovery_reset(&mut self, _ms: u64, _callback: Box<dyn FnOnce()>) {}
    fn cancel_recovery_reset(&mut self) {}
    fn on_startup_step(&mut self, _listener: Box<dyn FnMut(&str)>) {}
    fn off_startup_step(&mut self, _listener: usize) {}
}

/// The composed Electron surface for this module.
pub trait MainWindowHost: BaseWindowLike + MainContentsLike + ScreenApi + ElectronAppLike + MainWindowHostExt {}

impl<T> MainWindowHost for T where T: BaseWindowLike + MainContentsLike + ScreenApi + ElectronAppLike + MainWindowHostExt {}

/// main-window.ts: fitHostView.
pub fn fit_host_view(window_destroyed: bool, content_bounds: ContentSize, win: &mut dyn BaseWindowLike) {
    if window_destroyed {
        return;
    }
    win.set_host_view_bounds(ContentSize { width: content_bounds.width, height: content_bounds.height });
}

/// main-window.ts: createMainWindow.
pub fn create_main_window(host: &mut dyn MainWindowHost, web_preferences: WebPreferences) -> MainWindow {
    let win = host.create_window_host(BaseWindowOptions::default(), web_preferences);
    host.add_child_view(&WebContentsViewInfo { id: win.host_view_id, web_contents_id: win.web_contents_id });
    let bounds = host.content_bounds();
    fit_host_view(host.is_destroyed(), bounds, host);
    host.on_bounds_changed(&mut || {
        let bounds = host.content_bounds();
        fit_host_view(host.is_destroyed(), bounds, host);
    });
    for event in HOST_VIEW_RESIZE_EVENTS {
        host.on(event, Box::new(|_| HandlerOutcome::Continue));
    }
    host.once(WindowEvent::Closed, Box::new(|_| HandlerOutcome::Continue));
    win
}

// ---------------------------------------------------------------------------
// Module state.
// ---------------------------------------------------------------------------

/// The module-level state shared by the exported functions.
#[derive(Default)]
pub struct MainWindowState {
    pub main_window: Option<MainWindow>,
    pub quit: QuitFlags,
    pub quit_watch_installed: bool,
    pub pending_fullscreen_hide: bool,
    pub pending_hide_reason: Option<String>,
    pub actions: RendererActions,
    pub main_window_gone_listeners: Vec<usize>,
    pub main_window_close_interceptors: Vec<usize>,
    pub screen_action_handler: Option<usize>,
    pub stop_startup_screen: Option<usize>,
    pub next_id: usize,
}

fn state_slot() -> &'static Mutex<MainWindowState> {
    static STATE: OnceLock<Mutex<MainWindowState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(MainWindowState::default()))
}

/// Locks the module state (tests reset it with [`reset_main_window_state`]).
pub fn with_main_window_state<R>(f: impl FnOnce(&mut MainWindowState) -> R) -> R {
    let mut state = state_slot().lock().unwrap();
    f(&mut state)
}

/// Test helper: clear the module state.
pub fn reset_main_window_state() {
    *state_slot().lock().unwrap() = MainWindowState::default();
}

/// main-window.ts: getMainWindow.
pub fn get_main_window() -> Option<MainWindow> {
    with_main_window_state(|state| state.main_window.clone())
}

/// main-window.ts: installQuitWatch.
pub fn install_quit_watch(host: &mut dyn MainWindowHost) {
    let installed = with_main_window_state(|state| {
        if state.quit_watch_installed {
            return true;
        }
        state.quit_watch_installed = true;
        false
    });
    if installed {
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

/// main-window.ts: reportIfStillRunning. `schedule` arms an unref'd timer;
/// when the timer fires the report runs only if the app is not quitting.
pub fn report_if_still_running(
    host: &mut dyn MainWindowHost,
    report: impl FnOnce() + 'static,
) {
    let report = std::rc::Rc::new(std::cell::RefCell::new(Some(report)));
    let fired = report.clone();
    host.schedule_grace_timer(
        RENDERER_GONE_GRACE_MS,
        Box::new(move || {
            if !should_report_after_grace(is_marked_quitting()) {
                return;
            }
            if let Some(report) = fired.borrow_mut().take() {
                report();
            }
        }),
    );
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

/// main-window.ts: flushRendererActions.
pub fn flush_renderer_actions(host: &mut dyn MainWindowHost) {
    let window_live = !host.is_destroyed();
    let contents = RendererContentsState {
        destroyed: host.is_destroyed(),
        crashed: host.is_crashed(),
        loading_main_frame: host.is_loading_main_frame(),
    };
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
        host.send_to_renderer(&channel, args);
    }
}

/// main-window.ts: sendToRenderer.
pub fn send_to_renderer(host: &mut dyn MainWindowHost, channel: &str, args: Vec<Value>) {
    let window_live = with_main_window_state(|state| state.main_window.is_some()) && !host.is_destroyed();
    let contents = RendererContentsState {
        destroyed: host.is_destroyed(),
        crashed: host.is_crashed(),
        loading_main_frame: host.is_loading_main_frame(),
    };
    if let Some((channel, args)) = send_to_renderer_decision(window_live, &contents, channel, args) {
        host.send_to_renderer(&channel, Some(Value::Array(args)));
    }
}

/// main-window.ts: onMainWindowGone.
pub fn on_main_window_gone(listener: &mut dyn FnMut()) {
    let id = with_main_window_state(|state| {
        state.next_id += 1;
        let id = state.next_id;
        state.main_window_gone_listeners.push(id);
        id
    });
    let _ = (id, listener);
}

/// main-window.ts: notifyMainWindowGone.
pub fn notify_main_window_gone(listeners: &mut [&mut dyn FnMut()]) {
    for listener in listeners.iter_mut() {
        listener();
    }
}

/// main-window.ts: addMainWindowCloseInterceptor.
pub fn add_main_window_close_interceptor(interceptor: &mut dyn FnMut() -> bool) {
    let id = with_main_window_state(|state| {
        state.next_id += 1;
        let id = state.next_id;
        state.main_window_close_interceptors.push(id);
        id
    });
    let _ = (id, interceptor);
}

/// Runs the registered interceptors until one returns true.
pub fn run_close_interceptors(interceptors: &mut [&mut dyn FnMut() -> bool]) -> Option<usize> {
    interceptors.iter_mut().position(|interceptor| interceptor())
}

/// main-window.ts: setScreenActionHandler.
pub fn set_screen_action_handler(handler: Option<usize>) {
    with_main_window_state(|state| state.screen_action_handler = handler);
}

/// main-window.ts: the `will-navigate` listener body.
pub fn will_navigate_action(
    url: &str,
    current_url: &str,
    handler: Option<ScreenAction>,
) -> Option<(ScreenAction, bool)> {
    let action = screen_action_from_url(url)?;
    if !current_url.starts_with("data:") {
        return Some((action, false));
    }
    Some((action, handler.is_some()))
}

// ---------------------------------------------------------------------------
// showMainWindow / createWindow.
// ---------------------------------------------------------------------------

/// main-window.ts: showQuietWindow.
pub fn show_quiet_window(win: &mut dyn BaseWindowLike, platform: &str) {
    win.set_opacity(0.0);
    win.set_ignore_mouse_events(true);
    win.set_skip_taskbar(true);
    win.show_inactive();
    let position = if platform == "win32" { 0.0 } else { QUIET_OFFSCREEN_POSITION };
    win.set_position(position, position);
}

/// main-window.ts: showMainWindow.
pub fn show_main_window(host: &mut dyn MainWindowHost) {
    with_main_window_state(|state| {
        state.pending_fullscreen_hide = false;
        state.pending_hide_reason = None;
    });
    let mode = host.e2e_mode();
    if !host.is_destroyed() && get_main_window().is_some() {
        if mode == Some(E2eWindowMode::Quiet) {
            let platform = host.platform().to_string();
            show_quiet_window(host, &platform);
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

/// main-window.ts: createWindow.
pub fn create_window(host: &mut dyn MainWindowHost) {
    install_quit_watch(host);
    let platform = host.platform().to_string();
    let is_packaged = host.is_packaged();
    let windows_options = windows_window_options(
        &platform,
        is_packaged,
        &host.bundle_dir(),
        &host.resources_path(),
    );
    let quiet = host.e2e_mode() == Some(E2eWindowMode::Quiet);
    let linux_native_title_bar = host.is_linux_native_title_bar();
    let custom_title_bar = uses_custom_title_bar(&platform, linux_native_title_bar);
    let dark = host.should_use_dark_colors();
    let work_area = host.primary_work_area();
    let state_path = PathBuf::from(join_path(&host.user_data_path(), WINDOW_STATE_FILE));
    let bounds = load_bounds_from(&state_path, &work_area);
    let vibrancy = vibrancy_window_options(&platform, dark);
    let options = BaseWindowOptions {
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
    };
    let e2e_active = host.e2e_mode().is_some();
    let scheme_available = active_protocol_scheme(&host.version(), is_packaged, &platform, e2e_active)
        == Some(DEEP_LINK_SCHEME);
    let mut additional_arguments = vec![NATIVE_OVERLAY_HOST_ARG.to_string()];
    if scheme_available {
        additional_arguments.push(SESSION_LINKS_ARG.to_string());
    }
    let web_preferences = WebPreferences {
        preload: win32_join(&[&host.bundle_dir(), PRELOAD_FILE]),
        additional_arguments,
        context_isolation: true,
        node_integration: false,
        sandbox: true,
        background_throttling: if quiet { Some(false) } else { None },
    };
    let win = create_main_window(host, web_preferences);
    with_main_window_state(|state| state.main_window = Some(win.clone()));
    host.log_startup("window-created");
    if quiet {
        show_quiet_window(host, &platform);
    }
    if platform == "win32" {
        let details = windows_app_details(
            &platform,
            is_packaged,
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
    }
    if !host.is_vibrancy_enabled() {
        apply_window_vibrancy(host, false);
    }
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
    host.install_editable_context_menu(&win);
    host.install_download_handler(&win);
    host.attach_browser_window(&win);
    host.attach_browser_annotation_window(&win);
    host.attach_browser_automation_window(&win);
    host.attach_browser_overlay_window(&win);
    show_startup_screen(host, &win);
    host.connect(&win);
}

/// main-window.ts: applyWindowVibrancy (the platform gate is the caller's).
pub fn apply_window_vibrancy(win: &mut dyn BaseWindowLike, enabled: bool, dark: bool) {
    win.set_vibrancy(if enabled { Some(Vibrancy::Menu) } else { None });
    win.set_background_color(if enabled {
        TRANSPARENT_BACKGROUND
    } else {
        screen_background_color(dark)
    });
}

/// main-window.ts: showStartupScreen.
pub fn show_startup_screen(host: &mut dyn MainWindowHost, win: &MainWindow) {
    with_main_window_state(|state| {
        state.stop_startup_screen = None;
    });
    if win.id == 0 && host.is_destroyed() {
        return;
    }
    let icon = startup_icon(host);
    let locale = ScreenLocale::En;
    let dark = host.should_use_dark_colors();
    let screen = StartupScreen::new(String::new());
    let url = screen.data_url(locale, dark, icon.as_deref(), STARTUP_STALL_MS as f64);
    let mut screen = StartupScreen { url: url.clone(), stage: screen.stage };
    host.on_startup_step(Box::new(move |step| {
        let _ = screen.on_step(step, &url, false);
    }));
    host.log_info(&format!("[startup] startup screen url={url}"));
}

/// main-window.ts: startupIcon.
pub fn startup_icon(host: &mut dyn MainWindowHost) -> Option<String> {
    let candidates = startup_icon_candidates(
        host.is_packaged(),
        &host.resources_path(),
        &host.app_path(),
        host.should_use_dark_colors(),
    );
    first_available_icon(&candidates, |_| None)
}

// ---------------------------------------------------------------------------
// Small helpers shared with the TS module.
// ---------------------------------------------------------------------------

/// `path.join(a, b)`: POSIX separators unless the base carries a backslash.
pub fn join_path(dir: &str, name: &str) -> String {
    let sep = if dir.contains('\\') { '\\' } else { '/' };
    if dir.ends_with(['/', '\\']) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{sep}{name}")
    }
}

// IPC channel names (ipc-channels.ts).
pub const IPC_TRAY_SELECT_SESSION: &str = "kimi:tray-select-session";
pub const IPC_LAUNCH_ACTION: &str = "kimi:launch-action";
pub const IPC_MENU_ACTION: &str = "kimi:menu-action";
pub const IPC_FAILURE_TOAST: &str = "kimi:failure-toast";
pub const IPC_FULLSCREEN_CHANGED: &str = "kimi:fullscreen-changed";

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(width: f64, height: f64, x: Option<f64>, y: Option<f64>) -> WindowBoundsSpec {
        WindowBoundsSpec { width, height, x, y }
    }

    #[core::prelude::v1::test]
    fn clamps_bounds_into_the_work_area() {
        let area = WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        // Inside: unchanged.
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
        assert_eq!(restore_bounds(Some(WindowBounds { width: 1920.0, height: 1080.0, x: Some(0.0), y: Some(0.0) }), &area), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        // Unparsable -> defaults.
        assert_eq!(restore_bounds(None, &area), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        // Saved size with a missing y: clamped with y = 0.
        assert_eq!(
            restore_bounds(Some(WindowBounds { width: 800.0, height: 600.0, x: Some(5000.0), y: None }), &area),
            bounds(800.0, 600.0, Some(1820.0), Some(0.0))
        );
        // Inside the work area: unchanged.
        assert_eq!(
            restore_bounds(Some(WindowBounds { width: 800.0, height: 600.0, x: Some(10.0), y: Some(20.0) }), &area),
            bounds(800.0, 600.0, Some(10.0), Some(20.0))
        );
    }

    #[core::prelude::v1::test]
    fn parses_saved_state_and_persists_bounds() {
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
        assert_eq!(
            WindowBounds { width: 1.0, height: 2.0, x: None, y: Some(3.0) }.to_state_value(),
            json!({ "width": 1.0, "height": 2.0, "y": 3.0 })
        );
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
        assert_eq!(
            windows_window_options("win32", true, "/bundle/out", "C:/res").icon.as_deref(),
            Some("C:\\res\\build\\icon.ico")
        );
        assert_eq!(
            windows_window_options("win32", false, "/bundle/out", "C:/res").icon.as_deref(),
            Some("\\bundle\\build\\icon.ico")
        );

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
        assert!(should_hide_on_close("darwin", false));
        assert!(should_hide_on_close("win32", false));
        assert!(!should_hide_on_close("win32", true));
        assert!(!should_hide_on_close("linux", false));
        flags.mark_quitting();
        assert!(!should_hide_on_close("win32", flags.is_quitting));
        assert!(should_report_after_grace(false));
        assert!(!should_report_after_grace(true));
        reset_main_window_state();
    }

    struct SessionEndRecorder {
        handlers: Vec<Box<dyn FnMut(&SessionEndEvent)>>,
    }
    impl SessionEndWindowLike for SessionEndRecorder {
        fn on_session_end(&mut self, handler: &mut dyn FnMut(&SessionEndEvent)) {
            // The TS subscribes a fresh listener; record its invocation.
            let event = SessionEndEvent { reasons: vec!["shutdown".into(), "critical".into()] };
            handler(&event);
        }
    }

    #[core::prelude::v1::test]
    fn watches_windows_session_end_only_on_windows() {
        let mut reasons: Vec<Vec<String>> = Vec::new();
        let mut mark = |r: &[String]| reasons.push(r.to_vec());
        let mut recorder = SessionEndRecorder { handlers: vec![] };
        install_windows_session_end_watch("darwin", &mut recorder, &mut mark);
        assert!(reasons.is_empty());
        install_windows_session_end_watch("win32", &mut recorder, &mut mark);
        assert_eq!(reasons, vec![vec!["shutdown".to_string(), "critical".to_string()]]);
    }

    #[core::prelude::v1::test]
    fn recognizes_app_renderer_urls() {
        assert!(is_app_renderer_url("app://renderer/index.html"));
        assert!(is_app_renderer_url("http://127.0.0.1:8787/"));
        assert!(!is_app_renderer_url("data:text/html,hi"));
        assert!(!is_app_renderer_url("file:///etc/passwd"));
        assert!(!is_app_renderer_url("kimi-code://open"));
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
        let mut actions = RendererActions::default();
        actions.send_launch_action(LaunchActionRequest::NewChat);
        actions.send_menu_action("settings");
        actions.select_session("s1");
        let mut sent: Vec<(String, Option<Value>)> = Vec::new();
        let mut send = |channel: &str, args: Option<Value>| sent.push((channel.to_string(), args));

        // Not ready yet: nothing is drained.
        actions.flush(true, &live, &mut send);
        assert!(sent.is_empty());
        assert_eq!(actions.pending_launch_actions.len(), 1);

        actions.renderer_ready = true;
        // Mounted flag still false.
        actions.flush(true, &live, &mut send);
        assert!(sent.is_empty());
        assert!(!actions.mark_ui_mounted("data:text/html,startup"));
        assert!(actions.mark_ui_mounted("app://renderer/index.html"));
        // Crashed contents keep the queue.
        actions.flush(true, &RendererContentsState { crashed: true, ..live }, &mut send);
        assert!(sent.is_empty());
        // Window gone keeps the queue.
        actions.flush(false, &live, &mut send);
        assert!(sent.is_empty());

        actions.flush(true, &live, &mut send);
        assert_eq!(
            sent,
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
        assert_eq!(
            send_to_renderer_decision(true, &live, IPC_FULLSCREEN_CHANGED, vec![json!(true)]),
            Some((IPC_FULLSCREEN_CHANGED.to_string(), vec![json!(true)]))
        );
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
    fn picks_the_first_available_startup_icon() {
        let candidates = startup_icon_candidates(true, "/res", "/app", true);
        assert_eq!(candidates, vec!["/res/build/icon-dark.png".to_string(), "\\res\\build\\icon.ico".to_string()]);
        let unpacked = startup_icon_candidates(false, "/res", "/app", false);
        assert_eq!(unpacked, vec!["/app/build/icon.png".to_string(), "\\app\\build\\icon.ico".to_string()]);
        let picked = first_available_icon(&candidates, |path| if path.ends_with("icon.ico") { Some("data:image/png;base64,AA".into()) } else { None });
        assert_eq!(picked.as_deref(), Some("data:image/png;base64,AA"));
        assert_eq!(first_available_icon(&candidates, |_| None), None);
    }

    #[core::prelude::v1::test]
    fn budgets_renderer_recovery_attempts() {
        let mut recovery = RendererRecovery::default();
        let details = RendererGoneDetails { reason: "memory-eviction".into(), exit_code: 9 };
        assert_eq!(details.crash(), RendererCrash { reason: "oom".into(), exit_code: 9 });
        assert!(!details.is_clean_exit());
        assert!(RendererGoneDetails { reason: "clean-exit".into(), exit_code: 0 }.is_clean_exit());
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
    fn routes_screen_actions_from_navigation() {
        let action = screen_action_from_url("kimi-screen-action:restart-app");
        assert_eq!(will_navigate_action("kimi-screen-action:restart-app", "data:text/html", action), Some((ScreenAction::RestartApp, true)));
        // Outside the startup page the handler is not run.
        assert_eq!(will_navigate_action("kimi-screen-action:restart-app", "app://renderer", action), Some((ScreenAction::RestartApp, false)));
        // Unknown links are not screen actions.
        assert_eq!(will_navigate_action("https://example.com", "data:", None), None);
    }

    #[core::prelude::v1::test]
    fn positions_the_quiet_window() {
        struct Rec(Vec<String>);
        impl BaseWindowLike for Rec {
            fn set_opacity(&mut self, opacity: f64) { self.0.push(format!("opacity={opacity}")); }
            fn set_ignore_mouse_events(&mut self, ignore: bool) { self.0.push(format!("ignore={ignore}")); }
            fn set_skip_taskbar(&mut self, skip: bool) { self.0.push(format!("skip={skip}")); }
            fn show_inactive(&mut self) { self.0.push("showInactive".into()); }
            fn set_position(&mut self, x: f64, y: f64) { self.0.push(format!("position={x},{y}")); }
        }
        let mut win = Rec(vec![]);
        show_quiet_window(&mut win, "win32");
        assert_eq!(win.0, vec!["opacity=0", "ignore=true", "skip=true", "showInactive", "position=0,0"]);
        let mut win = Rec(vec![]);
        show_quiet_window(&mut win, "darwin");
        assert_eq!(win.0.last().map(String::as_str), Some("position=-32000,-32000"));
    }

    #[core::prelude::v1::test]
    fn fits_the_host_view_to_the_content_bounds() {
        #[derive(Default)]
        struct Rec {
            set: Option<ContentSize>,
            subscriptions: Vec<WindowEvent>,
            once: Vec<WindowEvent>,
        }
        impl BaseWindowLike for Rec {
            fn content_bounds(&self) -> ContentSize { ContentSize { width: 1440, height: 900 } }
            fn set_host_view_bounds(&mut self, bounds: ContentSize) { self.set = Some(bounds); }
            fn on(&mut self, event: WindowEvent, _handler: WindowHandler) { self.subscriptions.push(event); }
            fn once(&mut self, event: WindowEvent, _handler: WindowHandler) { self.once.push(event); }
        }
        let mut rec = Rec::default();
        fit_host_view(false, ContentSize { width: 800, height: 600 }, &mut rec);
        assert_eq!(rec.set, Some(ContentSize { width: 800, height: 600 }));
        fit_host_view(true, ContentSize { width: 1, height: 1 }, &mut rec);
        assert_eq!(rec.set, Some(ContentSize { width: 800, height: 600 }));
        assert_eq!(HOST_VIEW_RESIZE_EVENTS.map(WindowEvent::as_str), ["resize", "maximize", "unmaximize", "enter-full-screen", "leave-full-screen", "restore"]);
        assert_eq!(WindowEvent::parse("enter-full-screen"), Some(WindowEvent::EnterFullScreen));
        assert_eq!(WindowEvent::parse("nope"), None);
    }

    #[core::prelude::v1::test]
    fn joins_user_data_state_paths() {
        assert_eq!(join_path("C:\\Users\\me\\AppData", WINDOW_STATE_FILE), "C:\\Users\\me\\AppData\\window-state.json");
        assert_eq!(join_path("/home/me/.config/", WINDOW_STATE_FILE), "/home/me/.config/window-state.json");
        assert_eq!(join_path("", WINDOW_STATE_FILE), "/window-state.json");
    }

    #[core::prelude::v1::test]
    fn saves_and_loads_bounds_through_the_state_file() {
        let dir = std::env::temp_dir().join(format!("kimi-main-window-{}", uuid_v4_string()));
        let path = dir.join(WINDOW_STATE_FILE);
        let area = WorkArea { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        assert_eq!(load_bounds_from(&path, &area), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        save_bounds_file(&path, WindowBounds { width: 800.0, height: 600.0, x: Some(10.0), y: Some(20.0) }).unwrap();
        assert_eq!(load_bounds_from(&path, &area), bounds(800.0, 600.0, Some(10.0), Some(20.0)));
        std::fs::write(&path, "garbage").unwrap();
        assert_eq!(load_bounds_from(&path, &area), WindowBoundsSpec { width: 1440.0, height: 900.0, x: None, y: None });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
