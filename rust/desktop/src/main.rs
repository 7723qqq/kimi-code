//! Kimi Code desktop: a GPUI native frontend over the KAP backend.
//!
//! The module tree mirrors the TypeScript sources one file per module:
//! `apps/desktop/src/**` under `apps::desktop::src` and the shared
//! `packages/<name>/src/**` packages under `packages::<name>::src`. Each
//! mirrored module documents its TS source in its module doc.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]
#![allow(ambiguous_glob_reexports, hidden_glob_reexports)]
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

pub mod apps;
pub mod packages;
pub mod prelude;
pub use prelude::*;

pub use apps::desktop::src::main::{
    app, browser, diagnostics, home, ipc, release, screenshot, selftest, server, shell, system,
    terminal, window,
};
pub use apps::desktop::src::renderer;
pub use apps::desktop::src::shared::{browser_annotation, browser_user_agent, runtime_environment};

pub use packages::app_core::src::{api, conversation};
pub use packages::app_core::src::api::{hostRouting, pathEncoding};
pub use packages::app_core::src::lib::formatTokens;
pub use packages::app_client::src::client::promptId;
pub use packages::app_client::src::stores;
pub use packages::app_components::src::{chat, composer, dialogs, mobile, settings, worktree};
pub use packages::app_components::src::{file_preview_panel, files_panel};
pub use packages::app_i18n::src::i18n;

use gpui_kit::*;
use crate::i18n::{t, tr_fmt, tr_fmt_named, translate_text, Locale};
use crate::prelude::Desktop;

fn main() -> std::process::ExitCode {
    if std::env::args_os().nth(1).is_some_and(|argument| argument == "--native-package-identity") {
        println!("{}", app::identity::native_package_identity());
        return std::process::ExitCode::SUCCESS;
    }
    if let Some(code) = release::updater::run_native_update_network_entry(&std::env::args_os().collect::<Vec<_>>()) { return code; }
    if let Some(code) = release::native_update_installer::run_entry(&std::env::args_os().collect::<Vec<_>>()) { return code; }
    if let Some(code) = system::shell_env::run_shell_env_probe_entry(&std::env::args_os().collect::<Vec<_>>()) { return code; }
    if let Some(code) = release::pr_preview_processes::run_entry(&std::env::args_os().collect::<Vec<_>>()) { return code; }
    #[cfg(target_os = "macos")]
    if let Some(code) = release::pr_preview_launcher::run_url_open_probe_entry() { return code; }
    if std::env::args_os().nth(1).is_some_and(|argument| argument == browser::native_file_jobs::FILE_JOB_SWITCH) {
        return browser::native_file_jobs::run_file_job_entry();
    }
    if let Ok(directory) = std::env::var("KIMI_DESKTOP_SELFTEST_BROWSER_NATIVE") {
        return selftest::native_browser::run(&directory);
    }
    #[cfg(windows)]
    if std::env::args_os().any(|argument| argument == "--restore-lid-sleep-on-uninstall") {
        diagnostics::log::init_main_logging(&diagnostics::log::default_main_log_path());
        return std::process::ExitCode::from(system::uninstall_power_settings::restore_power_settings_for_uninstall() as u8);
    }
    let supervised_child = match release::pr_preview_launcher::initialize_child_session() {
        Ok(child) => child,
        Err(error) => { eprintln!("desktop native launcher startup failed: {error}"); return std::process::ExitCode::FAILURE; }
    };
    if !supervised_child {
        apply_runtime_environment_overrides();
        if let Err(error) = system::shell_env::resolve_shell_env() { eprintln!("desktop shell environment probe failed: {error}"); }
    }
    let is_selftest = ["KIMI_DESKTOP_SELFTEST_SHOT_LOG", "KIMI_DESKTOP_SELFTEST_WS_LOG", "KIMI_DESKTOP_SELFTEST_LOG"]
        .iter().any(|key| std::env::var_os(key).is_some());
    if !supervised_child && !is_selftest {
        return match release::pr_preview_launcher::supervise_native_desktop() {
            Ok(code) => code,
            Err(error) => { eprintln!("desktop native launcher failed: {error}"); std::process::ExitCode::FAILURE }
        };
    }
    use apps::desktop::src::main::app::single_instance::{
        acquire_single_instance_lock, instance_inbox, InstanceLaunch, InstanceScope, InstanceStartup,
    };
    let instance = (|| -> std::io::Result<InstanceStartup> {
        let argv = std::env::args_os().map(|arg| arg.into_string()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "desktop launch arguments must be valid Unicode")))
            .collect::<std::io::Result<Vec<_>>>()?;
        let startup = InstanceLaunch::new(if supervised_child { Vec::new() } else { argv }, std::env::current_dir()?)?;
        let channel = release::pr_preview_launcher::child_session().and_then(|session| session["channel"].as_str())
            .unwrap_or_else(|| release::pr_preview_launcher::channel(app::identity::native_desktop_version(), !cfg!(debug_assertions)));
        let scope = InstanceScope::new(&kimi_home(), &if supervised_child { format!("{channel}-ui") } else { channel.to_string() })?;
        acquire_single_instance_lock(scope, startup, instance_inbox().clone())
    })();
    let mut instance = match instance {
        Ok(InstanceStartup::Primary(instance)) => instance,
        Ok(InstanceStartup::Forwarded) => return std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("desktop single-instance startup failed: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    if !supervised_child {
        if let Err(error) = release::pr_preview_boot::initialize_native_pr_preview() {
            eprintln!("desktop PR preview startup failed: {error}");
        }
    }
    diagnostics::log::init_main_logging(&diagnostics::log::default_main_log_path());
    apps::desktop::src::main::server::windows_bash_runtime::prune_unused_windows_bash_runtimes();
    apps::desktop::src::renderer::uiPreferencesBoot::boot_ui_preferences(
        "desktop-prefs.json",
        &mut |key| {
            apps::desktop::src::main::diagnostics::log::log_info(&format!("ui-pref-boot:{key}"));
        },
    );
    {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let roots: Vec<std::path::PathBuf> = apps::desktop::src::main::diagnostics::log::diagnostic_roots()
            .into_iter()
            .map(std::path::PathBuf::from)
            .collect();
        let pruned = apps::desktop::src::main::diagnostics::log_retention::prune_diagnostic_files(
            now_ms,
            &roots,
            diagnostics::log::MAIN_LOG_FILE,
            diagnostics::log::INCIDENTS_DIR,
            diagnostics::log::CRASH_DUMPS_DIR,
        );
        if pruned > 0 {
            apps::desktop::src::main::diagnostics::log::log_info(&format!(
                "pruned {pruned} expired diagnostic files"
            ));
        }
    }
    let boot_prefs = read_local_json("desktop-prefs.json");
    apps::desktop::src::renderer::uiPreferencesBoot::apply_boot_preferences(&boot_prefs);
    refresh_font_cache_from(&boot_prefs);
    if let Ok(log_path) = std::env::var("KIMI_DESKTOP_SELFTEST_SHOT_LOG") {
        let result = capture_screenshot_region(100, 100, 400, 300);
        let (code, text) = match &result {
            Ok(path) => {
                let magic_ok = std::fs::read(path)
                    .map(|b| b.len() > 8 && b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4e && b[3] == 0x47)
                    .unwrap_or(false);
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                (
                    if magic_ok { 0 } else { 1 },
                    format!(
                        "capture ok path={} size={} png={magic_ok}\n",
                        path.to_string_lossy(),
                        size
                    ),
                )
            }
            Err(e) => (1, format!("capture failed: {e}\n")),
        };
        let write_ok = std::fs::write(&log_path, text).is_ok();
        return std::process::ExitCode::from((if write_ok { code } else { 1 }) as u8);
    }
    if let Ok(log_path) = std::env::var("KIMI_DESKTOP_SELFTEST_WS_LOG") {
        return std::process::ExitCode::from(selftest_ws(&log_path) as u8);
    }
    if let Ok(log_path) = std::env::var("KIMI_DESKTOP_SELFTEST_LOG") {
        return std::process::ExitCode::from(selftest(&log_path) as u8);
    }
    let mut native_services = app::native_services::NativeDesktopServices::start();
    let _ = system_light_theme();
    let application = gpui_kit::application().with_assets(apps::desktop::src::renderer::assets::KimiAssets);
    #[cfg(target_os = "macos")]
    release::pr_preview_launcher::install_native_url_handlers(&application);
    application.run(|cx| {
            gpui_kit::init(cx);
            let fonts = cx.text_system().clone();
            let install = cx.background_executor().spawn(async move { packages::app_core::src::composables::native_fonts::initialize(&fonts) });
            cx.spawn(async move |cx: &mut AsyncApp| {
                if let Err(error) = install.await { diagnostics::log::warn(&error); }
                cx.update(|cx| cx.refresh_windows());
            }).detach();
            if let Err(error) = shell::dock_icon::init_native_dock_icon() { diagnostics::log::warn(&error); }
            diagnostics::log::log_startup("app-ready", None);
            let display_bounds: Vec<Bounds<Pixels>> =
                cx.displays().iter().map(|d| d.bounds()).collect();
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some(app::index::app_name_override(&release::pr_preview_launcher::host_identity().0).unwrap_or("Kimi Code").into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    app_id: Some(app::identity::native_app_id()),
                    window_bounds: Some(initial_window_bounds(&display_bounds)),
                    window_min_size: Some(size(px(900.), px(480.))),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    app::native_dialog::attach(window, cx);
                    diagnostics::native_diagnostics::attach(window, cx);
                    diagnostics::log::log_startup("window-created", None);
                    let desktop = cx.new(|cx| Desktop::new(window, cx));
                    shell::native_actions::attach(&desktop, window, cx);
                    app::native_lifecycle::attach(&desktop, window, cx);
                    diagnostics::startup_milestones::record_renderer_milestone(
                        &serde_json::json!({"milestone":"ui-mounted"}),
                        |step| diagnostics::log::log_startup(step, None),
                        |phase, duration_ms| diagnostics::track::track_desktop_event("startup_timing", serde_json::json!({"phase":phase,"duration_ms":duration_ms})),
                        diagnostics::log::uptime_ms() as i64,
                    );
                    desktop
                },
            ).detach_and_log_err(cx);
        });
    native_browser_find_shutdown();
    native_download_shutdown();
    let instance_listener_shutdown = instance.stop_accepting();
    app::native_lifecycle::cancel_pending();
    let updater_shutdown = release::updater::shutdown_native_updater();
    let backend_shutdown = shutdown_desktop_backends();
    let instance_shutdown = instance_listener_shutdown.and(instance.shutdown());
    let native_shutdown = native_services.shutdown();
    if let Err(error) = &updater_shutdown { eprintln!("desktop updater shutdown failed: {error}"); }
    if let Err(error) = &backend_shutdown { eprintln!("desktop shutdown failed: {error}"); }
    if let Err(error) = &instance_shutdown { eprintln!("desktop single-instance shutdown failed: {error}"); }
    if let Err(error) = &native_shutdown { eprintln!("desktop native services shutdown failed: {error}"); }
    if updater_shutdown.is_ok() && backend_shutdown.is_ok() && instance_shutdown.is_ok() && native_shutdown.is_ok() {
        app::launch_state::mark_clean_exit();
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
