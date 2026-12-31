//! Port of `packages/app-client/src/client/index.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/client/index.ts";

pub use super::deps::{getDeviceApi, getKimiWebApi, resetKimiClientDeps, setKimiClientDeps, t, KimiClientDeps};
pub use super::observation_scope::session_observation_options;
pub use super::toast::ToastEvent;


pub const EXPORT_SURFACE: &[&str] = &[
    "super::deps::{getDeviceApi, getKimiWebApi, resetKimiClientDeps, setKimiClientDeps, t, KimiClientDeps}",
    "super::observation_scope::session_observation_options",
    "super::toast::ToastEvent"
];

pub fn export_surface() -> &'static [&'static str] {
    EXPORT_SURFACE
}
