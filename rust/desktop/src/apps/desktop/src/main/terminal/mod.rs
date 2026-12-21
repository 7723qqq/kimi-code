//! Local terminal: PTY manager and process inspection
//! (apps/desktop/src/main/terminal/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub mod manager;
pub mod processes;

pub use manager::*;
pub use processes::*;
