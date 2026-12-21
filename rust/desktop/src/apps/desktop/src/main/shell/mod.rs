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
