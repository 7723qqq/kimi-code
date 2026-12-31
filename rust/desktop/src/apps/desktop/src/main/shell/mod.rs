//! Shell main-process modules
//! (apps/desktop/src/main/shell/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



#[path = "dock-icon.rs"]
pub mod dock_icon;
#[path = "external-links.rs"]
pub mod external_links;
#[path = "jump-list.rs"]
pub mod jump_list;
pub mod shortcuts;
#[cfg(target_os = "macos")]
#[path = "shortcuts-macos.rs"]
mod shortcuts_macos;
#[path = "native-actions.rs"]
pub mod native_actions;
#[path = "native-menu.rs"]
pub mod native_menu;
#[cfg(target_os = "macos")]
#[path = "tray-macos.rs"]
mod tray_macos;
#[cfg(target_os = "linux")]
#[path = "native-bus.rs"]
mod native_bus;
#[cfg(target_os = "linux")]
#[path = "shortcuts-linux.rs"]
mod shortcuts_linux;
#[cfg(target_os = "linux")]
#[path = "tray-linux.rs"]
mod tray_linux;
pub mod tray;

pub use dock_icon::*;
pub use external_links::*;
pub use jump_list::*;
pub use shortcuts::*;
pub use tray::*;

use crate::prelude::*;
#[path = "context-menu.rs"]
pub mod context_menu;
pub mod menu;
pub mod taskbar;
#[path = "terminal-menu-focus.rs"]
pub mod terminal_menu_focus;
