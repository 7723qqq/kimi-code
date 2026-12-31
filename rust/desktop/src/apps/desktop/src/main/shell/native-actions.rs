use super::shortcuts::GlobalShortcutAction;
use gpui_kit::*;
use gpui_kit as gpui;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, PartialEq, gpui::Action)]
#[action(no_json, no_register)]
struct NativeTrayMenuAction(super::tray::TrayMenuItemSpec);

fn dock_menu_item(item: super::tray::TrayMenuItemSpec) -> gpui::MenuItem {
    if item.is_separator { return gpui::MenuItem::Separator; }
    gpui::MenuItem::Action { name: item.label.clone().into(), disabled: !item.enabled, action: Box::new(NativeTrayMenuAction(item)), checked: false, os_action: None }
}

fn tray_snapshot(desktop: &crate::prelude::Desktop) -> super::tray::TrayAttention {
    let state = desktop.tray_attention_snapshot();
    let pending = state.items.iter().map(|item| item.session_id.as_str()).collect::<std::collections::HashSet<_>>();
    let mut recent = desktop.sessions.iter().filter(|session| !session.archived && !pending.contains(session.id.as_str())).collect::<Vec<_>>();
    recent.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    let recent_items = recent.into_iter().take(super::tray::TRAY_MAX_RECENT_MENU_ITEMS).map(|session| super::tray::TrayRecentSessionItem {
        session_id: session.id.clone(), title: session.title.clone(), updated_at: session.updated_at.clone(),
        workspace_name: std::path::Path::new(&session.cwd).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
    }).collect();
    super::tray::TrayAttention { unread: state.unread, approvals: state.approvals, questions: state.questions, recent_items, items: state.items.into_iter().map(|item| super::tray::TrayAttentionItem {
        session_id: item.session_id, title: item.title, unread: item.unread, approvals: item.approvals, questions: item.questions,
    }).collect() }
}

static READY: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU8 = AtomicU8::new(0);
static RECORDING: AtomicBool = AtomicBool::new(false);
static TERMINAL: AtomicBool = AtomicBool::new(false);

pub fn dispatch_tray(item: &super::tray::TrayMenuItemSpec) {
    let Some(action) = item.action.as_deref() else { return; };
    let command = match action {
        "open-session" => item.session_id.as_ref().map(|id| super::tray::TrayCmd::OpenSession(id.clone())),
        "export-diagnostics" => Some(super::tray::TrayCmd::ExportDiagnostics),
        "open-logs-folder" => Some(super::tray::TrayCmd::OpenLogsFolder),
        "quit" => { crate::app::native_lifecycle::request_quit(); None },
        _ => None,
    };
    if let Some(command) = command { super::tray::tray_push(command); }
    match action {
        "show-window" | "open-session" => { PENDING.fetch_or(1, Ordering::AcqRel); },
        "new-chat" => { PENDING.fetch_or(5, Ordering::AcqRel); },
        "reload-window" => {
            if let Err(error) = crate::release::pr_preview_launcher::request_restart() { crate::app::native_dialog::warning(&crate::i18n::t(crate::app::ui_state::initial_locale(), "app.externalLinkOpenFailedTitle"), &error); }
        }
        "force-quit" => { PENDING.fetch_or(8, Ordering::AcqRel); },
        _ => {}
    }
    let attention = super::tray::tray_current_attention();
    crate::diagnostics::track::track_desktop_event("tray_action", serde_json::json!({ "action": action, "pending_count": attention.unread + attention.approvals + attention.questions }));
}

pub fn suspended(action: GlobalShortcutAction) -> bool {
    RECORDING.load(Ordering::Acquire)
        || (action == GlobalShortcutAction::SummonApp && TERMINAL.load(Ordering::Acquire))
}

pub fn set_suspended(recording: bool, terminal: bool) {
    RECORDING.store(recording, Ordering::Release);
    TERMINAL.store(terminal, Ordering::Release);
}

pub fn dispatch(action: GlobalShortcutAction) {
    if !READY.load(Ordering::Acquire) || suspended(action) { return; }
    let mask = match action { GlobalShortcutAction::SummonApp => 1, GlobalShortcutAction::CaptureScreenshot => 2 };
    PENDING.fetch_or(mask, Ordering::AcqRel);
}

pub fn shutdown() {
    READY.store(false, Ordering::Release);
    #[cfg(target_os = "macos")]
    super::shortcuts_macos::shutdown();
    PENDING.store(0, Ordering::Release);
    set_suspended(false, false);
}

pub fn attach(desktop: &Entity<crate::prelude::Desktop>, window: &mut Window, cx: &mut App) {
    super::native_menu::attach(desktop, window, cx);
    let desktop = desktop.downgrade();
    let handle = window.window_handle();
    #[cfg(target_os = "macos")]
    super::shortcuts_macos::initialize();
    #[cfg(target_os = "linux")]
    if let Err(error) = super::shortcuts_linux::initialize() { crate::diagnostics::log::warn(&error); }
    super::tray::initialize_native_tray();
    cx.on_action(|action: &NativeTrayMenuAction, _| dispatch_tray(&action.0));
    READY.store(true, Ordering::Release);
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut menu = super::native_menu::NativeMenu::default();
        let mut tray_last = None;
        let mut last_tray_refresh = std::time::Instant::now() - std::time::Duration::from_secs(1);
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
            let result = desktop.update(cx, |desktop, cx| {
                set_suspended(desktop.shortcut_recording, desktop.terminal_focused);
                menu.synchronize(desktop, cx);
                crate::diagnostics::native_diagnostics::record_session_count(desktop.sessions.len());
                #[cfg(target_os = "macos")]
                super::shortcuts_macos::synchronize();
                if last_tray_refresh.elapsed() >= std::time::Duration::from_millis(400) {
                    last_tray_refresh = std::time::Instant::now();
                    let attention = tray_snapshot(desktop);
                    let locale = desktop.locale().as_str().to_string();
                    if tray_last.as_ref() != Some(&(attention.clone(), locale.clone())) {
                        super::tray::set_native_tray_attention(attention.clone());
                        super::tray::tray_set_locale(desktop.locale());
                        #[cfg(target_os = "linux")]
                        super::tray_linux::synchronize(&attention, &locale);
                        #[cfg(target_os = "macos")]
                        {
                            if let Err(error) = super::tray_macos::synchronize(&attention, &locale) { crate::diagnostics::log::warn(&error); }
                            if crate::release::pr_preview_runtime::get_pr_preview_runtime_context().is_none() {
                                cx.set_dock_menu(super::tray::build_dock_menu(&attention, &locale).into_iter().map(dock_menu_item).collect());
                            }
                        }
                        tray_last = Some((attention, locale));
                    }
                }
                let pending = PENDING.swap(0, Ordering::AcqRel);
                if pending & 4 != 0 {
                    let request = desktop.new_session_worktree_request();
                    let _ = desktop.cmd_tx.send(crate::prelude::UiCmd::NewSession(desktop.swarm_on, desktop.tower_on, request));
                }
                if pending & 8 != 0 { desktop.capture_panel_snapshot(); cx.quit(); }
                if pending & 2 != 0 && !desktop.shortcut_recording {
                    desktop.screenshot_active = true;
                    desktop.status = desktop.tr("status.screenshot").into();
                    cx.notify();
                }
                pending
            });
            let Ok(pending) = result else { break; };
            if pending & 1 != 0 {
                if handle.update(cx, |_, window, cx| { window.activate_window(); cx.activate(true); }).is_err() { break; }
            }
        }
        shutdown();
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_shortcut_dispatch_coalesces_and_honors_suspension() {
        shutdown();
        dispatch(GlobalShortcutAction::CaptureScreenshot);
        assert_eq!(PENDING.load(Ordering::Acquire), 0);
        READY.store(true, Ordering::Release);
        dispatch(GlobalShortcutAction::CaptureScreenshot);
        dispatch(GlobalShortcutAction::CaptureScreenshot);
        dispatch(GlobalShortcutAction::SummonApp);
        assert_eq!(PENDING.swap(0, Ordering::AcqRel), 3);
        set_suspended(false, true);
        dispatch(GlobalShortcutAction::SummonApp);
        dispatch(GlobalShortcutAction::CaptureScreenshot);
        assert_eq!(PENDING.swap(0, Ordering::AcqRel), 2);
        set_suspended(true, false);
        dispatch(GlobalShortcutAction::CaptureScreenshot);
        assert_eq!(PENDING.load(Ordering::Acquire), 0);
        shutdown();
    }
}
