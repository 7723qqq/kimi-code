//! Kimi Code desktop: a GPUI native frontend over the KAP backend.
//!
//! The module tree mirrors the TypeScript sources one file per module:
//! `apps/desktop/src/**` under `apps::desktop::src` and the shared
//! `packages/<name>/src/**` packages under `packages::<name>::src`. Each
//! mirrored module documents its TS source in its module doc.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]
#![allow(ambiguous_glob_reexports, hidden_glob_reexports)]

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
    apply_runtime_environment_overrides();
    init_telemetry_slice();
    if let Ok(mut slot) = deep_link_pending_slot().lock() {
        *slot = std::env::args()
            .find(|a| a.to_lowercase().starts_with("kimi-code://"));
    }
    {
        let argv: Vec<String> = std::env::args().collect();
        let (new_chat, workspace) = parse_launch_args(&argv);
        if new_chat || workspace.is_some() {
            if let Ok(mut slot) = launch_pending_slot().lock() {
                *slot = Some((new_chat, workspace));
            }
        }
    }
    refresh_font_cache_from(&read_local_json("desktop-prefs.json"));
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
    let _ = system_light_theme();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let display_bounds: Vec<Bounds<Pixels>> =
                cx.displays().iter().map(|d| d.bounds()).collect();
            let _window_task = gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Kimi Code".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    window_bounds: Some(initial_window_bounds(&display_bounds)),
                    window_min_size: Some(size(px(900.), px(480.))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Desktop::new(window, cx)),
            );
        });
    std::process::ExitCode::SUCCESS
}
