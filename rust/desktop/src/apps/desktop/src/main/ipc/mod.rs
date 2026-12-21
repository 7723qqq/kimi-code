//! IPC main-process modules (apps/desktop/src/main/ipc/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



#[path = "ipc-channels.rs"]
pub mod ipc_channels;

pub mod bridge;
pub use ipc_channels::*;
pub use bridge::*;

use crate::prelude::*;
pub mod handlers;
pub mod preload;
pub mod register;
pub mod sender;
