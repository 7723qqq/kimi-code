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

/// dock-icon.ts: setDockIconChoice — the macOS-only apply step is a no-op on
/// other platforms; the persisted choice is the observable part here.
pub fn set_dock_icon_choice(choice: DockIconChoice, platform: &str, save: impl FnOnce(DockIconChoice)) {
    save(choice);
    if platform != "darwin" {
        return;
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
