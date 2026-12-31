//! Ported from apps/desktop/src/main/shell/dock-icon.ts (50 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockIconChoice {
    Light,
    Dark,
}

impl DockIconChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockIconEnv {
    pub is_packaged: bool,
    pub resources_path: String,
    pub app_path: String,
    pub is_dark: bool,
}

pub fn apply_dock_icon(choice: DockIconChoice, platform: &str, save: impl FnOnce(DockIconChoice)) {
    set_dock_icon_choice(choice, platform, save);
}

pub fn init_dock_icon(env: &DockIconEnv) -> String {
    if cfg!(target_os = "macos") {
        if let Err(error) = apply_native_dock_icon(if env.is_dark { DockIconChoice::Dark } else { DockIconChoice::Light }) { crate::diagnostics::log::warn(&error); }
    }
    dock_icon_path(env)
}

pub fn init_native_dock_icon() -> Result<(), String> {
    let state = crate::app::ui_state::read_ui_state_value();
    let choice = crate::app::ui_state::get_dock_icon_choice(&crate::app::ui_state::default_ui_state_file())
        .or_else(|| state["dock_icon_choice"].as_str());
    apply_native_dock_icon(if choice == Some("dark") { DockIconChoice::Dark } else { DockIconChoice::Light })
}

pub fn apply_native_dock_icon(choice: DockIconChoice) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject, MainThreadMarker};
        use objc2_app_kit::NSApplication;
        use objc2_foundation::NSData;
        let main_thread = MainThreadMarker::new().ok_or("Dock icon updates must run on the main thread")?;
        let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
        let bytes: &[u8] = match (crate::release::pr_preview_launcher::channel(&version, packaged), choice) {
            ("canary" | "dev-canary", DockIconChoice::Light) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon-canary.png")),
            ("canary" | "dev-canary", DockIconChoice::Dark) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon-canary-dark.png")),
            ("preview", DockIconChoice::Light) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon-preview.png")),
            ("preview", DockIconChoice::Dark) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon-preview-dark.png")),
            (_, DockIconChoice::Light) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon.png")),
            (_, DockIconChoice::Dark) => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/build/icon-dark.png")),
        };
        let data = NSData::with_bytes(bytes);
        let image: *mut AnyObject = unsafe { msg_send![class!(NSImage), alloc] };
        let image: *mut AnyObject = unsafe { msg_send![image, initWithData: &*data] };
        let image = unsafe { Retained::from_raw(image) }.ok_or("Could not decode the native Dock icon")?;
        let application = NSApplication::sharedApplication(main_thread);
        unsafe { let _: () = msg_send![&*application, setApplicationIconImage: &*image]; }
    }
    Ok(())
}

/// dock-icon.ts: dockIconPath — `<root>/build/icon[-dark].png`.
pub fn dock_icon_path(env: &DockIconEnv) -> String {
    let root = if env.is_packaged { &env.resources_path } else { &env.app_path };
    format!(
        "{}/build/{}",
        root.trim_end_matches(['/', '\\']),
        if env.is_dark { "icon-dark.png" } else { "icon.png" }
    )
}

/// dock-icon.ts: isDockIconChoice
pub fn is_dock_icon_choice(value: &str) -> bool {
    value == "light" || value == "dark"
}

pub fn set_dock_icon_choice(choice: DockIconChoice, platform: &str, save: impl FnOnce(DockIconChoice)) {
    save(choice);
    if platform == "darwin" {
        if let Err(error) = apply_native_dock_icon(choice) { crate::diagnostics::log::warn(&error); }
    }
}

pub fn dock_icon_self_checks() -> Result<(), String> {
    let env = DockIconEnv {
        is_packaged: true,
        resources_path: "/app/resources".into(),
        app_path: "/app".into(),
        is_dark: false,
    };
    if dock_icon_path(&env) != "/app/resources/build/icon.png" {
        return Err("packaged light".into());
    }
    let env = DockIconEnv { is_dark: true, ..env };
    if dock_icon_path(&env) != "/app/resources/build/icon-dark.png" {
        return Err("packaged dark".into());
    }
    let env = DockIconEnv { is_packaged: false, ..env };
    if dock_icon_path(&env) != "/app/build/icon-dark.png" {
        return Err("unpacked".into());
    }
    if !is_dock_icon_choice("light") || !is_dock_icon_choice("dark") || is_dock_icon_choice("auto") {
        return Err("choice parse".into());
    }
    let mut saved = None;
    set_dock_icon_choice(DockIconChoice::Dark, "linux", |c| saved = Some(c));
    if saved != Some(DockIconChoice::Dark) {
        return Err("save callback".into());
    }
    Ok(())
}
