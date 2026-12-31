//! Port of `apps/desktop/src/renderer/lib/dockIconChoice.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::Mutex;
use std::sync::OnceLock;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/dockIconChoice.ts";
pub const TS_LINES: usize = 40;
pub const STORAGE_KEY_DOCK_ICON_CHOICE: &str = "kimi-web.dock-icon-choice";

pub type DockIconChoice = String;

pub trait DockIconBridge {
    fn set_dock_icon_choice(&self, choice: &str) -> bool;
}

pub fn load_dock_icon_choice(value: Option<&str>) -> DockIconChoice {
    if value == Some("dark") { "dark".to_string() } else { "light".to_string() }
}

fn state() -> &'static Mutex<DockIconChoice> {
    static STATE: OnceLock<Mutex<DockIconChoice>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(load_dock_icon_choice(None)))
}

pub fn can_set_dock_icon_choice(bridge: Option<&dyn DockIconBridge>) -> bool {
    bridge.is_some()
}

fn bridge(available: bool) -> bool {
    available
}

fn push(choice: &str, bridge: Option<&dyn DockIconBridge>) -> bool {
    push_dock_icon_choice(choice, bridge)
}

pub fn push_dock_icon_choice(choice: &str, bridge: Option<&dyn DockIconBridge>) -> bool {
    match bridge {
        Some(b) => b.set_dock_icon_choice(choice),
        None => false,
    }
}

pub fn use_dock_icon_choice() -> String {
    state().lock().unwrap().clone()
}

pub fn set_dock_icon_choice(choice: &str, bridge: Option<&dyn DockIconBridge>) -> String {
    let value = load_dock_icon_choice(Some(choice));
    *state().lock().unwrap() = value.clone();
    push_dock_icon_choice(&value, bridge);
    value
}

pub struct DesktopDockIconBridge {
    pub platform: String,
    pub state_file: std::path::PathBuf,
}

impl Default for DesktopDockIconBridge {
    fn default() -> Self {
        Self {
            platform: if cfg!(target_os = "macos") {
                "darwin"
            } else if cfg!(windows) {
                "win32"
            } else {
                "linux"
            }
            .to_string(),
            state_file: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
        }
    }
}

impl DockIconBridge for DesktopDockIconBridge {
    fn set_dock_icon_choice(&self, choice: &str) -> bool {
        use crate::apps::desktop::src::main::shell::dock_icon;
        let parsed = if choice == "dark" {
            dock_icon::DockIconChoice::Dark
        } else if choice == "light" {
            dock_icon::DockIconChoice::Light
        } else {
            return false;
        };
        dock_icon::set_dock_icon_choice(parsed, &self.platform, |saved| {
            crate::apps::desktop::src::main::app::ui_state::save_dock_icon_choice(
                saved.as_str(),
                &self.state_file,
            );
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge;
    impl DockIconBridge for Bridge {
        fn set_dock_icon_choice(&self, _: &str) -> bool { true }
    }

    #[core::prelude::v1::test]
    fn defaults_light_and_pushes() {
        assert_eq!(load_dock_icon_choice(None), "light");
        assert_eq!(load_dock_icon_choice(Some("dark")), "dark");
        assert_eq!(load_dock_icon_choice(Some("other")), "light");
        assert!(!can_set_dock_icon_choice(None));
        assert!(can_set_dock_icon_choice(Some(&Bridge)));
        assert_eq!(set_dock_icon_choice("dark", Some(&Bridge)), "dark");
        assert_eq!(use_dock_icon_choice(), "dark");
    }
}