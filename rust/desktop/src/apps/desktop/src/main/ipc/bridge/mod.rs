//! Browser IPC bridge types (main/ipc/bridge/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[path = "browserBridge.rs"]
pub mod browser_bridge;

pub use browser_bridge::*;
pub mod releaseBridge;
pub mod systemBridge;
pub mod windowBridge;
