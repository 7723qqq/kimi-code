use super::menu::{self, EditingCommand, MenuClick, MenuItem, MenuSuspension};
use crate::prelude::{Desktop, Locale, PanelPage, UiCmd};
use gpui_kit as gpui;
use gpui_kit::*;

#[derive(Clone, PartialEq, gpui::Action)]
#[action(no_json, no_register)]
struct NativeMenuAction { click: Option<MenuClick>, role: Option<String> }

fn editing_action(action: &NativeMenuAction) -> Option<Box<dyn gpui::Action>> {
    use gpui::component::input;
    match (&action.click, action.role.as_deref()) {
        (Some(MenuClick::Editing(EditingCommand::Undo)), _) => Some(Box::new(input::Undo)),
        (Some(MenuClick::Editing(EditingCommand::Redo)), _) => Some(Box::new(input::Redo)),
        (Some(MenuClick::Editing(EditingCommand::SelectAll)), _) => Some(Box::new(input::SelectAll)),
        (_, Some("cut")) => Some(Box::new(input::Cut)),
        (_, Some("copy")) => Some(Box::new(input::Copy)),
        (_, Some("paste" | "pasteAndMatchStyle")) => Some(Box::new(input::Paste)),
        (_, Some("delete")) => Some(Box::new(input::Delete)),
        _ => None,
    }
}

fn os_action(action: &NativeMenuAction) -> Option<gpui::OsAction> {
    match (&action.click, action.role.as_deref()) {
        (Some(MenuClick::Editing(EditingCommand::Undo)), _) => Some(gpui::OsAction::Undo),
        (Some(MenuClick::Editing(EditingCommand::Redo)), _) => Some(gpui::OsAction::Redo),
        (Some(MenuClick::Editing(EditingCommand::SelectAll)), _) => Some(gpui::OsAction::SelectAll),
        (_, Some("cut")) => Some(gpui::OsAction::Cut),
        (_, Some("copy")) => Some(gpui::OsAction::Copy),
        (_, Some("paste")) => Some(gpui::OsAction::Paste),
        _ => None,
    }
}

fn role_label(role: &str, locale: Locale) -> &str {
    match (role, locale == Locale::Zh) {
        ("minimize", true) => "最小化", ("minimize", false) => "Minimize",
        ("zoom", true) => "缩放", ("zoom", false) => "Zoom",
        ("front", true) => "全部置前", ("front", false) => "Bring All to Front",
        ("showSubstitutions", true) => "显示替换", ("showSubstitutions", false) => "Show Substitutions",
        ("toggleSmartQuotes", true) => "智能引号", ("toggleSmartQuotes", false) => "Smart Quotes",
        ("toggleSmartDashes", true) => "智能破折号", ("toggleSmartDashes", false) => "Smart Dashes",
        ("toggleTextReplacement", true) => "文本替换", ("toggleTextReplacement", false) => "Text Replacement",
        ("startSpeaking", true) => "开始朗读", ("startSpeaking", false) => "Start Speaking",
        ("stopSpeaking", true) => "停止朗读", ("stopSpeaking", false) => "Stop Speaking",
        _ => role,
    }
}

fn keystroke(accelerator: &str) -> Option<String> {
    let tokens = accelerator.split('+').collect::<Vec<_>>();
    let (key, modifiers) = tokens.split_last()?;
    let mut parts = Vec::new();
    for modifier in modifiers {
        parts.push(match modifier.to_ascii_lowercase().as_str() {
            "commandorcontrol" | "cmdorctrl" => if cfg!(target_os = "macos") { "cmd" } else { "ctrl" },
            "command" | "cmd" => "cmd", "control" | "ctrl" => "ctrl", "shift" => "shift", "alt" => "alt", _ => return None,
        }.to_string());
    }
    let key = key.to_ascii_lowercase();
    parts.push(match key.as_str() { "plus" => "+", "space" => "space", "esc" => "escape", _ => key.as_str() }.to_string());
    Some(parts.join("-"))
}

fn convert(item: &MenuItem, locale: Locale, bindings: &mut Vec<KeyBinding>, cx: &App) -> gpui::MenuItem {
    if item.is_separator() { return gpui::MenuItem::Separator; }
    let label = item.label.clone().unwrap_or_else(|| role_label(item.role.as_deref().unwrap_or(""), locale).to_string());
    if let Some(children) = &item.submenu {
        return gpui::MenuItem::Submenu(gpui::Menu { name: label.into(), items: children.iter().map(|item| convert(item, locale, bindings, cx)).collect(), disabled: false });
    }
    if item.role.as_deref() == Some("services") { return gpui::MenuItem::os_submenu(label, gpui::SystemMenuType::Services); }
    let action = NativeMenuAction { click: item.click.clone(), role: item.role.clone() };
    if item.registerAccelerator != Some(false) {
        if let Some(binding) = item.accelerator.as_deref().and_then(keystroke) {
            match KeyBinding::load(&binding, Box::new(action.clone()), None, true, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(error) => crate::diagnostics::log::warn(&format!("Native menu shortcut rejected: {error}")),
            }
        }
    }
    let disabled = action.click.is_none() && action.role.is_none();
    let os_action = os_action(&action);
    gpui::MenuItem::Action { name: label.into(), action: Box::new(action), os_action, checked: false, disabled }
}

#[derive(Default)]
pub struct NativeMenu {
    template: Vec<MenuItem>,
    locale: Option<Locale>,
    overrides: std::collections::HashMap<String, Option<String>>,
    recording: bool,
    terminal: bool,
    tracing: bool,
}
impl NativeMenu {
    pub fn synchronize(&mut self, desktop: &Desktop, cx: &mut App) {
        let tracing = crate::diagnostics::trace::native_trace_recording();
        if self.locale == Some(desktop.locale()) && self.overrides == desktop.shortcut_overrides && self.recording == desktop.shortcut_recording && self.terminal == desktop.terminal_focused && self.tracing == tracing { return; }
        self.locale = Some(desktop.locale());
        self.overrides = desktop.shortcut_overrides.clone();
        self.recording = desktop.shortcut_recording;
        self.terminal = desktop.terminal_focused;
        self.tracing = tracing;
        let overrides = desktop.shortcut_overrides.iter().map(|(key, binding)| (key.clone(), binding.clone())).collect();
        let suspension = if desktop.shortcut_recording { MenuSuspension::Recording } else if desktop.terminal_focused { MenuSuspension::Terminal } else { MenuSuspension::None };
        let (_, packaged) = crate::release::pr_preview_launcher::host_identity();
        let template = menu::menu_build_plan(menu::platform_current(), menu::is_linux_native_title_bar(), desktop.locale(), &overrides, suspension, packaged, tracing).template;
        if self.template == template { return; }
        let mut bindings = Vec::new();
        let menus = template.iter().map(|item| gpui::Menu {
            name: item.label.clone().unwrap_or_default().into(),
            items: item.submenu.as_deref().unwrap_or(&[]).iter().map(|item| convert(item, desktop.locale(), &mut bindings, cx)).collect(),
            disabled: false,
        }).collect::<Vec<_>>();
        let retained = cx.key_bindings().borrow().bindings().filter(|binding| !binding.action().as_any().is::<NativeMenuAction>()).cloned().collect::<Vec<_>>();
        cx.clear_key_bindings();
        cx.bind_keys(retained);
        cx.bind_keys(bindings);
        cx.set_menus(menus);
        self.template = template;
    }
}

fn dispatch(desktop: &mut Desktop, action: &NativeMenuAction, window: &mut Window, cx: &mut Context<Desktop>) {
    if let Some(click) = &action.click {
        match click {
            MenuClick::OpenSettings => desktop.tm_run_action("openSettings", window, cx),
            MenuClick::CheckForUpdates => desktop.request_manual_update_check(cx),
            MenuClick::RetryConnection => { let _ = desktop.cmd_tx.send(UiCmd::FetchMeta); },
            MenuClick::CloseSessionView => {
                if desktop.panel_open {
                    if let Some(index) = desktop.panel_active_tab { desktop.close_panel_tab(index); } else { desktop.panel_open = false; }
                } else if desktop.selected.is_some() { desktop.tm_run_action("newChat", window, cx); }
                else if cfg!(target_os = "macos") { cx.hide(); }
                else if super::tray::tray_hide_on_close() { super::tray::tray_hide_main_window(); }
                else { window.minimize_window(); }
            }
            MenuClick::BrowserReload => {
                if let Some(view) = &desktop.browser_view {
                    if let Err(error) = view.read(cx).raw().evaluate_script("window.location.reload()") { desktop.browser_error = Some(error.to_string()); }
                }
            }
            MenuClick::BrowserFocusAddress => desktop.tm_run_action("browserAddress", window, cx),
            MenuClick::ToggleDevTools => {
                #[cfg(debug_assertions)]
                if let Some(view) = &desktop.browser_view { let raw = view.read(cx).raw(); if raw.is_devtools_open() { raw.close_devtools(); } else { raw.open_devtools(); } }
                #[cfg(not(debug_assertions))]
                { crate::app::native_dialog::warning(&menu::menu_strings(desktop.locale()).toggleDevTools, "This desktop build does not expose native WebView developer tools"); }
            }
            MenuClick::ToggleTerminal => desktop.tm_run_action("toggleTerminal", window, cx),
            MenuClick::NewTerminalTab => desktop.tm_run_action("newTerminal", window, cx),
            MenuClick::BrowserNewTab => desktop.tm_run_action("newBrowserTab", window, cx),
            MenuClick::NewChat => desktop.tm_run_action("newChat", window, cx),
            MenuClick::OpenFolder => desktop.tm_run_action("openFolder", window, cx),
            MenuClick::OpenFeedback => desktop.open_native_global_feedback("menu", cx),
            MenuClick::HelpDocs | MenuClick::HelpConsole => {
                let links = menu::help_links();
                let url = if *click == MenuClick::HelpDocs { links.docs } else { links.console };
                let _ = crate::shell::external_links::open_external_url(&url);
            }
            MenuClick::PerformanceTrace => crate::diagnostics::trace::toggle_native_trace(cx, desktop.locale()),
            MenuClick::ExportDiagnostics => super::tray::tray_push(super::tray::TrayCmd::ExportDiagnostics),
            MenuClick::OpenLogsFolder => super::tray::tray_push(super::tray::TrayCmd::OpenLogsFolder),
            MenuClick::Editing(_) => {},
        }
    } else if let Some(role) = action.role.as_deref() {
        match role {
            "quit" => { crate::app::native_lifecycle::request_quit(); },
            "about" => desktop.tm_run_action("about", window, cx),
            "hide" => cx.hide(), "hideOthers" => cx.hide_other_apps(), "unhide" => cx.unhide_other_apps(),
            "minimize" => window.minimize_window(), "zoom" => window.zoom_window(), "togglefullscreen" => window.toggle_fullscreen(),
            "front" => { window.activate_window(); cx.activate(true); },
            "resetZoom" => desktop.tm_run_action("zoomReset", window, cx),
            "zoomIn" => desktop.tm_run_action("zoomIn", window, cx),
            "zoomOut" => desktop.tm_run_action("zoomOut", window, cx),
            "forceReload" => { if let Err(error) = crate::release::pr_preview_launcher::request_restart() { crate::app::native_dialog::warning(&menu::menu_strings(desktop.locale()).forceReload, &error); } },
            _ => {
                #[cfg(target_os = "macos")]
                macos_role(role);
            }
        }
    }
    cx.notify();
}

#[cfg(target_os = "macos")]
fn macos_role(role: &str) {
    use objc2::{class, msg_send, runtime::AnyObject};
    let selector = match role {
        "showSubstitutions" => objc2::sel!(orderFrontSubstitutionsPanel:), "toggleSmartQuotes" => objc2::sel!(toggleAutomaticQuoteSubstitution:),
        "toggleSmartDashes" => objc2::sel!(toggleAutomaticDashSubstitution:), "toggleTextReplacement" => objc2::sel!(toggleAutomaticTextReplacement:),
        "startSpeaking" => objc2::sel!(startSpeaking:), "stopSpeaking" => objc2::sel!(stopSpeaking:), _ => return,
    };
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, sendAction: selector to: std::ptr::null::<AnyObject>() from: std::ptr::null::<AnyObject>()];
    }
}

pub fn attach(desktop: &Entity<Desktop>, window: &mut Window, cx: &mut App) {
    let desktop = desktop.downgrade();
    let main = window.window_handle();
    cx.on_action(move |action: &NativeMenuAction, cx| {
        if let Some(action) = editing_action(action) { cx.dispatch_action(action.as_ref()); return; }
        if matches!(action.role.as_deref(), Some("minimize" | "zoom" | "togglefullscreen")) || action.click == Some(MenuClick::CloseSessionView) {
            if let Some(focused) = cx.active_window().filter(|focused| focused.window_id() != main.window_id()) {
                let _ = focused.update(cx, |_, window, _| match action.role.as_deref() { Some("minimize") => window.minimize_window(), Some("zoom") => window.zoom_window(), Some("togglefullscreen") => window.toggle_fullscreen(), _ => window.remove_window() });
                return;
            }
        }
        let _ = main.update(cx, |_, window, cx| { let _ = desktop.update(cx, |desktop, cx| dispatch(desktop, action, window, cx)); });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_menu_accelerators_preserve_modifiers_and_punctuation() {
        assert_eq!(keystroke("Control+Shift+I").as_deref(), Some("ctrl-shift-i"));
        assert_eq!(keystroke("Command+,").as_deref(), Some("cmd-,"));
        assert!(keystroke("Unknown+Q").is_none());
        assert_eq!(role_label("minimize", Locale::Zh), "最小化");
    }
}
