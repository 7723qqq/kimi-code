//! Desktop app-level main-process modules
//! (apps/desktop/src/main/app/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



#[path = "atomic-json.rs"]
pub mod atomic_json;
#[path = "deep-link.rs"]
pub mod deep_link;
#[path = "e2e-mode.rs"]
pub mod e2e_mode;
pub mod identity;
pub mod permissions;
pub mod protocol;
#[path = "quit-confirm.rs"]
pub mod quit_confirm;
pub mod relaunch;
pub mod screens;
#[path = "single-instance.rs"]
pub mod single_instance;
#[path = "uncaught-error-notice.rs"]
pub mod uncaught_error_notice;

pub use atomic_json::*;
pub use deep_link::*;
pub use e2e_mode::*;
pub use identity::*;
pub use permissions::*;
pub use protocol::*;
pub use quit_confirm::*;
pub use relaunch::*;
pub use screens::*;
pub use single_instance::*;
pub use uncaught_error_notice::*;
#[path = "runtime-environment.rs"]
pub mod runtime_environment;
#[path = "ui-state.rs"]
pub mod ui_state;
pub use runtime_environment::*;
pub use ui_state::*;

use crate::prelude::*;

#[path = "launch-state.rs"]
pub mod launch_state;
pub use launch_state::*;
#[path = "failure-dialog.rs"]
pub mod failure_dialog;
pub mod index;
pub mod lifecycle;
#[path = "native-protocol.rs"]
pub mod native_protocol;
#[path = "native-dialog.rs"]
pub mod native_dialog;
#[path = "native-services.rs"]
pub mod native_services;
#[path = "native-lifecycle.rs"]
pub mod native_lifecycle;
